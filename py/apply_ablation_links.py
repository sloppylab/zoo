#!/usr/bin/env python3
"""Link dataset_quality_evals rows to `datasets` from seeds/ablation_dataset_links.csv (human decisions).
usage: python3 -I py/apply_ablation_links.py registry.db      idempotent; run after import_dataset_quality.py (it rebuilds the table).
Seed columns: dataset_label, variant, dataset_id, dataset_name, note.
  variant empty = rows whose variant is NULL/empty; a value = exact match.
dataset_id is a build-local id, so dataset_name must equal datasets.name; on mismatch the line is skipped with a warning.
Only rows with NULL dataset_id, or already pointing at an id listed in the seed, are touched."""
import csv, os, sqlite3, sys
db = sqlite3.connect(sys.argv[1], timeout=900)
seed = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "seeds", "ablation_dataset_links.csv")
ids = set(); changed = skipped = 0
rows = list(csv.DictReader(l for l in open(seed) if not l.startswith("#")))
for r in rows:
    did = int(r["dataset_id"]); nm = db.execute("SELECT name FROM datasets WHERE id=?", (did,)).fetchone()
    if not nm or nm[0] != r["dataset_name"]:
        print(f"warn: skip {r['dataset_label']!r}: dataset {did} is {nm and nm[0]!r}, seed says {r['dataset_name']!r}"); skipped += 1; continue
    ids.add(did)
for r in rows:
    did = int(r["dataset_id"])
    if did not in ids: continue
    v = r["variant"]
    vc, vp = ("(variant IS NULL OR variant='')", ()) if v == "" else ("variant=?", (v,))
    cur = db.execute(f"UPDATE dataset_quality_evals SET dataset_id=? WHERE dataset_label=? AND {vc} AND (dataset_id IS NULL OR dataset_id IN ({','.join(map(str, ids))})) AND dataset_id IS NOT ?",
                     (did, r["dataset_label"]) + vp + (did,))
    changed += cur.rowcount
db.commit()
t = db.execute("SELECT count(*), sum(dataset_id IS NULL), count(DISTINCT dataset_id) FROM dataset_quality_evals").fetchone()
print(f"ablation links: {changed} rows updated, {skipped} seed lines skipped; {t[1]} of {t[0]} rows unlinked; {t[2]} datasets with ablations")
