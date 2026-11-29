#!/usr/bin/env python3
"""Fill fit/architecture specs of open-weights models from HF config.json (+ safetensors total) into seeds, then apply to the DB.
usage: py/import_model_specs.py fetch [slug ...]  reads the DB (read-only) for open-weights models lacking hidden_size or params_total, fetches
         config.json and /api/models/<repo> (HF_TOKEN from env for gated repos; no weights), writes seeds/model_specs.csv (slug,key,value,source,note)
         and appends params_total rows to seeds/model_fixes.csv (only when HF reports a safetensors total or an exact param count for the checkpoint).
       py/import_model_specs.py apply   writes seeds/model_specs.csv into model_params (stage '', source hf_config) and models.context_length when NULL. Idempotent;
         never overwrites a key already present from the HF importer.
Keys follow param_definitions.hf_keys; every value's source is the config.json URL."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import csv, json, pgdb, re, urllib.request, urllib.error
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEED = os.path.join(ROOT, "seeds", "model_specs.csv"); FIXES = os.path.join(ROOT, "seeds", "model_fixes.csv")
KEYS = ["num_layers", "hidden_size", "num_attention_heads", "num_key_value_heads", "vocab_size", "max_position_embeddings", "intermediate_size",
        "head_dim", "num_experts", "num_experts_per_tok", "num_shared_experts", "moe_intermediate_size", "sliding_window", "kv_lora_rank", "qk_rope_head_dim"]
EXTRA = {"sliding_window": ["sliding_window"], "kv_lora_rank": ["kv_lora_rank"], "qk_rope_head_dim": ["qk_rope_head_dim"]}
HDR = "# slug,key,value,source,note: model_params values from HF config.json for open-weights models the HF importer left without specs. Written by py/import_model_specs.py fetch; applied by `apply`.\n"

def get(url):
    h = {"User-Agent": "zoo-registry"}
    if os.environ.get("HF_TOKEN"): h["Authorization"] = "Bearer " + os.environ["HF_TOKEN"]
    with urllib.request.urlopen(urllib.request.Request(url, headers=h), timeout=60) as r: return json.load(r)

def mirrors(repo):
    org, n = repo.split("/")
    if org == "meta-llama": return ([f"NousResearch/{n}"] if n.startswith(("Llama-2", "Meta-Llama-3-")) else []) + [f"unsloth/{n}"]
    return [f"unsloth/{n}"] if org == "google" else []

def flat(cfg):
    f = {}
    def walk(d):
        for k, v in d.items():
            if isinstance(v, dict) and k != "rope_scaling": walk(v)
            else: f.setdefault(k, v)
    walk({k: v for k, v in cfg.items() if k not in ("text_config", "vision_config", "audio_config")})
    for k, v in (cfg.get("text_config") or cfg.get("llm_config") or {}).items(): f[k] = v
    return f

def fetch(slugs):
    db = pgdb.connect("x"); defs = {k: json.loads(h) for k, h in db.execute("SELECT key,hf_keys FROM param_definitions WHERE hf_keys IS NOT NULL")}
    for k, h in EXTRA.items(): defs.setdefault(k, h)
    q = """SELECT m.slug, m.params_total, (SELECT external_id FROM external_ids e WHERE e.model_id=m.id AND e.external_id LIKE '%/%' LIMIT 1),
           EXISTS(SELECT 1 FROM model_params p WHERE p.model_id=m.id AND p.key='hidden_size')
           FROM models m WHERE m.access_type='open_weights' ORDER BY slug"""
    rows = [r for r in db.execute(q).fetchall() if (slugs and r[0] in slugs) or (not slugs and (r[1] is None or not r[3]))]
    old = [r for r in csv.reader(l for l in open(SEED) if not l.startswith("#"))] if os.path.exists(SEED) else []
    done = {r[0] for r in old[1:]}; out = old[1:] if old else []; fixes = []
    for slug, pt, repo, has in rows:
        repo = (repo or "").split(" ")[0]
        if not re.match(r"^[\w.-]+/[\w.-]+$", repo): print("skip (no HF repo)", slug); continue
        src = f"https://huggingface.co/{repo}/blob/main/config.json"
        if has: cfg = None
        else:
            cfg = None
            for r2 in [repo] + mirrors(repo):       # gated repos: byte-identical public re-uploads (same config.json), the source URL names the mirror
                try: cfg = get(f"https://huggingface.co/{r2}/raw/main/config.json"); src = f"https://huggingface.co/{r2}/blob/main/config.json"; break
                except Exception as e: err = e
            if cfg is None: print("no config", slug, repo, err)
        if cfg and slug not in done:
            f = flat(cfg)
            for key in KEYS:
                for hk in defs.get(key, []):
                    if isinstance(f.get(hk), (int, float)) and not isinstance(f.get(hk), bool): out.append([slug, key, f[hk], src, f"config.json key {hk}"]); break
        if pt is None:
            try: info = get(f"https://huggingface.co/api/models/{repo}")
            except Exception as e: print("no info", slug, e); continue
            tot = (info.get("safetensors") or {}).get("total")
            if tot: fixes.append([slug, "params_total", tot, f"https://huggingface.co/{repo}", "safetensors total from HF API"])
            else: print("no safetensors total", slug, repo)
    with open(SEED, "w") as fh:
        fh.write(HDR); w = csv.writer(fh, lineterminator="\n"); w.writerow(["slug", "key", "value", "source", "note"]); w.writerows(out)
    have = {(r[0], r[1]) for r in csv.reader(l for l in open(FIXES) if not l.startswith("#"))}
    with open(FIXES, "a") as fh:
        w = csv.writer(fh, lineterminator="\n")
        for r in fixes:
            if (r[0], r[1]) not in have: w.writerow(r)
    print("seed rows", len(out), "fixes", len(fixes))

def apply():
    db = pgdb.connect("x")
    sid = db.execute("SELECT id FROM sources WHERE name='hf_config'").fetchone()[0]; n = 0
    for s in csv.DictReader(l for l in open(SEED) if not l.startswith("#")):
        m = db.execute("SELECT id FROM models WHERE slug=?", (s["slug"],)).fetchone()
        if not m: continue
        v = int(float(s["value"]))
        n += db.execute("INSERT INTO model_params(model_id,key,stage,value_int,source_id,is_computed) VALUES (?,?, '',?,?,0) ON CONFLICT DO NOTHING", (m[0], s["key"], v, sid)).rowcount
        if s["key"] == "max_position_embeddings": db.execute("UPDATE models SET context_length=? WHERE id=? AND context_length IS NULL", (v, m[0]))
    db.commit(); print("apply_model_specs: params added", n)

if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in ("fetch", "apply"): sys.exit(__doc__)
    fetch(set(sys.argv[2:])) if sys.argv[1] == "fetch" else apply()
