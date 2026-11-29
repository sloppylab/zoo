#!/usr/bin/env python3
"""Register gated HF repos (config needs a token) as minimal 'stub' models from public metadata, so benchmark rows can attach.
usage: python3 -I py/add_stub.py registry.db repo [repo...]    idempotent; a later full import_hf.py (with token) fills the rest."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import json, re, pgdb, sys, urllib.request
HF = "https://huggingface.co"
db = pgdb.connect(sys.argv[1], timeout=900)
src = db.execute("SELECT id FROM sources WHERE name='hf_config'").fetchone()[0]
for repo in sys.argv[2:]:
    slug = repo.split("/")[-1].lower()
    if db.execute("SELECT 1 FROM models WHERE slug=?", (slug,)).fetchone(): print("exists", slug); continue
    try: info = json.load(urllib.request.urlopen(urllib.request.Request(f"{HF}/api/models/{repo}", headers={"User-Agent": "model-registry-edu"}), timeout=60))
    except Exception as e: print("FAIL", repo, e); continue
    params = (info.get("safetensors") or {}).get("total")
    m = re.search(r"(\d+(?:\.\d+)?)([BM])\b", repo.split("/")[-1], re.I)
    if not params and m: params = int(float(m.group(1)) * (1e9 if m.group(2).upper() == "B" else 1e6))
    db.execute("""INSERT INTO models(slug,name,access_type,release_date,repo_url,model_card_url,params_total) VALUES (?,?,'open_weights',?,?,?,?)""",
               (slug, repo.split("/")[-1], (info.get("createdAt") or "")[:10] or None, f"{HF}/{repo}", f"{HF}/{repo}", params))
    mid = db.execute("SELECT id FROM models WHERE slug=?", (slug,)).fetchone()[0]
    db.execute("INSERT OR IGNORE INTO external_ids(model_id,source_id,external_id,url) VALUES (?,?,?,?)", (mid, src, repo, f"{HF}/{repo}"))
    print("stub", slug, params)
db.commit()
