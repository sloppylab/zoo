#!/usr/bin/env python3
"""Link dataset_quality_evals rows to `datasets` from seeds/ablation_dataset_links.csv (human decisions).
usage: python3 -I py/apply_ablation_links.py registry.db      idempotent; run after import_dataset_quality.py (it rebuilds the table).
Seed columns: dataset_label, variant, dataset_id, dataset_name, note.
  variant empty = rows whose variant is NULL/empty; a value = exact match.
dataset_id is a build-local id and optional: empty = resolve by dataset_name (must be unique); if given, dataset_name must equal datasets.name, else the line is skipped with a warning.
Only rows with NULL dataset_id, or already pointing at an id listed in the seed, are touched."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, os, pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900)
seed = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "seeds", "ablation_dataset_links.csv")
ids = set(); changed = skipped = 0
rows = list(csv.DictReader(l for l in open(seed) if not l.startswith("#")))
for r in rows:
    if r["dataset_id"]:
        did = int(r["dataset_id"]); nm = db.execute("SELECT name FROM datasets WHERE id=?", (did,)).fetchone()
        ok = nm and nm[0] == r["dataset_name"]
    else:  # stable key: resolve by name, which must be unique
        f = db.execute("SELECT id FROM datasets WHERE name=?", (r["dataset_name"],)).fetchall(); did = f[0][0] if len(f) == 1 else None; ok = did is not None
    if not ok:
        print(f"warn: skip {r['dataset_label']!r}: dataset {r['dataset_name']!r} (id {r['dataset_id'] or 'by name'}) not found"); skipped += 1; r["_id"] = None; continue
    r["_id"] = did; ids.add(did)
for r in rows:
    did = r["_id"]
    if did is None: continue
    v = r["variant"]
    vc, vp = ("(variant IS NULL OR variant='')", ()) if v == "" else ("variant=?", (v,))
    cur = db.execute(f"UPDATE dataset_quality_evals SET dataset_id=? WHERE dataset_label=? AND {vc} AND (dataset_id IS NULL OR dataset_id IN ({','.join(map(str, ids))})) AND dataset_id IS NOT ?",
                     (did, r["dataset_label"]) + vp + (did,))
    changed += cur.rowcount
db.commit()
t = db.execute("SELECT count(*), sum(dataset_id IS NULL), count(DISTINCT dataset_id) FROM dataset_quality_evals").fetchone()
print(f"ablation links: {changed} rows updated, {skipped} seed lines skipped; {t[1]} of {t[0]} rows unlinked; {t[2]} datasets with ablations")
