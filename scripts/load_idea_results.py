#!/usr/bin/env python3
"""Load library/arxiv/*/*/extract/results.v1.json into idea_results (schema/idea_results.sql). Incremental: a paper is reloaded only when its input sha changed.
usage: .venv/bin/python -I scripts/load_idea_results.py"""
import glob, json, os, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb
COLS = ("uid paper idea idea_name source anchor comparison a_label b_label metric benchmark value_a value_b unit delta delta_rel higher_better direction "
        "scale params_b tokens_b setting quote section caption vs_slug fit fit_reason input_sha").split()


def load(db=None):
    db = db or pgdb.connect()
    for st in open(os.path.join(ZOO, "schema", "idea_results.sql")).read().split(";"):
        if st.strip(): db.execute(st)
    db.commit()
    have = {r[0]: r[1] for r in db.execute("select paper, max(input_sha) from idea_results group by paper")}
    lib = os.environ.get("ZOO_LIBRARY") or os.path.join(ZOO, "library"); n = p = 0
    for f in sorted(glob.glob(os.path.join(lib, "arxiv", "*", "*", "extract", "results.v1.json"))):
        o = json.load(open(f, encoding="utf-8")); ax = o["paper"]
        if not o.get("complete") or have.get(ax) == o["input_sha"]: continue
        db.execute("delete from idea_results where paper=?", (ax,))
        for r in o["results"]:
            r = dict(r, input_sha=o["input_sha"])
            db.execute("insert into idea_results (%s) values (%s)" % (",".join(COLS), ",".join("?" * len(COLS))), [int(r[c]) if c == "higher_better" and r.get(c) is not None else r.get(c) for c in COLS]); n += 1
        p += 1
    db.commit(); return p, n


if __name__ == "__main__": print("papers reloaded: %d, rows: %d" % load())
