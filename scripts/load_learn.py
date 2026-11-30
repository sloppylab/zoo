#!/usr/bin/env python3
"""Load seeds/learn_cards.jsonl into learn_cards (schema/learn_cards.sql), replacing all rows in one transaction.
usage: .venv/bin/python -I scripts/load_learn.py"""
import json, os, sys
ZOO = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ZOO, "py"))
import pgdb


def load(db=None):
    db = db or pgdb.connect(); f = os.path.join(ZOO, "seeds", "learn_cards.jsonl")
    for st in open(os.path.join(ZOO, "schema", "learn_cards.sql")).read().split(";"):
        if st.strip(): db.execute(st)
    db.execute("delete from learn_cards"); n = 0
    if os.path.isfile(f):
        for l in open(f, encoding="utf-8"):
            if not l.strip(): continue
            o = json.loads(l)
            db.execute("insert into learn_cards (arxiv_id, prompt, model, made_at, questions, ideas) values (?,?,?,?,?,?)",
                       (o["arxiv_id"], o["prompt"], o["model"], o.get("made_at"), json.dumps(o["questions"], ensure_ascii=False), json.dumps(o["ideas"], ensure_ascii=False))); n += 1
    db.commit(); return n


if __name__ == "__main__": print("learn_cards rows: %d" % load())
