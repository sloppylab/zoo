#!/usr/bin/env python3
"""Store the extra raw HF payloads (full API info, generation/tokenizer/preprocessor config, README, LICENSE) for repos already in the registry.
usage: python3 py/backfill_raw.py registry.db      (idempotent: skips payloads already stored)"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hashlib, json, pgdb, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor
HF = "https://huggingface.co"
EXP = ("downloadsAllTime downloads likes trendingScore childrenModelCount inferenceProviderMapping evalResults gguf spaces tags library_name "
       "pipeline_tag lastModified gated disabled sha siblings transformersInfo").split()

def opt(url, text=False):
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "model-registry-edu"}), timeout=60) as r:
            raw = r.read().decode("utf-8", "replace")
        return raw if text else json.loads(raw)
    except Exception:
        return None

def fetch(repo):
    return repo, [("model_info_full", opt(f"{HF}/api/models/{repo}?" + "&".join(f"expand[]={e}" for e in EXP))),
                  ("generation_config.json", opt(f"{HF}/{repo}/raw/main/generation_config.json")),
                  ("tokenizer_config.json", opt(f"{HF}/{repo}/raw/main/tokenizer_config.json")),
                  ("preprocessor_config.json", opt(f"{HF}/{repo}/raw/main/preprocessor_config.json")),
                  ("README.md", opt(f"{HF}/{repo}/raw/main/README.md", True)), ("LICENSE", opt(f"{HF}/{repo}/raw/main/LICENSE", True))]

db = pgdb.connect(sys.argv[1], timeout=900); db.execute("PRAGMA journal_mode=WAL")
sid = db.execute("SELECT id FROM sources WHERE name='hf_config'").fetchone()[0]
repos = [r for (r,) in db.execute("SELECT external_id FROM external_ids WHERE source_id=? AND external_id NOT LIKE '%#%'", (sid,))]
n = 0
with ThreadPoolExecutor(8) as ex:
    for repo, items in ex.map(fetch, repos):
        for kind, payload in items:
            if payload is None or db.execute("SELECT 1 FROM raw_imports WHERE source_id=? AND external_id=?", (sid, f"{repo}#{kind}")).fetchone():
                continue
            body = json.dumps(payload, sort_keys=True)
            db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                       (sid, f"{repo}#{kind}", body, hashlib.sha256(body.encode()).hexdigest())); n += 1
        db.commit()
print(f"{len(repos)} repos, {n} new raw payloads")
