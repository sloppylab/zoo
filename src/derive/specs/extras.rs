//! Architecture details, memory and compute budgets derived from the config and the tensor headers
//! (issue #1, items 11-15 and 19-24): activation variant, linear bias, attention internals, µP multipliers, dropout,
//! parameters per layer, KV-cache bytes, forward FLOPs, minimum VRAM, ratios.
//! Pure: JSON and `tensors::Summary` in, `Out` rows out.

use serde_json::{Value, json};

use super::config::{self, Flat, Kind};
use super::tensors::Summary;
use super::{Out, Raw};

/// Memory budgets the fits_* flags compare against: a 4090 and this Mac (32 GiB unified memory).
const GIB: f64 = 1_073_741_824.0;
const VRAM_4090: f64 = 24.0 * GIB;
const MEM_MAC: f64 = 32.0 * GIB;
/// Context at which `attention_flops_per_token_4k` is evaluated.
const CTX_SHORT: f64 = 4096.0;

fn first_num(flat: &Flat, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| flat.get(*k).and_then(Value::as_f64))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x > 0.0),
        _ => false,
    }
}

fn round(x: f64, digits: i32) -> f64 {
    let p = 10f64.powi(digits);
    (x * p).round() / p
}

/// "SwiGLU", "GeGLU", "ReGLU" when gated, "SiLU", "GELU", "ReLU" when not, "ReLU²" for squared ReLU; `None` for names we do not know.
pub fn activation_variant(act: &str, gated: bool) -> Option<String> {
    let a = act.to_lowercase();
    let (plain, glu) = match a.as_str() {
        "silu" | "swish" => ("SiLU", "SwiGLU"),
        "gelu" | "gelu_new" | "gelu_fast" | "gelu_pytorch_tanh" | "gelu_tanh" | "gelu_python" | "gelu_10" => {
            ("GELU", "GeGLU")
        }
        "relu" => ("ReLU", "ReGLU"),
        "relu2" | "relu_squared" | "squared_relu" | "relu^2" | "sq_relu" => ("ReLU²", "gated ReLU²"),
        "xielu" => ("xIELU", "gated xIELU"),
        "sigmoid" => ("sigmoid", "gated sigmoid"),
        "tanh" => ("tanh", "gated tanh"),
        _ => return None,
    };
    Some(if gated { glu } else { plain }.to_string())
}

fn put_config(out: &mut Vec<Out>, key: &str, v: Value, raw: Value, conf: f64) {
    out.push(Out::new(key, v, Some(raw), "config", "hf_config", Raw::Config, conf));
}

fn calc(out: &mut Vec<Out>, key: &str, v: Value, conf: f64) {
    out.push(Out::new(key, v, None, "calc", "calc", Raw::Config, conf));
}

/// Items 11-15 from the config alone.
pub fn from_config(flat: &Flat) -> Vec<Out> {
    let mut out = Vec::new();
    if flat.is_empty() {
        return out;
    }
    let heads = first_num(flat, &["num_attention_heads", "n_head", "num_heads"]);
    let hidden = first_num(flat, &["hidden_size", "n_embd", "d_model", "dim"]);
    let layers = first_num(flat, &["num_hidden_layers", "n_layer", "num_layers"]);
    let mla = flat.contains_key("kv_lora_rank");
    // 13: head_dim and whether it is decoupled from width / heads
    let mut head_dim = first_num(flat, &["head_dim", "attention_head_dim", "kv_channels"]);
    let width_per_head = match (hidden, heads) {
        (Some(h), Some(n)) if n > 0.0 && (h / n).fract() == 0.0 => Some(h / n),
        _ => None,
    };
    if head_dim.is_none()
        && !mla
        && let Some(w) = width_per_head
    {
        calc(&mut out, "head_dim", json!(w as i64), 0.85);
        head_dim = Some(w);
    }
    if let (Some(d), Some(h), Some(n), false) = (head_dim, hidden, heads, mla) {
        calc(&mut out, "head_dim_decoupled", json!((d * n - h).abs() > 0.5), 0.9);
    }
    // rotary dimension: stated, from the fraction, or the whole head when RoPE is on
    let rope_on = flat
        .keys()
        .any(|k| k.contains("rope_theta") || k.starts_with("rope_scaling") || k.starts_with("rope_parameters"));
    if let Some(d) = ["rotary_dim", "rotary_ndims", "qk_rope_head_dim"]
        .iter()
        .find_map(|k| flat.get(*k).and_then(Value::as_f64))
    {
        put_config(&mut out, "rotary_dim", json!(d as i64), json!(d), 0.95);
    } else if let (Some(f), Some(d)) = (
        first_num(
            flat,
            &["partial_rotary_factor", "rope_parameters.partial_rotary_factor"],
        ),
        head_dim,
    ) {
        out.push(Out::new(
            "rotary_dim",
            json!((f * d).round() as i64),
            Some(json!(f)),
            "calc",
            "calc",
            Raw::Config,
            0.9,
        ));
    } else if let (true, Some(d)) = (rope_on, head_dim) {
        out.push(Out::new(
            "rotary_dim",
            json!(d as i64),
            None,
            "calc",
            "calc",
            Raw::Config,
            0.7,
        ));
    }
    if let Some(v) = [
        "use_attention_sinks",
        "attention_sinks",
        "attention_sink",
        "sink_size",
        "num_sink_tokens",
    ]
    .iter()
    .find_map(|k| flat.get(*k).filter(|v| !v.is_null()))
    {
        put_config(&mut out, "attention_sinks", json!(truthy(v)), v.clone(), 0.8);
    }
    // 12: bias in linear layers, when the config says so
    let bias_keys = [
        "attention_bias",
        "mlp_bias",
        "use_bias",
        "bias",
        "qkv_bias",
        "add_bias_linear",
        "attn_bias",
    ];
    let stated: Vec<(&str, &Value)> = bias_keys
        .iter()
        .filter_map(|k| flat.get(*k).filter(|v| v.is_boolean()).map(|v| (*k, v)))
        .collect();
    if !stated.is_empty() {
        let any = stated.iter().any(|(_, v)| truthy(v));
        let raw: Value = stated.iter().map(|(k, v)| ((*k).to_string(), (*v).clone())).collect();
        put_config(&mut out, "linear_bias", json!(any), raw, 0.7);
    }
    // 11: activation when no tensors tell us whether the MLP is gated (silu and squared ReLU are unambiguous enough)
    if let Some(act) = ["hidden_act", "activation_function", "hidden_activation"]
        .iter()
        .find_map(|k| flat.get(*k).and_then(Value::as_str))
    {
        let low = act.to_lowercase();
        let v = match low.as_str() {
            "silu" | "swish" => activation_variant(&low, true),
            "relu2" | "relu_squared" | "squared_relu" => activation_variant(&low, false),
            _ => None,
        };
        if let Some(v) = v {
            put_config(&mut out, "activation_variant", json!(v), json!(act), 0.6);
        }
    }
    // 14: µP-style multipliers
    if let Some(m) = first_num(flat, &["scale_emb"]).filter(|_| !flat.contains_key("embedding_multiplier")) {
        put_config(&mut out, "embedding_multiplier", json!(m), json!(m), 0.9);
    }
    let mut mup = flat.contains_key("embedding_multiplier") || flat.contains_key("scale_emb");
    if let Some(m) = first_num(flat, &["residual_multiplier"]) {
        put_config(&mut out, "residual_multiplier", json!(m), json!(m), 0.95);
        mup = true;
    } else if let (Some(s), Some(l)) = (first_num(flat, &["scale_depth"]), layers)
        && l > 0.0
    {
        out.push(Out::new(
            "residual_multiplier",
            json!(round(s / l.sqrt(), 6)),
            Some(json!(s)),
            "calc",
            "calc",
            Raw::Config,
            0.85,
        ));
        mup = true;
    }
    if let Some(m) = first_num(flat, &["logits_scaling"]) {
        put_config(&mut out, "logits_scaling", json!(m), json!(m), 0.95);
        mup = true;
    } else if let (Some(base), Some(h)) = (first_num(flat, &["dim_model_base"]), hidden)
        && base > 0.0
    {
        out.push(Out::new(
            "logits_scaling",
            json!(round(h / base, 6)),
            Some(json!(base)),
            "calc",
            "calc",
            Raw::Config,
            0.85,
        ));
        mup = true;
    }
    if let Some(m) = first_num(flat, &["attention_multiplier"]) {
        put_config(&mut out, "attention_multiplier", json!(m), json!(m), 0.95);
        mup = true;
    }
    put_config(&mut out, "uses_mup", json!(mup), json!(mup), 0.6);
    // 15: dropout (attention dropout and the initializer range come from the generic hf_keys map)
    if let Some((k, d)) = [
        "hidden_dropout",
        "hidden_dropout_prob",
        "resid_pdrop",
        "dropout",
        "embd_pdrop",
    ]
    .iter()
    .find_map(|k| flat.get(*k).and_then(Value::as_f64).map(|d| (*k, d)))
    {
        put_config(&mut out, "hidden_dropout", json!(d), json!({ (k): d }), 0.9);
    }
    if !flat.contains_key("attention_dropout")
        && let Some(d) = first_num(flat, &["attention_probs_dropout_prob", "attn_pdrop", "attn_dropout"])
    {
        put_config(&mut out, "attention_dropout", json!(d), json!(d), 0.9);
    }
    out
}

/// Parameters that do matmul work for one token: dense parts, the output head, and the routed share of experts.
/// `None` for MoE without a known `top_k`.
pub(super) fn matmul_params(s: &Summary, top_k: Option<f64>) -> Option<f64> {
    let c = |k: &str| s.comp.get(k).copied().unwrap_or(0) as f64;
    let dense: f64 = [
        "attention",
        "linear_attn",
        "dense_mlp",
        "shared_expert",
        "router",
        "lookup_proj",
        "other",
        "norm",
    ]
    .iter()
    .map(|k| c(k))
    .sum();
    let head = if s.has_lm_head { c("lm_head") } else { c("embed_in") };
    let routed = c("routed_expert");
    if routed == 0.0 {
        return Some(dense + head);
    }
    let e = s.experts()? as f64;
    Some(dense + head + routed * top_k? / e)
}

struct Kv {
    /// Layers that keep a growing KV cache, and those capped by a sliding window.
    full: usize,
    sliding: usize,
    window: Option<f64>,
    /// Cache elements per token per layer.
    per_layer: f64,
    /// FLOPs per cached token per attention layer (QK and AV), per query.
    attn_flops: f64,
    conf: f64,
}

fn kv_shape(flat: &Flat, s: &Summary, kinds: Option<&[Kind]>, layers: Option<usize>) -> Option<Kv> {
    let archs: Vec<String> = flat
        .get("architectures")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let mt = flat.get("model_type").and_then(Value::as_str).unwrap_or("");
    if matches!(
        config::paradigm(&archs, mt),
        Some("encoder_only" | "encoder_decoder" | "dual_encoder")
    ) {
        return None;
    }
    let heads = first_num(flat, &["num_attention_heads", "n_head", "num_heads"])?;
    let kv_heads = first_num(
        flat,
        &[
            "num_key_value_heads",
            "num_kv_heads",
            "n_head_kv",
            "multi_query_group_num",
        ],
    )
    .unwrap_or(heads);
    let hidden = first_num(flat, &["hidden_size", "n_embd", "d_model", "dim"]);
    let (per_layer, attn_flops) = if let Some(rank) = first_num(flat, &["kv_lora_rank"]) {
        let rope = first_num(flat, &["qk_rope_head_dim"]).unwrap_or(0.0);
        let nope = first_num(flat, &["qk_nope_head_dim"]).unwrap_or(0.0);
        let v = first_num(flat, &["v_head_dim"]).unwrap_or(nope);
        (rank + rope, 2.0 * heads * (nope + rope + v))
    } else {
        let d = first_num(flat, &["head_dim", "attention_head_dim", "kv_channels"])
            .or_else(|| hidden.map(|h| h / heads))?;
        (2.0 * kv_heads * d, 4.0 * heads * d)
    };
    let (full, sliding, conf) = if let Some(k) = kinds {
        (config::count(k, Kind::Full), config::count(k, Kind::Sliding), 0.9)
    } else {
        let l = layers?;
        let attn = l.saturating_sub(s.linear_layers.len() + s.ssm_layers.len());
        (attn, 0, if attn == l { 0.85 } else { 0.8 })
    };
    let window = first_num(flat, &["sliding_window"]).filter(|w| *w > 0.0);
    // a window without a per-layer pattern: every layer is counted as full, so the cache is an upper bound
    let conf = if kinds.is_none() && window.is_some() { 0.5 } else { conf };
    Some(Kv {
        full,
        sliding,
        window,
        per_layer,
        attn_flops,
        conf,
    })
}

/// Items 11, 12, 13, 19-24: needs the tensor summary, and the config when stored.
pub fn derive(flat: Option<&Flat>, s: &Summary, top_k: Option<f64>, text_layers: Option<i64>) -> Vec<Out> {
    let mut out = Vec::new();
    if s.n == 0 {
        return out;
    }
    let mut t = |key: &str, v: Value, method: &'static str, conf: f64| {
        let source = if method == "calc" { "calc" } else { "file_header" };
        out.push(Out::new(key, v, None, method, source, Raw::Tensors, conf));
    };
    // 11, 12, 13 from tensors
    if s.mlp_seen
        && let Some(act) = flat.and_then(|f| {
            ["hidden_act", "activation_function", "hidden_activation"]
                .iter()
                .find_map(|k| f.get(*k).and_then(Value::as_str))
        })
        && let Some(v) = activation_variant(act, s.mlp_gated)
    {
        t("activation_variant", json!(v), "file_header", 0.9);
    }
    if s.lin_seen {
        t("linear_bias", json!(s.lin_bias), "file_header", 0.9);
    }
    if s.attn_seen {
        t("attention_sinks", json!(s.sinks), "file_header", 0.9);
    }
    // 19: depth profile
    let profile: Vec<i64> = s
        .layer_params
        .iter()
        .filter(|(l, _)| text_layers.is_none_or(|n| **l < n))
        .map(|(_, p)| *p)
        .collect();
    if !profile.is_empty() {
        let mean = profile.iter().sum::<i64>() as f64 / profile.len() as f64;
        let (lo, hi) = (
            profile.iter().min().copied().unwrap_or(0),
            profile.iter().max().copied().unwrap_or(0),
        );
        t("params_per_layer", json!(mean.round() as i64), "calc", 0.9);
        t("layer_params_profile", json!(profile), "file_header", 0.9);
        t(
            "layer_params_uniform",
            json!((hi - lo) as f64 <= 0.01 * hi as f64),
            "calc",
            0.9,
        );
    }
    // 24, 23 (active share, aspect)
    let total = s.logical as f64;
    let emb = (s.comp.get("embed_in").copied().unwrap_or(0) + s.comp.get("lm_head").copied().unwrap_or(0)) as f64;
    if total > 0.0 {
        t(
            "embedding_share_pct",
            json!(round(emb / total * 100.0, 1)),
            "calc",
            0.95,
        );
    }
    let routed = s.comp.get("routed_expert").copied().unwrap_or(0);
    let mm = matmul_params(s, top_k);
    if total > 0.0 {
        if routed == 0 {
            t("active_total_ratio", json!(1.0), "calc", 0.9);
        } else if let Some(m) = mm {
            t("active_total_ratio", json!(round(m / total, 4)), "calc", 0.85);
        }
    }
    let hidden = flat
        .and_then(|f| first_num(f, &["hidden_size", "n_embd", "d_model", "dim"]))
        .or_else(|| s.embed.map(|e| e.2 as f64));
    let layers = text_layers
        .or_else(|| flat.and_then(|f| first_num(f, &["num_hidden_layers", "n_layer", "num_layers"]).map(|x| x as i64)))
        .or_else(|| s.max_text_layer.map(|l| l + 1));
    if let (Some(h), Some(l)) = (hidden, layers)
        && h > 0.0
    {
        t("depth_width_ratio", json!(round(l as f64 / h, 5)), "calc", 0.9);
    }
    // 21: forward FLOPs per token (matmul only: 2 per parameter used), attention FLOPs added separately
    if let Some(m) = mm {
        t("flops_per_token", json!((2.0 * m).round() as i64), "calc", 0.85);
    }
    // 20, 21, 22 need the config
    let mut kv_bf16_full: Option<f64> = None;
    if let Some(f) = flat {
        let kinds = config::layer_kinds(f);
        let n_layers = layers.map(|l| l as usize);
        if let Some(kv) = kv_shape(f, s, kinds.as_deref(), n_layers) {
            let ctx = first_num(
                f,
                &[
                    "max_position_embeddings",
                    "n_positions",
                    "max_sequence_length",
                    "seq_length",
                    "n_ctx",
                ],
            );
            let elems_tok = (kv.full + kv.sliding) as f64 * kv.per_layer;
            let at = |c: f64| -> f64 {
                let capped = kv.window.map_or(c, |w| c.min(w));
                kv.full as f64 * c * kv.per_layer + kv.sliding as f64 * capped * kv.per_layer
            };
            let mut c = |key: &str, v: f64, conf: f64| {
                out.push(Out::new(
                    key,
                    json!(v.round() as i64),
                    None,
                    "calc",
                    "calc",
                    Raw::Config,
                    conf,
                ));
            };
            if elems_tok > 0.0 {
                c("kv_cache_bytes_per_token", elems_tok * 2.0, kv.conf);
                c("kv_cache_bytes_per_token_int8", elems_tok, kv.conf);
                c("kv_cache_bytes_per_token_int4", elems_tok * 0.5, kv.conf);
                if let Some(ctx) = ctx {
                    let full = at(ctx);
                    c("kv_cache_bytes_full_context_bf16", full * 2.0, kv.conf);
                    c("kv_cache_bytes_full_context_int8", full, kv.conf);
                    c("kv_cache_bytes_full_context_int4", full * 0.5, kv.conf);
                    kv_bf16_full = Some(full * 2.0);
                }
            } else {
                kv_bf16_full = Some(0.0);
            }
            let attn_at = |ctx: f64| -> f64 {
                let capped = kv.window.map_or(ctx, |w| ctx.min(w));
                (kv.full as f64 * ctx + kv.sliding as f64 * capped) * kv.attn_flops
            };
            if elems_tok > 0.0 {
                c("attention_flops_per_token_4k", attn_at(CTX_SHORT), kv.conf);
                if let Some(ctx) = ctx {
                    c("attention_flops_per_token_max_context", attn_at(ctx), kv.conf);
                }
            }
        }
    }
    // 22: minimum memory (weights, then weights plus the full-context bf16 KV cache)
    if total > 0.0 {
        let mut m = |key: &str, v: f64, conf: f64| {
            out.push(Out::new(
                key,
                json!(v.round() as i64),
                None,
                "calc",
                "calc",
                Raw::Tensors,
                conf,
            ))
        };
        let kvb = kv_bf16_full;
        for (name, bytes) in [("bf16", total * 2.0), ("int8", total), ("int4", total * 0.5)] {
            m(&format!("min_vram_{name}_bytes"), bytes, 0.9);
            if let Some(k) = kvb {
                m(&format!("min_vram_{name}_with_kv_bytes"), bytes + k, 0.8);
            }
        }
        let mut flag =
            |key: &str, v: bool, conf: f64| out.push(Out::new(key, json!(v), None, "calc", "calc", Raw::Tensors, conf));
        let w4 = total * 0.5;
        flag("fits_24gb", w4 <= VRAM_4090, 0.85);
        flag("fits_mac", w4 <= MEM_MAC, 0.85);
        if let Some(k) = kvb {
            flag("fits_24gb_with_kv", w4 + k <= VRAM_4090, 0.8);
            flag("fits_mac_with_kv", w4 + k <= MEM_MAC, 0.8);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::derive::specs::tensors::Row;

    fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
        o.iter().find(|x| x.key == k).map(|x| &x.value)
    }

    fn r<'a>(name: &'a str, comp: &'a str, shape: &'a [i64], layer: Option<i64>) -> Row<'a> {
        let n: i64 = shape.iter().product();
        Row {
            name,
            dtype: "BF16",
            shape,
            logical: n,
            bytes: n * 2,
            layer,
            expert: None,
            component: comp,
        }
    }

    #[test]
    fn config_gives_head_dim_rotary_mup_and_dropout() {
        let f = config::flatten(&json!({
            "hidden_size": 2304, "num_attention_heads": 8, "head_dim": 256, "partial_rotary_factor": 0.5,
            "rope_theta": 10000.0, "scale_emb": 12, "scale_depth": 1.4, "dim_model_base": 256, "num_hidden_layers": 40,
            "attention_bias": false, "mlp_bias": true, "hidden_act": "silu", "resid_pdrop": 0.1, "attn_pdrop": 0.2}));
        let o = from_config(&f);
        assert_eq!(get(&o, "head_dim_decoupled"), Some(&json!(true)));
        assert_eq!(get(&o, "rotary_dim"), Some(&json!(128)));
        assert_eq!(get(&o, "embedding_multiplier"), Some(&json!(12.0)));
        assert_eq!(
            get(&o, "residual_multiplier"),
            Some(&json!(round(1.4 / 40f64.sqrt(), 6)))
        );
        assert_eq!(get(&o, "logits_scaling"), Some(&json!(9.0)));
        assert_eq!(get(&o, "uses_mup"), Some(&json!(true)));
        assert_eq!(get(&o, "linear_bias"), Some(&json!(true)));
        assert_eq!(get(&o, "activation_variant"), Some(&json!("SwiGLU")));
        assert_eq!(get(&o, "hidden_dropout"), Some(&json!(0.1)));
        assert_eq!(get(&o, "attention_dropout"), Some(&json!(0.2)));
    }

    #[test]
    fn kv_flops_vram_and_profile_for_a_small_gqa_model() {
        let f = config::flatten(&json!({
            "architectures": ["LlamaForCausalLM"], "hidden_size": 64, "num_attention_heads": 4, "num_key_value_heads": 2,
            "num_hidden_layers": 2, "max_position_embeddings": 1000, "hidden_act": "silu"}));
        let mut s = Summary::default();
        s.add(&r("model.embed_tokens.weight", "embed_in", &[100, 64], None));
        s.add(&r("lm_head.weight", "lm_head", &[100, 64], None));
        for l in 0..2 {
            s.add(&r(
                "model.layers.0.self_attn.q_proj.weight",
                "attention",
                &[64, 64],
                Some(l),
            ));
            s.add(&r(
                "model.layers.0.mlp.gate_proj.weight",
                "dense_mlp",
                &[128, 64],
                Some(l),
            ));
        }
        let o = derive(Some(&f), &s, None, Some(2));
        // 2 layers * (2 kv heads * head_dim 16 * 2 (k and v)) elements * 2 bytes
        assert_eq!(get(&o, "kv_cache_bytes_per_token"), Some(&json!(2 * 64 * 2)));
        assert_eq!(
            get(&o, "kv_cache_bytes_full_context_int4"),
            Some(&json!(2 * 64 * 1000 / 2))
        );
        assert_eq!(get(&o, "activation_variant"), Some(&json!("SwiGLU")));
        assert_eq!(get(&o, "linear_bias"), Some(&json!(false)));
        assert_eq!(get(&o, "attention_sinks"), Some(&json!(false)));
        assert_eq!(get(&o, "params_per_layer"), Some(&json!(64 * 64 + 128 * 64)));
        assert_eq!(get(&o, "layer_params_uniform"), Some(&json!(true)));
        // matmul params: layers + lm_head = 2*12288 + 6400
        assert_eq!(get(&o, "flops_per_token"), Some(&json!(2 * (2 * 12288 + 6400))));
        // 4 heads * head_dim 16 * 4 * ctx 4096 * 2 layers
        assert_eq!(
            get(&o, "attention_flops_per_token_4k"),
            Some(&json!(2 * 4 * 16 * 4 * 4096))
        );
        let total = (100 * 64 * 2 + 2 * 12288) as i64;
        assert_eq!(get(&o, "min_vram_bf16_bytes"), Some(&json!(total * 2)));
        assert_eq!(
            get(&o, "min_vram_int4_with_kv_bytes"),
            Some(&json!(total / 2 + 2 * 64 * 1000 * 2))
        );
        assert_eq!(get(&o, "fits_24gb"), Some(&json!(true)));
        assert_eq!(get(&o, "active_total_ratio"), Some(&json!(1.0)));
        assert_eq!(get(&o, "depth_width_ratio"), Some(&json!(round(2.0 / 64.0, 5))));
        assert_eq!(
            get(&o, "embedding_share_pct"),
            Some(&json!(round(12800.0 / total as f64 * 100.0, 1)))
        );
    }

    #[test]
    fn sliding_layers_cap_the_full_context_cache_and_mla_uses_the_latent() {
        let s = Summary::default();
        let f = config::flatten(&json!({
            "hidden_size": 64, "num_attention_heads": 4, "num_key_value_heads": 4, "head_dim": 16, "num_hidden_layers": 4,
            "layer_types": ["sliding_attention", "full_attention", "sliding_attention", "full_attention"], "sliding_window": 100}));
        let kv = kv_shape(&f, &s, config::layer_kinds(&f).as_deref(), Some(4)).expect("kv");
        assert_eq!((kv.full, kv.sliding, kv.per_layer), (2, 2, 128.0));
        let f = config::flatten(&json!({
            "hidden_size": 64, "num_attention_heads": 4, "num_hidden_layers": 3, "kv_lora_rank": 512, "qk_rope_head_dim": 64,
            "qk_nope_head_dim": 128, "v_head_dim": 128}));
        let kv = kv_shape(&f, &s, None, Some(3)).expect("kv");
        assert_eq!((kv.full, kv.per_layer), (3, 576.0));
    }

    #[test]
    fn activation_names() {
        assert_eq!(activation_variant("gelu_pytorch_tanh", true).as_deref(), Some("GeGLU"));
        assert_eq!(activation_variant("gelu_new", false).as_deref(), Some("GELU"));
        assert_eq!(activation_variant("relu2", false).as_deref(), Some("ReLU²"));
        assert_eq!(activation_variant("mystery", false), None);
    }
}
