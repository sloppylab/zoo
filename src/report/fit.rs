//! Memory and decode-speed calculator: weights, KV cache, FLOPs per token and which hardware fits a model.
//! New report (no Python predecessor); everything is computed from rows already in `registry.db`.

use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};

/// Fraction of device memory usable for weights + KV (rest: activations, CUDA graphs, fragmentation).
const USABLE: f64 = 0.9;
/// Devices tried before a fit is reported as impossible.
const MAX_DEVICES: u64 = 64;
const DEFAULT_CTX: [u64; 3] = [32_768, 131_072, 1_048_576];

#[derive(clap::Args)]
pub struct Args {
    /// Model slug (omit with --all).
    slug: Option<String>,
    /// Summarise how many models have enough data for this report.
    #[arg(long, conflicts_with = "slug")]
    all: bool,
    /// Context lengths in tokens, comma separated.
    #[arg(long, value_delimiter = ',', default_values_t = DEFAULT_CTX)]
    ctx: Vec<u64>,
    /// KV cache element type used for fit and speed: bf16 or fp8.
    #[arg(long, default_value = "bf16")]
    kv: String,
    /// Print JSON instead of text.
    #[arg(long)]
    json: bool,
    /// Serving query (JSON): model slugs, comma separated. Needs --gpu; uses the first --ctx.
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["slug", "all"], requires = "gpu")]
    model: Vec<String>,
    /// Serving query: hardware name, id or unique part of the name.
    #[arg(long)]
    gpu: Option<String>,
    /// Serving query: GPU count (default: the smallest count that fits).
    #[arg(long)]
    gpus: Option<u64>,
    /// Serving query: store weights at bf16, fp8 or q4 instead of the published checkpoint bytes.
    #[arg(long)]
    quant: Option<String>,
    /// Serving query: concurrent sequences.
    #[arg(long, default_value_t = 1)]
    batch: u64,
}

// ---------------------------------------------------------------- model description

/// One decoder layer as far as KV memory is concerned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Layer {
    /// Full attention: caches every token.
    Global,
    /// Sliding window: caches the last `w` tokens.
    Sliding(u64),
    /// DeepSeek-V4 style: last `window` tokens uncompressed plus one entry per `ratio` older tokens (`ratio` 0: window only).
    Compressed { ratio: u64, window: u64 },
    /// Linear attention / SSM / conv: no per-token cache.
    Linear,
}

/// Width of one cached token in one attention layer, in elements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Geom {
    /// K and V per kv head: `2·kv_heads·head_dim`.
    Gqa { kv_heads: u64, head_dim: u64 },
    /// Latent + decoupled rope key: `kv_lora_rank + rope_dim`.
    Mla { rank: u64, rope: u64 },
    /// One shared K=V vector per kv head (DeepSeek-V4): `kv_heads·head_dim`.
    Shared { kv_heads: u64, head_dim: u64 },
}

impl Geom {
    pub fn elems_per_token(self) -> u64 {
        match self {
            Geom::Gqa { kv_heads, head_dim } => 2 * kv_heads * head_dim,
            Geom::Mla { rank, rope } => rank + rope,
            Geom::Shared { kv_heads, head_dim } => kv_heads * head_dim,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Spec {
    pub slug: String,
    pub params_total: Option<f64>,
    pub params_active: Option<f64>,
    pub is_moe: bool,
    pub context_length: Option<u64>,
    pub layers: Vec<Layer>,
    pub geom: Option<Geom>,
    /// Query heads (attention FLOPs).
    pub heads: u64,
    /// Constant recurrent state per sequence (linear attention / SSM layers), bytes.
    pub state_bytes: f64,
    /// `kv_cache_bytes_per_token` / `kv_bytes_per_token_reported` from the DB, for cross-checking.
    pub reported_kv: Option<f64>,
    pub notes: Vec<String>,
}

impl Layer {
    /// Tokens this layer keeps cached at context `ctx`.
    pub fn cached(self, ctx: f64) -> f64 {
        match self {
            Layer::Global => ctx,
            Layer::Sliding(w) => ctx.min(w as f64),
            Layer::Compressed { ratio: 0, window } => {
                if window == 0 {
                    ctx
                } else {
                    ctx.min(window as f64)
                }
            }
            Layer::Compressed { ratio, window } => ctx.min(window as f64) + ctx / ratio as f64,
            Layer::Linear => 0.0,
        }
    }
}

/// Cached elements of the whole model at `ctx` (0 when the attention geometry is unknown).
pub fn kv_elems(spec: &Spec, ctx: f64) -> f64 {
    let Some(g) = spec.geom else { return 0.0 };
    let per = g.elems_per_token() as f64;
    spec.layers.iter().map(|l| l.cached(ctx) * per).sum()
}

/// KV cache bytes for one sequence of `ctx` tokens (constant recurrent state is always fp32-sized as stored).
pub fn kv_bytes(spec: &Spec, ctx: u64, bytes_per_elem: f64) -> f64 {
    kv_elems(spec, ctx as f64) * bytes_per_elem + spec.state_bytes
}

/// Marginal bytes per extra token once every window is full (only unbounded layers grow).
pub fn kv_slope(spec: &Spec, bytes_per_elem: f64) -> f64 {
    let (a, b) = (1e9, 2e9);
    (kv_elems(spec, b) - kv_elems(spec, a)) / (b - a) * bytes_per_elem
}

/// FLOPs to generate one token at context `ctx`: `2·params_active` plus the attention term over the cached tokens.
pub fn flops_per_token(spec: &Spec, ctx: u64) -> Option<f64> {
    let active = spec.params_active.or(spec.params_total)?;
    let ctx = ctx as f64;
    let attn: f64 = match spec.geom {
        None => 0.0,
        Some(g) => {
            let h = spec.heads as f64;
            let per_cached = match g {
                Geom::Gqa { head_dim, .. } | Geom::Shared { head_dim, .. } => 4.0 * h * head_dim as f64,
                Geom::Mla { rank, rope } => 2.0 * h * (2 * rank + rope) as f64,
            };
            spec.layers.iter().map(|l| l.cached(ctx) * per_cached).sum()
        }
    };
    Some(2.0 * active + attn)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prec {
    Bf16,
    Fp8,
    Int4,
}

impl Prec {
    const ALL: [Prec; 3] = [Prec::Bf16, Prec::Fp8, Prec::Int4];
    pub fn bytes(self) -> f64 {
        match self {
            Prec::Bf16 => 2.0,
            Prec::Fp8 => 1.0,
            Prec::Int4 => 0.5,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Prec::Bf16 => "bf16",
            Prec::Fp8 => "fp8",
            Prec::Int4 => "int4",
        }
    }
}

/// Smallest device count whose usable memory holds `need` bytes, or `None` above `MAX_DEVICES`.
pub fn min_devices(need: f64, mem_bytes: f64) -> Option<u64> {
    let n = (need / (USABLE * mem_bytes)).ceil().max(1.0) as u64;
    (n <= MAX_DEVICES).then_some(n)
}

/// Longest context (<= `cap`) whose KV fits next to the weights on `devices` devices.
pub fn max_ctx(spec: &Spec, weights: f64, mem_bytes: f64, devices: u64, kv_b: f64, cap: u64) -> Option<u64> {
    let free = USABLE * mem_bytes * devices as f64 - weights;
    if free < kv_bytes(spec, 0, kv_b) {
        return None;
    }
    if kv_bytes(spec, cap, kv_b) <= free {
        return Some(cap);
    }
    let (mut lo, mut hi) = (0u64, cap);
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if kv_bytes(spec, mid, kv_b) <= free {
            lo = mid
        } else {
            hi = mid
        }
    }
    Some(lo)
}

// ---------------------------------------------------------------- loading

#[derive(Default)]
struct Params(HashMap<String, (Option<f64>, Option<String>)>);

impl Params {
    fn num(&self, k: &str) -> Option<f64> {
        self.0.get(k).and_then(|v| v.0)
    }
    fn uint(&self, k: &str) -> Option<u64> {
        self.num(k).filter(|v| *v > 0.0).map(|v| v as u64)
    }
    fn text(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(|v| v.1.as_deref())
    }
}

/// Non-negative integers found in a JSON-ish list such as `[0, 4, 128]`.
fn parse_ints(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// Layer kinds from a HF `layer_types` list such as `["linear_attention", "full_attention"]`.
fn parse_layer_types(s: &str, window: Option<u64>, notes: &mut Vec<String>) -> Vec<Layer> {
    s.split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .filter(|t| !t.is_empty())
        .map(|t| match t {
            "linear_attention" | "mamba" | "ssm" | "conv" => Layer::Linear,
            "sliding_attention" => match window {
                Some(w) => Layer::Sliding(w),
                None => {
                    notes.push("sliding layer without a window: treated as global".into());
                    Layer::Global
                }
            },
            _ => Layer::Global,
        })
        .collect()
}

pub fn load_spec(conn: &Connection, slug: &str) -> Result<Spec> {
    let row = conn
        .query_row(
            "select id, params_total, params_active, coalesce(is_moe,0), context_length from models where slug=?1",
            params![slug],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<f64>>(1)?,
                    r.get::<_, Option<f64>>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .optional()?
        .with_context(|| format!("no model with slug {slug}"))?;
    let (id, params_total, params_active, is_moe, ctx_len) = row;

    let mut p = Params::default();
    let mut st = conn.prepare_cached(
        "select key, coalesce(value_real, value_int), cast(coalesce(value_text, value_json) as text) from model_params where model_id=?1 and stage=''",
    )?;
    for r in st.query_map(params![id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<f64>>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (k, n, t) = r.with_context(|| format!("model_params of {slug}"))?;
        p.0.insert(k, (n, t));
    }

    let mut notes = Vec::new();
    let window = p.uint("sliding_window");

    // Layer kinds: model_layers, else layer_types, else all global.
    let mut layers: Vec<Layer> = Vec::new();
    let mut st = conn.prepare_cached(
        "select block_type, attention_scope, window from model_layers where model_id=?1 and stack='decoder' order by layer_index",
    )?;
    for r in st.query_map(params![id], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<i64>>(2)?,
        ))
    })? {
        let (block, scope, w) = r?;
        let w = w.filter(|w| *w > 0).map(|w| w as u64).or(window);
        layers.push(match (block.as_deref(), scope.as_deref()) {
            (Some("attention") | None, Some("sliding" | "chunked")) => match w {
                Some(w) => Layer::Sliding(w),
                None => Layer::Global,
            },
            (Some("attention") | None, _) => Layer::Global,
            _ => Layer::Linear,
        });
    }
    if layers.is_empty()
        && let Some(t) = p.text("layer_types")
    {
        layers = parse_layer_types(t, window, &mut notes);
    }
    if layers.is_empty() {
        let n = p.uint("num_layers").unwrap_or(0);
        layers = vec![Layer::Global; n as usize];
        if n > 0 {
            notes.push(if window.is_some() {
                "sliding_window present but no per-layer pattern: all layers treated as global (upper bound)".into()
            } else {
                "no per-layer pattern: all layers treated as global attention".into()
            });
        }
    }
    // DeepSeek-V4 compression ratios override the attention layers. Extra trailing entries belong to MTP layers and are dropped.
    if let Some(t) = p.text("kv_compress_ratios") {
        let ratios = parse_ints(t);
        if ratios.len() >= layers.len() {
            for (l, r) in layers.iter_mut().zip(ratios) {
                if *l != Layer::Linear {
                    *l = Layer::Compressed {
                        ratio: r,
                        window: window.unwrap_or(0),
                    };
                }
            }
        } else {
            notes.push("kv_compress_ratios shorter than the layer count: ignored".into());
        }
    }

    // Geometry.
    let heads = p.uint("num_attention_heads").unwrap_or(0);
    let head_dim = p.uint("head_dim").or_else(|| {
        let (h, n) = (p.uint("hidden_size")?, p.uint("num_attention_heads")?);
        Some(h / n)
    });
    let kv_heads = p.uint("num_key_value_heads").or_else(|| {
        notes.push("num_key_value_heads missing: MHA assumed".into());
        p.uint("num_attention_heads")
    });
    let geom = if let (Some(rank), Some(rope)) = (p.uint("kv_lora_rank"), p.uint("qk_rope_head_dim")) {
        Some(Geom::Mla { rank, rope })
    } else if let (Some(kv_heads), Some(head_dim)) = (kv_heads, head_dim) {
        Some(if p.text("kv_compress_ratios").is_some() {
            Geom::Shared { kv_heads, head_dim }
        } else {
            Geom::Gqa { kv_heads, head_dim }
        })
    } else {
        None
    };
    if layers.contains(&Layer::Linear) && p.num("state_bytes_per_sequence").is_none() {
        notes.push("linear/SSM layers present but state_bytes_per_sequence unknown: state counted as 0".into());
    }

    Ok(Spec {
        slug: slug.to_string(),
        params_total,
        params_active,
        is_moe: is_moe != 0,
        context_length: ctx_len.filter(|c| *c > 0).map(|c| c as u64),
        layers,
        geom,
        heads,
        state_bytes: p.num("state_bytes_per_sequence").unwrap_or(0.0),
        reported_kv: p
            .num("kv_cache_bytes_per_token")
            .or(p.num("kv_bytes_per_token_reported")),
        notes,
    })
}

#[derive(Debug, Clone)]
pub struct Hw {
    pub name: String,
    pub mem_gb: f64,
    pub bw_tbs: f64,
    pub usd_h: Option<f64>,
}

pub fn load_hardware(conn: &Connection) -> Result<Vec<Hw>> {
    let mut st = conn.prepare(
        "select h.name, h.memory_gb, h.mem_bandwidth_tbs,
                (select min(usd_per_hour) from hardware_prices p where p.hardware_id=h.id)
         from hardware h where h.memory_gb is not null and h.mem_bandwidth_tbs is not null order by h.memory_gb, h.name",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Hw {
            name: r.get(0)?,
            mem_gb: r.get(1)?,
            bw_tbs: r.get(2)?,
            usd_h: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Checkpoint size and its dominant dtypes, from the first safetensors artifact's tensors (else param_breakdown).
fn checkpoint(conn: &Connection, slug: &str) -> Result<Option<String>> {
    let art: Option<i64> = conn
        .query_row(
            "select a.id from artifacts a join models m on m.id=a.model_id where m.slug=?1 and a.format='safetensors' order by a.id limit 1",
            params![slug],
            |r| r.get(0),
        )
        .optional()?;
    let mut parts: Vec<(String, f64)> = Vec::new();
    if let Some(a) = art {
        let mut st = conn.prepare_cached(
            "select coalesce(dtype,'?'), sum(coalesce(bytes,0)) from tensors where artifact_id=?1 group by 1 order by 2 desc",
        )?;
        for r in st.query_map(params![a], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))? {
            parts.push(r?);
        }
    }
    let total: f64 = parts.iter().map(|p| p.1).sum();
    if total <= 0.0 {
        return Ok(None);
    }
    let top: Vec<String> = parts
        .iter()
        .take(3)
        .map(|(d, b)| format!("{d} {:.0}%", 100.0 * b / total))
        .collect();
    Ok(Some(format!("{} ({})", gb(total), top.join(", "))))
}

// ---------------------------------------------------------------- report

fn gb(b: f64) -> String {
    if b >= 1e12 {
        format!("{:.2} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.1} KB", b / 1e3)
    } else {
        format!("{b:.0} B")
    }
}

fn tps_fmt(t: f64) -> String {
    if t >= 100.0 {
        format!("{t:.0}")
    } else {
        format!("{t:.1}")
    }
}

fn params_fmt(p: Option<f64>) -> String {
    p.map_or("?".into(), |p| format!("{:.1}B", p / 1e9))
}

/// One cell of the fit table: hardware x precision x context.
#[derive(Debug, Clone)]
pub struct Cell {
    pub devices: Option<u64>,
    pub tps: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct HwRow {
    pub hw: Hw,
    /// Per precision: longest context on one device, and a cell per requested context.
    pub per_prec: Vec<(Prec, Option<u64>, Vec<Cell>)>,
}

/// Decode tokens/s upper bound: `devices·bandwidth / (active weight bytes + KV bytes)`, ideal tensor parallel scaling.
pub fn decode_tps(spec: &Spec, hw: &Hw, devices: u64, prec: Prec, kv_b: f64, ctx: u64) -> Option<f64> {
    let active = spec.params_active.or(spec.params_total)?;
    let bytes = active * prec.bytes() + kv_bytes(spec, ctx, kv_b);
    Some(devices as f64 * hw.bw_tbs * 1e12 / bytes)
}

pub fn fit_rows(spec: &Spec, hws: &[Hw], ctxs: &[u64], kv_b: f64) -> Vec<HwRow> {
    let total = spec.params_total.unwrap_or(0.0);
    let cap = spec.context_length.unwrap_or(131_072);
    hws.iter()
        .map(|hw| {
            let mem = hw.mem_gb * 1e9;
            let per_prec = Prec::ALL
                .iter()
                .map(|&p| {
                    let w = total * p.bytes();
                    let single = max_ctx(spec, w, mem, 1, kv_b, cap);
                    let cells = ctxs
                        .iter()
                        .map(|&c| {
                            let devices = min_devices(w + kv_bytes(spec, c, kv_b), mem);
                            let tps = devices.and_then(|n| decode_tps(spec, hw, n, p, kv_b, c));
                            Cell { devices, tps }
                        })
                        .collect();
                    (p, single, cells)
                })
                .collect();
            HwRow {
                hw: hw.clone(),
                per_prec,
            }
        })
        .collect()
}

fn attention_summary(spec: &Spec) -> String {
    let count = |f: &dyn Fn(&Layer) -> bool| spec.layers.iter().filter(|l| f(l)).count();
    let geom = match spec.geom {
        Some(Geom::Gqa { kv_heads, head_dim }) => format!("GQA {kv_heads} kv heads x {head_dim}"),
        Some(Geom::Mla { rank, rope }) => format!("MLA {rank}+{rope}"),
        Some(Geom::Shared { kv_heads, head_dim }) => format!("shared-KV {kv_heads} x {head_dim}, compressed"),
        None => "geometry unknown".into(),
    };
    format!(
        "{} layers: {} global, {} sliding, {} compressed, {} linear/SSM; {geom}",
        spec.layers.len(),
        count(&|l| *l == Layer::Global),
        count(&|l| matches!(l, Layer::Sliding(_))),
        count(&|l| matches!(l, Layer::Compressed { .. })),
        count(&|l| *l == Layer::Linear),
    )
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_num(v: Option<f64>) -> String {
    match v {
        Some(v) if v.is_finite() => format!("{v}"),
        _ => "null".into(),
    }
}

fn json_u(v: Option<u64>) -> String {
    v.map_or("null".into(), |v| v.to_string())
}

const ASSUMPTIONS: [&str; 8] = [
    "Memory in decimal GB (1e9 bytes); only 90% of device memory is usable for weights + KV.",
    "Weights = params_total x bytes/param (bf16 2, fp8 1, int4 0.5); quantisation scales and unquantised layers ignored.",
    "KV per layer: GQA 2*kv_heads*head_dim, MLA kv_lora_rank+qk_rope_dim, DeepSeek-V4 shared kv_heads*head_dim; sliding layers capped at the window.",
    "DeepSeek-V4 layers (kv_compress_ratios): window tokens + ctx/ratio compressed entries; ratio 0 = window only.",
    "Linear-attention/SSM layers keep no KV; their constant state is state_bytes_per_sequence (0 if unknown).",
    "FLOPs/token = 2*params_active + 4*heads*head_dim*cached tokens per attention layer (sparse attention not modelled).",
    "Decode tokens/s = devices*bandwidth / (params_active*bytes/param + KV bytes), batch 1, ideal tensor-parallel scaling, no compute or interconnect limit.",
    "KV precision follows --kv (default bf16) for fit and speed; the state is not scaled.",
];

pub fn render_text(spec: &Spec, ckpt: Option<&str>, rows: &[HwRow], ctxs: &[u64], kv_name: &str, kv_b: f64) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "fit: {}  ({}, {} total / {} active, max ctx {})",
        spec.slug,
        if spec.is_moe { "MoE" } else { "dense" },
        params_fmt(spec.params_total),
        params_fmt(spec.params_active),
        spec.context_length.map_or("?".into(), |c| c.to_string()),
    );
    let _ = writeln!(o, "attention: {}", attention_summary(spec));
    for n in &spec.notes {
        let _ = writeln!(o, "note: {n}");
    }
    let _ = writeln!(o, "\n1. Weights (params_total x bytes/param)");
    for p in Prec::ALL {
        let _ = writeln!(
            o,
            "  {:<5} {}",
            p.name(),
            gb(spec.params_total.unwrap_or(0.0) * p.bytes())
        );
    }
    if let Some(c) = ckpt {
        let _ = writeln!(o, "  checkpoint as published: {c}");
    }
    let _ = writeln!(o, "\n2. KV cache per sequence");
    let _ = writeln!(
        o,
        "  per token (all windows full): bf16 {}  fp8 {}   (DB reported: {})",
        gb(kv_slope(spec, 2.0)),
        gb(kv_slope(spec, 1.0)),
        spec.reported_kv.map_or("none".into(), gb),
    );
    if spec.state_bytes > 0.0 {
        let _ = writeln!(o, "  constant recurrent state: {}", gb(spec.state_bytes));
    }
    let _ = writeln!(
        o,
        "  {:>10} {:>12} {:>12} {:>14}",
        "ctx", "KV bf16", "KV fp8", "GFLOPs/token"
    );
    for &c in ctxs {
        let _ = writeln!(
            o,
            "  {:>10} {:>12} {:>12} {:>14}",
            c,
            gb(kv_bytes(spec, c, 2.0)),
            gb(kv_bytes(spec, c, 1.0)),
            flops_per_token(spec, c).map_or("?".into(), |f| format!("{:.1}", f / 1e9)),
        );
    }
    let _ = writeln!(
        o,
        "\n3. Fit (KV {kv_name}, {:.0} B/token slope). Cell = devices needed, decode tok/s upper bound",
        kv_slope(spec, kv_b)
    );
    let _ = writeln!(o, "  max ctx on ONE device, per precision:");
    let _ = writeln!(
        o,
        "  {:<24} {:>7} {:>6} {:>12} {:>12} {:>12}",
        "hardware", "GB", "$/h", "bf16", "fp8", "int4"
    );
    for r in rows {
        let single: Vec<String> = r
            .per_prec
            .iter()
            .map(|(_, m, _)| m.map_or("-".into(), |m| m.to_string()))
            .collect();
        let _ = writeln!(
            o,
            "  {:<24} {:>7.0} {:>6} {:>12} {:>12} {:>12}",
            r.hw.name,
            r.hw.mem_gb,
            r.hw.usd_h.map_or("-".into(), |p| format!("{p:.2}")),
            single[0],
            single[1],
            single[2],
        );
    }
    for (i, &c) in ctxs.iter().enumerate() {
        let _ = writeln!(o, "\n  minimal devices and tok/s at ctx {c}:");
        let _ = writeln!(o, "  {:<24} {:>16} {:>16} {:>16}", "hardware", "bf16", "fp8", "int4");
        for r in rows {
            let cells: Vec<String> = r
                .per_prec
                .iter()
                .map(|(_, _, cs)| match (cs[i].devices, cs[i].tps) {
                    (Some(n), Some(t)) => format!("{n}x {}", tps_fmt(t)),
                    (Some(n), None) => format!("{n}x ?"),
                    _ => format!(">{MAX_DEVICES}x"),
                })
                .collect();
            let _ = writeln!(
                o,
                "  {:<24} {:>16} {:>16} {:>16}",
                r.hw.name, cells[0], cells[1], cells[2]
            );
        }
    }
    let _ = writeln!(o, "\nAssumptions:");
    for a in ASSUMPTIONS {
        let _ = writeln!(o, "  - {a}");
    }
    o
}

pub fn render_json(spec: &Spec, ckpt: Option<&str>, rows: &[HwRow], ctxs: &[u64], kv_b: f64) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"slug\":{},\"is_moe\":{},\"params_total\":{},\"params_active\":{},\"context_length\":{},\"attention\":{},\"checkpoint\":{},\"notes\":[{}],",
        json_str(&spec.slug),
        spec.is_moe,
        json_num(spec.params_total),
        json_num(spec.params_active),
        json_u(spec.context_length),
        json_str(&attention_summary(spec)),
        ckpt.map_or("null".into(), json_str),
        spec.notes.iter().map(|n| json_str(n)).collect::<Vec<_>>().join(","),
    );
    let w: Vec<String> = Prec::ALL
        .iter()
        .map(|p| {
            format!(
                "\"{}\":{}",
                p.name(),
                json_num(spec.params_total.map(|t| t * p.bytes()))
            )
        })
        .collect();
    let _ = write!(o, "\"weights_bytes\":{{{}}},", w.join(","));
    let _ = write!(
        o,
        "\"kv_bytes_per_token\":{{\"bf16\":{},\"fp8\":{},\"reported\":{}}},\"state_bytes\":{},",
        json_num(Some(kv_slope(spec, 2.0))),
        json_num(Some(kv_slope(spec, 1.0))),
        json_num(spec.reported_kv),
        json_num(Some(spec.state_bytes)),
    );
    let ctx_rows: Vec<String> = ctxs
        .iter()
        .map(|&c| {
            format!(
                "{{\"ctx\":{c},\"kv_bf16\":{},\"kv_fp8\":{},\"flops_per_token\":{}}}",
                json_num(Some(kv_bytes(spec, c, 2.0))),
                json_num(Some(kv_bytes(spec, c, 1.0))),
                json_num(flops_per_token(spec, c)),
            )
        })
        .collect();
    let _ = write!(o, "\"ctx\":[{}],", ctx_rows.join(","));
    let hw_rows: Vec<String> = rows
        .iter()
        .map(|r| {
            let precs: Vec<String> = r
                .per_prec
                .iter()
                .map(|(p, single, cells)| {
                    let cs: Vec<String> = ctxs
                        .iter()
                        .zip(cells)
                        .map(|(c, x)| {
                            format!(
                                "{{\"ctx\":{c},\"devices\":{},\"tokens_per_s\":{}}}",
                                json_u(x.devices),
                                json_num(x.tps)
                            )
                        })
                        .collect();
                    format!(
                        "\"{}\":{{\"max_ctx_single_device\":{},\"at\":[{}]}}",
                        p.name(),
                        json_u(*single),
                        cs.join(",")
                    )
                })
                .collect();
            format!(
                "{{\"name\":{},\"memory_gb\":{},\"bandwidth_tbs\":{},\"usd_per_hour\":{},{}}}",
                json_str(&r.hw.name),
                json_num(Some(r.hw.mem_gb)),
                json_num(Some(r.hw.bw_tbs)),
                json_num(r.hw.usd_h),
                precs.join(",")
            )
        })
        .collect();
    let _ = write!(
        o,
        "\"kv_dtype_bytes\":{},\"hardware\":[{}],\"assumptions\":[{}]}}",
        json_num(Some(kv_b)),
        hw_rows.join(","),
        ASSUMPTIONS.iter().map(|a| json_str(a)).collect::<Vec<_>>().join(",")
    );
    o.push('\n');
    o
}

/// Coverage over every model: how many can be computed, and what is missing for the rest.
fn summary(conn: &Connection) -> Result<String> {
    let slugs: Vec<String> = conn
        .prepare("select slug from models order by slug")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let (mut full, mut assumed, mut no_params, mut no_geom) = (0, 0, 0, 0);
    let mut by_kind: HashMap<&str, usize> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    for s in &slugs {
        let spec = load_spec(conn, s)?;
        if spec.params_total.is_none() {
            no_params += 1;
            missing.push(format!("{s} (no params_total)"));
        } else if spec.geom.is_none() || spec.layers.is_empty() {
            no_geom += 1;
            missing.push(format!("{s} (no attention geometry)"));
        } else if spec.notes.is_empty() {
            full += 1;
        } else {
            assumed += 1;
        }
        if spec.geom.is_some() {
            let k = match (&spec.geom, spec.layers.contains(&Layer::Linear)) {
                (Some(Geom::Mla { .. }), _) => "mla",
                (Some(Geom::Shared { .. }), _) => "deepseek-v4 compressed",
                (_, true) => "gqa + linear/ssm hybrid",
                _ if spec.layers.iter().any(|l| matches!(l, Layer::Sliding(_))) => "gqa + sliding window",
                _ => "gqa global",
            };
            *by_kind.entry(k).or_default() += 1;
        }
    }
    let mut o = format!(
        "fit coverage over {} models\n  complete: {full}\n  computed with assumptions (see notes): {assumed}\n  missing params_total: {no_params}\n  missing attention geometry: {no_geom}\n  attention kinds:\n",
        slugs.len()
    );
    let mut kinds: Vec<_> = by_kind.into_iter().collect();
    kinds.sort();
    for (k, n) in kinds {
        let _ = writeln!(o, "    {k}: {n}");
    }
    if !missing.is_empty() {
        let _ = writeln!(o, "  cannot compute:");
        for m in missing {
            let _ = writeln!(o, "    {m}");
        }
    }
    Ok(o)
}

#[allow(clippy::print_stdout)]
pub fn run(conn: &Connection, args: &Args) -> Result<()> {
    if !args.model.is_empty() {
        let kv_b = if args.kv == "fp8" { 1.0 } else { 2.0 };
        let gpu = args.gpu.as_deref().context("--model needs --gpu")?;
        let ctx = args.ctx.first().copied().unwrap_or(DEFAULT_CTX[1]);
        let quant = match args.quant.as_deref() {
            None => None,
            Some("bf16") => Some(2.0),
            Some("fp8") => Some(1.0),
            Some("q4") => Some(0.5),
            Some(o) => bail!("--quant must be bf16, fp8 or q4, got {o}"),
        };
        let q = super::fit_query::Query {
            gpus: args.gpus,
            ctx,
            batch: args.batch,
            kv_b,
        };
        return super::fit_query::run(conn, &args.model, gpu, q, quant);
    }
    if args.all {
        print!("{}", summary(conn)?);
        return Ok(());
    }
    let slug = args.slug.as_deref().context("give a model slug or --all")?;
    let kv_b = match args.kv.as_str() {
        "bf16" => 2.0,
        "fp8" => 1.0,
        other => bail!("--kv must be bf16 or fp8, got {other}"),
    };
    let spec = load_spec(conn, slug)?;
    if spec.params_total.is_none() {
        bail!("{slug}: no params_total in the database, nothing to compute");
    }
    let rows = fit_rows(&spec, &load_hardware(conn)?, &args.ctx, kv_b);
    let ckpt = checkpoint(conn, slug)?;
    if args.json {
        print!("{}", render_json(&spec, ckpt.as_deref(), &rows, &args.ctx, kv_b));
    } else {
        print!(
            "{}",
            render_text(&spec, ckpt.as_deref(), &rows, &args.ctx, &args.kv, kv_b)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(layers: Vec<Layer>, geom: Geom) -> Spec {
        Spec {
            slug: "t".into(),
            params_total: Some(8e9),
            params_active: Some(8e9),
            is_moe: false,
            context_length: Some(1 << 20),
            layers,
            geom: Some(geom),
            heads: 32,
            state_bytes: 0.0,
            reported_kv: None,
            notes: vec![],
        }
    }

    #[test]
    fn gqa_matches_llama3_8b_128_kib_per_token() {
        // 32 layers x 2 x 8 kv heads x 128 = 65536 elems = 131072 B in bf16.
        let s = spec(
            vec![Layer::Global; 32],
            Geom::Gqa {
                kv_heads: 8,
                head_dim: 128,
            },
        );
        assert_eq!(kv_bytes(&s, 1, 2.0), 131_072.0);
        assert_eq!(kv_bytes(&s, 1000, 1.0), 65_536_000.0);
    }

    #[test]
    fn mla_matches_deepseek_v3_70272_bytes_per_token() {
        // 61 layers x (512 + 64) = 35136 elems.
        let s = spec(vec![Layer::Global; 61], Geom::Mla { rank: 512, rope: 64 });
        assert_eq!(kv_bytes(&s, 1, 2.0), 70_272.0);
    }

    #[test]
    fn sliding_layers_stop_growing_at_the_window() {
        // 1 global + 5 sliding(1024); 2 kv heads x 256 -> 1024 elems per cached token per layer.
        let mut layers = vec![Layer::Global];
        layers.extend([Layer::Sliding(1024); 5]);
        let s = spec(
            layers,
            Geom::Gqa {
                kv_heads: 2,
                head_dim: 256,
            },
        );
        assert_eq!(kv_elems(&s, 4096.0), (4096.0 + 5.0 * 1024.0) * 1024.0);
        assert_eq!(kv_elems(&s, 512.0), 6.0 * 512.0 * 1024.0);
        assert_eq!(kv_slope(&s, 2.0), 2048.0); // only the global layer grows
    }

    #[test]
    fn linear_layers_keep_only_constant_state() {
        // Qwen3.8-27B: 16 attention of 64 layers, 4 kv heads x 256 -> 65536 B/token bf16 (DB: kv_cache_bytes_per_token).
        let mut layers = vec![Layer::Linear; 48];
        layers.extend([Layer::Global; 16]);
        let mut s = spec(
            layers,
            Geom::Gqa {
                kv_heads: 4,
                head_dim: 256,
            },
        );
        s.state_bytes = 150_994_944.0;
        assert_eq!(kv_slope(&s, 2.0), 65_536.0);
        assert_eq!(kv_bytes(&s, 0, 2.0), 150_994_944.0);
    }

    #[test]
    fn compressed_layers_keep_window_plus_ratio_share() {
        let s = spec(
            vec![
                Layer::Compressed { ratio: 4, window: 128 },
                Layer::Compressed { ratio: 0, window: 128 },
            ],
            Geom::Shared {
                kv_heads: 1,
                head_dim: 512,
            },
        );
        assert_eq!(kv_elems(&s, 4096.0), (128.0 + 1024.0 + 128.0) * 512.0);
    }

    #[test]
    fn flops_add_the_attention_term() {
        // 2 layers, 32 heads x 128: 4*32*128 = 16384 per cached token per layer.
        let s = spec(
            vec![Layer::Global; 2],
            Geom::Gqa {
                kv_heads: 8,
                head_dim: 128,
            },
        );
        assert_eq!(flops_per_token(&s, 1000), Some(16e9 + 2.0 * 16384.0 * 1000.0));
    }

    #[test]
    fn max_ctx_and_device_count() {
        let s = spec(
            vec![Layer::Global; 32],
            Geom::Gqa {
                kv_heads: 8,
                head_dim: 128,
            },
        );
        // 80 GB device, 16 GB weights: free = 72 - 16 = 56 GB; 131072 B/token -> 427246 tokens.
        assert_eq!(max_ctx(&s, 16e9, 80e9, 1, 2.0, 1 << 20), Some(427_246));
        assert_eq!(max_ctx(&s, 100e9, 80e9, 1, 2.0, 1 << 20), None);
        assert_eq!(min_devices(100e9, 80e9), Some(2));
    }

    #[test]
    fn parses_hf_layer_lists() {
        let mut n = vec![];
        let l = parse_layer_types(
            "[\"linear_attention\", \"sliding_attention\", \"full_attention\"]",
            Some(512),
            &mut n,
        );
        assert_eq!(l, vec![Layer::Linear, Layer::Sliding(512), Layer::Global]);
        assert_eq!(parse_ints("[0, 4, 128]"), vec![0, 4, 128]);
    }
}
