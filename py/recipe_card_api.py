"""Recipe card (#/recipe-card/<slug>): everything needed to reproduce one small reference model, each value with its source.
Sections: architecture (every config.json field + the checklist of fields a re-implementation needs), tokenizer, stages (tokens, batch, LR schedule, optimiser,
context, hardware) each with its data mix (components, share, tokens, licence, source), compute (6*N*D) and the 4090 inputs.
Layers per value, first hit wins: seeds/recipe_card_facts.csv (paper/model-card anchor) > registry tables (training_stages, model_datasets, dataset_components)
> unknown (the page shows it red). Stage mixes: seeds/recipe_card_mix.csv > registry mix (seeds/recipe_mixes.csv via py/recipe_api.py).
Read-only; nothing here writes the database."""
import csv, json, os, pgdb, recipe_api

STAGE_FIELDS = [  # key, label, unit
    ("tokens", "Tokens", "tokens"), ("steps", "Optimizer steps", "steps"), ("seq_len", "Sequence length", "tokens"), ("batch_tokens", "Global batch", "tokens"),
    ("optimizer", "Optimizer", ""), ("betas", "Adam betas", ""), ("lr_peak", "Peak learning rate", ""), ("lr_min", "Final / minimum learning rate", ""),
    ("lr_schedule", "LR schedule", ""), ("warmup_steps", "Warmup", "steps"), ("weight_decay", "Weight decay", ""), ("grad_clip", "Gradient clipping", "norm"),
    ("precision", "Precision", ""), ("framework", "Training framework", ""), ("hardware", "Hardware", ""), ("gpu_hours", "GPU hours", "h")]
NUMERIC = {"tokens", "steps", "seq_len", "batch_tokens", "lr_peak", "lr_min", "warmup_steps", "weight_decay", "grad_clip", "gpu_hours"}
# checklist of architecture facts a re-implementation needs: label, raw config keys (first present wins), registry param key
CHECK = [("Hidden size", ["hidden_size", "n_embd", "d_model"], "hidden_size"), ("Layers", ["num_hidden_layers", "n_layer", "num_layers"], "num_layers"),
         ("Attention heads", ["num_attention_heads", "n_head"], "num_attention_heads"), ("KV heads", ["num_key_value_heads", "n_head_kv"], "num_key_value_heads"),
         ("Head dimension", ["head_dim"], "head_dim"), ("FFN width", ["intermediate_size", "n_inner"], "intermediate_size"),
         ("Activation", ["hidden_act", "activation_function"], "activation"), ("Normalisation", [], "norm_type"),
         ("Norm epsilon", ["rms_norm_eps", "layer_norm_eps", "layer_norm_epsilon", "norm_eps"], "norm_eps"), ("Vocabulary (embedding rows)", ["vocab_size"], "vocab_size"),
         ("Tied embeddings", ["tie_word_embeddings"], "tie_word_embeddings"), ("Max positions", ["max_position_embeddings", "n_positions"], "max_position_embeddings"),
         ("RoPE base", ["rope_theta", "rotary_emb_base"], "rope_theta"), ("RoPE scaling", ["rope_scaling"], "rope_scaling"),
         ("Rotary fraction", ["rotary_pct", "partial_rotary_factor"], "partial_rotary_factor"), ("Parallel residual", ["use_parallel_residual"], "use_parallel_residual"),
         ("QK-norm", [], "qk_norm"), ("Attention bias", ["attention_bias"], "attention_bias"), ("Sliding window", ["sliding_window"], "sliding_window")]


def _rows(c, sql, *a): return [dict(r) for r in c.execute(sql, a)]
def _csv(root, name):
    with open(os.path.join(root, "seeds", name), newline="", encoding="utf-8") as fh:
        return list(csv.DictReader(l for l in fh if not l.startswith("#")))
def _num(x):
    try: return float(x) if ("." in x or "e" in x.lower()) else int(x)
    except Exception: return x
def _conn(db_path): c = pgdb.connect("file:%s?mode=ro" % db_path, uri=True); c.row_factory = pgdb.Row; return c


def reference_models(db_path, root):
    """Models offered on the page: the named references + every fully-open / open-science model up to 2.2B parameters."""
    c = _conn(db_path)
    ref = ["smollm3-3b-base", "smollm2-1.7b", "smollm2-360m", "olmo-2-0425-1b", "qwen3-0.6b-base", "pythia-160m", "pythia-1b", "tinyllama-1.1b-intermediate-step-1431k-3t", "tinyllama_v1.1"]
    rows = _rows(c, "select slug, name, params_total, release_date, openness_class from models where slug in (%s) or (openness_class in ('fully_open','open_science') and params_total <= 2.2e9 and slug not like '%%instruct%%' and slug not like '%%chat%%') order by params_total desc nulls last" % ",".join("'%s'" % s for s in ref))
    for r in rows: r["ref"] = r["slug"] in ref
    rows.sort(key=lambda r: (not r["ref"], ref.index(r["slug"]) if r["ref"] else 0, -(r["params_total"] or 0)))
    return rows


def _val(v): return None if v is None or v == "" else v


def card(db_path, root, slug):
    c = _conn(db_path)
    m = _rows(c, "select m.id, m.slug, m.name, m.params_total, m.params_active, m.release_date, m.openness_class, m.license_tag, m.context_length, m.model_card_url, m.is_moe from models m where m.slug = ?", slug)
    if not m: return {"error": "no such model"}
    m = m[0]; mid = int(m["id"])
    hf = (_rows(c, "select external_id from external_ids where model_id = ? and external_id like '%/%' and external_id not like '%#%' and external_id not like '% %' order by source_id = 3 desc, external_id limit 1", mid) or [{}])[0].get("external_id")
    card_url = m["model_card_url"] or ("https://huggingface.co/" + hf if hf else None)
    facts = [r for r in _csv(root, "recipe_card_facts.csv") if r["slug"] == slug]
    mixrows = [r for r in _csv(root, "recipe_card_mix.csv") if r["slug"] == slug]

    # ---- architecture
    cfg = None
    if hf:
        r = _rows(c, "select payload from raw_imports where external_id = ? order by id desc limit 1", hf + "#config.json")
        if r:
            try: cfg = json.loads(r[0]["payload"])
            except Exception: cfg = None
    cfg_url = "https://huggingface.co/%s/blob/main/config.json" % hf if hf else None
    params = {}
    for r in _rows(c, "select p.key, p.stage, coalesce(p.value_int::text, p.value_real::text, p.value_text, p.value_json::text) v, s.name src, p.is_computed, d.label, d.unit, d.spec_group from model_params p join param_definitions d on d.key = p.key left join sources s on s.id = p.source_id where p.model_id = ? order by d.spec_group, d.spec_order", mid):
        params[r["key"]] = r
    files_url = "https://huggingface.co/%s/tree/main" % hf if hf else None
    def psrc(p): return {"url": cfg_url if p["src"] == "hf_config" else files_url, "where": {"hf_config": "config.json", "file_header": "safetensors header (derived)", "calc": "derived from config.json"}.get(p["src"], p["src"]), "derived": bool(p["is_computed"])}
    check = []
    OPTIONAL = {"RoPE scaling", "Rotary fraction", "Parallel residual", "Attention bias", "Sliding window"}
    QKN = {"olmo2": True, "qwen3": True, "qwen3_moe": True, "gemma3_text": True, "olmoe": True, "llama": False, "smollm3": False, "gpt_neox": False, "gpt2": False, "mistral": False, "qwen2": False, "olmo": False}
    got = {}
    for label, ck, pk in CHECK:
        v = src = None; derived = False
        for k in ck:
            if cfg is not None and k in cfg: v, src = cfg[k], {"url": cfg_url, "where": "config.json key " + k, "derived": False}; break
        if src is None and pk in params and not (cfg is not None and any(k in cfg for k in ck)): v, src = params[pk]["v"], psrc(params[pk])
        if src is None and label == "KV heads" and "Attention heads" in got and (params.get("attention_type") or {}).get("v") == "MHA":
            v, src, derived = got["Attention heads"], {"url": cfg_url, "where": "absent from config.json; attention_type is MHA, so KV heads = heads", "derived": True}, True
        if src is None and label == "Head dimension" and "Hidden size" in got and "Attention heads" in got and got["Attention heads"]:
            v, src, derived = got["Hidden size"] / got["Attention heads"], {"url": cfg_url, "where": "derived: hidden size / attention heads (no head_dim key)", "derived": True}, True
        if src is None and label == "QK-norm" and cfg and cfg.get("model_type") in QKN:
            mt = cfg["model_type"]; v, src, derived = QKN[mt], {"url": "https://github.com/huggingface/transformers/tree/main/src/transformers/models/" + mt, "where": "derived from model_type %s (transformers modeling code)" % mt, "derived": True}, True
        absent = False
        if src is None and label in OPTIONAL and cfg is not None:
            v, src, absent = "not set", {"url": cfg_url, "where": "key absent from config.json (feature not configured)", "derived": False}, True
        present = src is not None
        got[label] = v if isinstance(v, (int, float)) else None if not present else v
        check.append({"label": label, "key": pk, "v": v if present else None, "src": src, "present": present, "absent": absent, "derived": derived})
    arch = {"config_url": cfg_url, "config": cfg, "have_config": cfg is not None, "check": check,
            "specs": [{"group": p["spec_group"], "key": k, "label": p["label"], "unit": p["unit"], "v": p["v"], "src": psrc(p)} for k, p in params.items() if p["spec_group"] in ("architecture", "attention", "context", "weights", "tokenizer") and p["v"] not in (None, "")]}
    wb = params.get("weights_total_bytes")
    # ---- tokenizer
    f0 = {r["field"]: r for r in facts if r["stage"] == "0"}
    def fsrc(r): return {"url": r["source_url"] or None, "where": r["where"], "note": r["note"]} if r else None
    tk = []
    def trow(label, v, src): tk.append({"label": label, "v": _val(v), "src": src})
    trow("Tokenizer", f0["tok_name"]["value"] if "tok_name" in f0 else (params.get("tokenizer_type") or {}).get("v"), fsrc(f0.get("tok_name")) or (psrc(params["tokenizer_type"]) if "tokenizer_type" in params else None))
    trow("Vocabulary size (tokenizer)", _num(f0["tok_vocab"]["value"]) if "tok_vocab" in f0 else None, fsrc(f0.get("tok_vocab")))
    trow("Vocabulary rows in config.json", cfg.get("vocab_size") if cfg else None, {"url": cfg_url, "where": "config.json key vocab_size"} if cfg and "vocab_size" in cfg else None)
    trow("Tokenizer class", (params.get("tokenizer_class") or {}).get("v"), psrc(params["tokenizer_class"]) if "tokenizer_class" in params else None)
    trow("Trained on", f0["tok_training_data"]["value"] if "tok_training_data" in f0 else None, fsrc(f0.get("tok_training_data")))
    oi = _rows(c, "select status, evidence, url, osi_ok from model_openness_items where model_id = ? and component = 'tokenizer'", mid)
    trow("Tokenizer files public", oi[0]["status"] if oi else None, {"url": oi[0]["url"], "where": oi[0]["evidence"]} if oi else None)

    # ---- stages: registry (recipe_api) merged with seeds
    base = recipe_api.build(db_path, root, [slug])[0]
    reg = {s["order"]: s for s in base.get("stages", [])}
    reg_raw = {int(r["stage_order"]): r for r in _rows(c, "select * from training_stages where model_id = ? order by stage_order", mid)}
    fs = {}
    for r in facts:
        if r["stage"] != "0": fs.setdefault(int(r["stage"]), {})[r["field"]] = r
    orders = sorted(set(reg) | {o for o in fs if "name" in fs[o] or o in reg})
    stages = []
    for o in orders:
        rg = reg.get(o); rw = reg_raw.get(o) or {}
        try: ex = json.loads(rw.get("extra") or "{}")
        except Exception: ex = {}
        sd = {"order": o, "name": (fs.get(o, {}).get("name", {}) or {}).get("value") or (rg or {}).get("name") or "stage", "fields": {}, "overlap": "counted_in_previous" in fs.get(o, {})}
        rurl = ex.get("url") or card_url
        regv = {"tokens": rw.get("tokens"), "steps": rw.get("steps"), "seq_len": rw.get("seq_len"), "batch_tokens": rw.get("global_batch_tokens"), "optimizer": rw.get("optimizer"), "lr_peak": rw.get("lr_peak"), "lr_min": rw.get("lr_min"),
                "lr_schedule": rw.get("lr_schedule"), "warmup_steps": rw.get("warmup_steps"), "weight_decay": rw.get("weight_decay"), "grad_clip": rw.get("grad_clip"), "precision": rw.get("precision"), "framework": rw.get("framework"),
                "hardware": ex.get("hardware"), "gpu_hours": ex.get("gpu_hours")}
        for key, label, unit in STAGE_FIELDS:
            seed = fs.get(o, {}).get(key) or (f0.get(key) if o == min(orders or [1]) and key in ("hardware", "gpu_hours") else None)
            rv = _val(regv.get(key))
            if seed is not None and seed["value"] != "":
                v = _num(seed["value"]) if key in NUMERIC else seed["value"]
                e = {"v": v, "src": fsrc(seed), "layer": "paper/card"}
                if rv is not None and str(rv) != str(v) and not (isinstance(rv, (int, float)) and isinstance(v, (int, float)) and abs(rv - v) < 1e-12 * max(1, abs(v))): e["registry"] = rv
            elif seed is not None:  # checked and not published
                e = {"v": None, "src": fsrc(seed), "layer": "checked", "checked": True}
            elif rv is not None:
                e = {"v": rv, "src": {"url": rurl, "where": "registry training_stages" + (" (oss_research)" if ex.get("src") else "")}, "layer": "registry"}
            else: e = {"v": None, "src": None, "layer": None}
            sd["fields"][key] = e
        if sd["fields"]["steps"]["v"] is None and sd["fields"]["tokens"]["v"] and sd["fields"]["batch_tokens"]["v"]:
            sd["fields"]["steps"] = {"v": round(sd["fields"]["tokens"]["v"] / sd["fields"]["batch_tokens"]["v"]), "src": {"url": None, "where": "derived: tokens / global batch"}, "layer": "derived"}
        # mix
        sm = [r for r in mixrows if int(r["stage"]) == o]
        mix = None
        if sm:
            comps = []
            for r in sm:
                d = (_rows(c, "select d.id, d.name, d.hf_id, l.spdx_id lic, d.license_raw, d.data_from, d.data_to from datasets d left join licenses l on l.id = d.license_id where d.hf_id = ?", r["dataset_hf_id"]) or [None])[0] if r["dataset_hf_id"] else None
                comps.append({"name": r["component"], "child_id": d["id"] if d else None, "share_pct": float(r["share_pct"]) if r["share_pct"] else None, "tokens": int(float(r["tokens"])) if r["tokens"] else None,
                              "lic": r["licence"] or (d or {}).get("lic") or (d or {}).get("license_raw") or None, "dom": recipe_api.domain(r["component"]), "note": r["note"],
                              "src": {"url": r["source_url"], "where": r["where"]}, "data_from": (d or {}).get("data_from"), "data_to": (d or {}).get("data_to")})
            mix = {"origin": "seeds/recipe_card_mix.csv", "components": comps, "id": None, "name": None}
        elif rg and rg.get("mix"):
            mx = rg["mix"]; comps = []
            for x in mx["components"]:
                comps.append({"name": x["name"], "child_id": x.get("child_id"), "share_pct": x.get("share_pct"), "tokens": x.get("tokens"), "lic": x.get("lic") or x.get("license_raw") or mx.get("lic"), "lic_of_mix": not (x.get("lic") or x.get("license_raw")),
                              "dom": x.get("dom"), "note": x.get("note"), "src": {"url": ("https://huggingface.co/datasets/" + x["hf_id"]) if x.get("hf_id") else (mx.get("hf_id") and "https://huggingface.co/datasets/" + mx["hf_id"]), "where": "registry dataset_components of " + (mx.get("name") or "mix")},
                              "data_from": x.get("data_from"), "data_to": x.get("data_to")})
            mix = {"origin": "registry (%s)" % base.get("mapped_by"), "components": comps, "id": mx.get("id"), "name": mx.get("name"), "hf_id": mx.get("hf_id")}
        sd["mix"] = mix
        stages.append(sd)
    # ---- compute
    n = m["params_active"] or m["params_total"]
    parts = [s["fields"]["tokens"]["v"] for s in stages if not s["overlap"]]
    d_sum = sum(x for x in parts if x); n_unk = sum(1 for x in parts if not x)
    dt = f0.get("tokens_total")
    d = _num(dt["value"]) if dt else (d_sum or None)
    reported = _rows(c, "select scope, basis, method, training_tokens, params_active_used, compute_flop, gpu_hours, wallclock_days, mfu, cost_usd, source_url, notes from training_compute where model_id = ?", mid)
    compute = {"n": n, "n_src": "registry params_active" if m["params_active"] else "registry params_total (dense)", "d": d, "d_partial": bool(n_unk) and not dt, "d_unknown_stages": n_unk,
               "d_src": fsrc(dt) if dt else {"url": None, "where": "sum of the stage tokens above"}, "flops": 6 * n * d if n and d else None, "reported": reported,
               "weights_bytes": int(wb["v"]) if wb else None}
    # ---- unknown count
    nk = nu = 0
    for ch in check:
        if ch["present"]: nk += 1
        else: nu += 1
    for t in tk:
        if t["v"] is not None: nk += 1
        else: nu += 1
    for s in stages:
        for key, e in s["fields"].items():
            if key in ("steps", "gpu_hours", "betas") and e["v"] is None: continue  # optional extras: not counted as gaps
            if e["v"] is not None: nk += 1
            else: nu += 1
        if s["mix"] is None: nu += 1
        else:
            nu += sum(1 for x in s["mix"]["components"] if x["share_pct"] is None)
    if not stages: nu += 1
    return {"model": dict(m, hf_id=hf, card_url=card_url), "arch": arch, "tokenizer": tk, "stages": stages, "compute": compute, "counts": {"known": nk, "unknown": nu},
            "steps": base.get("steps", []), "tokenizer_files": oi[0] if oi else None}
