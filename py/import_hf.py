#!/usr/bin/env python3
"""Import a Hugging Face model repo into the registry.

usage: python3 py/import_hf.py registry.db <repo_id> [--slug SLUG] [--name NAME]

Fetches config.json, model info (safetensors param counts, card data) and the file tree.
Stores raw payloads in raw_imports, maps config keys -> canonical params via
param_definitions.hf_keys, builds the per-layer table, the artifact row, and
computed fields (KV cache / recurrent state). Every value gets a field_provenance row.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, hashlib, json, pgdb, urllib.request, hfnet

HF = "https://huggingface.co"
DTYPE_BYTES = {"F32": 4, "BF16": 2, "F16": 2, "F8_E4M3": 1, "F8_E5M2": 1, "F8_E8M0": 1, "I8": 1, "U8": 1, "I32": 4, "I64": 8}


def get_json(url):
    with hfnet.urlopen(urllib.request.Request(url, headers={"User-Agent": "model-registry-edu"}), timeout=60) as r:
        return json.load(r)


def flatten(cfg):
    """text_config wins over top level; nested dicts also exposed as dotted keys."""
    flat = {}
    def walk(d, prefix=""):
        for k, v in d.items():
            key = f"{prefix}{k}"
            if isinstance(v, dict) and k not in ("rope_scaling",):
                walk(v, key + ".")
            flat.setdefault(key, v)
    walk({k: v for k, v in cfg.items() if k not in ("text_config", "vision_config")})
    tc = cfg.get("text_config") or {}
    for k, v in tc.items():           # text_config overrides top-level for LM params
        flat[k] = v
        if isinstance(v, dict) and k != "rope_scaling":
            for k2, v2 in v.items():
                flat[f"{k}.{k2}"] = v2
    return flat


def source_id(db, name):
    return db.execute("SELECT id FROM sources WHERE name=?", (name,)).fetchone()[0]


def put_param(db, model_id, key, vtype, value, src, raw_import_id, computed=False, method="api"):
    cols = {"int": "value_int", "real": "value_real", "text": "value_text", "bool": "value_int", "json": "value_json"}
    col = cols[vtype]
    if isinstance(value, (list, dict)) and vtype != "json":      # e.g. per-layer lists of KV heads: keep as JSON, not int()
        vtype, col = "json", "value_json"
    if vtype == "json":
        value = json.dumps(value)
    elif vtype == "int":
        value = int(value)
    elif vtype == "real":
        value = float(value)
    elif vtype == "bool":
        value = int(bool(value))
    db.execute("DELETE FROM field_provenance WHERE entity='model_params' AND entity_id=? AND field=? AND method=?", (model_id, key, method))
    db.execute(f"INSERT OR REPLACE INTO model_params(model_id,key,stage,{col},source_id,is_computed) VALUES (?,?, '',?,?,?)",
               (model_id, key, value, src, int(computed)))
    db.execute("""INSERT INTO field_provenance(entity,entity_id,field,value,source_id,raw_import_id,method,confidence,is_selected,fetched_at)
                  VALUES ('model_params',?,?,?,?,?,?,?,1,CURRENT_TIMESTAMP)""",
               (model_id, key, json.dumps(value), src, raw_import_id, method, 0.8 if computed else 0.95))


def _scalar(v):   # some configs give per-layer lists (Hunyuan-A13B): keep the largest
    return max(v) if isinstance(v, list) and v else v


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("db"); ap.add_argument("repo")
    ap.add_argument("--slug"); ap.add_argument("--name")
    a = ap.parse_args()

    cfg = get_json(f"{HF}/{a.repo}/raw/main/config.json")
    info = get_json(f"{HF}/api/models/{a.repo}?expand[]=safetensors&expand[]=cardData&expand[]=createdAt")
    tree = get_json(f"{HF}/api/models/{a.repo}/tree/main?recursive=1")

    db = pgdb.connect(a.db, timeout=900); db.execute("PRAGMA journal_mode=WAL"); db.execute("PRAGMA foreign_keys=ON")
    src_cfg, src_calc = source_id(db, "hf_config"), source_id(db, "calc")

    raw_ids = {}
    def opt(url, text=False):                                   # optional files: absent in many repos
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "model-registry-edu"})
            with hfnet.urlopen(req, timeout=60) as r:
                raw = r.read().decode("utf-8", "replace")
            return raw if text else json.loads(raw)
        except Exception:
            return None
    # keep EVERYTHING the repo exposes as raw JSON/text; sorting out columns can happen later
    full = opt(f"{HF}/api/models/{a.repo}?expand[]=downloadsAllTime&expand[]=downloads&expand[]=likes&expand[]=trendingScore&expand[]=childrenModelCount"
                    "&expand[]=inferenceProviderMapping&expand[]=evalResults&expand[]=gguf&expand[]=spaces&expand[]=tags&expand[]=library_name"
                    "&expand[]=pipeline_tag&expand[]=lastModified&expand[]=gated&expand[]=disabled&expand[]=sha&expand[]=siblings&expand[]=transformersInfo")
    extras = (("model_info_full", full), ("generation_config.json", opt(f"{HF}/{a.repo}/raw/main/generation_config.json")),
              ("tokenizer_config.json", opt(f"{HF}/{a.repo}/raw/main/tokenizer_config.json")),
              ("preprocessor_config.json", opt(f"{HF}/{a.repo}/raw/main/preprocessor_config.json")),
              ("README.md", opt(f"{HF}/{a.repo}/raw/main/README.md", text=True)),
              ("LICENSE", opt(f"{HF}/{a.repo}/raw/main/LICENSE", text=True)))
    for kind, payload in (("config.json", cfg), ("model_info", info), ("tree", tree)) + tuple(e for e in extras if e[1] is not None):
        body = json.dumps(payload, sort_keys=True)
        db.execute("INSERT OR IGNORE INTO raw_imports(source_id,external_id,payload,payload_sha256) VALUES (?,?,?,?)",
                   (src_cfg, f"{a.repo}#{kind}", body, hashlib.sha256(body.encode()).hexdigest()))
        raw_ids[kind] = db.execute("SELECT id FROM raw_imports WHERE external_id=? ORDER BY id DESC LIMIT 1",
                                   (f"{a.repo}#{kind}",)).fetchone()[0]

    flat = flatten(cfg)
    tc = cfg.get("text_config", cfg)
    card = info.get("cardData") or {}
    st = info.get("safetensors") or {}

    # license
    lic_id = None
    if card.get("license"):
        db.execute("INSERT OR IGNORE INTO licenses(spdx_id,name) VALUES (?,?)", (card["license"], card["license"]))
        lic_id = db.execute("SELECT id FROM licenses WHERE spdx_id=?", (card["license"],)).fetchone()[0]

    n_experts = flat.get("n_routed_experts") or flat.get("num_local_experts") or flat.get("num_experts")
    layer_types = tc.get("layer_types")
    slug = a.slug or a.repo.split("/")[-1].lower()
    db.execute("""INSERT INTO models(slug,name,model_type,architecture_class,paradigm,is_moe,is_multimodal,
                    params_total,context_length,license_id,access_type,release_date,repo_url,model_card_url)
                  VALUES (?,?,?,?,?,?,?,?,?,?,'open_weights',?,?,?)
                  ON CONFLICT(slug) DO UPDATE SET model_type=coalesce(excluded.model_type, models.model_type),
                    params_total=coalesce(models.params_total, excluded.params_total),
                    context_length=coalesce(models.context_length, excluded.context_length),
                    license_id=coalesce(models.license_id, excluded.license_id), updated_at=CURRENT_TIMESTAMP""",
               (slug, a.name or a.repo.split("/")[-1], cfg.get("model_type"),
                "hybrid" if layer_types and len(set(layer_types)) > 1 else "transformer", "decoder_only",
                int(bool(n_experts)), int("vision_config" in cfg), st.get("total"),
                flat.get("max_position_embeddings"), lic_id, (info.get("createdAt") or "")[:10] or None,
                f"{HF}/{a.repo}", f"{HF}/{a.repo}"))
    model_id = db.execute("SELECT id FROM models WHERE slug=?", (slug,)).fetchone()[0]
    db.execute("INSERT OR IGNORE INTO external_ids(model_id,source_id,external_id,url) VALUES (?,?,?,?)",
               (model_id, src_cfg, a.repo, f"{HF}/{a.repo}"))

    # ---- map config keys via the dictionary
    mapped, unmapped = [], set(flat)
    for key, vtype, hf_keys in db.execute("SELECT key,value_type,hf_keys FROM param_definitions WHERE hf_keys IS NOT NULL").fetchall():
        for hk in json.loads(hf_keys):
            if hk in flat and flat[hk] is not None:
                put_param(db, model_id, key, vtype, flat[hk], src_cfg, raw_ids["config.json"])
                mapped.append((key, hk)); unmapped.discard(hk)
                break
    # keep unmapped keys too, so nothing from the source is lost
    extra = {k: flat[k] for k in sorted(unmapped) if not isinstance(flat[k], dict)}
    db.execute("UPDATE models SET extra=jsonb_set(coalesce(extra,'{}'::jsonb),'{unmapped_config}',?::jsonb) WHERE id=?",
               (json.dumps(extra), model_id))

    # ---- per-layer table
    L = tc.get("num_hidden_layers") or len(tc.get("layers_block_type") or []) or 0
    db.execute("DELETE FROM model_layers WHERE model_id=?", (model_id,))
    first_dense = tc.get("first_k_dense_replace", 0) or 0
    for i in range(L):
        lt = layer_types[i] if layer_types else "full_attention"
        moe = bool(n_experts) and i >= first_dense
        db.execute("""INSERT INTO model_layers(model_id,layer_index,stack,block_type,attention_scope,\"window\",uses_rope,ffn_type,num_experts,top_k,d_ff)
                      VALUES (?,?,'decoder',?,?,?,?,?,?,?,?)""",
                   (model_id, i, "linear_attn" if lt == "linear_attention" else "attention",
                    "global" if lt == "full_attention" else ("sliding" if lt == "sliding_attention" else None),
                    tc.get("sliding_window") if lt == "sliding_attention" else None, 1,
                    "moe" if moe else "dense", n_experts if moe else None,
                    tc.get("num_experts_per_tok") if moe else None,
                    _scalar(tc.get("moe_intermediate_size") if moe else tc.get("intermediate_size"))))

    # ---- artifact (file set) + dtype breakdown from the HF safetensors index
    files = [f for f in tree if f.get("path", "").endswith(".safetensors")]
    qc = flat.get("quantization_config.quant_method")
    db.execute("DELETE FROM artifacts WHERE model_id=? AND url=?", (model_id, f"{HF}/{a.repo}"))
    db.execute("""INSERT INTO artifacts(model_id,format,dtype,quant_method,total_size_bytes,shard_count,url,header,fetched_at)
                  VALUES (?,'safetensors',?,?,?,?,?,?,CURRENT_TIMESTAMP)""",
               (model_id, flat.get("dtype") or flat.get("torch_dtype"), qc, sum(f.get("size", 0) for f in files),
                len(files), f"{HF}/{a.repo}", json.dumps({"hf_param_counts_by_dtype": st.get("parameters")})))
    art_id = db.execute("SELECT last_insert_rowid()").fetchone()[0]
    for f in files:
        db.execute("INSERT INTO artifact_files(artifact_id,path,size_bytes,sha256) VALUES (?,?,?,?)",
                   (art_id, f["path"], f.get("size"), (f.get("lfs") or {}).get("oid")))

    # ---- computed: KV cache per token (standard / GQA attention only) and recurrent state
    computed = []
    if "compress_ratios" not in tc and tc.get("num_key_value_heads"):
        n_full = sum(1 for t in layer_types if t == "full_attention") if layer_types else L
        hd = tc.get("head_dim") or tc["hidden_size"] // tc["num_attention_heads"]
        kv = 2 * n_full * tc["num_key_value_heads"] * hd * 2   # K and V, bf16
        put_param(db, model_id, "kv_cache_bytes_per_token", "int", kv, src_calc, raw_ids["config.json"], True, "calc")
        computed.append(("kv_cache_bytes_per_token", kv, f"2*{n_full}*{tc['num_key_value_heads']}*{hd}*2"))
    lin_keys = ("linear_num_value_heads", "linear_key_head_dim", "linear_value_head_dim")
    if layer_types and "linear_attention" in layer_types and all(tc.get(k) for k in lin_keys):
        n_lin = layer_types.count("linear_attention")
        b = 4 if tc.get("mamba_ssm_dtype") == "float32" else 2
        state = n_lin * tc["linear_num_value_heads"] * tc["linear_key_head_dim"] * tc["linear_value_head_dim"] * b
        put_param(db, model_id, "state_bytes_per_sequence", "int", state, src_calc, raw_ids["config.json"], True, "calc")
        computed.append(("state_bytes_per_sequence", state,
                         f"{n_lin}*{tc['linear_num_value_heads']}*{tc['linear_key_head_dim']}*{tc['linear_value_head_dim']}*{b}"))

    db.commit()
    print(f"{a.repo} -> model_id {model_id} ({slug})")
    print(f"  mapped {len(mapped)} params; {len(extra)} unmapped config keys kept in models.extra")
    print(f"  {len(files)} safetensors files, {sum(f.get('size',0) for f in files)/1e9:.1f} GB")
    for c in computed:
        print("  calc", *c)


if __name__ == "__main__":
    main()
