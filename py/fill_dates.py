#!/usr/bin/env python3
"""Freshness dates for models. usage: python3 -I py/fill_dates.py registry.db      idempotent
- models.release_date NULL -> HF repo createdAt (approximate: repos can be created privately before release); recorded in field_provenance (method 'hf_created_at', confidence 0.7)
- models.hf_last_modified <- HF lastModified (last time weights/card changed) for every HF model.
Uses stored raw payloads (#model_info_full) first, else the public HF API."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, pgdb, sys, urllib.request
db = pgdb.connect(sys.argv[1], timeout=900)
if "hf_last_modified" not in {r[1] for r in db.execute("PRAGMA table_info(models)")}: db.execute("ALTER TABLE models ADD COLUMN hf_last_modified TEXT")
src = db.execute("SELECT id FROM sources WHERE name='hf_config'").fetchone()[0]
def info(repo):
    r = db.execute("SELECT id, payload FROM raw_imports WHERE external_id=?", (repo + "#model_info_full",)).fetchone()
    if r:
        try:
            j = json.loads(r[1]); j = json.loads(j) if isinstance(j, str) else j
            if j.get("createdAt"): return j, r[0]
        except Exception: pass
    try: return json.load(urllib.request.urlopen(urllib.request.Request(f"https://huggingface.co/api/models/{repo}", headers={"User-Agent": "model-registry-edu"}), timeout=60)), None
    except Exception: return None, None
filled = lm = 0
for mid, repo, rel in db.execute("""SELECT m.id, min(x.external_id), m.release_date FROM models m JOIN external_ids x ON x.model_id=m.id AND x.source_id=?
                                    WHERE x.external_id LIKE '%/%' AND x.external_id NOT LIKE '%#%' AND x.external_id NOT LIKE '% %' GROUP BY m.id""", (src,)).fetchall():
    j, rid = info(repo)
    if not j: continue
    if j.get("lastModified"): db.execute("UPDATE models SET hf_last_modified=? WHERE id=?", (j["lastModified"][:10], mid)); lm += 1
    if rel is None and j.get("createdAt"):
        d = j["createdAt"][:10]
        db.execute("UPDATE models SET release_date=? WHERE id=?", (d, mid))
        db.execute("DELETE FROM field_provenance WHERE entity='models' AND entity_id=? AND field='release_date' AND method='hf_created_at'", (mid,))
        db.execute("""INSERT INTO field_provenance(entity,entity_id,field,value,raw_value,source_id,raw_import_id,method,confidence,is_selected,fetched_at)
                      VALUES ('models',?,'release_date',?,?,?,?,'hf_created_at',0.7,1,date('now'))""", (mid, json.dumps(d), json.dumps(j["createdAt"]), src, rid)); filled += 1
db.commit()
print(f"fill_dates: release_date filled {filled}, hf_last_modified {lm}; still no date:",
      [r[0] for r in db.execute("SELECT slug FROM models WHERE release_date IS NULL")])
