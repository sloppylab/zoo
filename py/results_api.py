"""Evidence of ideas: structured results from table `idea_results` (scripts/extract_results.py + load_idea_results.py).
GET /api/idea-results?slug=  -> {results: [...], summary}   GET /api/idea-evidence -> {slug: summary} for the ranked list. The Rust serve must port it.
summary (fit results only) = {n, partial, excluded, papers, better, worse, same, median_gain (median relative gain in %, metric direction applied; positive = A is better), pct_better}.
Slugs merged into another idea (seeds/idea_decisions.csv) are counted on the idea they were merged into."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import statistics, threading, time, pgdb, ideas_api

_C = {"t": 0, "d": None}; _L = threading.Lock()
COLS = ("uid paper idea idea_name source anchor comparison a_label b_label metric benchmark value_a value_b unit delta delta_rel higher_better direction "
        "scale params_b tokens_b setting quote section caption fit fit_reason").split()


def _rows(root, db_path):
    with _L:
        if _C["d"] is not None and time.time() - _C["t"] < 15: return _C["d"]
    try:
        db = pgdb.connect("file:%s?mode=ro" % db_path, uri=True)
        rs = [dict(zip(COLS, r)) for r in db.execute("select %s from idea_results order by paper, anchor, uid" % ",".join(COLS))]
    except Exception: rs = []
    gone = ideas_api.build_index(root, db_path)["gone"]
    for r in rs:
        r["idea"] = gone.get(r["idea"], r["idea"])
        d = r["delta_rel"]; r["gain"] = None if d is None else round(100 * d * (1 if r["higher_better"] else -1), 2)
    with _L: _C.update(t=time.time(), d=rs)
    return rs


def summarize(rs):
    """counts over results that FIT only; partial and excluded are counted separately."""
    part = sum(1 for r in rs if r.get("fit") == "partial"); exc = sum(1 for r in rs if r.get("fit") == "nofit")
    rs = [r for r in rs if r.get("fit") in ("fit", None)]   # not yet judged counts as shown
    k = {x: sum(1 for r in rs if r["direction"] == x) for x in ("better", "worse", "same")}
    g = [r["gain"] for r in rs if r["gain"] is not None]
    return dict(k, partial=part, excluded=exc, n=len(rs), papers=len({r["paper"] for r in rs}), median_gain=round(statistics.median(g), 2) if g else None,
                pct_better=round(100 * k["better"] / len(rs), 1) if rs else None)


def for_idea(root, db_path, slug):
    rs = [r for r in _rows(root, db_path) if r["idea"] == slug]
    return {"results": rs, "summary": summarize(rs)}


def all_summary(root, db_path):
    by = {}
    for r in _rows(root, db_path): by.setdefault(r["idea"], []).append(r)
    return {s: summarize(v) for s, v in by.items() if any(r.get("fit") in ("fit", None) for r in v)}
