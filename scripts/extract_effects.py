#!/usr/bin/env python3
"""Effects ledger ("does it work?"): ablation / comparison tables of every parsed paper -> library/arxiv/<yymm>/<id>/extract/effects.v1.json.

Builds on scripts/extract_results.py (same cell-pointing design: Haiku only names rows/columns + the change, code reads the numbers and verifies
them verbatim against the row). Differences: works on ALL parsed papers (no paragraph labels needed), Haiku also names the change ("change") and maps it
to a registry idea slug when one fits (hints = the paper's own labelled ideas + the most-cited registry ideas); unmapped changes keep idea = "c:<normalised change>".
Cache: effects.v1.raw.json holds each Haiku answer by prompt sha. Calls are logged in obs (run step "effects").
Usage: .venv/bin/python -I scripts/extract_effects.py [--paper ID ...] [--limit N] [--roles ablation,...] [--workers 4] [--dry-run]"""
import sys, os, re, json, glob, argparse, time, threading
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE); sys.path.insert(0, os.path.join(HERE, "pilot")); sys.path.insert(0, os.path.join(ROOT, "py"))
import extract_results as X
VERSION = "e1"
CODE = "c2"
HINTS = 120

SYS2 = X.SYSTEM.replace(
    "You map rows/columns of a paper's results table to research ideas.",
    "You find 'does it work?' evidence in a paper's ablation / results table: rows where a baseline is compared with the same system plus one change.") + """
Extra for this task: every comparison also carries "change": the name of what differs between A and B as a short canonical technique name (2-6 words, the name the field uses, e.g. "QK-norm", "multi-token prediction", "rotary position embedding", "FineWeb-Edu filtering", "learning-rate warmup 2000 steps"), not a sentence and not the paper's private row label like "Variant 3".
"idea" is the slug from the list when the change IS that listed idea, else null. Ablation rows like "w/o X" / "- X" / "no X": A = the full model (has X), B = the row without X, change = X.
Rows like "+ X" below a baseline row: A = the "+ X" row, B = the baseline row. Scale or size sweeps of one family: only when the table is about scaling.
Compare against the plain baseline row, not against another variant; one comparison per (change, A row, B row). The change must be a technique, data or training choice the authors chose to test; skip comparisons whose only difference is the model brand or an unexplained variant id. When the table has grouped columns (a group header over several columns), say the group in "metric" and compare cells of the same group only."""
SYS2 = SYS2.replace('"idea":"<slug from the list>"', '"idea":"<slug from the list or null>","change":"<name of the change>"').replace('{"idea":"...",', '{"idea":null,"change":"...",')
SYS2 = SYS2.replace("Use only slugs from the list; skip a comparison when no listed idea fits.", "Use only slugs from the list, else null; never skip a clean comparison because no idea is listed.")
X.SYSTEM = SYS2   # haiku() and the cache key read it

_lock = threading.Lock(); RUN = None


def hint_ideas(ax, reg, top):
    lab = X.labels(ax); own = X.paper_ideas(lab, reg) if lab else []
    seen = {s for s, _ in own}
    return own[:40] + [h for h in top if h[0] not in seen]


def top_ideas(reg):
    r = sorted(reg.values(), key=lambda i: -len(i.get("papers") or []))
    skip = re.compile(r"^(attention|transformer|model|dense-model|benchmark|evaluation|training|data|dataset)$")
    return [(i["slug"], i["name"]) for i in r if len(i.get("papers") or []) >= 3 and not skip.match(i["slug"])][:HINTS]


def call(prompt, cache):
    """Haiku call with obs accounting; same cache protocol as extract_results.haiku."""
    import llm_claude
    k = X.sha(X.SYSTEM, prompt)
    if k in cache: return cache[k], False
    last = None
    for _ in range(2):
        try:
            txt, u = llm_claude.chat(X.SYSTEM, prompt, model="haiku", timeout=300)
            with _lock:
                if RUN: RUN.llm("claude-haiku", u.get("prompt_tokens", 0), u.get("completion_tokens", 0), usd=0)
            m = re.search(r"\{.*\}", txt, re.S)
            j = json.loads(m.group(0)) if m else {"comparisons": []}
            cache[k] = j; return j, True
        except Exception as e: last = e
    raise RuntimeError("haiku failed: %s" % last)


def normalise(answer, names):
    """Make Haiku's answer fit table_results: unknown / null idea -> synthetic key c:<normalised change>, registered in names."""
    out = []
    for c in answer.get("comparisons") or []:
        ch = X.ws(c.get("change"))[:80]
        if not ch: continue
        s = c.get("idea")
        if s not in names:
            s = "c:" + X.nz(ch)[:60]; names[s] = ch
        out.append(dict(c, idea=s, change=ch))
    return out


def run_paper(ax, roles, workers, dry, top, reg):
    d = X.paper_dir(ax); docf = os.path.join(d, "parsed", "doc.json")
    if not os.path.isfile(docf): return None
    doc = json.load(open(docf, encoding="utf-8"))
    tabs = [c for c in doc["chunks"] if c["kind"] == "table" and c.get("table", {}).get("rows") and c["role"].replace("appendix-", "") in roles]
    if not tabs: return None
    ideas = hint_ideas(ax, reg, top)
    jobs = [(c, part, idx, X.prompt_for(c, part, idx, ideas)) for c in tabs for part, idx in X.table_parts(c)]
    insha = X.sha(VERSION, CODE, X.SYSTEM, json.dumps(ideas), *[j[3] for j in jobs])
    out_f = os.path.join(d, "extract", "effects.v1.json"); raw_f = os.path.join(d, "extract", "effects.v1.raw.json")
    if os.path.isfile(out_f):
        o = json.load(open(out_f))
        if o.get("input_sha") == insha and o.get("complete"): return o
    if dry: return {"tables": len(jobs), "ideas": len(ideas)}
    cache = json.load(open(raw_f)) if os.path.isfile(raw_f) else {}
    stats = {"tables": len(jobs), "calls": 0, "rejected_idea": 0, "rejected_index": 0, "rejected_unit": 0, "rejected_verbatim": 0, "skipped_nonnumeric": 0}
    errors = []

    def one(j):
        try: return j, call(j[3], cache)
        except Exception as e: errors.append(str(e)[:200]); return j, None
    res = []; names = dict(ideas)
    with ThreadPoolExecutor(workers) as ex:
        for j, ans in ex.map(one, jobs):
            if ans is None: continue
            if ans[1]: stats["calls"] += 1
            chg = {}
            comps = normalise(ans[0], names)
            for r in X.table_results(ax, j[0], j[1], j[2], {"comparisons": comps}, list(names.items()), stats): res.append(r)
    os.makedirs(os.path.dirname(raw_f), exist_ok=True); json.dump(cache, open(raw_f, "w"))
    for r in res:
        r["concept"] = r["idea_name"]; r["registry"] = None if r["idea"].startswith("c:") else r["idea"]
    res = X.dedupe(res); stats["results"] = len(res)
    o = {"paper": ax, "version": VERSION, "input_sha": insha, "complete": not errors, "errors": errors, "stats": stats, "run_at_unix": int(time.time()), "results": res}
    json.dump(o, open(out_f, "w"), ensure_ascii=False)
    return o


def main():
    global RUN
    ap = argparse.ArgumentParser(); ap.add_argument("--paper", nargs="*"); ap.add_argument("--limit", type=int); ap.add_argument("--skip", type=int, default=0)
    ap.add_argument("--roles", default="ablation"); ap.add_argument("--workers", type=int, default=4); ap.add_argument("--dry-run", action="store_true"); a = ap.parse_args()
    roles = tuple(a.roles.split(",")); reg = X.registry(); top = top_ideas(reg)
    ids = a.paper or sorted(f.split(os.sep)[-3] for f in glob.glob(os.path.join(X.lib(), "arxiv", "*", "*", "parsed", "doc.json")))
    if not a.dry_run:
        import obs; RUN = obs.Run("effects", item="ablation tables", version="haiku", params={"roles": roles}, heartbeat=True); RUN.finish_at_exit()
    n = tot = 0
    todo = ids[a.skip:]
    if a.limit: todo = todo[:a.limit * 3]
    def work(ax):
        try: return ax, run_paper(ax, roles, 1, a.dry_run, top, reg)
        except Exception as e: return ax, {"stats": {"error": str(e)[:200]}}
    with ThreadPoolExecutor(a.workers) as ex:
        for ax, o in ex.map(work, todo):
            if o is None: continue
            if a.limit and n >= a.limit: continue
            n += 1; tot += (o.get("stats") or {}).get("results", 0)
            print(ax, json.dumps(o.get("stats", o)), flush=True)
    print("papers", n, "results", tot)
    if RUN:
        RUN.metrics({"papers": n, "results": tot}); RUN.end("ok")


if __name__ == "__main__": main()
