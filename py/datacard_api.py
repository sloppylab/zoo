"""Dataset nutrition label, graphical compare, true-OSS audit and mix trends (#/dataset label, #/dlabels, #/mixtrends).
 card(id) / cards(ids): label fields with their sources + the openness audit (tables dataset_card, dataset_openness; py/datacard_build.py).
 index(): per dataset tier / usable flag / filled fields, for the list filter.  trends(): share of web/code/math/synthetic/multilingual ... per quarter of released model mixes."""
import re, json, pgdb
from recipe_api import domain
FIELDS = ["tokens", "languages", "domains", "dates", "cc_dumps", "dedup", "filter_heuristic", "filter_classifier", "pii", "toxicity", "synthetic", "decontam", "license_data", "license_code"]
def _c():
    c = pgdb.connect("file:%s?mode=ro" % pgdb.DSN, uri=True); c.row_factory = pgdb.Row; return c
def _rows(c, sql): return [dict(r) for r in c.execute(sql)]
def _ids(ids): return [int(i) for i in re.findall(r"\d+", str(ids))][:8]
def card(ident): r = cards(ident); return r[0] if r else None
def cards(ids):
    c = _c(); out = []
    for i in _ids(ids):
        d = _rows(c, "select d.id, d.name, d.hf_id, d.url, d.kind, d.size_tokens from datasets d where d.id = %d" % i)
        if not d: continue
        f = {r["field"]: r for r in _rows(c, "select field, value, num, kind, source_ref, anchor, evidence, extractor from dataset_card where dataset_id = %d" % i)}
        o = _rows(c, "select * from dataset_openness where dataset_id = %d" % i)
        o = o[0] if o else None
        if o: o["reasons"] = json.loads(o["reasons"])
        out.append({"dataset": d[0], "fields": f, "openness": o})
    return out
def index():
    c = _c()
    return {r["dataset_id"]: {"tier": r["tier"], "usable": r["usable_neuroslop"], "n": r["n"]} for r in _rows(c,
        "select o.dataset_id, o.tier, o.usable_neuroslop, (select count(*) from dataset_card k where k.dataset_id = o.dataset_id) n from dataset_openness o")}
CATS = [("web", "web"), ("code", "code"), ("math", "math"), ("synthetic", "synthetic"), ("multilingual", "multilingual"), ("science", "science & reference"), ("instruction", "instructions & reasoning"), ("other", "other")]
DMAP = {"math": "math", "code": "code", "web": "web", "multilingual": "multilingual", "science": "science", "reference": "science", "books": "science", "biomedical": "science", "legal": "science", "encyclopedias": "science",
        "reasoning": "instruction", "instructions": "instruction", "dialogue": "instruction", "human": "instruction", "exams": "instruction", "synthetic": "synthetic"}
def trends():
    c = _c()
    meta = {r["id"]: r for r in _rows(c, "select d.id, d.name, d.domain, d.languages, d.kind, (select lang from dataset_languages l where l.dataset_id = d.id order by share desc nulls last limit 1) lang, "
            "(select share from dataset_languages l where l.dataset_id = d.id order by share desc nulls last limit 1) lshare, exists (select 1 from pipeline_steps s where s.dataset_id = d.id and s.step_type = 'synthetic_gen') syn from datasets d")}
    comps = {}
    for r in _rows(c, "select parent_id, child_id, name, share_pct from dataset_components where share_pct is not null"): comps.setdefault(r["parent_id"], []).append(r)
    def cat(did, name=None):
        m = meta.get(did) or {}; nm = name or m.get("name") or ""
        l = (m.get("lang") or (m.get("languages") or "").strip().split(" ")[0] or "").lower().strip(",;")
        if m.get("domain") == "multilingual" or (l and l not in ("en", "eng", "english", "code", "python") and (m.get("lshare") is None or m.get("lshare") > 0.5) and not re.search(r"en", l[:2] if len(l) == 2 else "x") and len(l) <= 3): return "multilingual"
        if m.get("syn") or re.search(r"synth|cosmopedia|rewrit|persona", nm, re.I): return "synthetic"
        d = domain(nm)
        if d == "other" and m.get("domain"): d = m["domain"]
        if d == "other":
            if re.search(r"pajama|datacomp|madlad|hplt|skypile|roots|\bc4\b|oscar|common ?pile|pile\b|dolma|redpajama|culturax|cc[-_ ]", nm, re.I): d = "web"
            elif re.search(r"europarl|law|book|news|patent|youtube|libri|gutenberg|openalex", nm, re.I): d = "science"
            elif re.search(r"software heritage|jupyter|github", nm, re.I): d = "code"
        return DMAP.get(d, "other")
    mods = {r["id"]: r for r in _rows(c, "select id, slug, name, release_date, openness_class from models where release_date is not null")}
    by = {}
    for r in _rows(c, "select model_id, dataset_id, role, tokens, weight from model_datasets where role in ('pretrain','midtrain','anneal') and model_id in (select id from models where release_date is not null)"): by.setdefault(r["model_id"], []).append(r)
    rows = []
    for mid, L in by.items():
        m = mods[mid]
        if all(x["tokens"] for x in L): basis, w = "tokens", [x["tokens"] for x in L]
        elif all(x["weight"] for x in L): basis, w = "weight", [x["weight"] for x in L]
        else: basis, w = "equal", [1.0] * len(L)
        tot = float(sum(w)); sh = {}
        for x, wi in zip(L, w):
            if x["dataset_id"] in comps:
                cs = comps[x["dataset_id"]]; st = sum(y["share_pct"] for y in cs) or 1
                for y in cs: k = cat(y["child_id"], y["name"]); sh[k] = sh.get(k, 0) + wi / tot * y["share_pct"] / st
            else: k = cat(x["dataset_id"]); sh[k] = sh.get(k, 0) + wi / tot
        rows.append({"slug": m["slug"], "name": m["name"], "date": m["release_date"][:10], "q": m["release_date"][:4] + "-Q%d" % ((int(m["release_date"][5:7]) - 1) // 3 + 1), "basis": basis, "n_datasets": len(L),
                     "oc": m["openness_class"], "share": {k: round(100 * v, 1) for k, v in sh.items()}})
    rows.sort(key=lambda r: r["date"])
    def qagg(rs):
        Q = []
        for q in sorted({r["q"] for r in rs}):
            R = [r for r in rs if r["q"] == q]
            Q.append({"q": q, "n": len(R), "share": {k: round(sum(r["share"].get(k, 0) for r in R) / len(R), 1) for k, _ in CATS}})
        return Q
    Q = qagg(rows); Qs = qagg([r for r in rows if r["basis"] != "equal"])
    # what is rising: share-weighted-by-model linear slope per year over all models
    t = [int(r["date"][:4]) + (int(r["date"][5:7]) - 1) / 12.0 for r in rows]; tm = sum(t) / len(t); rise = []
    for k, lab in CATS:
        y = [r["share"].get(k, 0) for r in rows]; ym = sum(y) / len(y); vv = sum((a - tm) ** 2 for a in t) or 1
        s = sum((a - tm) * (b - ym) for a, b in zip(t, y)) / vv
        first = [r["share"].get(k, 0) for r in rows if r["date"] < "2024-07-01"]; last = [r["share"].get(k, 0) for r in rows if r["date"] >= "2025-07-01"]
        rise.append({"cat": k, "label": lab, "slope_per_year": round(s, 1), "early": round(sum(first) / len(first), 1) if first else None, "late": round(sum(last) / len(last), 1) if last else None, "n_early": len(first), "n_late": len(last)})
    return {"cats": [{"k": k, "label": l} for k, l in CATS], "quarters": Q, "quarters_weighted": Qs, "models": rows, "rise": rise}
