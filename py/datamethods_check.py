#!/usr/bin/env python3 -I
"""Sonnet check of 30 values per feature (f9): random sample, Sonnet sees the source text and the stored values, answers ok / partly / wrong with a reason.
  python3 -I py/datamethods_check.py mix|synth|repro   -> data/datamethods/check_<feature>.json (and a one-line summary)"""
import os, sys, json, random
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE); sys.path.insert(0, os.path.join(os.path.dirname(HERE), "scripts", "pilot"))
import pgdb, llm_claude, datamethods_extract as X
SYS = """You audit extracted facts. For each numbered item you get SOURCE text and the EXTRACTED values. Judge each: "ok" (all stated values are supported by the source), "partly" (core right but a detail such as number, unit, baseline, scale or role is off or unsupported), "wrong" (contradicted or invented). Output ONLY a JSON array [{"n":1,"verdict":"ok|partly|wrong","reason":"<=20 words"}]."""
def run(items):
    out = []
    for k in range(0, len(items), 10):
        ch = items[k:k + 10]
        txt, u = llm_claude.chat(SYS, "\n\n".join("### ITEM %d\nSOURCE:\n%s\nEXTRACTED:\n%s" % (i + 1, c["src"][:5000], c["val"]) for i, c in enumerate(ch)), "sonnet", timeout=900)
        for r in X.jparse(txt) or []:
            c = ch[int(r["n"]) - 1]; out.append(dict(c, verdict=r["verdict"], reason=r["reason"]))
    return out
def main():
    f = sys.argv[1]; random.seed(7); db = pgdb.connect(os.path.join(X.ROOT, "registry.db")); items = []
    if f == "mix":
        rows = db.execute("select id,arxiv_id,source,anchor,method,role,gain,gain_value,gain_unit,baseline,benchmark,scale_params,method_cost,open_code,quote from dm_mix_evidence").fetchall()
        for r in (rows if "--all" in sys.argv else random.sample(rows, 30)):
            if r[2] == "abstract": src = db.execute("select abstract from papers where arxiv_id=?", (r[1],)).fetchone()[0]
            else:
                a = db.execute("select c.text from paper_chunks c join papers p on p.id=c.paper_id where p.arxiv_id=? and c.anchor=?", (r[1], r[3])).fetchone(); src = a[0] if a else r[14]
            items.append({"key": r[1] + "|" + (r[14] or ""), "src": src, "val": json.dumps(dict(zip("method role gain gain_value gain_unit baseline benchmark scale_params method_cost open_code".split(), r[4:14])), default=str)})
    else:
        ids = [r[0] for r in db.execute("select dataset_id from dm_ledger").fetchall()]
        syn = [r[0] for r in db.execute("select dataset_id from dm_ledger where synthetic in ('partly','fully')").fetchall()]
        pick = random.sample(syn, min(18, len(syn))) + random.sample([i for i in ids if i not in syn], 30 - min(18, len(syn))) if f == "synth" else random.sample(ids, 30)
        for did in pick:
            d, src, has = X.led_src(db, did)
            if f == "synth":
                l = db.execute("select synthetic,share,methods,quote from dm_ledger where dataset_id=?", (did,)).fetchone(); g = db.execute("select generator,role,licence,restricts from dm_generators where dataset_id=?", (did,)).fetchall()
                val = json.dumps({"synthetic": l[0], "share_pct": l[1], "methods": l[2], "generators(with licence and whether it restricts training on output)": g}, default=str)
            else:
                r = db.execute("select score,code,code_ev,raw,raw_ev,config,config_ev,rebuild,rebuild_ev from dm_repro where dataset_id=?", (did,)).fetchone()
                val = json.dumps(dict(zip("score code code_evidence raw_sources raw_evidence config config_evidence rebuild rebuild_evidence".split(), r)) if r else None)
            items.append({"key": did, "name": d[0], "src": src, "val": val})
    res = run(items); json.dump(res, open(os.path.join(X.OUT, ("verify_%s.json" if "--all" in sys.argv else "check_%s.json") % f), "w"), indent=1)
    c = {}; [c.__setitem__(r["verdict"], c.get(r["verdict"], 0) + 1) for r in res]; print(f, len(res), c)
main()
