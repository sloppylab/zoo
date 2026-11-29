#!/usr/bin/env python3 -I
"""Stores the search end-task for #/stage/search_embed: rank of 2611.20218 for "Digital workers" (semantic leg) and warm query latency.
Run: .venv/bin/python -I scripts/stage_probe.py   (spawns the e5 worker; no LLM)"""
import os, sys, json, time
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(ROOT, "py"))
import pgdb, search_client
db = pgdb.connect(autocommit=True, readonly=True)
pid = db.execute("select id from papers where arxiv_id='2611.20218'").fetchone()[0]
search_client.sem("Digital workers", 10); t = time.time(); hits = search_client.sem("Digital workers", 1000); lat = time.time() - t
ids = [h[0] for h in hits]; rank = ids.index(pid) + 1 if pid in ids else None
top = [r[0] for r in (db.execute("select title from papers where id=?", (i,)).fetchone() for i in ids[:5])]
res = dict(value=(1 / rank) if rank else 0.0, text=("rank %d" % rank) if rank else "not in top 1000", latency=lat, detail="reciprocal rank of 2611.20218 (SWE-CoWork) for 'Digital workers', semantic leg; top hits: " + " | ".join(t[:45] for t in top), ts=time.time(),
           worst=[dict(label="Digital workers", link=["papers", "", {"q": "Digital workers"}])])
f = os.path.join(ROOT, "reports", "stage_cache.json")
try: P = json.load(open(f))
except Exception: P = {}
P["endtask"] = res; os.makedirs(os.path.dirname(f), exist_ok=True); json.dump(P, open(f, "w")); print(res)
