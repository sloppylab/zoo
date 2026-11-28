//! Specs read from the repository's small files and file listing: tokenizer_config, chat template, the file tree,
//! `model.safetensors.index.json`, the HF API payloads. Pure: JSON in, `Out` rows out.

use serde_json::{Value, json};

use super::{Out, Raw};

/// Everything the stored small files can say about one repository.
#[derive(Default)]
pub struct Files<'a> {
    pub tok_cfg: Option<&'a Value>,
    pub chat_template_text: Option<&'a str>,
    pub tree: Option<&'a Value>,
    pub info: Option<&'a Value>,
    pub full: Option<&'a Value>,
    pub index: Option<&'a Value>,
    pub tok_summary: Option<&'a Value>,
}

const WEIGHT_EXT: [(&str, &str); 11] = [
    (".safetensors", "safetensors"),
    (".gguf", "gguf"),
    (".bin", "pytorch"),
    (".pt", "pytorch"),
    (".pth", "pytorch"),
    (".onnx", "onnx"),
    (".h5", "keras"),
    (".msgpack", "flax"),
    (".ckpt", "checkpoint"),
    (".tflite", "tflite"),
    (".mlmodel", "coreml"),
];

fn tree_files(tree: &Value) -> Vec<(String, i64)> {
    tree.as_array()
        .map(|a| {
            a.iter()
                .filter(|f| f.get("type").and_then(Value::as_str).unwrap_or("file") == "file")
                .filter_map(|f| {
                    Some((
                        f.get("path")?.as_str()?.to_string(),
                        f.get("size").and_then(Value::as_i64).unwrap_or(0),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Weight format of a repository path; auxiliary `.bin` (training args, optimizer) are not weights.
fn weight_format(path: &str) -> Option<&'static str> {
    let base = path.rsplit('/').next().unwrap_or(path);
    if base.ends_with(".bin") && !(base.contains("model") || base.contains("pytorch") || base.contains("weights")) {
        return None;
    }
    WEIGHT_EXT.iter().find(|(e, _)| base.ends_with(e)).map(|(_, f)| *f)
}

pub fn chat_template_style(t: &str) -> &'static str {
    if t.contains("<|im_start|>") {
        "chatml"
    } else if t.contains("<|start_header_id|>") {
        "llama3"
    } else if t.contains("<start_of_turn>") {
        "gemma"
    } else if t.contains("[INST]") {
        "inst (Llama 2 / Mistral)"
    } else if t.contains("<｜User｜>") || t.contains("<｜begin▁of▁sentence｜>") {
        "deepseek"
    } else if t.contains("<|user|>") || t.contains("<|assistant|>") {
        "role tags (Zephyr / Phi)"
    } else {
        "other"
    }
}

fn template_text(f: &Files) -> Option<String> {
    if let Some(t) = f.chat_template_text {
        return Some(t.to_string());
    }
    match f.tok_cfg?.get("chat_template")? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(
            a.iter()
                .filter_map(|x| x.get("template").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

pub fn derive(f: &Files) -> Vec<Out> {
    let mut out = Vec::new();
    let tree = f.tree.map(tree_files);
    let names: Vec<&str> = tree.iter().flatten().map(|(p, _)| p.as_str()).collect();
    let has = |n: &str| names.contains(&n);

    if let Some(t) = f.tok_cfg {
        let dec = t.get("added_tokens_decoder").and_then(Value::as_object);
        if let Some(d) = dec {
            out.push(Out::new(
                "added_tokens_count",
                json!(d.len()),
                None,
                "config",
                "hf_config",
                Raw::TokCfg,
                0.95,
            ));
            let sp = d
                .values()
                .filter(|v| v.get("special").and_then(Value::as_bool) == Some(true))
                .count();
            out.push(Out::new(
                "special_tokens_count",
                json!(sp),
                None,
                "config",
                "hf_config",
                Raw::TokCfg,
                0.95,
            ));
        }
        if let Some(m) = t.get("model_max_length").and_then(Value::as_f64).filter(|m| *m < 1e12) {
            out.push(Out::new(
                "model_max_length",
                json!(m as i64),
                None,
                "config",
                "hf_config",
                Raw::TokCfg,
                0.9,
            ));
        }
    }
    let tpl = template_text(f);
    if let Some(t) = &tpl {
        out.push(Out::new(
            "has_chat_template",
            json!(true),
            None,
            "config",
            "hf_config",
            Raw::TokCfg,
            0.95,
        ));
        out.push(Out::new(
            "chat_template_chars",
            json!(t.chars().count()),
            None,
            "config",
            "hf_config",
            Raw::TokCfg,
            0.95,
        ));
        out.push(Out::new(
            "chat_template_style",
            json!(chat_template_style(t)),
            None,
            "config",
            "hf_config",
            Raw::TokCfg,
            0.8,
        ));
    } else if has("chat_template.jinja") || has("chat_template.json") {
        out.push(Out::new(
            "has_chat_template",
            json!(true),
            None,
            "config",
            "hf_config",
            Raw::Tree,
            0.9,
        ));
    } else if f.tok_cfg.is_some() && f.tree.is_some() {
        out.push(Out::new(
            "has_chat_template",
            json!(false),
            None,
            "config",
            "hf_config",
            Raw::TokCfg,
            0.8,
        ));
    }

    // tokenizer kind: the summary of tokenizer.json (wifi, --big) is exact; otherwise the files give it away.
    let tok_class = f
        .tok_cfg
        .and_then(|t| t.get("tokenizer_class"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(s) = f.tok_summary {
        if let Some(ty) = s.get("model_type").and_then(Value::as_str) {
            let byte_level = s.get("byte_level").and_then(Value::as_bool) == Some(true);
            let label = if ty == "BPE" && byte_level {
                "BPE (byte-level)".to_string()
            } else {
                ty.to_string()
            };
            out.push(Out::new(
                "tokenizer_type",
                json!(label),
                None,
                "file_header",
                "file_header",
                Raw::TokSummary,
                0.98,
            ));
        }
        if let Some(b) = s.get("byte_fallback").and_then(Value::as_bool) {
            out.push(Out::new(
                "byte_fallback",
                json!(b),
                None,
                "file_header",
                "file_header",
                Raw::TokSummary,
                0.98,
            ));
        }
    } else if tree.is_some() {
        let tk = if names.iter().any(|p| p.ends_with(".tiktoken")) || tok_class.to_lowercase().contains("tiktoken") {
            Some("tiktoken")
        } else if has("tokenizer.model") || has("spiece.model") || has("sentencepiece.bpe.model") {
            Some("SentencePiece")
        } else if has("merges.txt") {
            Some("BPE")
        } else if has("vocab.txt") {
            Some("WordPiece")
        } else {
            None
        };
        if let Some(tk) = tk {
            out.push(Out::new(
                "tokenizer_type",
                json!(tk),
                None,
                "config",
                "hf_config",
                Raw::Tree,
                0.85,
            ));
        }
    }
    if let Some(files) = &tree {
        let tok_bytes: i64 = files
            .iter()
            .filter(|(p, _)| {
                matches!(
                    p.as_str(),
                    "tokenizer.json" | "tokenizer.model" | "vocab.json" | "merges.txt" | "vocab.txt" | "spiece.model"
                ) || p.ends_with(".tiktoken")
            })
            .map(|(_, s)| *s)
            .sum();
        if tok_bytes > 0 {
            out.push(Out::new(
                "tokenizer_files_bytes",
                json!(tok_bytes),
                None,
                "api",
                "hf_config",
                Raw::Tree,
                0.95,
            ));
        }
        // weights: the dominant format's files only (a repo may carry safetensors and a .bin copy, or many gguf quants)
        let mut by_fmt: Vec<(&str, i64, usize)> = Vec::new();
        let sharded = files
            .iter()
            .any(|(p, _)| p.ends_with(".safetensors") && !p.starts_with("consolidated"));
        for (p, s) in files {
            // a `consolidated*.safetensors` next to the sharded files is a second copy of the same weights
            if sharded && p.starts_with("consolidated") {
                continue;
            }
            if let Some(fm) = weight_format(p) {
                match by_fmt.iter_mut().find(|x| x.0 == fm) {
                    Some(x) => {
                        x.1 += s;
                        x.2 += 1;
                    }
                    None => by_fmt.push((fm, *s, 1)),
                }
            }
        }
        if !by_fmt.is_empty() {
            out.push(Out::new(
                "weight_formats",
                json!(by_fmt.iter().map(|x| x.0).collect::<Vec<_>>()),
                None,
                "api",
                "hf_config",
                Raw::Tree,
                0.95,
            ));
            let main = by_fmt
                .iter()
                .find(|x| x.0 == "safetensors")
                .or_else(|| by_fmt.iter().find(|x| x.0 == "pytorch"))
                .unwrap_or(&by_fmt[0]);
            if main.0 != "gguf" {
                out.push(Out::new(
                    "weights_total_bytes",
                    json!(main.1),
                    None,
                    "api",
                    "hf_config",
                    Raw::Tree,
                    0.95,
                ));
                out.push(Out::new(
                    "shard_count",
                    json!(main.2),
                    None,
                    "api",
                    "hf_config",
                    Raw::Tree,
                    0.95,
                ));
            }
        }
        let gguf =
            by_fmt.iter().any(|x| x.0 == "gguf") || f.full.and_then(|x| x.get("gguf")).is_some_and(|g| !g.is_null());
        out.push(Out::new(
            "has_gguf",
            json!(gguf),
            None,
            "api",
            "hf_config",
            Raw::Tree,
            0.9,
        ));
    }
    if let Some(m) = f.index.and_then(|i| i.get("weight_map")).and_then(Value::as_object) {
        out.push(Out::new(
            "tensor_count",
            json!(m.len()),
            None,
            "config",
            "hf_config",
            Raw::Index,
            0.95,
        ));
    }
    if let Some(p) = f
        .info
        .and_then(|i| i.pointer("/safetensors/parameters"))
        .and_then(Value::as_object)
    {
        out.push(Out::new(
            "param_dtype_breakdown",
            json!(p),
            None,
            "api",
            "hf_config",
            Raw::Info,
            0.95,
        ));
        let sum: i64 = p.values().filter_map(Value::as_i64).sum();
        if sum > 0 {
            out.push(Out::new(
                "params_total",
                json!(sum),
                Some(json!(p)),
                "api",
                "hf_config",
                Raw::Info,
                0.9,
            ));
        }
    }
    let src = f.full.or(f.info);
    if let Some(x) = src {
        let s = |k: &str| x.get(k).and_then(Value::as_str).map(str::to_string);
        for (key, v) in [
            ("revision", s("sha")),
            ("library_name", s("library_name")),
            ("pipeline_tag", s("pipeline_tag")),
        ] {
            if let Some(v) = v {
                out.push(Out::new(key, json!(v), None, "api", "hf_config", Raw::InfoFull, 0.95));
            }
        }
        if let Some(b) = x.pointer("/cardData/base_model") {
            let t = match b {
                Value::String(s) => Some(s.clone()),
                Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")),
                _ => None,
            };
            if let Some(t) = t.filter(|t| !t.is_empty()) {
                out.push(Out::new(
                    "base_model",
                    json!(t),
                    None,
                    "api",
                    "hf_config",
                    Raw::InfoFull,
                    0.95,
                ));
            }
        }
        if let Some(g) = x.get("gated") {
            out.push(Out::new(
                "gated",
                json!(!matches!(g, Value::Bool(false) | Value::Null)),
                Some(g.clone()),
                "api",
                "hf_config",
                Raw::InfoFull,
                0.95,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
        o.iter().find(|x| x.key == k).map(|x| &x.value)
    }

    #[test]
    fn qwen_like_repo_gives_tokenizer_template_and_weights() {
        let tok = json!({"added_tokens_decoder": {"1": {"content": "<a>", "special": true}, "2": {"content": "x", "special": false}},
                         "model_max_length": 1e30, "chat_template": "{{ '<|im_start|>' }}"});
        let tree = json!([{"path": "merges.txt", "size": 100, "type": "file"}, {"path": "tokenizer.json", "size": 900, "type": "file"},
                          {"path": "model-1.safetensors", "size": 10, "type": "file"}, {"path": "model-2.safetensors", "size": 20, "type": "file"},
                          {"path": "training_args.bin", "size": 5, "type": "file"}]);
        let info = json!({"safetensors": {"parameters": {"BF16": 30}, "total": 7}});
        let o = derive(&Files {
            tok_cfg: Some(&tok),
            tree: Some(&tree),
            info: Some(&info),
            ..Default::default()
        });
        assert_eq!(get(&o, "added_tokens_count"), Some(&json!(2)));
        assert_eq!(get(&o, "special_tokens_count"), Some(&json!(1)));
        assert_eq!(get(&o, "model_max_length"), None);
        assert_eq!(get(&o, "chat_template_style"), Some(&json!("chatml")));
        assert_eq!(get(&o, "tokenizer_type"), Some(&json!("BPE")));
        assert_eq!(get(&o, "tokenizer_files_bytes"), Some(&json!(1000)));
        assert_eq!(get(&o, "weights_total_bytes"), Some(&json!(30)));
        assert_eq!(get(&o, "shard_count"), Some(&json!(2)));
        assert_eq!(get(&o, "weight_formats"), Some(&json!(["safetensors"])));
        assert_eq!(
            get(&o, "params_total"),
            Some(&json!(30)),
            "sum of dtype counts, not the unreliable HF total"
        );
    }

    #[test]
    fn missing_template_is_false_only_when_both_files_were_seen() {
        let tok = json!({"added_tokens_decoder": {}});
        let tree = json!([{"path": "config.json", "size": 1, "type": "file"}]);
        assert_eq!(
            get(
                &derive(&Files {
                    tok_cfg: Some(&tok),
                    tree: Some(&tree),
                    ..Default::default()
                }),
                "has_chat_template"
            ),
            Some(&json!(false))
        );
        assert_eq!(
            get(
                &derive(&Files {
                    tok_cfg: Some(&tok),
                    ..Default::default()
                }),
                "has_chat_template"
            ),
            None
        );
        let tree2 = json!([{"path": "chat_template.jinja", "size": 1, "type": "file"}]);
        assert_eq!(
            get(
                &derive(&Files {
                    tok_cfg: Some(&tok),
                    tree: Some(&tree2),
                    ..Default::default()
                }),
                "has_chat_template"
            ),
            Some(&json!(true))
        );
    }

    #[test]
    fn tokenizer_json_summary_is_exact() {
        let s = json!({"model_type": "BPE", "byte_level": true, "byte_fallback": false});
        let o = derive(&Files {
            tok_summary: Some(&s),
            ..Default::default()
        });
        assert_eq!(get(&o, "tokenizer_type"), Some(&json!("BPE (byte-level)")));
        assert_eq!(get(&o, "byte_fallback"), Some(&json!(false)));
    }
}
