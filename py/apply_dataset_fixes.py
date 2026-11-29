#!/usr/bin/env python3
"""Add missing datasets and apply dataset fixes from seeds (human decisions). Idempotent.
usage: python3 -I py/apply_dataset_fixes.py registry.db      run after import_dataset_quality.py, before apply_ablation_links.py.
1. seeds/datasets_add.csv (name,hf_id,url,kind,license,description,note): insert a row unless one exists with the same hf_id (case-insensitive),
   or, for rows without hf_id, the same name. Existing rows are never changed here.
2. seeds/dataset_fixes.csv (action,a,b,c,note): rename / merge / sethf / repoint_component / unlink_ablation; see the seed's comment lines.
   Keys are names or hf_ids ('name:<n>' / 'hf:<id>'), never ids. A step whose target is missing or already done is skipped.
   setfield: a=key, b=field (kind|domain|data_from|data_to|data_dates_how|license), c=value ('' sets NULL); note carries the source (URL + quote).
   field 'license' sets license_raw=c and license_id by licenses.spdx_id or name (case-insensitive), creating the licenses row if absent."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, os, pgdb, sys
db = pgdb.connect(sys.argv[1], timeout=900); db.execute("PRAGMA foreign_keys=OFF")
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def seed(n): return list(csv.DictReader(l for l in open(os.path.join(root, "seeds", n)) if not l.startswith("#")))
def find(key):
    k, v = key.split(":", 1)
    r = db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?)" if k == "hf" else "SELECT id FROM datasets WHERE name=?", (v,)).fetchall()
    return r[0][0] if len(r) == 1 else None
added = 0
for r in seed("datasets_add.csv"):
    h = r["hf_id"] or None
    ex = db.execute("SELECT id FROM datasets WHERE lower(hf_id)=lower(?)", (h,)).fetchone() if h else db.execute("SELECT id FROM datasets WHERE lower(name)=lower(?) AND hf_id IS NULL", (r["name"],)).fetchone()
    if ex: continue
    lic = db.execute("SELECT id FROM licenses WHERE spdx_id=?", (r["license"],)).fetchone() if r["license"] else None
    db.execute("INSERT INTO datasets(name,hf_id,url,kind,license_id,license_raw,description) VALUES (?,?,?,?,?,?,?)",
               (r["name"], h, r["url"] or None, r["kind"] or None, lic and lic[0], r["license"] or None, r["description"] or None)); added += 1
n = {"setfield": 0, "rename": 0, "merge": 0, "sethf": 0, "repoint": 0, "unlink": 0}
refs = [(t, c) for t, c in db.execute("select c.conrelid::regclass::text, a.attname from pg_constraint c join pg_attribute a on a.attrelid=c.conrelid and a.attnum=c.conkey[1] where c.contype='f' and c.confrelid='datasets'::regclass").fetchall()]
for r in seed("dataset_fixes.csv"):
    a, b, c, act = r["a"], r["b"], r["c"], r["action"]
    if act == "setfield":
        i = find(a)
        if i is None: continue
        if b in ("kind", "domain", "data_from", "data_to", "data_dates_how"):
            cur = db.execute(f"UPDATE datasets SET {b}=? WHERE id=? AND {b} IS NOT ?", (c or None, i, c or None)); n["setfield"] += cur.rowcount
        elif b == "license":
            l = db.execute("SELECT id FROM licenses WHERE lower(spdx_id)=lower(?) OR lower(name)=lower(?) ORDER BY id LIMIT 1", (c, c)).fetchone()
            if l is None: l = (db.execute("INSERT INTO licenses(spdx_id,name) VALUES (?,?)", (c.lower(), c)).lastrowid,)
            cur = db.execute("UPDATE datasets SET license_raw=?, license_id=? WHERE id=? AND (license_raw IS NOT ? OR license_id IS NOT ?)", (c, l[0], i, c, l[0])); n["setfield"] += cur.rowcount
        else: print("warn: setfield unknown field", b)
    elif act == "rename":
        cur = db.execute("UPDATE datasets SET name=? WHERE lower(hf_id)=lower(?) AND name=?", (c, a, b)); n["rename"] += cur.rowcount
    elif act == "merge":
        keep, drop = find(a), find(b)
        if keep is None or drop is None or keep == drop: continue
        for t, col in refs:
            # unique indexes may reject a move (duplicate child rows); those rows are dropped with the merged dataset
            for (ct,) in db.execute(f"SELECT ctid::text FROM {t} WHERE {col}=?", (drop,)).fetchall():   # UPDATE OR IGNORE, row by row
                try: db.execute(f"UPDATE {t} SET {col}=? WHERE ctid=?::tid", (keep, ct))
                except pgdb.IntegrityError: pass
            db.execute(f"DELETE FROM {t} WHERE {col}=?", (drop,))
        db.execute("DELETE FROM datasets WHERE id=?", (drop,)); n["merge"] += 1
    elif act == "sethf":
        i = find(a)
        if i is None or db.execute("SELECT 1 FROM datasets WHERE lower(hf_id)=lower(?) AND id<>?", (b, i)).fetchone(): continue
        cur = db.execute("UPDATE datasets SET hf_id=?, url=? WHERE id=? AND hf_id IS NOT ?", (b, "https://huggingface.co/datasets/" + b, i, b)); n["sethf"] += cur.rowcount
    elif act == "repoint_component":
        p, ch = find(a), find(c)
        if p is None or ch is None: continue
        cur = db.execute("UPDATE dataset_components SET child_id=? WHERE parent_id=? AND name=? AND child_id IS NOT ?", (ch, p, b, ch)); n["repoint"] += cur.rowcount
    elif act == "unlink_ablation":
        cur = db.execute("UPDATE dataset_quality_evals SET dataset_id=NULL WHERE dataset_label=? AND dataset_id IS NOT NULL", (a,)); n["unlink"] += cur.rowcount
    else: print("warn: unknown action", act)
db.commit()
print(f"dataset fixes: {added} datasets added; {n['setfield']} fields set, {n['rename']} renamed, {n['merge']} merged, {n['sethf']} hf_id set, {n['repoint']} components repointed, {n['unlink']} ablation rows unlinked")
