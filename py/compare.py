#!/usr/bin/env python3
"""Full side-by-side comparison of two registry models.

usage:
  python3 py/compare.py                                   # list models in the registry
  python3 py/compare.py deepseek-v4.1-flash qwen3.8-27b   # compare
  python3 py/compare.py A B --only arch,bench             # sections: id,arch,layers,params,phase,memory,throughput,price,train,flops,own,bench,gaps
  python3 py/compare.py A B --db other.db
Every number is read from registry.db (built by ./build.sh); nothing is hard-coded here.
"""
import os, sys; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import argparse, json, os, pgdb, sys
from itertools import groupby

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
W = 34  # label column width


def fmt(v, unit=None):
    if v is None or v == "":
        return "—"
    if isinstance(v, bool):
        return "yes" if v else "no"
    if isinstance(v, (int, float)):
        a = abs(v)
        if unit == "params":
            return f"{v/1e9:.2f}B" if a >= 1e9 else f"{v/1e6:.1f}M"
        if unit == "bytes":
            return f"{v/1e9:.2f} GB" if a >= 1e9 else (f"{v/1e6:.1f} MB" if a >= 1e6 else f"{v/1e3:.1f} KB" if a >= 1e3 else f"{v:.0f} B")
        if unit == "flop":
            return f"{v:.2e}"
        if isinstance(v, float) and not v.is_integer():
            return f"{v:.4g}"
        return f"{int(v):,}"
    if isinstance(v, (list, dict)):
        s = json.dumps(v, separators=(",", ":"))
        return s if len(s) <= 40 else s[:37] + "..."
    return str(v)


def table(headers, rows, widths=None, maxw=62):
    import textwrap
    rows = [[fmt(c) if not isinstance(c, str) else c for c in r] for r in rows]
    widths = widths or [min(maxw, max(len(str(h)), *(len(r[i]) for r in rows))) if rows else len(str(h)) for i, h in enumerate(headers)]
    print("  " + "  ".join(f"{h:<{w}}" for h, w in zip(headers, widths)))
    print("  " + "  ".join("─" * w for w in widths))
    for r in rows:
        cells = [textwrap.wrap(c, w) or [""] for c, w in zip(r, widths)]
        for i in range(max(len(c) for c in cells)):
            print("  " + "  ".join(f"{(c[i] if i < len(c) else ''):<{w}}" for c, w in zip(cells, widths)).rstrip())


def hw_price(db, hwname, n):
    """-> (purchase_total or None, rent_per_hour_total or None) for n devices; hwname like 'Mac Studio M5 Ultra 512GB'."""
    r = db.execute("SELECT p.usd FROM hardware_purchase p JOIN hardware h ON h.id=p.hardware_id WHERE h.name=?", (hwname,)).fetchone()
    t = db.execute("SELECT min(p.usd_per_hour) FROM hardware_prices p JOIN hardware h ON h.id=p.hardware_id WHERE h.name=? AND p.kind='rental'", (hwname,)).fetchone()
    return (r[0] * n if r else None, t[0] * n if t and t[0] else None)


def money(v):
    return "—" if v is None else (f"${v/1e3:,.1f}k" if v >= 1e4 else f"${v:,.0f}")


def section(title):
    print(f"\n━━ {title} " + "━" * max(0, 100 - len(title)))


class M:
    """Everything the registry knows about one model."""

    def __init__(self, db, slug):
        r = db.execute("""SELECT m.id, m.slug, m.name, m.model_type, m.paradigm, m.architecture_class, m.release_date,
                                 m.params_total, m.params_active, m.context_length, m.access_type, l.spdx_id, m.description
                          FROM models m LEFT JOIN licenses l ON l.id=m.license_id WHERE m.slug=?""", (slug,)).fetchone()
        if not r:
            sys.exit(f"unknown model '{slug}'. Run without arguments to list models.")
        (self.id, self.slug, self.name, self.model_type, self.paradigm, self.arch_class, self.release,
         self.params_total, self.params_active, self.ctx, self.access, self.license, self.description) = r
        self.p = {}
        for k, vi, vr, vt, vj in db.execute("SELECT key,value_int,value_real,value_text,value_json FROM model_params WHERE model_id=? AND stage=''", (self.id,)):
            self.p[k] = vi if vi is not None else vr if vr is not None else json.loads(vj) if vj else vt
        raw = db.execute("""SELECT r.payload FROM raw_imports r JOIN external_ids e ON r.external_id = e.external_id||'#config.json'
                            WHERE e.model_id=? ORDER BY r.id DESC LIMIT 1""", (self.id,)).fetchone()
        self.cfg = json.loads(raw[0]) if raw else {}
        self.tc = self.cfg.get("text_config", self.cfg)
        self.vc = self.cfg.get("vision_config") or {}
        a = db.execute("SELECT id, total_size_bytes, shard_count, dtype, quant_method FROM artifacts WHERE model_id=? ORDER BY id DESC LIMIT 1", (self.id,)).fetchone()
        self.art_id, self.weights_bytes, self.shards, self.dtype, self.quant = a if a else (None,) * 5
        self.comp = {c: (p or 0, b or 0) for c, p, b in db.execute(
            """SELECT CASE WHEN t.name LIKE 'aligner.%' OR t.name LIKE 'image_%' THEN 'vision' ELSE t.component END,
                      sum(t.params_logical), sum(t.bytes) FROM tensors t WHERE t.artifact_id=? GROUP BY 1""", (self.art_id,))}
        self.layer_tensors = {}
        for li, name in db.execute("SELECT layer_index, name FROM tensors WHERE artifact_id=? AND layer_index IS NOT NULL AND name NOT LIKE 'mtp%' AND name NOT LIKE '%mtp.%'", (self.art_id,)):
            self.layer_tensors.setdefault(li, []).append(name)

    def g(self, *keys, default=None):
        for k in keys:
            if k in self.p and self.p[k] is not None:
                return self.p[k]
            if k in self.tc and self.tc[k] is not None:
                return self.tc[k]
        return default

    # ── derived architecture facts
    @property
    def n_layers(self):
        return self.g("num_layers", "num_hidden_layers")

    @property
    def experts(self):
        return self.g("num_experts")

    @property
    def topk(self):
        return self.g("num_experts_per_tok")

    def attention_kind(self):
        h, kv = self.g("num_attention_heads"), self.g("num_key_value_heads")
        lt = self.g("layer_types") or []
        parts = []
        if lt and "linear_attention" in lt:
            parts.append(f"hybrid: {lt.count('linear_attention')} Gated DeltaNet (linear) + {lt.count('full_attention')} full-attention layers")
        if kv == 1:
            parts.append(f"MQA ({h} query heads, 1 KV head of dim {self.g('head_dim')})")
        elif kv and h and kv < h:
            parts.append(f"GQA ({h} query heads / {kv} KV heads, head dim {self.g('head_dim')})")
        elif h:
            parts.append(f"MHA ({h} heads)")
        if self.g("q_lora_rank"):
            parts.append(f"low-rank Q ({self.g('q_lora_rank')})")
        if self.g("o_lora_rank"):
            parts.append(f"grouped low-rank O ({self.g('o_groups')}x{self.g('o_lora_rank')})")
        if self.g("sparse_attn_topk"):
            parts.append(f"sparse: indexer picks top-{self.g('sparse_attn_topk')} + sliding window {self.g('sliding_window')}")
        cr = [r for r in (self.g("kv_compress_ratios") or [])[: self.n_layers or 0]]
        if cr and not self.g("kv_shared_source_layers") and max(cr) > 2:
            from collections import Counter
            parts.append("compressed KV: " + ", ".join(f"ratio {r} x{n} layers" for r, n in sorted(Counter(cr).items())))
        if self.g("kv_shared_source_layers"):
            parts.append(f"cross-layer KV from layers {self.g('kv_shared_source_layers')}")
        if self.g("attn_output_gate"):
            parts.append(f"gated output ({self.g('attn_output_gate_type')})")
        return "; ".join(parts) or "—"

    def layer_signature(self, i):
        names = self.layer_tensors.get(i, [])
        has = lambda s: any(s in n for n in names)
        sig = []
        sig.append("LIN" if has("linear_attn") else "ATT")
        if has("compressor"): sig.append("+KVcompress")
        if has("indexer"): sig.append("+indexer")
        if has("engram"): sig.append("+ENGRAM")
        sig.append("MoE" if has("experts.") else "FFN")
        enc = self.g("encoder_layers")
        stack = "enc" if enc and i < enc else ("dec" if enc else "")
        return f"{stack+' ' if stack else ''}{' '.join(sig)}"

    def layout(self):
        sigs = [(i, self.layer_signature(i)) for i in range(self.n_layers or 0)]
        out = []
        for sig, grp in groupby(sigs, key=lambda x: x[1]):
            idx = [i for i, _ in grp]
            out.append((f"{idx[0]}" if len(idx) == 1 else f"{idx[0]}-{idx[-1]}", len(idx), sig))
        if len(out) <= 14:
            return out
        by = {}                                   # periodic stack: summarize per signature
        for i, s in sigs:
            by.setdefault(s, []).append(i)
        def ranges(ix):
            if len(ix) > 2 and all(b - a == ix[1] - ix[0] for a, b in zip(ix, ix[1:])):
                return f"{ix[0]}..{ix[-1]} step {ix[1]-ix[0]}"
            return ",".join(map(str, ix))
        return [(ranges(ix), len(ix), s) for s, ix in sorted(by.items(), key=lambda kv: kv[1][0])]

    # ── per-phase activity (exact, from tensors)
    def activity(self):
        c = lambda k: self.comp.get(k, (0, 0))
        E, K, L = self.experts, self.topk, self.n_layers
        routed_p, routed_b = c("routed_expert")
        dense_keys = ["attention", "linear_attn", "dense_mlp", "shared_expert", "router", "lookup_proj", "other", "norm"]
        dense_p = sum(c(k)[0] for k in dense_keys); dense_b = sum(c(k)[1] for k in dense_keys)
        frac = (K / E) if E else 0
        head_p, head_b = c("lm_head")
        rows = {}
        rows["decode (per output token)"] = (dense_p + routed_p * frac + head_p, dense_b + routed_b * frac + head_b)
        enc = self.g("encoder_layers")
        if enc:
            rows["prefill (per input token)"] = (self.p.get("params_active_prefill"), f"encoder only: layers 0-{enc-1}")
        else:
            rows["prefill (per input token)"] = (dense_p + routed_p * frac, "all layers, no lm_head")
        if c("mtp")[0]:
            rows["draft / MTP (per drafted token)"] = (self.p.get("params_active_draft") or c("mtp")[0], f"of {fmt(c('mtp')[0], 'params')} stored")
        if c("vision")[0]:
            rows["vision encoder (per image)"] = (c("vision")[0], c("vision")[1])
        if c("lookup_table")[0]:
            rows["lookup memory (engram) — rows read"] = (None, self.lookup_bytes_per_token())
        return rows

    def mtp_active(self, de, dk):
        db_rows = self._db.execute("""SELECT sum(CASE WHEN name LIKE '%experts.%' THEN params_logical ELSE 0 END),
                                             sum(CASE WHEN name NOT LIKE '%experts.%' THEN params_logical ELSE 0 END)
                                      FROM tensors WHERE artifact_id=? AND component='mtp'""", (self.art_id,)).fetchone()
        exp, rest = db_rows
        n_mtp = self.g("num_nextn_predict_layers") or 1
        return rest + exp * dk / de

    def lookup_bytes_per_token(self):
        h, n, d = self.g("lookup_heads"), self.g("lookup_max_ngram"), self.g("lookup_table_dim")
        layers = self.g("lookup_table_layers") or []
        if not (h and n and d):
            return None
        return len(layers) * h * (n - 1) * d * 1   # FP8 rows, n-gram orders 2..n

    def kv_per_token(self):
        rep = self.p.get("kv_bytes_per_token_reported")
        return (rep, "reported") if rep else (self.p.get("kv_cache_bytes_per_token"), "calc")

    def state_per_seq(self):
        return self.p.get("state_bytes_per_sequence") or 0


def two(title_rows, a, b):
    col = lambda i, h: min(62, max(len(h), *(len(str(r[i])) for r in title_rows)))
    table(["", a.name, b.name], title_rows, widths=[W, col(1, a.name), col(2, b.name)])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("a", nargs="?"); ap.add_argument("b", nargs="?")
    ap.add_argument("--db", default=os.path.join(ROOT, "registry.db"))
    ap.add_argument("--only", default="id,arch,layers,params,phase,memory,throughput,price,train,flops,own,bench,gaps")
    ap.add_argument("--util", type=float, default=0.2, help="own section: fraction of roofline max-batch throughput actually achieved (and sold)")
    args = ap.parse_args()
    db = pgdb.connect(args.db)
    if not args.a or not args.b:
        print("models in registry:")
        for s, n in db.execute("SELECT slug, name FROM models ORDER BY slug"):
            print(f"  {s:24} {n}")
        print("\nusage: python3 py/compare.py <slug-a> <slug-b>")
        return
    A, B = M(db, args.a), M(db, args.b)
    A._db = B._db = db
    only = set(args.only.split(","))

    if "id" in only:
        section("1. Identity")
        two([["release", A.release, B.release], ["type", A.model_type, B.model_type],
             ["paradigm", A.paradigm, B.paradigm], ["license", A.license, B.license], ["access", A.access, B.access],
             ["context (config)", fmt(A.ctx), fmt(B.ctx)],
             ["weights on disk", f"{fmt(A.weights_bytes,'bytes')} in {A.shards} files", f"{fmt(B.weights_bytes,'bytes')} in {B.shards} files"],
             ["release precision", f"{A.dtype or '—'}" + (f" + {A.quant} (experts {A.g('expert_dtype')})" if A.quant else ""),
              f"{B.dtype or '—'}" + (f" + {B.quant}" if B.quant else "")]], A, B)

    if "arch" in only:
        section("2. Architecture")
        def moe(m):
            if not m.experts: return "dense (no experts)"
            return f"{m.experts} routed + {m.g('num_shared_experts') or 0} shared, top-{m.topk}; expert d_ff {m.g('moe_intermediate_size')}"
        def router(m):
            if not m.experts: return "—"
            return f"{m.g('router_scoring')}, {m.g('load_balancing') or 'aux-loss'}, norm_topk={fmt(m.g('norm_topk_prob'))}, scale {fmt(m.g('routed_scaling_factor'))}"
        def pos(m):
            s = f"RoPE θ={fmt(m.g('rope_theta'))}"
            if m.g("partial_rotary_factor"): s += f", partial {m.g('partial_rotary_factor')}"
            rs = m.g("rope_scaling")
            if isinstance(rs, dict) and rs.get("rope_type") not in (None, "default"):
                s += f", {rs.get('rope_type')} x{rs.get('factor')} from {fmt(rs.get('original_max_position_embeddings'))}"
            if m.g("mrope_section"): s += f", M-RoPE {m.g('mrope_section')}"
            return s
        def resid(m):
            n = m.g("residual_streams")
            return f"hyper-connections: {n} streams, Sinkhorn-constrained mixing ({m.g('residual_mixing_sinkhorn_iters')} iters)" if n and n > 1 else "standard residual"
        def mem(m):
            if not m.g("lookup_table_layers"): return "—"
            rows = m.g("lookup_table_rows") or []
            return f"ENGRAM n-gram tables at layers {m.g('lookup_table_layers')}: {len(rows)}x{fmt(sum(rows)/len(rows)/1e6)}M rows x {m.g('lookup_table_dim')}, n≤{m.g('lookup_max_ngram')}"
        def draft(m):
            n = m.g("num_nextn_predict_layers")
            if not n: return "—"
            s = f"{n} MTP layer(s)"
            if m.g("draft_experts"): s += f", MoE {m.g('draft_experts')} experts top-{m.g('draft_experts_per_tok')}, block {m.g('draft_block_size')}, reads layers {m.g('draft_target_layers')}"
            return s
        def vision(m):
            v = m.vc
            if not v: return "—"
            return f"ViT {v.get('num_hidden_layers') or v.get('depth')}L x {v.get('hidden_size')}, patch {v.get('patch_size')}"
        two([["layers", fmt(A.n_layers) + (f" (encoder {A.g('encoder_layers')} + decoder {A.n_layers-A.g('encoder_layers')})" if A.g('encoder_layers') else ""),
                        fmt(B.n_layers) + (f" (encoder {B.g('encoder_layers')} + decoder {B.n_layers-B.g('encoder_layers')})" if B.g('encoder_layers') else "")],
             ["hidden size", fmt(A.g("hidden_size")), fmt(B.g("hidden_size"))],
             ["vocab", fmt(A.g("vocab_size")), fmt(B.g("vocab_size"))],
             ["FFN", moe(A), moe(B)], ["router", router(A), router(B)],
             ["dense FFN d_ff", fmt(A.g("intermediate_size")), fmt(B.g("intermediate_size"))],
             ["activation", f"{A.g('activation')}" + (f" (clamp {A.g('swiglu_limit')})" if A.g('swiglu_limit') else ""), f"{B.g('activation')}"],
             ["norm", f"RMSNorm eps {fmt(A.g('norm_eps'))}", f"RMSNorm eps {fmt(B.g('norm_eps'))}"],
             ["position", pos(A), pos(B)], ["residual", resid(A), resid(B)],
             ["memory layers", mem(A), mem(B)], ["multi-token / draft", draft(A), draft(B)],
             ["vision", vision(A), vision(B)]], A, B)
        print(f"\n  attention  {A.name}: {A.attention_kind()}")
        print(f"  attention  {B.name}: {B.attention_kind()}")

    if "layers" in only:
        section("3. Layer layout (from tensor names; consecutive identical layers merged)")
        for m in (A, B):
            print(f"  {m.name}")
            for rng, n, sig in m.layout():
                print(f"    layers {rng:<18} x{n:<3} {sig}")

    if "params" in only:
        section("4. Parameters by component (exact, from safetensors headers)")
        keys = sorted(set(A.comp) | set(B.comp), key=lambda k: -(A.comp.get(k, (0, 0))[0] + B.comp.get(k, (0, 0))[0]))
        rows = [[k, f"{fmt(A.comp[k][0],'params')} / {fmt(A.comp[k][1],'bytes')}" if k in A.comp else "—",
                 f"{fmt(B.comp[k][0],'params')} / {fmt(B.comp[k][1],'bytes')}" if k in B.comp else "—"] for k in keys]
        rows.append(["TOTAL stored", f"{fmt(sum(v[0] for v in A.comp.values()),'params')} / {fmt(sum(v[1] for v in A.comp.values()),'bytes')}",
                     f"{fmt(sum(v[0] for v in B.comp.values()),'params')} / {fmt(sum(v[1] for v in B.comp.values()),'bytes')}"])
        two(rows, A, B)

    if "phase" in only:
        section("5. What is active, per phase (params computed / bytes read per token at batch 1)")
        aa, bb = A.activity(), B.activity()
        rows = []
        for k in list(dict.fromkeys(list(aa) + list(bb))):
            f_ = lambda d: "—" if k not in d else " / ".join(x for x in (fmt(d[k][0], "params") if d[k][0] else None,
                                                                        (d[k][1] if isinstance(d[k][1], str) else fmt(d[k][1], "bytes")) if d[k][1] else None) if x) or "—"
            rows.append([k, f_(aa), f_(bb)])
        two(rows, A, B)
        print("  engram tables are only *looked up* (a few rows per token): they cost storage, not FLOPs or bandwidth.")

    if "memory" in only:
        section("6. Memory per user and FLOPs per generated token")
        def per(m, ctx):
            kv, src = m.kv_per_token()
            return (kv or 0) * ctx + m.state_per_seq()
        rows = []
        kva, sa = A.kv_per_token(); kvb, sb = B.kv_per_token()
        rows.append(["KV cache per token", f"{fmt(kva,'bytes')} ({sa})", f"{fmt(kvb,'bytes')} ({sb})"])
        rows.append(["fixed state per sequence", fmt(A.state_per_seq() or None, "bytes"), fmt(B.state_per_seq() or None, "bytes")])
        for ctx in (8192, 131072, 1048576):
            rows.append([f"memory per user @ {ctx//1024}K", fmt(per(A, ctx), "bytes"), fmt(per(B, ctx), "bytes")])
        rows.append(["weights resident in HBM", fmt(A.weights_bytes, "bytes"), fmt(B.weights_bytes, "bytes")])
        lt = A.comp.get("lookup_table", (0, 0))[1], B.comp.get("lookup_table", (0, 0))[1]
        if any(lt):
            rows.append(["...if lookup tables moved to host", fmt(A.weights_bytes - lt[0], "bytes"), fmt(B.weights_bytes - lt[1], "bytes")])
        rows.append(["matmul FLOPs / output token", fmt(2 * A.params_active, "flop"), fmt(2 * B.params_active, "flop")])
        two(rows, A, B)

    if "throughput" in only:
        section("7. Decode roofline per GPU (physics.py; assumptions stored with each row)")
        q = """SELECT (scenario->>'hw'), (scenario->>'ctx')::numeric, (scenario->>'B')::numeric, value,
                      (SELECT value FROM derived_metrics j WHERE j.model_id=d.model_id AND j.metric='joules_per_token' AND j.scenario=d.scenario)
               FROM derived_metrics d WHERE model_id=? AND metric='decode_tok_s_per_gpu' ORDER BY 1,2,3"""
        for m in (A, B):
            rows = db.execute(q, (m.id,)).fetchall()
            if not rows:
                print(f"  {m.name}: no roofline yet (run physics.py)"); continue
            hw = {}
            for h, ctx, B_, v, j in rows:
                d = hw.setdefault(h, {})
                if B_ == 1: d[(ctx, "b1")] = v
                if B_ > d.get((ctx, "B"), 0): d[(ctx, "B")], d[(ctx, "max")], d[(ctx, "j")] = B_, v, j
            print(f"  {m.name}   (sorted by GPU-h per 1M tok at 8K, max batch; lower = cheaper)")
            lo, hi = 8192, 131072
            out = sorted(hw.items(), key=lambda kv: 1e6 / (kv[1][(lo, "max")] * 3600))
            def pr(h):
                n, nm = h.split("x ", 1)
                buy, rent = hw_price(db, nm, int(n))
                return " / ".join(x for x in (money(buy) if buy else "", f"{money(rent)}/h" if rent else "") if x) or "—"
            table(["hardware", "buy / rent (system)", "tok/s/GPU b=1", "tok/s/GPU max-b 8K", "max-b 128K", "GPU-h/1M tok 8K", "J/tok 8K", "batch 8K"],
                  [[h, pr(h), f"{d[(lo,'b1')]:,.0f}", f"{d[(lo,'max')]:,.0f}", f"{d[(hi,'max')]:,.0f}" if (hi, "max") in d else "—",
                    f"{1e6/(d[(lo,'max')]*3600):.4f}", f"{d[(lo,'j')]:.3f}", f"{d[(lo,'B')]:,}"] for h, d in out])
        print("  batch 1 across all GPUs shown (4x/8x) assumes perfect parallel bandwidth; real single-user speed is latency-bound (all-to-all, kernels).")
        print("  'max fit' = largest batch whose KV/state fits in HBM: an upper bound, users would see only a few tok/s each.")

    if "price" in only:
        section("8. API price per workload (USD; cheapest listed offering and window)")
        def cost(m, wl):
            best = None
            for oid, prov in db.execute("SELECT id, provider FROM api_offerings WHERE model_id=?", (m.id,)):
                for (win,) in db.execute("SELECT DISTINCT time_window FROM api_prices WHERE offering_id=?", (oid,)):
                    pr = dict(db.execute("SELECT token_kind, usd_per_mtok FROM api_prices WHERE offering_id=? AND time_window=?", (oid, win)))
                    _, name, inp, cf, out, req = wl
                    c = req * (inp * (1 - cf) * pr["input"] + inp * cf * pr.get("cached_input", pr["input"]) + out * pr["output"]) / 1e6
                    if best is None or c < best[0]:
                        best = (c, f"{prov}{' '+win if win!='any' else ''}")
            return best
        rows = []
        for wl in db.execute("SELECT id,name,input_tokens,cached_input_fraction,output_tokens,requests FROM workloads ORDER BY id"):
            ca, cb = cost(A, wl), cost(B, wl)
            rows.append([wl[1], f"${ca[0]:.4f} ({ca[1]})" if ca else "—", f"${cb[0]:.4f} ({cb[1]})" if cb else "—"])
        two(rows, A, B)
        pt = lambda m: db.execute("""SELECT e.mean_cost_usd, e.mean_output_tokens FROM eval_results e JOIN sources s ON s.id=e.source_id
                                     JOIN benchmarks b ON b.id=e.benchmark_id WHERE e.model_id=? AND b.name='LMArena agent' AND e.subset='overall'
                                     ORDER BY e.value DESC LIMIT 1""", (m.id,)).fetchone()
        a_, b_ = pt(A), pt(B)
        if a_ or b_:
            two([["real agent task (LMArena, median)", f"${a_[0]:.3f} / {a_[1]:,.0f} tok" if a_ else "—", f"${b_[0]:.3f} / {b_[1]:,.0f} tok" if b_ else "—"]], A, B)

    if "train" in only:
        section("9. Training compute (pretraining, final run)")
        for m in (A, B):
            rows = db.execute("""SELECT basis, training_tokens, params_active_used, compute_flop, gpu_hours, energy_kwh, cost_usd, notes
                                 FROM training_compute WHERE model_id=? ORDER BY compute_flop""", (m.id,)).fetchall()
            print(f"  {m.name}")
            if not rows:
                print("    no data"); continue
            table(["basis", "tokens", "N active", "FLOP", "H800-hours", "energy"],
                  [[r[0], f"{r[1]/1e12:.0f}T" if r[1] else "—", fmt(r[2], "params"), fmt(r[3], "flop"),
                    f"{r[4]/1e6:.2f}M" if r[4] else "—", f"{r[5]/1e6:.1f} GWh" if r[5] else "—"] for r in rows])
            for r in rows:
                if r[7]:
                    print(f"    · {r[1]/1e12:.0f}T: {r[7]}" if r[1] else f"    · {r[7]}")
            ext = db.execute("""SELECT 1 FROM eval_results e JOIN sources s ON s.id=e.source_id WHERE s.name='epoch_benchmarks' AND e.model_id=? LIMIT 1""", (m.id,)).fetchone()

    if "flops" in only:
        section("9b. Compute cost in TFLOP (inference per token; training total)")
        sys.path.insert(0, HERE)
        import physics
        pm = {}
        for m in (A, B):
            row = db.execute("SELECT id, slug, name FROM models WHERE id=?", (m.id,)).fetchone()
            pm[m.id] = physics.Model(db, *row)
        rows = []
        for ctx in physics.CONTEXTS:
            f = lambda m: 2 * pm[m.id].act_decode + pm[m.id].attn_flops(ctx)
            rows.append([f"{ctx//1024}K ctx: TFLOP/token", f"{f(A)/1e12:.4f}", f"{f(B)/1e12:.4f}"])
            rows.append([f"{ctx//1024}K ctx: TFLOP/1M tok", f"{f(A)/1e6:,.0f}", f"{f(B)/1e6:,.0f}"])
        two(rows, A, B)
        print("  decode = 2*N_active + attention FLOPs at that context (physics.py); 1 TFLOP = 1e12 FLOP")
        for m in (A, B):
            r = db.execute("SELECT basis, training_tokens, compute_flop FROM training_compute WHERE model_id=? ORDER BY compute_flop", (m.id,)).fetchall()
            print(f"  {m.name} pretraining")
            table(["basis", "tokens", "TFLOP", "ZFLOP"],
                  [[b, f"{t/1e12:.0f}T" if t else "—", f"{c/1e12:.2e}", f"{c/1e21:,.0f}"] for b, t, c in r] or [["no data", "", "", ""]])

    if "own" in only:
        section(f"9c. Run {A.name} yourself: 10 cheapest ways to own it, and renting; payback vs OpenCode Go")
        KWH, GO, PUE = 0.15, 10.0, 1.2
        # cheapest API price per 1M tokens (avg of input and output) for A
        apis = []
        for oid, prov in db.execute("SELECT id, provider FROM api_offerings WHERE model_id=?", (A.id,)):
            for (win,) in db.execute("SELECT DISTINCT time_window FROM api_prices WHERE offering_id=?", (oid,)):
                pr_ = dict(db.execute("SELECT token_kind, usd_per_mtok FROM api_prices WHERE offering_id=? AND time_window=?", (oid, win)))
                if "input" in pr_ and "output" in pr_:
                    apis.append(((pr_["input"] + pr_["output"]) / 2, prov))
        api_p, api_by = min(apis) if apis else (None, None)
        rows = db.execute("""SELECT (scenario->>'hw'), (scenario->>'B')::numeric, value FROM derived_metrics
                             WHERE model_id=? AND metric='decode_tok_s_per_gpu' AND (scenario->>'ctx')::numeric=8192""", (A.id,)).fetchall()
        opts = {}
        for h, B_, v in rows:
            d = opts.setdefault(h, {"b1": 0, "max": 0, "B": 0})
            if B_ == 1: d["b1"] = v
            if B_ > d["B"]: d["B"], d["max"] = B_, v
        owned, rented = [], []
        for h, d in opts.items():
            n, nm = h.split("x ", 1); n = int(n)
            buy, rent = hw_price(db, nm, n)
            tdp = db.execute("SELECT tdp_watts FROM hardware WHERE name=?", (nm,)).fetchone()[0]
            kw = n * tdp * PUE / 1000
            elec = kw * 730 * KWH
            d.update(n=n, name=nm, buy=buy, rent=rent, kw=kw, elec=elec)
            if buy: owned.append((buy, h, d))
            if rent: rented.append((rent, h, d))
        MO = 730 * 3600
        def pay(upfront, d, key):
            toks = d[key] * d["n"] * MO * (args.util if key == "max" else 1)                       # tokens per month, 24/7
            val = toks / 1e6 * api_p if api_p else 0         # what the same tokens cost on the cheapest API
            net = val - d["elec"]
            return toks, val, (f"{upfront/net:,.0f} mo" if net > 0 else "never")
        out = []
        for buy, h, d in sorted(owned)[:10]:
            _, v1, p1 = pay(buy, d, "b1"); _, vm, pm = pay(buy, d, "max")
            go = f"{buy/(GO-d['elec']):,.0f} mo" if GO > d["elec"] else "never"
            out.append([h, money(buy), f"{d['kw']*1000:,.0f} W", f"${d['elec']:,.0f}", f"{d['b1']*d['n']:,.0f}", f"{d['max']*d['n']:,.0f}",
                        go, f"${v1:,.0f} → {p1}", f"${vm:,.0f} → {pm}"])
        print(f"  OWN: 10 cheapest by upfront price (devices only: no host server/network). Assumed ${KWH}/kWh, PUE {PUE}, 24/7.")
        table(["system", "upfront", "power", "elec $/mo", "tok/s b=1", "tok/s max-batch", "payback vs Go $10/mo",
               "API-equiv value/mo → payback (b=1)", f"…(max batch x {args.util:.0%} of roofline)"], out, maxw=40)
        print(f"  Go = OpenCode Go ${GO:.0f}/mo flat (includes DeepSeek V4.1 Flash; per-model allowance not public in docs). Payback vs Go counts electricity,")
        print("  so it is 'never' whenever power costs more than $10/mo. 'API-equiv' = same tokens bought at the cheapest API "
              f"(${api_p:.3f}/1M avg in+out, {api_by}) minus electricity." if api_p else "")
        print("  max-batch tok/s is a roofline upper bound at full KV-cache memory; the payback column scales it by --util (default 0.2).\n")
        out = [[h, f"${r:,.2f}/h", f"${r*730:,.0f}", f"{r*730/GO:,.0f}×", f"{d['b1']*d['n']:,.0f}", f"{d['max']*d['n']:,.0f}",
                f"${r / (d['max']*d['n']*3600) * 1e6:,.3f}"] for r, h, d in sorted(rented)]
        print("  RENT (cheapest listed on-demand per GPU, 24/7):")
        table(["system", "rent", "$/month", "vs Go $10", "tok/s b=1", "tok/s max-batch", "$ / 1M tok at max batch"], out)

    if "bench" in only:
        section("10. Benchmarks: same source, same conditions (tier A independent+logs, B independent leaderboard, C self-reported)")
        q = """WITH best AS (
                 SELECT e.*, b.name bench, b.version ver, s.name src,
                   row_number() OVER (PARTITION BY e.model_id, e.benchmark_id, coalesce(e.subset,''), e.source_id, coalesce(e.tools,0)
                                      ORDER BY e.value DESC) rn
                 FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN sources s ON s.id=e.source_id
                 WHERE e.checkpoint IS NULL AND (e.subset IS NULL OR e.subset='overall'))
               SELECT a.trust_tier, a.src, a.bench||coalesce(' '||a.ver,'')||CASE WHEN a.tools=1 THEN ' w/ tools' ELSE '' END,
                      coalesce(a.value_pct,a.value), a.reasoning_effort, a.rank, a.rank_of, a.ci95, a.harness,
                      coalesce(b.value_pct,b.value), b.reasoning_effort, b.rank, b.rank_of, b.ci95, b.harness
               FROM best a JOIN best b ON b.benchmark_id=a.benchmark_id AND coalesce(b.subset,'')=coalesce(a.subset,'')
                    AND b.source_id=a.source_id AND coalesce(b.tools,0)=coalesce(a.tools,0)
               WHERE a.rn=1 AND b.rn=1 AND a.model_id=? AND b.model_id=? ORDER BY a.trust_tier, a.src, 3"""
        rows, wins = [], [0, 0]
        for t, src, bench, va, ea, ra, oa, ca, ha, vb, eb, rb, ob, cb, hb in db.execute(q, (A.id, B.id)):
            sm = lambda v: f"{v:.3f}" if abs(v) < 5 else f"{v:.1f}"
            within = ca is not None and cb is not None and abs(va - vb) <= (ca + cb) * (100 if abs(va) > 5 and abs(ca) < 1 else 1)
            winner = "≈ (CI)" if within else ("=" if va == vb else (A.name if va > vb else B.name))
            if not within and va != vb and t != "C":
                wins[0 if va > vb else 1] += 1
            note = f"harness {ha or '?'} vs {hb or '?'}" if (ha or hb) and ha != hb else ""
            if (ea or eb) and ea != eb:
                note = (note + "; " if note else "") + f"effort {ea or '?'} vs {eb or '?'}"
            rows.append([t, bench[:30], f"{sm(va)}{' ('+ea+')' if ea else ''}", f"{ra}/{oa}" if ra and oa else "",
                         f"{sm(vb)}{' ('+eb+')' if eb else ''}", f"{rb}/{ob}" if rb and ob else "", winner, note])
        table(["tier", "benchmark", A.name, "rank", B.name, "rank", "better", "caveat"], rows)
        print(f"\n  independent (tier A/B) wins outside CI: {A.name} {wins[0]} — {B.name} {wins[1]}; tier C rows are self-reported, not counted")

    if "gaps" in only:
        section("11. What the registry does NOT know (fill these to tighten the comparison)")
        for m in (A, B):
            gaps = []
            if not db.execute("SELECT 1 FROM training_compute WHERE model_id=? AND basis='reported'", (m.id,)).fetchone():
                gaps.append("training compute not published (estimates only)")
            if not db.execute("SELECT 1 FROM inference_measurements WHERE model_id=?", (m.id,)).fetchone():
                gaps.append("no measured throughput (roofline only)")
            if not m.p.get("kv_bytes_per_token_reported") and not m.p.get("kv_cache_bytes_per_token"):
                gaps.append("KV cache size unknown")
            if db.execute("SELECT 1 FROM training_compute WHERE model_id=? AND notes LIKE '%NOT published%'", (m.id,)).fetchone():
                gaps.append("training token count not published")
            print(f"  {m.name}: " + ("; ".join(gaps) or "nothing flagged"))


if __name__ == "__main__":
    main()
