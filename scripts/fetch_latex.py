"""LaTeX-only paper download: one arXiv e-print request per paper, 3 s apart (arXiv's limit for automated clients), then
`zoo paper parse` on each batch as it lands. Writes library/arxiv/<yymm>/<id>/v<N>/source.tar.gz (or paper.pdf when the
e-print is itself a PDF: the parser's fallback reads it). Skips papers that already have a source or a parsed doc.
usage: .venv/bin/python -I scripts/fetch_latex.py <queue file> [batch=25]
Faster than `zoo paper fetch --bulk` (3 requests per paper: Atom metadata, source, PDF); metadata comes later from that tool."""
import os, sys, time, subprocess, urllib.request, urllib.error
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "py"))
import pgdb

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
LIB = os.path.join(ROOT, "library", "arxiv")
ZOO = os.path.join(ROOT, "..", ".cache", "target", "release", "zoo")
GAP = 3.0


def have(ax):
    d = os.path.join(LIB, ax.split(".")[0], ax)
    if os.path.isfile(os.path.join(d, "parsed", "doc.json")): return True
    return os.path.isdir(d) and any(os.path.isfile(os.path.join(d, v, f)) for v in os.listdir(d) if v.startswith("v") for f in ("source.tar.gz", "paper.pdf"))


def main():
    ids = [l.strip() for l in open(sys.argv[1]) if l.strip()]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 25
    ver = dict(pgdb.connect().execute("select arxiv_id, latest_version from papers where arxiv_id = any(?)", (ids,)).fetchall())
    todo = [a for a in ids if not have(a)]
    print("queue %d, to fetch %d" % (len(ids), len(todo)), flush=True)
    batch, last, ok, fail, t0 = [], 0.0, 0, 0, time.time()
    for i, ax in enumerate(todo, 1):
        v = ver.get(ax) or 1
        wait = 0
        for attempt in range(5):
            time.sleep(max(0.0, GAP + wait - (time.time() - last))); last = time.time()
            req = urllib.request.Request("https://arxiv.org/e-print/%sv%d" % (ax, v), headers={"User-Agent": "zoo-paper-library/1.0"})
            try:
                with urllib.request.urlopen(req, timeout=120) as r:
                    body, ct = r.read(), r.headers.get("Content-Type", "")
                break
            except urllib.error.HTTPError as e:
                if e.code in (429, 503): wait = min(300, 30 * 2 ** attempt); print("  %s HTTP %d, backing off %ds" % (ax, e.code, wait), flush=True); continue
                body = None; print("  %s HTTP %d" % (ax, e.code), flush=True); break
            except Exception as e:
                body = None; wait = 10; print("  %s %s" % (ax, str(e)[:80]), flush=True)
        else:
            body = None
        if not body: fail += 1; continue
        d = os.path.join(LIB, ax.split(".")[0], ax, "v%d" % v); os.makedirs(d, exist_ok=True)
        name = "paper.pdf" if ("pdf" in ct or body[:4] == b"%PDF") else "source.tar.gz"
        tmp = os.path.join(d, name + ".part"); open(tmp, "wb").write(body); os.replace(tmp, os.path.join(d, name))
        ok += 1; batch.append(ax)
        if len(batch) >= n or i == len(todo):
            p = subprocess.run(["nice", "-n", "10", ZOO, "paper", "parse"] + batch, capture_output=True, text=True, cwd=ROOT)
            rate = ok / max(1e-9, (time.time() - t0) / 3600)
            print("%s fetched %d/%d (fail %d, %.0f/h) | %s" % (time.strftime("%H:%M:%S"), i, len(todo), fail, rate, (p.stdout + p.stderr).strip().splitlines()[-1:]), flush=True)
            batch = []
    print("FETCH-LATEX-DONE ok %d fail %d" % (ok, fail), flush=True)


if __name__ == "__main__":
    main()
