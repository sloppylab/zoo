#!/usr/bin/env python3 -I
"""Seeded sample of verified extracted values (Haiku files) for the precision audit. Prints each item with the chunk text it was quoted
from (table: caption, header, the row) so a reviewer can mark it correct / wrong. usage: extract_audit_sample.py <n> <seed> [ids...]"""
import sys, json, glob, os, random
n, seed = int(sys.argv[1]), int(sys.argv[2]); ids = sys.argv[3:]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
items = []
for f in sorted(glob.glob(ROOT + "/library/arxiv/*/*/extract/*.haiku.*.json")):
    j = json.load(open(f)); pid = j["paper"]
    if ids and pid not in ids: continue
    for k in ("facts", "datasets", "results"):
        for it in j.get(k) or []:
            if it.get("verified") and it.get("source") != "rule": items.append((pid, j["pass"], it))
random.Random(seed).shuffle(items)
for i, (pid, ps, it) in enumerate(items[:n]):
    doc = json.load(open(glob.glob(ROOT + "/library/arxiv/*/%s/parsed/doc.json" % pid)[0]))
    ch = next((c for c in doc["chunks"] if c["anchor"] == it["anchor"]), None)
    ctx = ""
    if ch:
        ctx = ch["text"] if ch.get("kind") != "table" else "\n".join(ch["text"].split("\n")[:4]) + "\n  ...\n  ROW: " + it["quote"]
        ctx = ctx[:700]
    it2 = {k: v for k, v in it.items() if k not in ("verified", "quote", "anchor")}
    print("### %d  %s %s [%s]\n%s\nQUOTE: %s\nCTX: %s\n" % (i, pid, ps, it["anchor"], json.dumps(it2), it["quote"], ctx))
