"""Parse re-audit sampler, seed 2029: 30 LaTeX chunks (24 non-table + 6 table) + 10 pdf-2 fallback chunks, over all parsed papers.
usage: python3 scripts/audit/sample_parse7.py  -> tests/audit/packets_p7/parse.jsonl"""
import glob, json, os, random, re, subprocess, sys, tarfile
ZOO = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
sys.argv = sys.argv[:1]
src = open(os.path.join(ZOO, "scripts/audit/sample.py")).read()
head = src.split("# ---------------- a. parse ----------------")[1].split("doc = {}")[0]   # reuse tex_of/locate/raw_span verbatim
import re as _re
g = {"os": os, "re": re, "glob": glob, "tarfile": tarfile, "json": json}
exec("def clip(s, n): s = s or ''; return s if len(s) <= n else s[:n] + ' ...[cut]'\n" + head, g)
RNG = random.Random(2029)
def clip(s, n): s = s or ""; return s if len(s) <= n else s[:n] + " ...[cut]"
docs = {}
for f in sorted(glob.glob(ZOO + "/library/arxiv/*/*/parsed/doc.json")):
    pdir = os.path.dirname(os.path.dirname(f)); docs[os.path.basename(pdir)] = (pdir, json.load(open(f)))
print("papers", len(docs))
lat = [(a, p, c) for a, (p, d) in docs.items() if d["version"] == "latex-7" and g["tex_of"](p) for c in d["chunks"] if len(c.get("text") or "") > 60]
pdf = [(a, p, c) for a, (p, d) in docs.items() if d["version"] == "pdf-2" for c in d["chunks"] if len(c.get("text") or "") > 60]
tabs = [x for x in lat if x[2]["kind"] == "table"]; oth = [x for x in lat if x[2]["kind"] != "table"]
pick = RNG.sample(oth, 24) + RNG.sample(tabs, 6) + RNG.sample(pdf, 10)
_pdf = {}
def pdftxt(pdir):
    if pdir not in _pdf:
        p = glob.glob(pdir + "/v*/paper.pdf"); _pdf[pdir] = subprocess.run(["pdftotext", "-layout", sorted(p)[-1], "-"], capture_output=True, text=True).stdout if p else ""
    return _pdf[pdir]
def pdfplain(pdir):
    p = glob.glob(pdir + "/v*/paper.pdf")
    return subprocess.run(["pdftotext", sorted(p)[-1], "-"], capture_output=True, text=True).stdout if p else ""
rows = []
for k, (a, p, c) in enumerate(pick):
    d = docs[a][1]; r = {"id": f"p7-{k:02d}", "paper": a, "parser": d["version"], "anchor": c["anchor"], "kind": c["kind"], "section": c.get("section"), "role": c.get("role"), "text": clip(c["text"], 1500)}
    if c["kind"] == "table": r["table"] = clip(json.dumps(c.get("table"), ensure_ascii=False), 2500)
    if d["version"] == "latex-7":
        s = g["raw_span"](p, c)
        if not s and c["kind"] == "table":   # caption not found verbatim: fall back to header/first rows (sliding 4-word window)
            hit = g["locate"](g["tex_of"](p), "\n".join(c["text"].split("\n")[1:6]), 3)
            if hit:
                fn, src, pos = hit; a = max(src.rfind("\\begin{table", 0, pos), pos - 1500)
                s = {"file": fn, "located_by": "rows", "raw": src[a:pos + 2500]}
        r["source"] = s or "NOT_FOUND"

    else:
        t = pdftxt(p); w = re.findall(r"[A-Za-z]{4,}", c["text"])[:6]; pos = -1
        pat = re.compile(r"\W+".join(map(re.escape, w[:4]))) if len(w) >= 4 else None
        m = pat.search(t) if pat else None
        if m: r["source"] = {"raw": clip(t[max(0, m.start() - 200): m.start() + 2200], 2400)}
        else:   # sliding window over the plain (non-layout) text; math glyphs often break the first words
            hit = g["locate"]([("pdf", pdfplain(p))], c["text"], 4)
            r["source"] = {"located_by": "plain-window", "raw": hit[1][max(0, hit[2] - 300): hit[2] + 2400]} if hit else "NOT_FOUND"
    if isinstance(r["source"], dict): r["source"]["raw"] = clip(r["source"]["raw"], 3200)
    rows.append(r)
with open(ZOO + "/tests/audit/packets_p7/parse.jsonl", "w") as f:
    for r in rows: f.write(json.dumps(r, ensure_ascii=False) + "\n")
print(len(rows), sum(r["source"] == "NOT_FOUND" for r in rows), "not found")
