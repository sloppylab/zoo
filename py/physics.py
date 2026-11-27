#!/usr/bin/env python3
"""Compute / memory / energy analysis for EVERY model in the registry that has tensor headers.

usage: python3 py/physics.py registry.db

Weights come from `tensors` (real safetensors headers). Attention cost is modeled from config per family:
  standard / GQA / MQA      full attention over the context
  hybrid linear (DeltaNet)  constant-cost recurrent layers + full-attention layers
  DeepSeek V4 (CSA/HCA)     ratio-4 layers: indexer + top-k sparse; ratio-128 layers: dense over compressed KV; + sliding window
  DeepSeek V4.1 (CSA2)      cross-layer KV reuse, top-k + window, indexer over candidate blocks
Results go to derived_metrics / param_breakdown / training_compute(basis='estimated') with ASSUMPTIONS attached.
"""
import json, math, sqlite3, sys

ASSUMPTIONS = {
    "bw_eff": 0.80, "compute_eff": 0.50, "mem_usable": 0.90, "pue": 1.2,
    "train_seq_len": 4096, "routing": "uniform", "calibration": "DeepSeek-V3 reported H800-hours",
}
CONTEXTS = (8192, 131072)
DENSE = ("attention", "linear_attn", "dense_mlp", "shared_expert", "router", "lookup_proj", "other", "norm")


def q(db, sql, *a):
    return db.execute(sql, a).fetchall()


def put(db, mid, metric, value, unit, scenario, method):
    db.execute("INSERT INTO derived_metrics(model_id,metric,scenario,value,unit,method,assumptions) VALUES (?,?,?,?,?,?,?)",
               (mid, metric, json.dumps(scenario, sort_keys=True), value, unit, method, json.dumps(ASSUMPTIONS)))


class Model:
    def __init__(self, db, mid, slug, name):
        self.id, self.slug, self.name = mid, slug, name
        self.p = {k: (vi if vi is not None else vr if vr is not None else (json.loads(vj) if vj else vt))
                  for k, vi, vr, vt, vj in q(db, "SELECT key,value_int,value_real,value_text,value_json FROM model_params WHERE model_id=? AND stage=''", mid)}
        raw = q(db, """SELECT r.payload FROM raw_imports r JOIN external_ids e ON r.external_id=e.external_id||'#config.json'
                       WHERE e.model_id=? ORDER BY r.id DESC LIMIT 1""", mid)
        cfg = json.loads(raw[0][0]) if raw else {}
        self.c = cfg.get("text_config", cfg)
        self.art, = q(db, "SELECT id FROM artifacts WHERE model_id=? ORDER BY id DESC LIMIT 1", mid)[0]
        cls = "CASE WHEN name LIKE 'aligner.%' OR name LIKE 'image_%' THEN 'vision' ELSE component END"
        self.comp = {c: (p or 0, b or 0) for c, p, b in q(db, f"SELECT {cls}, sum(params_logical), sum(bytes) FROM tensors WHERE artifact_id=? GROUP BY 1", self.art)}
        self.L = self.c.get("num_hidden_layers")
        self.E = self.c.get("n_routed_experts") or self.c.get("num_local_experts") or self.c.get("num_experts")
        self.K = self.c.get("num_experts_per_tok") or self.c.get("num_experts_per_token")
        self.moe_layers = q(db, "SELECT count(DISTINCT layer_index) FROM tensors WHERE artifact_id=? AND component='routed_expert'", self.art)[0][0]
        cp = lambda k: self.comp.get(k, (0, 0))
        self.dense_p = sum(cp(k)[0] for k in DENSE); self.dense_b = sum(cp(k)[1] for k in DENSE)
        self.routed_p, self.routed_b = cp("routed_expert")
        self.head_p, self.head_b = cp("lm_head")
        frac = self.K / self.E if self.E else 0
        self.act_decode = self.dense_p + self.routed_p * frac + self.head_p
        self.bytes_b1 = self.dense_b + self.routed_b * frac + self.head_b
        self.exp_b = self.routed_b / (self.moe_layers * self.E) if self.E and self.moe_layers else 0
        enc = self.p.get("encoder_layers")
        if enc:
            ep, = q(db, f"""SELECT sum(params_logical) FROM tensors WHERE artifact_id=? AND layer_index < ? AND component IN ({','.join('?'*len(DENSE))})""",
                    self.art, enc, *DENSE)[0]
            er, = q(db, "SELECT sum(params_logical) FROM tensors WHERE artifact_id=? AND layer_index < ? AND component='routed_expert'", self.art, enc)[0]
            self.act_prefill = (ep or 0) + (er or 0) * frac
        else:
            self.act_prefill = self.act_decode - self.head_p
        mtp_exp, mtp_rest = q(db, """SELECT sum(CASE WHEN name LIKE '%experts.%' THEN params_logical ELSE 0 END),
                                            sum(CASE WHEN name NOT LIKE '%experts.%' THEN params_logical ELSE 0 END)
                                     FROM tensors WHERE artifact_id=? AND component='mtp'""", self.art)[0]
        de, dk = self.c.get("dspark_n_routed_experts"), self.c.get("dspark_num_experts_per_tok")
        self.act_mtp = (mtp_rest or 0) + (mtp_exp or 0) * (dk / de if de and dk else (frac if mtp_exp else 1))
        self.weights_b = sum(b for _, b in self.comp.values())
        self.weights_p = sum(p for p, _ in self.comp.values())
        self.low_precision = self.weights_b / max(self.weights_p, 1) < 1.5    # FP8/FP4 weights -> FP8 tensor peak
        self.kv_tok = self.p.get("kv_bytes_per_token_reported") or self.p.get("kv_cache_bytes_per_token")
        self.state = self.p.get("state_bytes_per_sequence") or 0

    # attention FLOPs per decode token at context `ctx`
    def attn_flops(self, ctx):
        c = self.c
        if c.get("layers_block_type"):                 # Nemotron-H style Mamba/MoE/attention interleave: not modelled yet
            raise KeyError("layers_block_type (Mamba hybrid)")
        H, hd = c.get("num_attention_heads"), c.get("head_dim") or c["hidden_size"] // c["num_attention_heads"]
        la = c.get("linear_attn_config")
        if isinstance(la, dict) and la.get("kda_layers"):       # Kimi Delta Attention hybrid (Kimi-K3, GLM-5.3-Flash): MLA full layers + KDA state layers
            nf, nk = len(la["full_attn_layers"]), len(la["kda_layers"])
            qk = (c.get("qk_nope_head_dim") or 0) + (c.get("qk_rope_head_dim") or 0) or c.get("qk_head_dim") or hd
            eff = min(ctx, c["index_topk"]) if c.get("index_topk") else ctx
            return nf * 2 * H * (qk + (c.get("v_head_dim") or qk)) * eff + nk * 6 * la["num_heads"] * la["head_dim"] ** 2
        lt = c.get("layer_types")
        if lt and "linear_attention" in lt:
            n_full, n_lin = lt.count("full_attention"), lt.count("linear_attention")
            return n_full * 4 * H * hd * ctx + n_lin * c["linear_num_value_heads"] * c["linear_key_head_dim"] * c["linear_value_head_dim"] * 6
        if c.get("index_topk"):
            topk, win = c["index_topk"], c.get("sliding_window") or 0
            if c.get("kv_source_layer_ids"):                       # V4.1: cross-layer KV, candidate blocks
                main = self.L * 4 * H * hd * min(ctx, topk + win)
                cands = min(ctx, (c.get("candidate_topk_blocks") or 0) * (c.get("candidate_block_size") or 1))
                idx = len(c.get("index_source_layer_ids") or []) * 2 * c["index_n_heads"] * c["index_head_dim"] * cands \
                    + 2 * c["index_n_heads"] * c["index_head_dim"] * math.ceil(ctx / (c.get("candidate_block_size") or 1))
                return main + idx
            ratios = (c.get("compress_ratios") or [])[: self.L]     # V4: CSA (4) / HCA (128)
            tot = 0
            for r in ratios:
                if r and r <= 8:      # CSA: indexer over ctx/r compressed entries, attend top-k + window
                    tot += 4 * H * hd * (min(ctx / r, topk) + min(ctx, win)) + 2 * c["index_n_heads"] * c["index_head_dim"] * ctx / r
                elif r:               # HCA: dense over heavily compressed entries + window
                    tot += 4 * H * hd * (ctx / r + min(ctx, win))
                else:
                    tot += 4 * H * hd * ctx
            return tot
        return self.L * 4 * H * hd * ctx

    def kv_read(self, ctx):
        return (self.kv_tok or 0) * ctx + 2 * self.state         # KV read + recurrent state read&write

    def mem_user(self, ctx):
        return (self.kv_tok or 0) * ctx + self.state


def main():
    db = sqlite3.connect(sys.argv[1])
    db.execute("""CREATE TABLE IF NOT EXISTS derived_metrics (id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
        metric TEXT NOT NULL, scenario JSON, value REAL, unit TEXT, method TEXT, assumptions JSON, computed_at TEXT DEFAULT CURRENT_TIMESTAMP)""")
    db.execute("DELETE FROM derived_metrics")
    hw = {n: dict(zip(("id", "mem", "bw", "bf16", "fp8", "tdp"), r)) for n, *r in
          q(db, "SELECT name,id,memory_gb,mem_bandwidth_tbs,bf16_tflops,fp8_tflops,tdp_watts FROM hardware")}
    calc = q(db, "SELECT id FROM sources WHERE name='calc'")[0][0]
    cal = q(db, """SELECT effective_tflops_per_gpu FROM training_compute tc JOIN models m ON m.id=tc.model_id
                   WHERE m.slug='deepseek-v3' AND basis='reported'""")[0][0]
    A = ASSUMPTIONS
    models = []
    for r in q(db, """SELECT DISTINCT m.id, m.slug, m.name FROM models m JOIN artifacts a ON a.model_id=m.id
                      JOIN tensors t ON t.artifact_id=a.id ORDER BY m.slug"""):
        try:
            models.append(Model(db, *r))
        except (KeyError, TypeError, ZeroDivisionError) as e:
            print(f"  SKIP {r[2]}: cannot build model ({type(e).__name__}: {e})")
    ok = []
    for m in models:                                    # models whose config lacks what attn_flops needs are skipped, not fatal
        try:
            m.attn_flops(8192)
            ok.append(m)
        except (KeyError, TypeError) as e:
            print(f"  SKIP {m.name}: config lacks {e} for the attention model")
    models = ok
    db.execute("DELETE FROM training_compute WHERE basis='estimated'")
    for m in models:
        # core facts back into the registry
        db.execute("UPDATE models SET params_active=? WHERE id=?", (int(m.act_decode), m.id))
        for key, v in (("params_active_decode", m.act_decode), ("params_active_prefill", m.act_prefill), ("params_active_draft", m.act_mtp)):
            db.execute("INSERT OR REPLACE INTO model_params(model_id,key,stage,value_int,source_id,is_computed) VALUES (?,?,'',?,?,1)", (m.id, key, int(v), calc))
        db.execute("DELETE FROM param_breakdown WHERE model_id=?", (m.id,))
        use = {"routed_expert": f"top_{m.K}_of_{m.E}", "lookup_table": "lookup_only", "mtp": "draft_only", "vision": "images_only", "embed_in": "lookup_only"}
        for comp, (p, b) in m.comp.items():
            db.execute("INSERT INTO param_breakdown VALUES (?,?,?,?,?,?)", (m.id, comp, p, None, b, use.get(comp, "all")))

        # roofline sweep
        for name, h in hw.items():
            if name == "H800 SXM":                      # training-calibration part, not an inference target
                continue
            peak = "fp8" if m.low_precision and h["fp8"] else "bf16"
            ngpu = next((n for n in (1, 2, 4, 8) if m.weights_b <= 0.8 * n * h["mem"] * 1e9), None)
            if ngpu is None:                            # would need >8 devices: not a realistic deployment
                continue
            for ctx in CONTEXTS:
                if not m.kv_tok and not m.state:
                    continue
                free = ngpu * h["mem"] * 1e9 * A["mem_usable"] - m.weights_b
                bmax = int(free // m.mem_user(ctx))
                for B in sorted({1, 8, 32, 64, 128, 256, 512, 1024, 2048, bmax}):
                    if B < 1 or B > bmax:
                        continue
                    distinct = m.E * (1 - (1 - m.K / m.E) ** B) if m.E else 0
                    wbytes = (m.dense_b + m.head_b + m.moe_layers * distinct * m.exp_b) if m.E else m.bytes_b1
                    byts = wbytes + B * m.kv_read(ctx)
                    flops = B * (2 * m.act_decode + m.attn_flops(ctx))
                    tb = byts / (ngpu * h["bw"] * 1e12 * A["bw_eff"])
                    tc = flops / (ngpu * h[peak] * 1e12 * A["compute_eff"])
                    t = max(tb, tc)
                    sc = {"hw": f"{ngpu}x {name}", "ctx": ctx, "B": B}
                    put(db, m.id, "decode_tok_s_per_gpu", B / t / ngpu, "tok/s", sc, f"roofline, {peak} peak, {'memory' if tb > tc else 'compute'}-bound")
                    put(db, m.id, "joules_per_token", ngpu * h["tdp"] * A["pue"] / (B / t), "J", sc, "roofline")
                    put(db, m.id, "tok_s_per_user", 1 / t, "tok/s", sc, "roofline")

        # training estimate: tokens from Epoch / report, else parent model, else scenarios
        D = q(db, """SELECT training_tokens FROM training_compute WHERE model_id=? AND training_tokens IS NOT NULL
                     AND basis IN ('reported','epoch') ORDER BY basis='reported' DESC LIMIT 1""", m.id)
        why = "tokens: Epoch AI Models / report"
        if not D:
            D = q(db, """SELECT tc.training_tokens FROM model_relations r JOIN training_compute tc ON tc.model_id=r.parent_id
                         WHERE r.child_id=? AND tc.training_tokens IS NOT NULL AND tc.basis IN ('reported','epoch') LIMIT 1""", m.id)
            why = "tokens inherited from parent model (same pretraining)"
        avg = A["train_seq_len"] / 2
        scen = [(D[0][0], why)] if D else [(t * 1e12, f"SCENARIO {t}T: token count NOT published") for t in (18, 36, 50)]
        h800 = hw["H800 SXM"]
        for Dt, note in scen:
            base, attn, mtp = 6 * m.act_decode * Dt, 3 * m.attn_flops(avg) * Dt, 6 * m.act_mtp * Dt
            total = base + attn + mtp
            gh = total / (cal * 1e12) / 3600
            db.execute("""INSERT INTO training_compute(model_id,scope,basis,method,training_tokens,params_active_used,compute_flop,
                            hardware_id,gpu_hours,effective_tflops_per_gpu,energy_kwh,notes)
                          VALUES (?,'pretrain','estimated','6ND + 3*attn_fwd*D + 6*N_mtp*D, calibrated:deepseek-v3',?,?,?,?,?,?,?,?)""",
                       (m.id, Dt, m.act_decode, total, h800["id"], gh, cal, gh * h800["tdp"] * A["pue"] / 1e3,
                        f"{note}; 6ND={base:.2e} attn={attn:.1e} mtp={mtp:.1e}"))
    db.commit()

    f = lambda x: f"{x/1e9:.2f}B"
    print("== Active parameters (exact, from tensor headers)")
    for m in models:
        print(f"  {m.name:26} decode {f(m.act_decode):>8}  prefill {f(m.act_prefill):>8}  draft {f(m.act_mtp):>7}  "
              f"stored {f(m.weights_p):>9} / {m.weights_b/1e9:6.1f} GB  KV/token {m.kv_tok or 0:,.0f} B  state {m.state/1e6:.0f} MB")
    print("\n== Per generated token")
    for m in models:
        for ctx in CONTEXTS:
            print(f"  {m.name:26} ctx {ctx:>6}: {(2*m.act_decode+m.attn_flops(ctx))/1e9:6.1f} GFLOP (attn {m.attn_flops(ctx)/1e9:5.1f}) | "
                  f"bytes b=1 {(m.bytes_b1+m.kv_read(ctx))/1e9:6.2f} GB | mem/user {m.mem_user(ctx)/1e9:.3f} GB")


if __name__ == "__main__":
    main()
