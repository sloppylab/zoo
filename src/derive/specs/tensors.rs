//! Specs counted from safetensors headers (the `tensors` table): parameters, embeddings, experts, towers, dtypes.
//! `Summary::add` is called once per tensor row; `derive` turns the totals into `Out` rows.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{Out, Raw};

#[derive(Default, Debug)]
pub struct Summary {
    pub n: i64,
    pub logical: i64,
    pub bytes: i64,
    pub comp: BTreeMap<String, i64>,
    pub dtype_bytes: BTreeMap<String, i64>,
    pub embed: Option<(i64, i64, i64)>, // (numel, rows, dim) of the biggest input embedding
    pub has_lm_head: bool,
    pub qk_norm: bool,
    pub attn_seen: bool,
    pub norm_bias: bool,
    pub norm_seen: bool,
    pub packed_i32: bool,
    pub moe_layers: BTreeSet<i64>,
    pub max_expert_index: Option<i64>,
    pub fused_expert_dim: Option<i64>,
    pub linear_layers: BTreeSet<i64>,
    pub ssm_layers: BTreeSet<i64>,
    pub max_text_layer: Option<i64>,
    pub vision: i64,
    pub audio: i64,
    pub projector: i64,
    /// Parameters per text layer index (attention, MLP, experts, norms): the depth profile.
    pub layer_params: BTreeMap<i64, i64>,
    pub mlp_seen: bool,
    pub mlp_gated: bool,
    pub lin_seen: bool,
    pub lin_bias: bool,
    pub sinks: bool,
}

pub struct Row<'a> {
    pub name: &'a str,
    pub dtype: &'a str,
    pub shape: &'a [i64],
    pub logical: i64,
    pub bytes: i64,
    pub layer: Option<i64>,
    pub expert: Option<i64>,
    pub component: &'a str,
}

impl Summary {
    pub fn add(&mut self, r: &Row) {
        self.n += 1;
        self.logical += r.logical;
        self.bytes += r.bytes;
        *self.comp.entry(r.component.to_string()).or_default() += r.logical;
        *self.dtype_bytes.entry(r.dtype.to_string()).or_default() += r.bytes;
        let n = r.name;
        match r.component {
            "embed_in" => {
                let numel: i64 = r.shape.iter().product();
                if r.shape.len() == 2 && self.embed.is_none_or(|e| numel > e.0) {
                    self.embed = Some((numel, r.shape[0], r.shape[1]));
                }
            }
            "lm_head" => self.has_lm_head = true,
            "attention" => {
                self.attn_seen = true;
                if [
                    "q_norm",
                    "k_norm",
                    "qk_norm",
                    "qk_layernorm",
                    "q_layernorm",
                    "k_layernorm",
                    "query_layernorm",
                    "key_layernorm",
                ]
                .iter()
                .any(|k| n.contains(k))
                {
                    self.qk_norm = true;
                }
            }
            "routed_expert" => {
                if let Some(l) = r.layer {
                    self.moe_layers.insert(l);
                }
                match r.expert {
                    Some(e) => self.max_expert_index = Some(self.max_expert_index.map_or(e, |m| m.max(e))),
                    None if r.shape.len() >= 3 => self.fused_expert_dim = Some(r.shape[0]),
                    None => {}
                }
            }
            "linear_attn" => {
                if let Some(l) = r.layer {
                    self.linear_layers.insert(l);
                }
            }
            "vision" => {
                let l = n.to_lowercase();
                if l.contains("audio") || l.contains("speech") || l.contains("whisper") {
                    self.audio += r.logical;
                } else if ["projector", "merger", "aligner", "connector", "mm_proj"]
                    .iter()
                    .any(|k| l.contains(k))
                {
                    self.projector += r.logical;
                } else {
                    self.vision += r.logical;
                }
            }
            _ => {}
        }
        if r.dtype == "I32" && n.ends_with(".weight_packed") {
            self.packed_i32 = true;
        }
        // only the block norms decide LayerNorm vs RMSNorm (indexer and QK norms may differ)
        const BLOCK_NORMS: [&str; 7] = [
            "input_layernorm",
            "post_attention_layernorm",
            ".ln_1",
            ".ln_2",
            "model.norm",
            "ln_f",
            "final_layernorm",
        ];
        if r.component != "vision" && BLOCK_NORMS.iter().any(|k| n.contains(k)) {
            if n.ends_with(".weight") {
                self.norm_seen = true;
            }
            if n.ends_with(".bias") {
                self.norm_bias = true;
            }
        }
        self.track_extras(r);
        if let Some(l) = r.layer {
            if matches!(
                r.component,
                "attention"
                    | "linear_attn"
                    | "dense_mlp"
                    | "routed_expert"
                    | "shared_expert"
                    | "router"
                    | "norm"
                    | "other"
            ) {
                self.max_text_layer = Some(self.max_text_layer.map_or(l, |m| m.max(l)));
            }
            if (n.contains(".mixer.") && n.contains("A_log"))
                || n.contains(".mamba.")
                || (n.contains(".ssm.") && n.contains("A_log"))
            {
                self.ssm_layers.insert(l);
            }
        }
    }

    /// Per-layer parameters, gated MLP, linear-layer bias and attention sinks (specs 11, 12, 13, 19).
    fn track_extras(&mut self, r: &Row) {
        let n = r.name;
        if let Some(l) = r.layer
            && matches!(
                r.component,
                "attention"
                    | "linear_attn"
                    | "dense_mlp"
                    | "routed_expert"
                    | "shared_expert"
                    | "router"
                    | "norm"
                    | "other"
            )
        {
            *self.layer_params.entry(l).or_default() += r.logical;
        }
        if matches!(r.component, "dense_mlp" | "routed_expert" | "shared_expert") {
            self.mlp_seen = true;
            if ["gate_proj", "gate_up_proj", "up_gate", ".w3.", "w1_w3"]
                .iter()
                .any(|k| n.contains(k))
            {
                self.mlp_gated = true;
            }
        }
        if matches!(
            r.component,
            "attention" | "dense_mlp" | "routed_expert" | "shared_expert"
        ) {
            let norm = ["norm", "ln_", "dt_bias", "e_score", "layernorm"]
                .iter()
                .any(|k| n.contains(k));
            if n.ends_with(".weight") && !norm {
                self.lin_seen = true;
            }
            if n.ends_with(".bias") && !norm {
                self.lin_bias = true;
            }
        }
        if r.component == "attention" && (n.ends_with(".sinks") || n.contains(".sinks.") || n.ends_with("attn_sink")) {
            self.sinks = true;
        }
    }

    fn comp(&self, k: &str) -> i64 {
        self.comp.get(k).copied().unwrap_or(0)
    }

    /// Experts per MoE layer: indexed tensors give max index + 1, fused tensors the leading dimension.
    pub fn experts(&self) -> Option<i64> {
        self.max_expert_index.map(|m| m + 1).or(self.fused_expert_dim)
    }

    /// Parameters used per token when `k` of the experts are selected (`physics.py` rule: dense part + routed share + output head).
    pub fn active(&self, k: f64) -> Option<i64> {
        let e = self.experts()? as f64;
        let dense: i64 = [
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
        .map(|c| self.comp(c))
        .sum();
        let head = if self.has_lm_head {
            self.comp("lm_head")
        } else {
            self.comp("embed_in")
        };
        Some(dense + head + (self.comp("routed_expert") as f64 * k / e).round() as i64)
    }
}

fn torch_dtype(d: &str) -> &str {
    match d {
        "BF16" => "bfloat16",
        "F16" => "float16",
        "F32" => "float32",
        "F64" => "float64",
        "F8_E4M3" => "float8_e4m3fn",
        "F8_E5M2" => "float8_e5m2",
        // The importer counts I8/U8 as two FP4 values per byte (tensor_class::logical), so name it that way.
        "I8" | "U8" => "fp4 (packed in int8)",
        "I32" => "int32",
        other => other,
    }
}

/// `top_k`: experts per token from the config (None when unknown).
/// `text_layers`: num_hidden_layers from the config; tensors of higher layer indices are the MTP module, not decoder layers.
pub fn derive(s: &Summary, top_k: Option<f64>, have_physics_active: bool, text_layers: Option<i64>) -> Vec<Out> {
    let mut out = Vec::new();
    if s.n == 0 {
        return out;
    }
    let mut put = |key: &str, v: Value, method: &'static str, conf: f64| {
        let source = if method == "calc" { "calc" } else { "file_header" };
        out.push(Out::new(key, v, None, method, source, Raw::Tensors, conf));
    };
    put("params_total", json!(s.logical), "file_header", 0.98);
    put("tensor_count", json!(s.n), "file_header", 0.98);
    put("weights_total_bytes", json!(s.bytes), "file_header", 0.98);
    if s.logical > 0 {
        put(
            "bits_per_param",
            json!((s.bytes as f64 * 8.0 / s.logical as f64 * 100.0).round() / 100.0),
            "calc",
            0.95,
        );
    }
    if let Some((d, _)) = s.dtype_bytes.iter().max_by_key(|(_, b)| **b) {
        let name = if d == "I32" && s.packed_i32 {
            "int4 (packed in int32)"
        } else {
            torch_dtype(d)
        };
        put("weights_dtype", json!(name), "file_header", 0.9);
    }
    let emb = s.comp("embed_in") + s.comp("lm_head");
    put("params_embedding", json!(emb), "file_header", 0.95);
    put(
        "params_non_embedding",
        json!(s.logical - emb - s.vision - s.audio - s.projector),
        "calc",
        0.95,
    );
    if let Some((_, rows, dim)) = s.embed {
        put("embedding_rows", json!(rows), "file_header", 0.95);
        put("hidden_size", json!(dim), "file_header", 0.9);
        put("tie_word_embeddings", json!(!s.has_lm_head), "file_header", 0.8);
    }
    if let (Some(l), None) = (s.max_text_layer, text_layers) {
        put("num_layers", json!(l + 1), "file_header", 0.9);
    }
    let moe_layers = s
        .moe_layers
        .iter()
        .filter(|l| text_layers.is_none_or(|t| **l < t))
        .count();
    if s.attn_seen {
        put("qk_norm", json!(s.qk_norm), "file_header", 0.9);
    }
    if s.norm_seen {
        out.push(Out::new(
            "norm_type",
            json!(if s.norm_bias { "LayerNorm" } else { "RMSNorm" }),
            None,
            "file_header",
            "file_header",
            Raw::Tensors,
            0.9,
        ));
    }
    let mut put = |key: &str, v: Value, method: &'static str, conf: f64| {
        let source = if method == "calc" { "calc" } else { "file_header" };
        out.push(Out::new(key, v, None, method, source, Raw::Tensors, conf));
    };
    if !s.linear_layers.is_empty() {
        put(
            "linear_attention_layers",
            json!(s.linear_layers.len()),
            "file_header",
            0.9,
        );
    }
    if !s.ssm_layers.is_empty() {
        put("ssm_layers", json!(s.ssm_layers.len()), "file_header", 0.9);
    }
    for (k, v) in [
        ("vision_params", s.vision),
        ("audio_params", s.audio),
        ("projector_params", s.projector),
    ] {
        if v > 0 {
            put(k, json!(v), "file_header", 0.9);
        }
    }
    let routed = s.comp("routed_expert");
    put("is_moe", json!(routed > 0), "file_header", 0.9);
    put(
        "is_multimodal",
        json!(s.vision + s.audio + s.projector > 0),
        "file_header",
        0.8,
    );
    if routed > 0 {
        put("moe_layers", json!(moe_layers), "file_header", 0.95);
        put("params_routed_experts", json!(routed), "file_header", 0.95);
        put(
            "params_shared_experts",
            json!(s.comp("shared_expert")),
            "file_header",
            0.9,
        );
        put(
            "expert_share_pct",
            json!((routed as f64 / s.logical as f64 * 1000.0).round() / 10.0),
            "calc",
            0.95,
        );
        if let Some(e) = s.experts() {
            put("num_experts", json!(e), "file_header", 0.9);
            if moe_layers > 0 {
                put(
                    "params_per_expert",
                    json!(routed / (e * moe_layers as i64)),
                    "calc",
                    0.9,
                );
            }
            if let (Some(k), false) = (top_k, have_physics_active)
                && let Some(a) = s.active(k)
            {
                put("params_active", json!(a), "calc", 0.85);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r<'a>(name: &'a str, comp: &'a str, shape: &'a [i64], layer: Option<i64>, expert: Option<i64>) -> Row<'a> {
        let n: i64 = shape.iter().product();
        Row {
            name,
            dtype: "BF16",
            shape,
            logical: n,
            bytes: n * 2,
            layer,
            expert,
            component: comp,
        }
    }

    fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
        o.iter().find(|x| x.key == k).map(|x| &x.value)
    }

    #[test]
    fn moe_model_counts_experts_layers_and_active_params() {
        let mut s = Summary::default();
        s.add(&r("model.embed_tokens.weight", "embed_in", &[100, 8], None, None));
        s.add(&r("lm_head.weight", "lm_head", &[100, 8], None, None));
        for l in 0..2 {
            s.add(&r(
                "model.layers.0.self_attn.q_norm.weight",
                "attention",
                &[8],
                Some(l),
                None,
            ));
            for e in 0..4 {
                s.add(&r(
                    "model.layers.0.mlp.experts.0.w",
                    "routed_expert",
                    &[10, 8],
                    Some(l),
                    Some(e),
                ));
            }
        }
        let o = derive(&s, Some(2.0), false, None);
        assert_eq!(get(&o, "num_experts"), Some(&json!(4)));
        assert_eq!(get(&o, "moe_layers"), Some(&json!(2)));
        assert_eq!(get(&o, "qk_norm"), Some(&json!(true)));
        assert_eq!(get(&o, "tie_word_embeddings"), Some(&json!(false)));
        assert_eq!(get(&o, "embedding_rows"), Some(&json!(100)));
        assert_eq!(get(&o, "num_layers"), Some(&json!(2)));
        // dense 2*8 + head 800 + routed 8*80 * 2/4 = 16 + 800 + 320
        assert_eq!(get(&o, "params_active"), Some(&json!(1136)));
        assert_eq!(get(&o, "weights_dtype"), Some(&json!("bfloat16")));
        assert_eq!(get(&o, "bits_per_param"), Some(&json!(16.0)));
    }

    #[test]
    fn fused_experts_use_the_leading_dimension_and_tied_head_is_detected() {
        let mut s = Summary::default();
        s.add(&r("model.embed_tokens.weight", "embed_in", &[50, 4], None, None));
        s.add(&r(
            "model.layers.3.mlp.experts.down_proj",
            "routed_expert",
            &[256, 6, 4],
            Some(3),
            None,
        ));
        let o = derive(&s, None, true, None);
        assert_eq!(get(&o, "num_experts"), Some(&json!(256)));
        assert_eq!(get(&o, "tie_word_embeddings"), Some(&json!(true)));
        assert_eq!(get(&o, "params_active"), None);
    }

    #[test]
    fn towers_are_split_by_name() {
        let mut s = Summary::default();
        s.add(&r("model.visual.blocks.0.w", "vision", &[10], None, None));
        s.add(&r("model.visual.merger.w", "vision", &[5], None, None));
        s.add(&r("audio_tower.w", "vision", &[3], None, None));
        let o = derive(&s, None, true, None);
        assert_eq!(get(&o, "vision_params"), Some(&json!(10)));
        assert_eq!(get(&o, "projector_params"), Some(&json!(5)));
        assert_eq!(get(&o, "audio_params"), Some(&json!(3)));
        assert_eq!(get(&o, "is_multimodal"), Some(&json!(true)));
    }
}
