"""Dataset-method views: GET /api/dm -> {methods, evidence, gaps, ds} for #/mixing (data-mixing methods compared), the synthetic-data ledger (#/synthetic) and
the badges / reproducibility score on dataset pages. Tables dm_* are filled by scripts/load_datamethods.py. Read-only; the Rust serve must port it."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, pgdb

def build(db):
    q = lambda sql, a=(): db.execute(sql, a).fetchall()
    try: methods = q("select method,family,arxiv_id,year,what,parsed,chunks from dm_methods order by year,method")
    except Exception: return {"error": "dm tables not loaded (run scripts/load_datamethods.py)"}
    ev = q("select id,arxiv_id,paper_title,source,role,method,family,gain,gain_value,gain_unit,baseline,benchmark,scale_params,scale_tokens,method_cost,open_code,quote,anchor,verdict from dm_mix_evidence order by id")
    EC = ["id", "arxiv", "paper", "source", "role", "method", "family", "gain", "gain_value", "gain_unit", "baseline", "benchmark", "scale_params", "scale_tokens", "method_cost", "open_code", "quote", "anchor", "verdict"]
    ev = [dict(zip(EC, r)) for r in ev]
    pid = {r[0]: r[1] for r in q("select arxiv_id,id from papers where arxiv_id in (select arxiv_id from dm_mix_evidence union select arxiv_id from dm_methods)")}
    for e in ev: e["paper_id"] = pid.get(e["arxiv"])
    meth = [dict(zip(["method", "family", "arxiv", "year", "what", "parsed", "chunks"], r), paper_id=pid.get(r[2]), n_ev=sum(1 for e in ev if e["arxiv"] == r[2])) for r in methods]
    gens = {}
    for r in q("select dataset_id,generator,role,family,licence,restricts,openness,true_oss,note,url from dm_generators"):
        gens.setdefault(r[0], []).append(dict(zip(["g", "role", "family", "licence", "restricts", "openness", "true_oss", "note", "url"], r[1:])))
    ds = {}
    for r in q("select l.dataset_id,l.synthetic,l.share,l.methods,l.quote,l.quote_ok,l.flag from dm_ledger l"):
        ds[r[0]] = {"syn": r[1], "share": r[2], "how": json.loads(r[3] or "[]"), "quote": r[4], "qok": r[5], "flag": r[6], "gens": gens.get(r[0], [])}
    for r in q("select dataset_id,score,code,code_ev,code_url,raw,raw_ev,config,config_ev,rebuild,rebuild_ev from dm_repro"):
        ds.setdefault(r[0], {})["rep"] = dict(zip(["score", "code", "code_ev", "code_url", "raw", "raw_ev", "config", "config_ev", "rebuild", "rebuild_ev"], r[1:]))
    return {"methods": meth, "evidence": ev, "gaps": [m for m in meth if not m["parsed"]], "ds": ds}
