#!/usr/bin/env python3 -I
"""Writes <dir>/model.txt, dataset.txt, bench.txt: parsed library papers that are tech reports/introductions of registry models,
dataset papers, or papers that introduce a benchmark (arXiv ids, one per line)."""
import os, sys, glob
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "py")); import pgdb
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); out = sys.argv[1]; os.makedirs(out, exist_ok=True)
parsed = {os.path.basename(os.path.dirname(os.path.dirname(p))) for p in glob.glob(ROOT + "/library/arxiv/*/*/parsed/doc.json")}
db = pgdb.connect()
Q = {"model": "select p.arxiv_id from model_papers mp join papers p on p.id=mp.paper_id where mp.role in ('tech_report','introduces')",
     "dataset": "select p.arxiv_id from dataset_papers dp join papers p on p.id=dp.paper_id",
     "bench": "select p.arxiv_id from paper_links pl join papers p on p.id=pl.paper_id where pl.target_kind='benchmark' and pl.role='introduces'"}
seen = set()
for k, q in Q.items():
    ids = sorted({r[0] for r in db.execute(q) if r[0] in parsed} - seen); seen |= set(ids) if k != "bench" else set()
    open(os.path.join(out, k + ".txt"), "w").write(" ".join(ids)); print(k, len(ids))
