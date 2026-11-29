"""RAM needed to serve one sequence per model at 64K..1M context.  usage: python3 -I py/memctx.py registry.db [slug-substring]
RAM = weights (tensor bytes) + KV bytes/token * ctx + recurrent state.  Excludes activations/runtime overhead (add ~5-10%)."""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pgdb, sys, json
db = pgdb.connect(sys.argv[1]); flt = sys.argv[2] if len(sys.argv) > 2 else ""
CTX = [64, 128, 256, 512, 1024]
rows = []
for mid, slug, ctxmax in db.execute("SELECT id,slug,context_length FROM models WHERE slug LIKE ? ORDER BY slug", (f"%{flt}%",)):
    a = db.execute("SELECT id FROM artifacts WHERE model_id=? ORDER BY id DESC LIMIT 1", (mid,)).fetchone()
    w, pl = db.execute("SELECT sum(bytes), sum(params_logical) FROM tensors WHERE artifact_id=?", (a[0],)).fetchone() if a else (None, None)
    if not w: continue
    p = {k: (i if i is not None else r) for k, i, r in db.execute("SELECT key,value_int,value_real FROM model_params WHERE model_id=? AND stage=''", (mid,))}
    kv = p.get("kv_bytes_per_token_reported") or p.get("kv_cache_bytes_per_token")
    st = p.get("state_bytes_per_sequence") or 0
    r = db.execute("""SELECT r.payload FROM raw_imports r JOIN external_ids e ON r.external_id=e.external_id||'#config.json' WHERE e.model_id=? ORDER BY r.id DESC LIMIT 1""", (mid,)).fetchone()
    c = json.loads(r[0]) if r else {}; c = c.get("text_config", c)
    if c.get("kv_lora_rank") and not p.get("kv_bytes_per_token_reported"):      # MLA: latent + rope per full-attention layer, bf16
        la = c.get("linear_attn_config") if isinstance(c.get("linear_attn_config"), dict) else {}
        nf = len(la["full_attn_layers"]) if la.get("full_attn_layers") else c.get("num_hidden_layers", 0)
        kv = nf * (c["kv_lora_rank"] + (c.get("qk_rope_head_dim") or 0)) * 2
        if la.get("kda_layers"): st = len(la["kda_layers"]) * la["num_heads"] * la["head_dim"] ** 2 * 4   # KDA state fp32
        slug += " [MLA]"
    rows.append((slug, w / 1e9, kv, st, ctxmax, (pl or 0) / 1e9))
QB = {"native": None, "q8": 1.06, "q4": 0.57}   # bytes/param: Q8_0 ~8.5 bit, Q4_K_M ~4.6 bit; never larger than native
print(f"{'model':30}{'quant':>7}{'weights':>8}" + "".join(f"{str(c)+'K':>8}" for c in CTX) + "   (GB, 1 sequence, KV bf16)")
for slug, w, kv, st, cm, pb in rows:
    for q, b in QB.items():
        wq = w if b is None else min(w, pb * b)
        if kv is None:
            if q == "native": print(f"{slug:30}{q:>7}{wq:8.0f}   KV size unknown (weights only)")
            continue
        cells = "".join(f"{wq + (kv * c * 1024 + st) / 1e9:7.0f}" + ("*" if cm and c * 1024 > cm else " ") for c in CTX)
        print(f"{slug if q == 'native' else '':30}{q:>7}{wq:8.0f}{cells}")
print("* = beyond declared max context. Q8/Q4 are size estimates from param counts, not real quantized files. KV stays bf16 (q8 cache = half, q4 = quarter).")
