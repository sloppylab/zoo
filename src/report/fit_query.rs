//! One serving query: weights, KV, fit, decode speed, FLOPs and self-hosted cost of models on one GPU type, as JSON.
//! The only serving calculation: the catalogue (Compare, GPU fit) asks `zoo report fit --model .. --gpu ..` for it.
//! New (no Python predecessor).

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::fit::{Spec, flops_per_token, kv_elems, kv_slope, load_spec};

/// Fraction of device memory usable for weights + KV (rest: activations, CUDA graphs, fragmentation).
pub const USABLE: f64 = 0.9;
/// Devices tried before "does not fit" is reported.
pub const MAX_GPUS: u64 = 64;
/// Achieved fraction of peak memory bandwidth and peak tensor throughput.
const BW_EFF: f64 = 0.80;
const COMPUTE_EFF: f64 = 0.50;

#[derive(Debug, Clone)]
pub struct Gpu {
    pub id: i64,
    pub name: String,
    pub mem_gb: f64,
    pub bw_tbs: f64,
    pub bf16: Option<f64>,
    pub fp8: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Price {
    pub provider: String,
    pub usd_per_hour: f64,
    pub as_of: Option<String>,
}

/// Bytes of the checkpoint split by how a decode step touches them.
#[derive(Debug, Clone, PartialEq)]
pub struct Weights {
    /// Bytes resident in memory (everything except vision and the speculative-decoding draft head).
    pub total: f64,
    /// Bytes read every step (attention, dense MLP, shared experts, router, output head).
    pub always: f64,
    /// Routed-expert bytes, read in proportion to the experts a batch touches.
    pub routed: f64,
    /// (experts per token, experts) of the routed MoE layers.
    pub topk: Option<(f64, f64)>,
    /// Resident bytes per parameter, to choose the tensor-core precision.
    pub bytes_per_param: f64,
    pub source: &'static str,
}

impl Weights {
    /// Bytes read in one decode step for a batch of `b` sequences: each expert is read when any sequence routes to it.
    pub fn read_per_step(&self, b: u64) -> f64 {
        let touched = match self.topk {
            Some((k, e)) if e > 0.0 => 1.0 - (1.0 - k / e).powf(b as f64),
            _ => 1.0,
        };
        self.always + self.routed * touched
    }
}

/// Weights from `param_breakdown` (real tensor-header bytes); without it params_total x 2 (bf16).
pub fn load_weights(conn: &Connection, spec: &Spec) -> Result<Weights> {
    let mut st = conn.prepare_cached(
        "select pb.component, coalesce(pb.bytes,0), coalesce(pb.params_logical,0), coalesce(pb.used_per_token,'')
         from param_breakdown pb join models m on m.id=pb.model_id where m.slug=?1",
    )?;
    let rows = st
        .query_map(params![spec.slug], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(weights_from(&rows, spec.params_total))
}

/// `rows`: (component, bytes, params, used_per_token).
pub fn weights_from(rows: &[(String, f64, f64, String)], params_total: Option<f64>) -> Weights {
    let (mut total, mut always, mut routed, mut params) = (0.0, 0.0, 0.0, 0.0);
    let mut topk = None;
    for (comp, bytes, p, used) in rows {
        if matches!(used.as_str(), "images_only" | "draft_only") {
            continue;
        }
        total += bytes;
        params += p;
        // Lookup tables and the input embedding are resident but a step reads only a few rows of them.
        if used == "lookup_only" {
            continue;
        }
        if comp == "routed_expert" {
            routed += bytes;
            topk = parse_topk(used);
        } else {
            always += bytes;
        }
    }
    if total > 0.0 {
        return Weights {
            total,
            always,
            routed,
            topk,
            bytes_per_param: if params > 0.0 { total / params } else { 2.0 },
            source: "param_breakdown (tensor headers; vision and draft head excluded)",
        };
    }
    let w = params_total.unwrap_or(0.0) * 2.0;
    Weights {
        total: w,
        always: w,
        routed: 0.0,
        topk: None,
        bytes_per_param: 2.0,
        source: "params_total x 2 bytes (bf16 assumed, no tensor headers)",
    }
}

impl Weights {
    /// What-if: the same model stored at `bpp` bytes per parameter (bf16 2, fp8 1, 4-bit 0.5), keeping the read split.
    pub fn requant(&self, params_total: f64, bpp: f64) -> Weights {
        let new = params_total * bpp;
        let f = if self.total > 0.0 { new / self.total } else { 1.0 };
        Weights {
            total: new,
            always: self.always * f,
            routed: self.routed * f,
            topk: self.topk,
            bytes_per_param: bpp,
            source: "params_total x chosen bytes/param (what-if quantisation)",
        }
    }
}

/// `top_6_of_384` -> (6, 384).
fn parse_topk(s: &str) -> Option<(f64, f64)> {
    let rest = s.strip_prefix("top_")?;
    let (k, e) = rest.split_once("_of_")?;
    Some((k.parse().ok()?, e.parse().ok()?))
}

/// Match a GPU by exact name, id, or unique substring (case-insensitive).
pub fn find_gpu(conn: &Connection, q: &str) -> Result<Gpu> {
    let map = |r: &rusqlite::Row| {
        Ok(Gpu {
            id: r.get(0)?,
            name: r.get(1)?,
            mem_gb: r.get(2)?,
            bw_tbs: r.get(3)?,
            bf16: r.get(4)?,
            fp8: r.get(5)?,
        })
    };
    const SEL: &str = "select id, name, memory_gb, mem_bandwidth_tbs, bf16_tflops, fp8_tflops from hardware where memory_gb is not null and mem_bandwidth_tbs is not null";
    if let Some(g) = conn
        .query_row(
            &format!("{SEL} and (lower(name)=lower(?1) or cast(id as text)=?1)"),
            params![q],
            map,
        )
        .optional()?
    {
        return Ok(g);
    }
    let mut st = conn.prepare(&format!("{SEL} and lower(name) like '%'||lower(?1)||'%'"))?;
    let hits = st.query_map(params![q], map)?.collect::<rusqlite::Result<Vec<_>>>()?;
    match hits.len() {
        1 => Ok(hits.into_iter().next().context("one hit")?),
        0 => bail!("no hardware matches {q:?}"),
        _ => bail!(
            "{q:?} is ambiguous: {}",
            hits.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Cheapest rental price of a GPU.
pub fn cheapest_rental(conn: &Connection, gpu_id: i64) -> Result<Option<Price>> {
    Ok(conn
        .query_row(
            "select provider, usd_per_hour, as_of from hardware_prices where hardware_id=?1 and coalesce(kind,'rental')='rental'
             order by usd_per_hour limit 1",
            params![gpu_id],
            |r| {
                Ok(Price {
                    provider: r.get(0)?,
                    usd_per_hour: r.get(1)?,
                    as_of: r.get(2)?,
                })
            },
        )
        .optional()?)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Query {
    pub gpus: Option<u64>,
    pub ctx: u64,
    pub batch: u64,
    pub kv_b: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub weights_gb: f64,
    pub kv_gb: f64,
    pub total_gb: f64,
    pub gpus: Option<u64>,
    pub min_gpus: Option<u64>,
    pub fits: bool,
    pub per_gpu: Option<f64>,
    pub total_tok_s: Option<f64>,
    pub per_user_tok_s: Option<f64>,
    pub bound: Option<&'static str>,
    pub peak: &'static str,
    pub gflop_per_token: Option<f64>,
    pub tflop_per_1m: Option<f64>,
    pub usd_per_1m: Option<f64>,
}

/// Factor below 1 when the model publishes a KV size per token (`kv_bytes_per_token_reported`) far under what the per-layer
/// geometry gives (cross-layer KV sharing as in DeepSeek-V4.1, which `load_spec` does not model); else 1.
pub fn kv_scale(spec: &Spec) -> f64 {
    let computed = kv_slope(spec, 2.0);
    match spec.reported_kv {
        Some(r) if r > 0.0 && computed > 0.0 && r < 0.5 * computed => r / computed,
        _ => 1.0,
    }
}

/// KV cache bytes of one sequence at `ctx` (without recurrent state).
fn kv_cache(spec: &Spec, ctx: u64, kv_b: f64) -> f64 {
    kv_elems(spec, ctx as f64) * kv_b * kv_scale(spec)
}

/// FLOPs per token with the attention term scaled like the KV cache.
fn flops(spec: &Spec, ctx: u64) -> Option<f64> {
    let full = flops_per_token(spec, ctx)?;
    let base = flops_per_token(spec, 0).unwrap_or(full);
    Some(base + (full - base) * kv_scale(spec))
}

/// Memory-bound roofline of one decode step for `batch` sequences on `n` devices, capped by compute.
pub fn answer(spec: &Spec, w: &Weights, gpu: &Gpu, price: Option<&Price>, q: &Query) -> Answer {
    let batch = q.batch.max(1);
    let b = batch as f64;
    let per_seq = kv_cache(spec, q.ctx, q.kv_b) + spec.state_bytes;
    let (weights, kv) = (w.total, b * per_seq);
    let cap = USABLE * gpu.mem_gb * 1e9;
    let min_gpus = {
        let n = ((weights + kv) / cap).ceil().max(1.0) as u64;
        (n <= MAX_GPUS).then_some(n)
    };
    let n = q.gpus.or(min_gpus);
    let fits = n.is_some_and(|n| weights + kv <= cap * n as f64);
    // Tensor-core precision: fp8 peak for sub-bf16 checkpoints when the part has one.
    let (peak, peak_tf) = match (w.bytes_per_param < 1.5, gpu.fp8) {
        (true, Some(f)) => ("fp8", Some(f)),
        _ => ("bf16", gpu.bf16),
    };
    let flops = flops(spec, q.ctx);
    let mut a = Answer {
        weights_gb: weights / 1e9,
        kv_gb: kv / 1e9,
        total_gb: (weights + kv) / 1e9,
        gpus: n,
        min_gpus,
        fits,
        per_gpu: None,
        total_tok_s: None,
        per_user_tok_s: None,
        bound: None,
        peak,
        gflop_per_token: flops.map(|f| f / 1e9),
        tflop_per_1m: flops.map(|f| f / 1e6),
        usd_per_1m: None,
    };
    let (Some(n), Some(flops)) = (n, flops) else { return a };
    let nf = n as f64;
    let bytes = w.read_per_step(batch) + b * (kv_cache(spec, q.ctx, q.kv_b) + 2.0 * spec.state_bytes);
    let t_mem = bytes / (nf * gpu.bw_tbs * 1e12 * BW_EFF);
    let t_cmp = peak_tf.map(|tf| b * flops / (nf * tf * 1e12 * COMPUTE_EFF));
    let (t, bound) = match t_cmp {
        Some(c) if c > t_mem => (c, "compute"),
        _ => (t_mem, "memory"),
    };
    let total = b / t;
    a.per_gpu = Some(total / nf);
    a.total_tok_s = Some(total);
    a.per_user_tok_s = Some(1.0 / t);
    a.bound = Some(bound);
    a.usd_per_1m = price.map(|p| nf * p.usd_per_hour / (total * 3600.0) * 1e6);
    a
}

fn price_json(p: Option<&Price>) -> Value {
    p.map_or(
        Value::Null,
        |p| json!({"provider": p.provider, "usd_per_hour": p.usd_per_hour, "as_of": p.as_of}),
    )
}

fn answer_json(spec: &Spec, w: &Weights, a: &Answer) -> Value {
    json!({
        "slug": spec.slug,
        "weights_gb": a.weights_gb, "kv_gb": a.kv_gb, "total_gb": a.total_gb,
        "gpus": a.gpus, "min_gpus": a.min_gpus, "fits": a.fits,
        "decode_tok_s_per_gpu": a.per_gpu, "decode_tok_s_total": a.total_tok_s, "tok_s_per_user": a.per_user_tok_s,
        "bound": a.bound, "tensor_precision": a.peak,
        "gflop_per_token": a.gflop_per_token, "tflop_per_1m_tokens": a.tflop_per_1m,
        "self_hosted_usd_per_1m_tokens": a.usd_per_1m,
        "weights_source": w.source,
        "kv_scale": kv_scale(spec),
        "kv_known": spec.geom.is_some() && !spec.layers.is_empty(),
        "notes": spec.notes,
    })
}

const ASSUMPTIONS: [&str; 9] = [
    "Memory in decimal GB; only 90% of device memory holds weights + KV (min_gpus = smallest count where weights + batch x KV fits that).",
    "Weights = real checkpoint bytes from tensor headers (vision and speculative draft head excluded); lookup tables count as resident.",
    "KV per sequence at the given context (GQA, MLA, sliding, DeepSeek-V4 compressed per layer), x batch; KV dtype bf16 unless --kv fp8.",
    "Decode step reads the always-active weights, the routed experts any sequence in the batch touches, and every sequence's whole KV cache (sparse attention reads are not reduced).",
    "Step time = max(bytes / (gpus x bandwidth x 0.80), batch x FLOPs / (gpus x peak x 0.50)); ideal tensor parallel scaling, no interconnect cost.",
    "Peak = fp8 dense when the checkpoint is under 1.5 bytes/param and the part has an fp8 figure, else bf16.",
    "FLOPs/token = 2 x active params + 4 x heads x head_dim per cached token per attention layer.",
    "If the DB publishes kv_bytes_per_token_reported below half the per-layer estimate (cross-layer KV sharing), KV and the attention FLOPs are scaled to it (kv_scale).",
    "Self-hosted $/1M = gpus x cheapest rental $/h / (total tok/s x 3600) x 1e6: full utilisation, output tokens only.",
];

#[allow(clippy::print_stdout)]
pub fn run(conn: &Connection, slugs: &[String], gpu: &str, q: Query, quant: Option<f64>) -> Result<()> {
    let hw = find_gpu(conn, gpu)?;
    let price = cheapest_rental(conn, hw.id)?;
    let models: Vec<Value> = slugs
        .iter()
        .map(|slug| {
            let res = load_spec(conn, slug).and_then(|spec| {
                if spec.params_total.is_none() {
                    bail!("no params_total in the database");
                }
                let mut w = load_weights(conn, &spec)?;
                if let (Some(bpp), Some(pt)) = (quant, spec.params_total) {
                    w = w.requant(pt, bpp);
                }
                Ok(answer_json(&spec, &w, &answer(&spec, &w, &hw, price.as_ref(), &q)))
            });
            res.unwrap_or_else(|e| json!({"slug": slug, "error": format!("{e:#}")}))
        })
        .collect();
    let out = json!({
        "gpu": {"id": hw.id, "name": hw.name, "memory_gb": hw.mem_gb, "bandwidth_tbs": hw.bw_tbs, "bf16_tflops": hw.bf16, "fp8_tflops": hw.fp8},
        "price": price_json(price.as_ref()),
        "gpus": q.gpus, "ctx": q.ctx, "batch": q.batch, "max_gpus_searched": MAX_GPUS,
        "assumptions": ASSUMPTIONS, "models": models,
    });
    println!("{out}");
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::fit::{Geom, Layer};
    use super::*;

    fn spec(params_active: f64, is_moe: bool) -> Spec {
        // 32 layers, GQA 8 kv heads x 128, 32 query heads: KV 131072 B/token bf16; attention 16384 FLOPs/token/layer.
        Spec {
            slug: "t".into(),
            params_total: Some(8e9),
            params_active: Some(params_active),
            is_moe,
            context_length: Some(1 << 20),
            layers: vec![Layer::Global; 32],
            geom: Some(Geom::Gqa {
                kv_heads: 8,
                head_dim: 128,
            }),
            heads: 32,
            state_bytes: 0.0,
            reported_kv: None,
            notes: vec![],
        }
    }

    fn gpu() -> Gpu {
        Gpu {
            id: 1,
            name: "X".into(),
            mem_gb: 80.0,
            bw_tbs: 2.0,
            bf16: Some(1000.0),
            fp8: Some(2000.0),
        }
    }

    fn price() -> Price {
        Price {
            provider: "p".into(),
            usd_per_hour: 2.0,
            as_of: Some("2026-11".into()),
        }
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn dense_model_hand_checked() {
        // 16 GB weights bf16; ctx 10000, batch 4: KV = 4 x 10000 x 131072 = 5.24288 GB; total 21.24288 GB.
        let s = spec(8e9, false);
        let w = weights_from(&[("dense_mlp".into(), 16e9, 8e9, "all".into())], Some(8e9));
        let q = Query {
            gpus: None,
            ctx: 10_000,
            batch: 4,
            kv_b: 2.0,
        };
        let a = answer(&s, &w, &gpu(), Some(&price()), &q);
        close(a.weights_gb, 16.0);
        close(a.kv_gb, 5.24288);
        close(a.total_gb, 21.24288);
        assert_eq!(a.min_gpus, Some(1)); // 21.24 GB <= 72 GB usable
        assert!(a.fits);
        // bytes/step = 16e9 + 5.24288e9; t_mem = 21.24288e9 / (2e12 x 0.8) = 0.0132768 s.
        // compute: 4 x 21.24288e9 / (2e15 fp8? no: bf16 16 GB / 8e9 params = 2 B/param -> bf16 1e15 x 0.5) = 0.00016994 s.
        assert_eq!(a.bound, Some("memory"));
        assert_eq!(a.peak, "bf16");
        close(a.total_tok_s.unwrap(), 4.0 / 0.013_276_8);
        close(a.per_gpu.unwrap(), 4.0 / 0.013_276_8);
        close(a.per_user_tok_s.unwrap(), 1.0 / 0.013_276_8);
        // FLOPs/token = 2 x 8e9 + 32 layers x 16384 x 10000 = 21.24288e9.
        close(a.gflop_per_token.unwrap(), 21.242_88);
        close(a.tflop_per_1m.unwrap(), 21_242.88);
        // $/1M = 2 / (total tok/s x 3600) x 1e6 = 2 x 0.0132768 / 4 / 3600 x 1e6
        close(a.usd_per_1m.unwrap(), 2.0 * 0.013_276_8 / 4.0 / 3600.0 * 1e6);
    }

    #[test]
    fn dense_min_gpus_and_given_gpus() {
        let s = spec(8e9, false);
        let w = weights_from(&[("dense_mlp".into(), 100e9, 50e9, "all".into())], Some(8e9));
        // 100 GB + 131072 x 1000 B = 100.13 GB needs 2 x 72 GB usable.
        let q = Query {
            gpus: None,
            ctx: 1000,
            batch: 1,
            kv_b: 2.0,
        };
        let a = answer(&s, &w, &gpu(), None, &q);
        assert_eq!(a.min_gpus, Some(2));
        assert_eq!(a.gpus, Some(2));
        let one = answer(&s, &w, &gpu(), None, &Query { gpus: Some(1), ..q });
        assert!(!one.fits);
        assert_eq!(one.min_gpus, Some(2));
        assert!(one.usd_per_1m.is_none());
    }

    #[test]
    fn moe_reads_only_touched_experts() {
        // 10 GB always read + 80 GB routed, top 2 of 8. Batch 1 reads 25% of the experts; batch 2 reads 1 - 0.75^2 = 43.75%.
        let w = weights_from(
            &[
                ("attention".into(), 10e9, 5e9, "all".into()),
                ("routed_expert".into(), 80e9, 40e9, "top_2_of_8".into()),
                ("vision".into(), 1e9, 1e9, "images_only".into()),
                ("mtp".into(), 2e9, 1e9, "draft_only".into()),
            ],
            Some(50e9),
        );
        close(w.total, 90e9);
        close(w.read_per_step(1), 10e9 + 20e9);
        close(w.read_per_step(2), 10e9 + 80e9 * 0.4375);
        close(w.bytes_per_param, 2.0);
        // 2 x 4e9 = 8 GFLOP + attention at ctx 1000 (32 x 16384 x 1000 = 0.524288 GFLOP).
        let s = spec(4e9, true);
        let q = Query {
            gpus: Some(2),
            ctx: 1000,
            batch: 1,
            kv_b: 2.0,
        };
        let a = answer(&s, &w, &gpu(), Some(&price()), &q);
        assert_eq!(a.min_gpus, Some(2)); // 90.131 GB / 72 GB -> 2
        // bytes = 30e9 + 131.072e6; t = bytes / (2 gpus x 2e12 x 0.8)
        let t = (30e9 + 131_072_000.0) / 3.2e12;
        close(a.total_tok_s.unwrap(), 1.0 / t);
        close(a.per_gpu.unwrap(), 0.5 / t);
        close(a.gflop_per_token.unwrap(), 8.0 + 0.524_288);
        close(a.usd_per_1m.unwrap(), 2.0 * 2.0 * t / 3600.0 * 1e6);
    }

    #[test]
    fn compute_bound_at_large_batch() {
        let s = spec(8e9, false);
        let w = weights_from(&[("dense_mlp".into(), 16e9, 8e9, "all".into())], Some(8e9));
        // batch 512, ctx 0: bytes 16e9 -> 0.01 s; FLOPs 512 x 16e9 / (1e15 x 0.5) = 0.016384 s: compute-bound.
        let q = Query {
            gpus: Some(1),
            ctx: 0,
            batch: 512,
            kv_b: 2.0,
        };
        let a = answer(&s, &w, &gpu(), None, &q);
        assert_eq!(a.bound, Some("compute"));
        close(a.total_tok_s.unwrap(), 512.0 / 0.016_384);
    }

    #[test]
    fn requant_scales_the_split() {
        let w = weights_from(
            &[
                ("attention".into(), 10e9, 5e9, "all".into()),
                ("routed_expert".into(), 80e9, 40e9, "top_2_of_8".into()),
            ],
            Some(45e9),
        );
        let r = w.requant(45e9, 0.5); // 22.5 GB from 90 GB: factor 0.25
        close(r.total, 22.5e9);
        close(r.always, 2.5e9);
        close(r.routed, 20e9);
        close(r.read_per_step(1), 2.5e9 + 5e9);
    }

    #[test]
    fn parses_topk() {
        assert_eq!(parse_topk("top_6_of_384"), Some((6.0, 384.0)));
        assert_eq!(parse_topk("all"), None);
    }
}
