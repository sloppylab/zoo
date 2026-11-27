#!/usr/bin/env python3
"""Freeze question sets into runs.db.question_sets (run with runs/.venv/bin/python).
  gpqa_diamond  198 q   inspect_evals pinned CSV (sha256 checked by inspect on download)
  aime2026      30 q    math-ai/aime26 @ pinned revision
  hle_text300   300 q   cais/hle (GATED: needs HF_TOKEN + accepted terms); text-only, random seed 20261126, skipped if no token
usage: runs/.venv/bin/python runs/freeze_datasets.py runs.db"""
import hashlib, os, random, sqlite3, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); import envload; envload.load()
db = sqlite3.connect(sys.argv[1])

def put(name, ids, sha):
    db.execute("DELETE FROM question_sets WHERE name=?", (name,))
    db.executemany("INSERT INTO question_sets VALUES (?,?,?,?)", [(name, str(i), k, sha) for k, i in enumerate(ids)])
    print(name, len(ids), "questions, dataset", sha[:16])

from inspect_evals import gpqa, aime2026
g = gpqa.get_gpqa_diamond_dataset()
put("gpqa_diamond", [s.id for s in g], gpqa.gpqa.GPQA_DIAMOND_DATASET_SHA256)
a = aime2026.aime2026().dataset
put("aime2026", [s.id for s in a], "hf:math-ai/aime26@" + aime2026.aime2026.DATASET_REVISION if hasattr(aime2026.aime2026, "DATASET_REVISION") else "hf:math-ai/aime26@79037aebdb6580008fb960d17cb21fd3099083e3")

if os.environ.get("HF_TOKEN"):
    from inspect_evals.hle import dataset as hled
    ds = hled.get_hle_dataset(include_multi_modal=False)          # text-only, pinned revision
    ids = sorted(str(s.id) for s in ds)
    pick = random.Random(20261126).sample(ids, 300)
    put("hle_text300", pick, "hf:cais/hle@" + hled.HLE_DATASET_REVISION + " text-only n=%d" % len(ids))
else:
    print("hle_text300: skipped (no HF_TOKEN)")
db.commit()
