#!/usr/bin/env python3
"""Fill missing dataset metadata (created, modified, downloads, likes, gated, license tag, languages, size category, task categories) from the public HF API.
usage: python3 -I py/fill_dataset_meta.py registry.db    idempotent; only fills NULL fields (coalesce), refreshes downloads/likes/modified."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, pgdb, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor
db = pgdb.connect(sys.argv[1], timeout=900)
def get(h):
    try: return h, json.load(urllib.request.urlopen(urllib.request.Request(f"https://huggingface.co/api/datasets/{h}", headers={"User-Agent": "model-registry-edu"}), timeout=60))
    except Exception: return h, None
ids = [h for (h,) in db.execute("SELECT hf_id FROM datasets WHERE hf_id LIKE '%/%' AND hf_id NOT LIKE '% %'")]
n = 0
with ThreadPoolExecutor(8) as ex:
    for h, j in ex.map(get, ids):
        if not j: continue
        tags = j.get("tags", [])
        tv = lambda p: ",".join(t.split(":", 1)[1] for t in tags if t.startswith(p + ":")) or None
        db.execute("""UPDATE datasets SET created=coalesce(created,?), modified=?, downloads=?, likes=?, gated=coalesce(gated,?), license_raw=coalesce(license_raw,?),
                      languages=coalesce(languages,?), size_category=coalesce(size_category,?), task_categories=coalesce(task_categories,?) WHERE hf_id=?""",
                   ((j.get("createdAt") or "")[:10] or None, (j.get("lastModified") or "")[:10] or None, j.get("downloads"), j.get("likes"), int(bool(j.get("gated"))),
                    tv("license"), tv("language"), tv("size_categories"), tv("task_categories"), h)); n += 1
db.commit(); print("fill_dataset_meta:", n, "of", len(ids))
