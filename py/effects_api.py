"""Effects ledger ("does it work?"): measured A (baseline + change) vs B (baseline) comparisons from ablation tables of every parsed paper (table `effects`,
scripts/extract_effects.py + load_effects.py). Stdlib only; the Rust serve must port it.
GET /api/effects                -> {concepts: [{key, name, registry, n, papers, better, worse, same, median_gain, pct_better, paper_up, paper_down, conflict}], total}
GET /api/effect?key=            -> {key, name, registry, summary, results: [...], papers: {id: {up, down, median}}}   (key = registry slug or c:<name>; also the idea page's data)
Conflict = at least one paper where the change helped (median gain >= +1%) and one where it hurt (<= -1%). Merged idea slugs are folded like results_api does."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import statistics, threading, time, pgdb, ideas_api

_C = {"t": 0, "d": None}; _L = threading.Lock()
COLS = ("paper uid concept concept_name registry change anchor a_label b_label benchmark metric value_a value_b unit delta delta_rel higher_better direction gain "
        "scale params_b tokens_b setting quote section caption fit fit_reason").split()
THR = 1.0   # % relative gain that counts as up / down for a paper


def _rows(root, db_path):
    with _L:
        if _C["d"] is not None and time.time() - _C["t"] < 60: return _C["d"]
    try:
        db = pgdb.connect("file:%s?mode=ro" % db_path, uri=True)
        rs = [dict(zip(COLS, r)) for r in db.execute("select %s from effects order by paper, anchor, uid" % ",".join(COLS))]
        titles = dict(db.execute("select arxiv_id, title from papers where arxiv_id in (select distinct paper from effects)").fetchall())
    except Exception: rs, titles = [], {}
    gone = {}
    for dcs in ideas_api.read_decisions(root):   # decisions "same": b is an alias of a (cheap, instead of ideas_api.build_index)
        if dcs.get("decision") == "same": gone[dcs["b"]] = dcs["a"]
    for b in list(gone):
        a, hops = gone[b], 0
        while a in gone and hops < 10: a = gone[a]; hops += 1
        gone[b] = a
    for r in rs:
        k = gone.get(r["concept"], r["concept"]); r["concept"] = k
        r["registry"] = None if k.startswith("c:") else k
    d = {"rows": rs, "titles": titles}
    if rs:
        with _L: _C.update(t=time.time(), d=d)
    return d


def papers_of(rs):
    """per paper: how the change fared (median gain over its fit rows)."""
    by = {}
    for r in rs:
        if r["gain"] is not None and r.get("fit") in ("fit", None): by.setdefault(r["paper"], []).append(r["gain"])
    return {p: {"n": len(g), "median": round(statistics.median(g), 2), "up": statistics.median(g) >= THR, "down": statistics.median(g) <= -THR} for p, g in by.items()}


def summarize(rs):
    """counts over results that FIT (A vs B isolates the change) or are not yet judged; partial / excluded are counted separately."""
    part = sum(1 for r in rs if r.get("fit") == "partial"); exc = sum(1 for r in rs if r.get("fit") == "nofit")
    rs = [r for r in rs if r.get("fit") in ("fit", None)]
    k = {x: sum(1 for r in rs if r["direction"] == x) for x in ("better", "worse", "same")}
    g = [r["gain"] for r in rs if r["gain"] is not None]; pp = papers_of(rs)
    up = sorted(p for p, v in pp.items() if v["up"]); down = sorted(p for p, v in pp.items() if v["down"])
    return dict(k, partial=part, excluded=exc, n=len(rs), papers=len({r["paper"] for r in rs}), median_gain=round(statistics.median(g), 2) if g else None,
                pct_better=round(100 * k["better"] / len(rs), 1) if rs else None, paper_up=up, paper_down=down, conflict=bool(up and down))


def concepts(root, db_path):
    by = {}
    for r in _rows(root, db_path)["rows"]: by.setdefault(r["concept"], []).append(r)
    out = []
    for k, rs in by.items():
        if not any(r.get("fit") in ("fit", None) for r in rs): continue
        s = summarize(rs); nm = max((r["concept_name"] for r in rs), key=lambda x: sum(1 for r in rs if r["concept_name"] == x))
        out.append(dict(s, key=k, name=nm, registry=rs[0]["registry"]))
    out.sort(key=lambda c: (-c["papers"], -c["n"], c["name"]))
    return {"concepts": out, "total": sum(c["n"] for c in out)}


def one(root, db_path, key):
    d = _rows(root, db_path); rs = [r for r in d["rows"] if r["concept"] == key]
    if not rs: return {"key": key, "name": key, "registry": None if key.startswith("c:") else key, "results": [], "summary": summarize([]), "papers": {}, "titles": {}}
    nm = max((r["concept_name"] for r in rs), key=lambda x: sum(1 for r in rs if r["concept_name"] == x))
    return {"key": key, "name": nm, "registry": rs[0]["registry"], "results": rs, "summary": summarize(rs), "papers": papers_of(rs), "titles": {p: d["titles"].get(p) for p in {r["paper"] for r in rs}}}
