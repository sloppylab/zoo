//! Specs read from the repository's small files and file listing: tokenizer_config, chat template, the file tree,
//! `model.safetensors.index.json`, the HF API payloads. Pure: JSON in, `Out` rows out.

use serde_json::{Value, json};

use super::{Out, Raw, tokstats};
use sha2::{Digest, Sha256};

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
    /// Repository id (left out of its own lineage comparison).
    pub repo: &'a str,
    pub config: Option<&'a Value>,
    /// MinHash signatures of the stored tokenizers.
    pub known_tokenizers: &'a [Known],
    /// `#gguf.summary` (see `gguf::summarize`), when a header range was stored.
    pub gguf_summary: Option<&'a Value>,
}

/// A stored tokenizer's vocabulary signature.
pub struct Known {
    pub repo: String,
    pub sig: Vec<u32>,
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
    tokenizer_details(f, &mut out);
    template_markers(tpl.as_deref(), &mut out);
    quantization(f, &mut out);
    hashes(f, &mut out);
    gguf_fields(f, &mut out);
    out
}

fn push(out: &mut Vec<Out>, key: &str, v: Value, raw: Raw, method: &'static str, source: &'static str, conf: f64) {
    out.push(Out::new(key, v, None, method, source, raw, conf));
}

/// Items 27-29, 31: from the tokenizer.json summary (`tokstats::analyze`); summaries stored before version 2 lack these keys.
fn tokenizer_details(f: &Files, out: &mut Vec<Out>) {
    let Some(s) = f.tok_summary else { return };
    let fh =
        |out: &mut Vec<Out>, k: &str, v: Value| push(out, k, v, Raw::TokSummary, "file_header", "file_header", 0.95);
    let calc =
        |out: &mut Vec<Out>, k: &str, v: Value, conf: f64| push(out, k, v, Raw::TokSummary, "calc", "calc", conf);
    let mut max_digit: i64 = 0;
    if let Some(vs) = s.get("vocab_stats") {
        if let Some(sc) = vs
            .get("scripts")
            .filter(|x| x.as_object().is_some_and(|o| !o.is_empty()))
        {
            fh(out, "vocab_script_shares", sc.clone());
        }
        let n = vs.get("n").and_then(Value::as_f64).unwrap_or(0.0);
        if n > 0.0
            && let Some(c) = vs.get("code_like").and_then(Value::as_f64)
        {
            // 0.6: keyword / bracket heuristic
            calc(out, "vocab_code_share", json!((c / n * 10000.0).round() / 10000.0), 0.6);
        }
        for (key, k) in [
            ("vocab_digit_tokens", "digit_tokens"),
            ("vocab_whitespace_tokens", "whitespace_tokens"),
            ("vocab_indent_tokens", "indent_tokens"),
        ] {
            if let Some(v) = vs.get(k).filter(|v| v.is_i64() || v.is_u64()) {
                fh(out, key, v.clone());
            }
        }
        max_digit = vs.get("max_digit_len").and_then(Value::as_i64).unwrap_or(0);
    }
    if let Some(p) = s.get("pretok") {
        let style = tokstats::pretok_style(p);
        fh(out, "pretokenizer_style", json!(style));
        let regex = p
            .get("regex")
            .and_then(Value::as_array)
            .filter(|r| !r.is_empty())
            .map(|r| r.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"));
        if let Some(r) = regex {
            fh(out, "pretokenizer_regex", json!(r));
        }
        if s.get("vocab_stats").is_some() || style != "none" {
            fh(out, "digit_splitting", json!(tokstats::digit_splitting(p, max_digit)));
        }
    }
    if let Some(t) = s.get("tokens_per_word").filter(|t| t.is_object()) {
        // 0.7: short built-in reference sentences, whitespace words, BPE only
        calc(out, "tokens_per_word", t.clone(), 0.7);
        if let Some(en) = t.get("en") {
            calc(out, "tokens_per_word_en", en.clone(), 0.7);
        }
    }
    // lineage: closest other stored vocabulary by estimated Jaccard
    let sig: Option<Vec<u32>> = s.get("minhash").and_then(|m| serde_json::from_value(m.clone()).ok());
    if let Some(sig) = sig.filter(|g| g.len() == tokstats::MINHASH_K) {
        let best = f
            .known_tokenizers
            .iter()
            .filter(|k| k.repo != f.repo)
            .filter_map(|k| tokstats::jaccard(&sig, &k.sig).map(|j| (j, k.repo.as_str())))
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(a.1)));
        if let Some((j, repo)) = best {
            calc(out, "tokenizer_closest_repo", json!(repo), 0.8);
            calc(
                out,
                "tokenizer_closest_jaccard",
                json!((j * 1000.0).round() / 1000.0),
                0.8,
            );
            let fam = if j >= 0.5 {
                tokstats::family_of(repo)
            } else {
                "distinct".to_string()
            };
            calc(out, "tokenizer_family", json!(fam), 0.8);
        }
    }
}

/// Item 30: tool-call and reasoning markers, system-prompt support, from the chat template text.
fn template_markers(tpl: Option<&str>, out: &mut Vec<Out>) {
    let Some(t) = tpl else { return };
    let mut put = |k: &str, v: Value| push(out, k, v, Raw::TokCfg, "config", "hf_config", 0.8);
    const TOOL_FORMATS: [(&str, &str); 8] = [
        ("<tool_call>", "<tool_call> JSON tags (Hermes/Qwen)"),
        ("[TOOL_CALLS]", "[TOOL_CALLS] (Mistral)"),
        ("<|python_tag|>", "<|python_tag|> (Llama 3.1)"),
        ("<function=", "<function=name> (Llama 3.x)"),
        ("<｜tool▁calls▁begin｜>", "tool▁calls tags (DeepSeek)"),
        ("<|tool_call_begin|>", "<|tool_call_begin|> (Kimi)"),
        ("<start_function_call>", "<start_function_call> (Gemma)"),
        ("tool_calls", "OpenAI-style tool_calls"),
    ];
    let fmt = TOOL_FORMATS.iter().find(|(m, _)| t.contains(*m)).map(|(_, n)| *n);
    let tools = t.contains("tools") && (fmt.is_some() || t.contains("function_call") || t.contains("tool_call"));
    put("chat_tool_calling", json!(tools));
    if let Some(n) = fmt.filter(|_| tools) {
        put("chat_tool_format", json!(n));
    }
    let mut r: Vec<&str> = Vec::new();
    for (m, n) in [
        ("<think>", "<think>"),
        ("<|thinking|>", "<|thinking|>"),
        ("<|channel|>analysis", "harmony analysis channel"),
        ("reasoning_content", "reasoning_content field"),
        ("enable_thinking", "enable_thinking switch"),
    ] {
        if t.contains(m) {
            r.push(n);
        }
    }
    put(
        "chat_reasoning_markers",
        json!(if r.is_empty() { "none".to_string() } else { r.join(", ") }),
    );
    let sys = if t.contains("System role not supported") {
        "unsupported"
    } else if t.contains("system") || t.contains("SYSTEM_PROMPT") {
        "native"
    } else {
        "none"
    };
    put("chat_system_prompt", json!(sys));
}

/// Item 33: quantization method, bits, group size and FP8 block from `config.quantization_config` where the generic
/// key map finds nothing (AWQ `w_bit`, bitsandbytes `load_in_4bit`, compressed-tensors `config_groups`), plus a one-line scheme.
fn quantization(f: &Files, out: &mut Vec<Out>) {
    let Some(q) = f.config.and_then(|c| {
        c.get("quantization_config")
            .or_else(|| c.pointer("/text_config/quantization_config"))
    }) else {
        return;
    };
    let mut put = |k: &str, v: Value, conf: f64| push(out, k, v, Raw::Config, "config", "hf_config", conf);
    let num = |k: &str| q.get(k).and_then(Value::as_i64);
    let grp = q
        .get("config_groups")
        .and_then(Value::as_object)
        .and_then(|o| o.values().next().and_then(|g| g.get("weights")));
    let method = q
        .get("quant_method")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            (q.get("load_in_4bit").is_some() || q.get("load_in_8bit").is_some()).then(|| "bitsandbytes".to_string())
        });
    if q.get("quant_method").is_none()
        && let Some(m) = &method
    {
        put("quant_method", json!(m), 0.9);
    }
    let flag = |k: &str| q.get(k).and_then(Value::as_bool);
    let bits = num("bits")
        .or(num("w_bit"))
        .or(grp.and_then(|g| g.get("num_bits")).and_then(Value::as_i64))
        .or_else(|| match (flag("load_in_4bit"), flag("load_in_8bit")) {
            (Some(true), _) => Some(4),
            (_, Some(true)) => Some(8),
            _ => None,
        })
        .or(match method.as_deref() {
            Some("fp8") => Some(8),
            Some("mxfp4") => Some(4),
            _ => None,
        });
    if let Some(b) = bits
        && q.get("bits").is_none()
    {
        put("quant_bits", json!(b as f64), 0.9);
    }
    let group = num("group_size")
        .or_else(|| num("q_group_size"))
        .or_else(|| grp.and_then(|g| g.get("group_size")).and_then(Value::as_i64))
        .filter(|g| *g > 0);
    if let Some(g) = group
        && q.get("group_size").is_none()
    {
        put("quant_group_size", json!(g), 0.9);
    }
    let block = q.get("weight_block_size").and_then(Value::as_array).map(|b| {
        b.iter()
            .map(|x| x.as_i64().map_or_else(|| "?".to_string(), |n| n.to_string()))
            .collect::<Vec<_>>()
            .join("x")
    });
    let mut scheme = method.unwrap_or_else(|| "unknown".into());
    if let Some(b) = bits {
        scheme += &format!(" {b}-bit");
    }
    if let Some(g) = group {
        scheme += &format!(" group {g}");
    }
    if let Some(b) = block {
        scheme += &format!(" block {b}");
    }
    if let Some(t) = q.get("bnb_4bit_quant_type").and_then(Value::as_str) {
        scheme += &format!(" {t}");
    }
    if flag("bnb_4bit_use_double_quant") == Some(true) {
        scheme += " double-quant";
    }
    put("quant_scheme", json!(scheme), 0.9);
}

fn sha_of(lines: &mut [String]) -> String {
    lines.sort();
    let mut h = Sha256::new();
    for l in lines.iter() {
        h.update(l.as_bytes());
        h.update(b"\n");
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
}

/// Item 35: file hashes from the stored tree (LFS sha256) to spot re-uploads and duplicates.
/// `weights_fingerprint` is equal for two repositories exactly when their weight files are byte-identical.
fn hashes(f: &Files, out: &mut Vec<Out>) {
    let Some(tree) = f.tree.and_then(Value::as_array) else {
        return;
    };
    let mut weights: Vec<(String, Option<String>, i64)> = Vec::new();
    let mut tok: Vec<String> = Vec::new();
    for e in tree
        .iter()
        .filter(|e| e.get("type").and_then(Value::as_str).unwrap_or("file") == "file")
    {
        let Some(path) = e.get("path").and_then(Value::as_str) else {
            continue;
        };
        let lfs = e.pointer("/lfs/oid").and_then(Value::as_str).map(str::to_string);
        let size = e.get("size").and_then(Value::as_i64).unwrap_or(0);
        if weight_format(path).is_some() {
            weights.push((path.to_string(), lfs.clone(), size));
        }
        let is_tok = matches!(
            path,
            "tokenizer.json" | "tokenizer.model" | "vocab.json" | "merges.txt" | "vocab.txt" | "spiece.model"
        ) || path.ends_with(".tiktoken");
        if let (true, Some(h)) = (
            is_tok,
            lfs.or_else(|| e.get("oid").and_then(Value::as_str).map(str::to_string)),
        ) {
            tok.push(format!("{path}:{h}"));
        }
    }
    // a content sha256 exists only for LFS files: a repo whose weights lack it is not fingerprinted
    if !weights.is_empty() && weights.iter().all(|w| w.1.is_some()) {
        let map: serde_json::Map<String, Value> = weights
            .iter()
            .filter_map(|(p, h, _)| Some((p.clone(), json!(h.as_ref()?))))
            .collect();
        push(
            out,
            "weight_file_hashes",
            Value::Object(map),
            Raw::Tree,
            "api",
            "hf_config",
            0.95,
        );
        let mut lines: Vec<String> = weights
            .iter()
            .map(|(_, h, s)| format!("{}:{s}", h.as_deref().unwrap_or("")))
            .collect();
        push(
            out,
            "weights_fingerprint",
            json!(sha_of(&mut lines)),
            Raw::Tree,
            "calc",
            "calc",
            0.95,
        );
    }
    if !tok.is_empty() {
        push(
            out,
            "tokenizer_fingerprint",
            json!(sha_of(&mut tok)),
            Raw::Tree,
            "calc",
            "calc",
            0.9,
        );
    }
}

/// Item 34: GGUF facts. The HF API's `gguf` block is stored for every GGUF repository; per-tensor types and the embedded
/// tokenizer come from a parsed header range (`gguf::summarize`) when one was stored as `#gguf.summary`.
fn gguf_fields(f: &Files, out: &mut Vec<Out>) {
    if let Some(g) = f.full.and_then(|x| x.get("gguf")).filter(|g| g.is_object()) {
        if let Some(a) = g.get("architecture").and_then(Value::as_str) {
            push(
                out,
                "gguf_architecture",
                json!(a),
                Raw::InfoFull,
                "api",
                "hf_config",
                0.95,
            );
        }
        if g.get("chat_template").and_then(Value::as_str).is_some() {
            push(
                out,
                "gguf_embedded_template",
                json!(true),
                Raw::InfoFull,
                "api",
                "hf_config",
                0.95,
            );
        }
    }
    if let Some(s) = f.gguf_summary {
        let fh = |out: &mut Vec<Out>, k: &str, v: Value| push(out, k, v, Raw::Gguf, "file_header", "file_header", 0.98);
        if let Some(t) = s
            .get("tensor_types")
            .filter(|t| t.as_object().is_some_and(|o| !o.is_empty()))
        {
            fh(out, "gguf_tensor_types", t.clone());
        }
        if let Some(a) = s.get("architecture").and_then(Value::as_str) {
            fh(out, "gguf_architecture", json!(a));
        }
        if let Some(t) = s.get("tokenizer_model").and_then(Value::as_str) {
            fh(out, "gguf_tokenizer_model", json!(t));
        }
        if let Some(b) = s.get("has_chat_template").and_then(Value::as_bool) {
            fh(out, "gguf_embedded_template", json!(b));
        }
        if let Some(t) = s.get("file_type").and_then(Value::as_i64) {
            fh(out, "gguf_file_type", json!(t));
        }
    }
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

    #[test]
    fn template_markers_name_tool_format_reasoning_and_system_support() {
        let mut o = Vec::new();
        template_markers(
            Some("{% for t in tools %}{{ t }}{% endfor %}[TOOL_CALLS] {{ enable_thinking }}"),
            &mut o,
        );
        assert_eq!(get(&o, "chat_tool_calling"), Some(&json!(true)));
        assert_eq!(get(&o, "chat_tool_format"), Some(&json!("[TOOL_CALLS] (Mistral)")));
        assert_eq!(
            get(&o, "chat_reasoning_markers"),
            Some(&json!("enable_thinking switch"))
        );
        assert_eq!(get(&o, "chat_system_prompt"), Some(&json!("none")));
        let mut o = Vec::new();
        template_markers(Some("{{ raise_exception('System role not supported') }}"), &mut o);
        assert_eq!(get(&o, "chat_tool_calling"), Some(&json!(false)));
        assert_eq!(get(&o, "chat_system_prompt"), Some(&json!("unsupported")));
    }

    #[test]
    fn quantization_reads_awq_bnb_fp8_block_and_leaves_keys_the_generic_map_owns() {
        let awq = json!({"quantization_config": {"quant_method": "awq", "w_bit": 4, "q_group_size": 128}});
        let o = derive(&Files {
            config: Some(&awq),
            ..Default::default()
        });
        assert_eq!(get(&o, "quant_bits"), Some(&json!(4.0)));
        assert_eq!(get(&o, "quant_group_size"), Some(&json!(128)));
        assert_eq!(
            get(&o, "quant_method"),
            None,
            "present in the config: the generic map reads it"
        );
        assert_eq!(get(&o, "quant_scheme"), Some(&json!("awq 4-bit group 128")));
        let bnb = json!({"quantization_config": {"load_in_4bit": true, "bnb_4bit_quant_type": "nf4", "bnb_4bit_use_double_quant": true}});
        let o = derive(&Files {
            config: Some(&bnb),
            ..Default::default()
        });
        assert_eq!(get(&o, "quant_method"), Some(&json!("bitsandbytes")));
        assert_eq!(
            get(&o, "quant_scheme"),
            Some(&json!("bitsandbytes 4-bit nf4 double-quant"))
        );
        let fp8 = json!({"quantization_config": {"quant_method": "fp8", "weight_block_size": [128, 128]}});
        let o = derive(&Files {
            config: Some(&fp8),
            ..Default::default()
        });
        assert_eq!(get(&o, "quant_scheme"), Some(&json!("fp8 8-bit block 128x128")));
    }

    #[test]
    fn identical_lfs_weights_share_a_fingerprint_and_git_only_files_do_not() {
        let t = |oid: &str, name: &str| json!([{"path": name, "size": 10, "type": "file", "oid": "git", "lfs": {"oid": oid, "size": 10}}]);
        let (a, b, c) = (
            t("aa", "model.safetensors"),
            t("aa", "renamed.safetensors"),
            t("bb", "model.safetensors"),
        );
        let fp = |tree: &Value| {
            get(
                &derive(&Files {
                    tree: Some(tree),
                    ..Default::default()
                }),
                "weights_fingerprint",
            )
            .cloned()
        };
        assert!(fp(&a).is_some());
        assert_eq!(fp(&a), fp(&b), "a re-upload under another file name");
        assert_ne!(fp(&a), fp(&c));
        let plain = json!([{"path": "model.safetensors", "size": 10, "type": "file", "oid": "git"}]);
        assert_eq!(fp(&plain), None);
    }

    #[test]
    fn lineage_picks_the_closest_other_vocabulary_and_skips_itself() {
        let own = tokstats::minhash(
            (0..500)
                .map(|i| format!("t{i}"))
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str),
        );
        let near = tokstats::minhash(
            (10..510)
                .map(|i| format!("t{i}"))
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str),
        );
        let far = tokstats::minhash(
            (900..1400)
                .map(|i| format!("t{i}"))
                .collect::<Vec<_>>()
                .iter()
                .map(String::as_str),
        );
        let known = vec![
            Known {
                repo: "o/self".into(),
                sig: own.clone(),
            },
            Known {
                repo: "Qwen/Qwen3-8B".into(),
                sig: near,
            },
            Known {
                repo: "x/far".into(),
                sig: far,
            },
        ];
        let s = json!({"minhash": own});
        let o = derive(&Files {
            tok_summary: Some(&s),
            repo: "o/self",
            known_tokenizers: &known,
            ..Default::default()
        });
        assert_eq!(get(&o, "tokenizer_closest_repo"), Some(&json!("Qwen/Qwen3-8B")));
        assert_eq!(get(&o, "tokenizer_family"), Some(&json!("Qwen")));
    }

    #[test]
    fn gguf_block_of_the_hub_api_gives_architecture_and_template() {
        let full = json!({"gguf": {"architecture": "llama", "chat_template": "x", "total": 1}});
        let o = derive(&Files {
            full: Some(&full),
            ..Default::default()
        });
        assert_eq!(get(&o, "gguf_architecture"), Some(&json!("llama")));
        assert_eq!(get(&o, "gguf_embedded_template"), Some(&json!(true)));
    }
}
