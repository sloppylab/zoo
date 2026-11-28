//! Specs of hosted models, read from the stored OpenRouter model entry.

use serde_json::{Value, json};

use super::{Out, Raw};

/// `entry` is one element of OpenRouter's `data` array.
pub fn derive(entry: &Value) -> Vec<Out> {
    let mut out = Vec::new();
    let mut put = |key: &str, v: Value, conf: f64| out.push(Out::new(key, v, None, "api", "openrouter", Raw::Or, conf));
    if let Some(c) = entry
        .pointer("/top_provider/context_length")
        .and_then(Value::as_i64)
        .or_else(|| entry.get("context_length").and_then(Value::as_i64))
    {
        put("api_context_length", json!(c), 0.9);
    }
    if let Some(m) = entry
        .pointer("/top_provider/max_completion_tokens")
        .and_then(Value::as_i64)
    {
        put("api_max_output_tokens", json!(m), 0.9);
    }
    if let Some(p) = entry.get("supported_parameters").and_then(Value::as_array) {
        let names: Vec<&str> = p.iter().filter_map(Value::as_str).collect();
        let has = |k: &str| names.contains(&k);
        put("api_supported_parameters", json!(names), 0.9);
        put("api_supports_tools", json!(has("tools")), 0.9);
        put(
            "api_supports_structured_outputs",
            json!(has("structured_outputs") || has("response_format")),
            0.9,
        );
        put(
            "api_supports_reasoning",
            json!(has("reasoning") || has("include_reasoning") || entry.get("reasoning").is_some_and(|r| !r.is_null())),
            0.8,
        );
    }
    if let Some(a) = entry.get("architecture") {
        for (key, path) in [
            ("input_modalities", "input_modalities"),
            ("output_modalities", "output_modalities"),
        ] {
            if let Some(v) = a.get(path).filter(|v| v.is_array()) {
                put(key, v.clone(), 0.9);
            }
        }
        if let Some(t) = a.get("tokenizer").and_then(Value::as_str) {
            put("api_tokenizer_family", json!(t), 0.9);
        }
    }
    if let Some(d) = entry
        .get("description")
        .and_then(Value::as_str)
        .filter(|d| !d.is_empty())
    {
        put("description", json!(d), 0.7);
    }
    if let Some(k) = entry
        .get("knowledge_cutoff")
        .and_then(Value::as_str)
        .filter(|d| !d.is_empty())
    {
        put("knowledge_cutoff", json!(k), 0.8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openrouter_entry_gives_limits_features_and_modalities() {
        let e = json!({"top_provider": {"context_length": 131072, "max_completion_tokens": 32768},
            "supported_parameters": ["tools", "response_format", "reasoning"],
            "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"], "tokenizer": "Other"}});
        let o = derive(&e);
        let g = |k: &str| o.iter().find(|x| x.key == k).map(|x| x.value.clone());
        assert_eq!(g("api_max_output_tokens"), Some(json!(32768)));
        assert_eq!(g("api_supports_tools"), Some(json!(true)));
        assert_eq!(g("api_supports_structured_outputs"), Some(json!(true)));
        assert_eq!(g("input_modalities"), Some(json!(["text", "image"])));
        assert_eq!(g("knowledge_cutoff"), None);
    }
}
