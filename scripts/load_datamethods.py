#!/usr/bin/env python3
"""Load data/datamethods/{mix,ledger}/*.json + seeds/dm_*.csv into live.dm_* (schema/datamethods.sql) in ONE transaction. Extraction: py/datamethods_extract.py (Haiku).
usage: .venv/bin/python -I scripts/load_datamethods.py"""
import csv, glob, json, os, re, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
D = os.path.join(ZOO, "data", "datamethods")
FAM = [("learned", r"doremi|doge|regmix|mixing law|bimix|aioli|\bado\b|adaptive data opt|climb|domain2vec|mixmin|mixmax|swarm|proxy|olmix|conditional mixing|trex|fastmix|autoscale|quadmix|scaling.law|online data mixing|regress|learned|optimi[sz]"),
       ("annealing", r"anneal|cool-?down|mid-?training|microanneal|decay"),
       ("curriculum", r"curriculum|stage|phase|schedule"),
       ("handtuned", r"hand|manual|heuristic|upsampl|ablation|fixed|balanc|epoch-capped|proportion")]
def family(m):
    m = (m or "").lower()
    for f, rx in FAM:
        if re.search(rx, m): return f
    return "other"
def jb(v): return None if v is None else int(bool(v))
def num(v):
    try: return None if v is None else float(v)
    except Exception: return None
def main():
    db = pgdb.connect()
    ddl = open(os.path.join(ZOO, "schema", "datamethods.sql")).read()
    for st in ddl.split(";"):
        if st.strip(): db.execute(st)
    # methods
    for r in csv.DictReader(open(os.path.join(ZOO, "seeds", "dm_methods.csv"))):
        p = db.execute("select id from papers where arxiv_id=?", (r["arxiv_id"],)).fetchone()
        ch = db.execute("select count(*) from paper_chunks where paper_id=?", (p[0],)).fetchone()[0] if p else 0
        db.execute("insert into dm_methods values (?,?,?,?,?,?,?,?)", (r["method"], r["family"], r["arxiv_id"], int(r["year"]), r["what"], int(ch > 0), ch, p[0] if p else None))
    # evidence (Sonnet verdicts from py/datamethods_check.py mix --all: wrong / unsupported rows are dropped, partly rows are marked)
    vf = os.path.join(D, "verify_mix.json"); V = {}
    if os.path.exists(vf): V = {(r["key"]): r for r in json.load(open(vf))}
    n = 0; dropped = 0
    for f in sorted(glob.glob(os.path.join(D, "mix", "*.json"))):
        o = json.load(open(f)); src = o.get("source") or "parsed"
        for i in o["items"]:
            gv = num(i.get("gain_value")); gu = i.get("gain_unit")
            if gv is None: gu = None
            v = V.get(o["arxiv"] + "|" + (i.get("quote") or ""))
            if v and v["verdict"] in ("wrong", "unsupported"): dropped += 1; continue
            n += 1
            db.execute("insert into dm_mix_evidence values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (n, o["arxiv"], o["title"], src, i.get("role"), i["method"], family(i["method"]), i.get("gain"), gv, gu,
                i.get("baseline"), i.get("benchmark"), num(i.get("scale_params")), num(i.get("scale_tokens")), i.get("method_cost"), jb(i.get("open_code")), i.get("quote"), i.get("anchor"), v["verdict"] if v else None))
    # generators
    seeds = [(re.compile(r["pattern"]), r) for r in csv.DictReader(open(os.path.join(ZOO, "seeds", "dm_generator_licences.csv")))]
    RANK = {"restricted": 3, "conditional": 2, "not_true_oss": 1, "clean": 0}
    nl = ng = 0
    code_use = {r[0]: r[1] for r in db.execute("select cu.dataset_id, min(cr.url) from code_usage cu join code_repos cr on cr.id=cu.repo_id where cu.dataset_id is not null group by 1")}
    for f in glob.glob(os.path.join(D, "ledger", "*.json")):
        o = json.load(open(f)); did = o["id"]
        syn = o.get("synthetic") or "unknown"
        if o.get("no_text"): syn = "unknown"
        worst = None; flag = ""
        SC = re.compile(r"\bscor(e|ed|ing)\b|classif|annotat(e|ed|ion)|\bfilter|\bjudg|\brating|\brated|reward model|quality label", re.I); GN = re.compile(r"generat|rewrit|translat|respons|caption|synthes|paraphras|answer|distill|augment|summar|persona", re.I)
        gl = o.get("generators") or []
        if syn in ("partly", "fully") and gl and all(SC.search(g.get("role") or "") and not GN.search(g.get("role") or "") for g in gl):
            syn = "none"; o["method"] = ["model_scored_filter"]   # the model only scored or filtered real text: not synthetic content
        if syn in ("partly", "fully"):
            seen = set(); unk = False; worst = "clean"; gens = o.get("generators") or []
            for g in gens:
                nm = (g.get("model") or "").strip()
                if not nm or nm.lower() in seen or re.search(r"(?i)unnamed|unknown|not (given|stated)|unspecified|powerful|frontier|existing|in-house|teacher models|^sft model|mllms|^vlm|^llm$|names not", nm): continue
                seen.add(nm.lower()); m = next((r for rx, r in seeds if rx.search(nm)), None)
                res = m and {"yes": "restricted", "conditional": "conditional"}.get(m["restricts_training"])
                if m is None: lvl = "unknown"
                elif res: lvl = res
                elif m["openness"] != "fully_open": lvl = "not_true_oss"
                else: lvl = "clean"
                if lvl == "unknown": unk = True
                if lvl in RANK and RANK[lvl] > RANK[worst]: worst = lvl
                db.execute("insert into dm_generators values (?,?,?,?,?,?,?,?,?,?)", (did, nm, g.get("role"), m and m["family"], m and m["licence"], m and m["restricts_training"] or "unknown",
                    m and m["openness"] or "unknown", int(bool(m and m["openness"] == "fully_open")), m and m["note"], m and m["url"])); ng += 1
            if not seen or (unk and worst == "clean"): worst = "unknown"
            flag = worst
        db.execute("insert into dm_ledger values (?,?,?,?,?,?,?,?)", (did, syn, num(o.get("synthetic_share")), json.dumps(o.get("method") or []), o.get("synth_quote"), int(not o.get("synth_unverified")) if syn in ("partly", "fully") else None, flag, worst)); nl += 1
        r = o.get("repro") or {}
        def pt(vk, qk):
            v = r.get(vk); ok = bool(v) and not r.get(vk + "_unverified")
            return (1 if ok else (0 if v is False or v is None or r.get(vk + "_unverified") else 0)), (r.get(qk) if ok else None)
        code, code_ev = pt("code", "code_quote"); url = r.get("code_url")
        if not code and did in code_use: code, code_ev, url = 1, "registry links a repo that uses this dataset: " + code_use[did], code_use[did]
        raw, raw_ev = pt("raw_sources", "raw_quote"); conf, conf_ev = pt("config", "config_quote"); reb, reb_ev = pt("rebuild", "rebuild_quote")
        if reb and not (code and raw and conf): reb, reb_ev = 0, None   # a rebuild needs the code, its inputs and the exact config
        db.execute("insert into dm_repro values (?,?,?,?,?,?,?,?,?,?,?)", (did, code + raw + conf + reb, code, code_ev, url, raw, raw_ev, conf, conf_ev, reb, reb_ev))
    db.commit(); print("dropped by Sonnet check", dropped, "methods", len(open(os.path.join(ZOO, "seeds", "dm_methods.csv")).readlines()) - 1, "evidence", n, "ledger", nl, "generators", ng)
main()
