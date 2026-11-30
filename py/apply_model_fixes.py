#!/usr/bin/env python3
"""Apply seeds/model_fixes.csv (slug,field,value,source,note): sourced corrections to model fields. Idempotent; run after every importer.
usage: python3 -I py/apply_model_fixes.py registry.db   Only the fields in FIELDS; a missing slug is skipped. The source URL lives in the seed."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, pgdb
FIELDS = {"params_total": int, "params_active": int, "is_moe": int, "architecture_class": str, "paradigm": str, "model_card_url": str, "release_date": str, "context_length": int}
db = pgdb.connect(sys.argv[1], timeout=900)
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
n = 0
for r in csv.DictReader(l for l in open(os.path.join(root, "seeds", "model_fixes.csv")) if not l.startswith("#")):
    f = r["field"]
    if f not in FIELDS: sys.exit(f"model_fixes.csv: field {f} not allowed")
    v = FIELDS[f](float(r["value"])) if FIELDS[f] is int else r["value"]
    n += db.execute(f"UPDATE models SET {f}=? WHERE slug=? AND {f} IS DISTINCT FROM ?", (v, r["slug"], v)).rowcount
db.commit()
print("apply_model_fixes: fields set", n)
