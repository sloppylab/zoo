//! Specs read from `config.json` (and its siblings): the generic `hf_keys` mapping plus the calculations that need only the config.
//! Pure: JSON in, `Out` rows out. Replaces nothing; `py/import_hf.py` keeps writing the old keys, this covers the new ones offline.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Def, Out, Raw};

pub type Flat = BTreeMap<String, Value>;

/// `import_hf.flatten` plus dotted children of every dict and the vision/audio blocks: text_config wins over the top level.
pub fn flatten(cfg: &Value) -> Flat {
    fn walk(d: &serde_json::Map<String, Value>, prefix: &str, flat: &mut Flat, skip: &[&str]) {
        for (k, v) in d {
            if prefix.is_empty() && skip.contains(&k.as_str()) {
                continue;
            }
            let key = format!("{prefix}{k}");
            if let Value::Object(o) = v {
                walk(o, &format!("{key}."), flat, skip);
            }
            flat.entry(key).or_insert_with(|| v.clone());
        }
    }
    let mut flat = Flat::new();
    let Some(top) = cfg.as_object() else { return flat };
    walk(top, "", &mut flat, &["text_config", "vision_config", "audio_config"]);
    for blk in ["vision_config", "audio_config"] {
        if let Some(Value::Object(o)) = top.get(blk) {
            for (k, v) in o {
                flat.insert(format!("{blk}.{k}"), v.clone());
            }
        }
    }
    if let Some(Value::Object(tc)) = top.get("text_config") {
        for (k, v) in tc {
            flat.insert(k.clone(), v.clone());
            if let Value::Object(o) = v {
                for (k2, v2) in o {
                    flat.insert(format!("{k}.{k2}"), v2.clone());
                }
            }
        }
    }
    flat
}

/// Coerces a JSON value to the declared type of a definition; `None` when it does not fit.
pub fn coerce(vtype: &str, v: &Value) -> Option<Value> {
    match (vtype, v) {
        (_, Value::Null) => None,
        ("json", v) => Some(v.clone()),
        (_, Value::Array(_) | Value::Object(_)) => Some(v.clone()),
        ("int", Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
            .map(|i| json!(i)),
        ("int", Value::Bool(b)) => Some(json!(i64::from(*b))),
        ("int", Value::String(s)) => s.trim().parse::<i64>().ok().map(|i| json!(i)),
        ("real", Value::Number(n)) => n.as_f64().map(|f| json!(f)),
        ("real", Value::String(s)) => s.trim().parse::<f64>().ok().map(|f| json!(f)),
        ("bool", Value::Bool(b)) => Some(json!(*b)),
        ("bool", Value::Number(n)) => n.as_i64().map(|i| json!(i != 0)),
        ("text", Value::String(s)) => Some(json!(s)),
        ("text", other) => Some(json!(other.to_string())),
        _ => None,
    }
}

/// Which stored file a definition's `hf_keys` are looked up in.
pub fn file_of(key: &str) -> Raw {
    match key {
        k if k.starts_with("gen_") => Raw::GenCfg,
        "bos_token" | "eos_token" | "pad_token" | "unk_token" | "add_bos_token" | "padding_side"
        | "tokenizer_class" => Raw::TokCfg,
        "image_processor" => Raw::PreCfg,
        _ => Raw::Config,
    }
}

/// The text of a token field: a string, or `{"content": "<s>"}` in newer tokenizer configs.
fn token_text(v: &Value) -> Value {
    match v {
        Value::Object(o) => o.get("content").cloned().unwrap_or(Value::Null),
        v => v.clone(),
    }
}

/// First `hf_keys` entry present (and non-null) in `flat`, mapped to the definition's type.
pub fn generic(defs: &[Def], flat: &Flat, which: Raw, method: &'static str, source: &'static str) -> Vec<Out> {
    let mut out = Vec::new();
    for d in defs.iter().filter(|d| file_of(&d.key) == which) {
        for hk in &d.hf_keys {
            let Some(raw) = flat.get(hk).filter(|v| !v.is_null()) else {
                continue;
            };
            let raw = if which == Raw::TokCfg {
                token_text(raw)
            } else {
                raw.clone()
            };
            // generation_config / tokenizer_config placeholders: model_max_length = 1e30 and similar are not data
            if let Some(v) = coerce(&d.vtype, &raw) {
                out.push(Out::new(&d.key, v, Some(raw), method, source, which, 0.95));
                break;
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Full,
    Sliding,
    Linear,
    Ssm,
    Conv,
    MoeOnly,
    MlpOnly,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Full => "full attention",
            Kind::Sliding => "sliding-window attention",
            Kind::Linear => "linear attention",
            Kind::Ssm => "SSM (Mamba)",
            Kind::Conv => "short convolution",
            Kind::MoeOnly => "MoE (no mixer)",
            Kind::MlpOnly => "dense MLP (no mixer)",
        }
    }
}

fn num(flat: &Flat, k: &str) -> Option<f64> {
    flat.get(k).and_then(Value::as_f64)
}

fn list_of_strings(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
        Value::String(s) if s.trim_start().starts_with('[') => {
            serde_json::from_str::<Vec<String>>(&s.replace('\'', "\"")).ok()
        }
        _ => None,
    }
}

/// Per-layer mixer kind when the config states it (`layer_types`, Nemotron-H patterns, Kimi KDA lists, Qwen-Next interval).
pub fn layer_kinds(flat: &Flat) -> Option<Vec<Kind>> {
    let map_name = |s: &str| match s {
        "full_attention" | "attention" | "global_attention" => Some(Kind::Full),
        "sliding_attention" | "chunked_attention" | "local_attention" => Some(Kind::Sliding),
        "linear_attention" | "kda" | "gated_deltanet" => Some(Kind::Linear),
        "mamba" | "mamba2" | "ssm" => Some(Kind::Ssm),
        "conv" => Some(Kind::Conv),
        "moe" => Some(Kind::MoeOnly),
        "mlp" => Some(Kind::MlpOnly),
        _ => None,
    };
    if let Some(Value::String(p)) = flat.get("hybrid_override_pattern") {
        let k: Option<Vec<Kind>> = p
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| match c {
                'M' => Some(Kind::Ssm),
                '*' => Some(Kind::Full),
                'E' => Some(Kind::MoeOnly),
                '-' => Some(Kind::MlpOnly),
                _ => None,
            })
            .collect();
        if k.as_ref().is_some_and(|k| !k.is_empty()) {
            return k;
        }
    }
    for key in ["layers_block_type", "layer_types"] {
        if let Some(names) = flat.get(key).and_then(list_of_strings) {
            let k: Option<Vec<Kind>> = names.iter().map(|s| map_name(s)).collect();
            if k.as_ref().is_some_and(|k| !k.is_empty()) {
                return k;
            }
        }
    }
    let l = num(flat, "num_hidden_layers").map(|x| x as usize);
    if let Some(Value::Object(la)) = flat.get("linear_attn_config") {
        let ids = |k: &str| -> Vec<i64> {
            la.get(k)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default()
        };
        let (kda, full) = (ids("kda_layers"), ids("full_attn_layers"));
        let n = l.unwrap_or(kda.len() + full.len());
        let one_based = kda.iter().chain(&full).all(|i| *i >= 1) && kda.iter().chain(&full).any(|i| *i as usize == n);
        let off = i64::from(one_based);
        let mut k = vec![Kind::Full; n];
        for i in kda {
            if let Some(s) = k.get_mut((i - off) as usize) {
                *s = Kind::Linear;
            }
        }
        if n > 0 {
            return Some(k);
        }
    }
    if let (Some(n), Some(l)) = (num(flat, "full_attention_interval"), l) {
        let n = n as usize;
        if n > 1 {
            return Some(
                (0..l)
                    .map(|i| if (i + 1) % n == 0 { Kind::Full } else { Kind::Linear })
                    .collect(),
            );
        }
    }
    None
}

pub fn count(kinds: &[Kind], k: Kind) -> usize {
    kinds.iter().filter(|x| **x == k).count()
}

/// "48 linear attention + 16 full attention", biggest group first.
pub fn pattern_text(kinds: &[Kind]) -> String {
    let mut groups: Vec<(Kind, usize)> = [
        Kind::Full,
        Kind::Sliding,
        Kind::Linear,
        Kind::Ssm,
        Kind::Conv,
        Kind::MoeOnly,
        Kind::MlpOnly,
    ]
    .into_iter()
    .map(|k| (k, count(kinds, k)))
    .filter(|(_, n)| *n > 0)
    .collect();
    groups.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    groups
        .iter()
        .map(|(k, n)| format!("{n} {}", k.name()))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// decoder_only / encoder_only / encoder_decoder / dual_encoder from the architecture class names; `None` when unclear.
pub fn paradigm(archs: &[String], model_type: &str) -> Option<&'static str> {
    let a = archs.join(" ").to_lowercase();
    let mt = model_type.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| a.contains(w) || mt.contains(w));
    if has(&[
        "t5",
        "bart",
        "whisper",
        "pegasus",
        "marian",
        "blenderbot",
        "encoderdecoder",
        "seq2seq",
        "prophetnet",
        "mt5",
        "umt5",
    ]) {
        Some("encoder_decoder")
    } else if has(&["clip", "siglip"]) && !has(&["causal"]) {
        Some("dual_encoder")
    } else if has(&["causallm", "lmheadmodel", "forconditionalgeneration"])
        || has(&["gpt", "llama", "mamba", "rwkv", "qwen", "gemma", "mistral", "deepseek"])
    {
        Some("decoder_only")
    } else if has(&[
        "maskedlm",
        "bert",
        "electra",
        "sequenceclassification",
        "embedding",
        "tokenclassification",
    ]) {
        Some("encoder_only")
    } else {
        None
    }
}

pub fn attention_type(flat: &Flat, kinds: Option<&[Kind]>) -> Option<String> {
    let heads = num(flat, "num_attention_heads");
    let base = if flat.contains_key("kv_lora_rank") {
        Some("MLA".to_string())
    } else if let Some(h) = heads {
        let kv = num(flat, "num_key_value_heads").unwrap_or(h);
        Some(
            if kv <= 1.0 {
                "MQA"
            } else if (kv - h).abs() < 0.5 {
                "MHA"
            } else {
                "GQA"
            }
            .to_string(),
        )
    } else {
        None
    };
    let mixed = kinds.is_some_and(|k| k.iter().any(|x| matches!(x, Kind::Linear | Kind::Ssm | Kind::Conv)));
    match (base, mixed) {
        (Some(b), true) => Some(format!("hybrid ({b} + linear/SSM layers)")),
        (None, true) => Some("hybrid (linear/SSM layers)".to_string()),
        (b, false) => b,
    }
}

fn modalities(flat: &Flat, pre: Option<&Value>, has_proc: bool) -> Vec<&'static str> {
    let mut m = vec!["text"];
    let any = |ks: &[&str]| {
        ks.iter()
            .any(|k| flat.keys().any(|f| f == k || f.starts_with(&format!("{k}."))))
    };
    let pre_s = pre.map(Value::to_string).unwrap_or_default().to_lowercase();
    if any(&[
        "vision_config",
        "image_token_id",
        "image_token_index",
        "vision_start_token_id",
    ]) || pre_s.contains("image")
    {
        m.push("image");
    }
    if any(&["audio_config", "audio_token_id", "audio_token_index"]) || pre_s.contains("feature_extractor") {
        m.push("audio");
    }
    if any(&["video_token_id", "video_token_index"]) {
        m.push("video");
    }
    let _ = has_proc;
    m
}

/// Calculations that need only the config. `pre` = preprocessor_config.json when stored.
pub fn derived(flat: &Flat, pre: Option<&Value>) -> Vec<Out> {
    let mut out = Vec::new();
    let mut put = |key: &str, v: Value, conf: f64| out.push(Out::new(key, v, None, "calc", "calc", Raw::Config, conf));
    if flat.is_empty() {
        return out;
    }
    let kinds = layer_kinds(flat);
    let l = num(flat, "num_hidden_layers")
        .map(|x| x as usize)
        .or_else(|| kinds.as_ref().map(Vec::len));
    if let Some(k) = &kinds {
        put("layer_pattern", json!(pattern_text(k)), 0.9);
        for (key, kind) in [
            ("full_attention_layers", Kind::Full),
            ("sliding_attention_layers", Kind::Sliding),
            ("linear_attention_layers", Kind::Linear),
            ("ssm_layers", Kind::Ssm),
        ] {
            let n = count(k, kind);
            if n > 0 || (kind == Kind::Full && l.is_some()) {
                put(key, json!(n), 0.9);
            }
        }
    } else if let (Some(l), true) = (l, flat.contains_key("num_attention_heads")) {
        let sw = flat
            .get("sliding_window")
            .is_some_and(|v| v.as_f64().unwrap_or(0.0) > 0.0);
        let sw_on = sw && flat.get("use_sliding_window").and_then(Value::as_bool) != Some(false);
        if sw_on {
            put(
                "layer_pattern",
                json!(format!(
                    "{l} attention layers, sliding window in some or all (per-layer pattern not in the config)"
                )),
                0.5,
            );
        } else {
            put("layer_pattern", json!(format!("{l} full attention")), 0.8);
            put("full_attention_layers", json!(l), 0.8);
        }
    }
    if let Some(a) = attention_type(flat, kinds.as_deref()) {
        put("attention_type", json!(a), 0.9);
    }
    if let (Some(h), Some(kv)) = (num(flat, "num_attention_heads"), num(flat, "num_key_value_heads"))
        && kv > 0.0
        && (h / kv).fract() == 0.0
        && !flat.contains_key("kv_lora_rank")
    {
        put("gqa_group_size", json!((h / kv) as i64), 0.9);
    }
    if flat.keys().any(|k| k.contains("rms_norm_eps")) {
        put("norm_type", json!("RMSNorm"), 0.8);
    } else if flat.contains_key("layer_norm_eps") || flat.contains_key("layer_norm_epsilon") {
        put("norm_type", json!("LayerNorm"), 0.5);
    }
    let archs: Vec<String> = flat.get("architectures").and_then(list_of_strings).unwrap_or_default();
    let mt = flat.get("model_type").and_then(Value::as_str).unwrap_or("");
    if let Some(p) = paradigm(&archs, mt) {
        put("paradigm", json!(p), 0.8);
    }
    if kinds.is_some() || flat.contains_key("hidden_size") || flat.contains_key("n_embd") {
        let hybrid = kinds
            .as_ref()
            .is_some_and(|k| k.iter().any(|x| matches!(x, Kind::Linear | Kind::Ssm | Kind::Conv)));
        let pure_ssm = mt.contains("mamba") && !hybrid && !kinds.as_ref().is_some_and(|k| k.contains(&Kind::Full));
        put(
            "architecture_class",
            json!(if pure_ssm {
                "ssm"
            } else if hybrid {
                "hybrid"
            } else {
                "transformer"
            }),
            0.8,
        );
    }
    let experts = [
        "n_routed_experts",
        "num_local_experts",
        "num_experts",
        "moe_num_experts",
    ]
    .iter()
    .filter_map(|k| num(flat, k))
    .find(|n| *n > 0.0);
    let moe_kinds = kinds.as_ref().map(|k| count(k, Kind::MoeOnly)).unwrap_or(0);
    put("is_moe", json!(experts.is_some() || moe_kinds > 0), 0.8);
    if let Some(l) = l {
        let moe_layers = if moe_kinds > 0 {
            Some(moe_kinds)
        } else if experts.is_some() {
            let freq = num(flat, "moe_layer_freq")
                .or_else(|| num(flat, "decoder_sparse_step"))
                .unwrap_or(1.0);
            let first = num(flat, "first_k_dense_replace").unwrap_or(0.0) as usize;
            (freq <= 1.0).then(|| l.saturating_sub(first))
        } else {
            None
        };
        if let Some(m) = moe_layers {
            put("moe_layers", json!(m), 0.7);
            put("dense_layers", json!(l.saturating_sub(m)), 0.7);
        }
    }
    let mm = flat
        .keys()
        .any(|k| k.starts_with("vision_config") || k.starts_with("audio_config"))
        || flat.contains_key("image_token_id");
    put("is_multimodal", json!(mm), 0.8);
    put("input_modalities", json!(modalities(flat, pre, false)), 0.8);
    if let Some(t) = [
        "rope_scaling.rope_type",
        "rope_scaling.type",
        "rope_parameters.rope_type",
    ]
    .iter()
    .find_map(|k| flat.get(*k).and_then(Value::as_str))
        && t != "default"
    {
        put("context_extension", json!(t), 0.9);
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn flat(v: Value) -> Flat {
        flatten(&v)
    }

    fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
        o.iter().find(|x| x.key == k).map(|x| &x.value)
    }

    #[test]
    fn text_config_wins_and_rope_children_are_dotted() {
        let f = flat(
            json!({"hidden_size": 1, "text_config": {"hidden_size": 2, "rope_parameters": {"rope_theta": 5.0}},
                            "vision_config": {"depth": 24}, "rope_scaling": {"type": "yarn", "factor": 4.0}}),
        );
        assert_eq!(f["hidden_size"], json!(2));
        assert_eq!(f["rope_parameters.rope_theta"], json!(5.0));
        assert_eq!(f["vision_config.depth"], json!(24));
        assert_eq!(f["rope_scaling.type"], json!("yarn"));
    }

    #[test]
    fn nemotron_pattern_gives_hybrid_layer_counts() {
        let f = flat(
            json!({"hybrid_override_pattern": "ME*E-M", "num_hidden_layers": 6, "num_attention_heads": 32, "num_key_value_heads": 2}),
        );
        let k = layer_kinds(&f).expect("kinds");
        assert_eq!(
            pattern_text(&k),
            "2 SSM (Mamba) + 2 MoE (no mixer) + 1 full attention + 1 dense MLP (no mixer)"
        );
        let o = derived(&f, None);
        assert_eq!(get(&o, "architecture_class"), Some(&json!("hybrid")));
        assert_eq!(get(&o, "ssm_layers"), Some(&json!(2)));
        assert_eq!(get(&o, "moe_layers"), Some(&json!(2)));
        assert_eq!(get(&o, "is_moe"), Some(&json!(true)));
    }

    #[test]
    fn attention_kinds_from_heads() {
        let t = |h: i64, kv: i64, mla: bool| {
            let mut v = json!({"num_attention_heads": h, "num_key_value_heads": kv});
            if mla {
                v["kv_lora_rank"] = json!(512);
            }
            attention_type(&flat(v), None)
        };
        assert_eq!(t(32, 32, false).as_deref(), Some("MHA"));
        assert_eq!(t(32, 8, false).as_deref(), Some("GQA"));
        assert_eq!(t(32, 1, false).as_deref(), Some("MQA"));
        assert_eq!(t(128, 128, true).as_deref(), Some("MLA"));
    }

    #[test]
    fn qwen_next_interval_and_layer_types_hybrid() {
        let f = flat(json!({"num_hidden_layers": 8, "full_attention_interval": 4}));
        let k = layer_kinds(&f).expect("kinds");
        assert_eq!((count(&k, Kind::Full), count(&k, Kind::Linear)), (2, 6));
        let f = flat(json!({"layer_types": ["sliding_attention", "full_attention"]}));
        assert_eq!(layer_kinds(&f).map(|k| k.len()), Some(2));
    }

    #[test]
    fn deepseek_v41_is_decoder_only_even_if_a_seed_said_otherwise() {
        assert_eq!(
            paradigm(&["DeepseekV41ForCausalLM".into()], "deepseek_v41"),
            Some("decoder_only")
        );
        assert_eq!(
            paradigm(&["T5ForConditionalGeneration".into()], "t5"),
            Some("encoder_decoder")
        );
        assert_eq!(paradigm(&["BertForMaskedLM".into()], "bert"), Some("encoder_only"));
    }

    #[test]
    fn token_objects_and_missing_keys_are_handled() {
        let defs = vec![Def {
            key: "bos_token".into(),
            vtype: "text".into(),
            hf_keys: vec!["bos_token".into()],
        }];
        let f = flat(json!({"bos_token": {"content": "<s>", "lstrip": false}}));
        let o = generic(&defs, &f, Raw::TokCfg, "config", "hf_config");
        assert_eq!(o[0].value, json!("<s>"));
        assert!(generic(&defs, &flat(json!({})), Raw::TokCfg, "config", "hf_config").is_empty());
    }

    #[test]
    fn dense_model_without_layer_types_is_all_full_attention() {
        let o = derived(
            &flat(
                json!({"num_hidden_layers": 32, "num_attention_heads": 32, "num_key_value_heads": 8, "hidden_size": 4096,
                                      "rms_norm_eps": 1e-5, "architectures": ["LlamaForCausalLM"]}),
            ),
            None,
        );
        assert_eq!(get(&o, "layer_pattern"), Some(&json!("32 full attention")));
        assert_eq!(get(&o, "norm_type"), Some(&json!("RMSNorm")));
        assert_eq!(get(&o, "gqa_group_size"), Some(&json!(4)));
        assert_eq!(get(&o, "is_multimodal"), Some(&json!(false)));
    }
}
