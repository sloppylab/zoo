//! Provenance of a repository, read from small files (issue #1 section D, items 66-68, 73, 74 and the GGUF half of 69):
//! training artifacts and logs, config leaks (`_name_or_path`, `auto_map`), identity claims in chat templates, GGUF
//! quantizer metadata, template sanity and the LICENSE file audit. Pure: JSON / text in, `Out` rows out.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{Out, Raw};

#[path = "provenance_identity.rs"]
mod identity;
#[path = "provenance_license.rs"]
mod licence;
#[cfg(test)]
#[path = "provenance_tests.rs"]
mod tests;

/// Everything the stored small files can say about one repository's provenance.
#[derive(Default)]
pub struct Prov<'a> {
    pub repo: &'a str,
    pub config: Option<&'a Value>,
    pub tok_cfg: Option<&'a Value>,
    pub chat_template_text: Option<&'a str>,
    pub tree: Option<&'a Value>,
    /// `#model_info` / `#model_info_full`: the card license tag is the fallback for `declared_license`.
    pub info: Option<&'a Value>,
    pub full: Option<&'a Value>,
    pub gguf_summary: Option<&'a Value>,
    /// `#trainer_state.json`
    pub trainer_state: Option<&'a Value>,
    /// `#all_results.json` (or `train_results.json`)
    pub all_results: Option<&'a Value>,
    /// `#adapter_config.json`
    pub adapter_config: Option<&'a Value>,
    /// Contents of LICENSE / LICENSE.md / LICENSE.txt
    pub license_text: Option<&'a str>,
    /// The card's license tag, e.g. `apache-2.0`.
    pub declared_license: Option<&'a str>,
}

fn put(out: &mut Vec<Out>, key: &str, v: Value, raw: Raw, method: &'static str, conf: f64) {
    out.push(Out::new(key, v, None, method, "hf_config", raw, conf));
}

pub fn derive(p: &Prov) -> Vec<Out> {
    let mut out = Vec::new();
    if let Some(t) = p.tree {
        from_tree(t, &mut out);
    }
    if let Some(t) = p.trainer_state {
        from_trainer(t, &mut out);
    }
    if let Some(r) = p.all_results {
        from_results(r, &mut out);
    }
    if let Some(a) = p.adapter_config {
        from_adapter(a, &mut out);
    }
    from_config(p, &mut out);
    if let Some(s) = p.gguf_summary {
        from_gguf(s, &mut out);
    }
    identity::derive(p, &mut out);
    identity::sanity(p, &mut out);
    licence::derive(p, &mut out);
    out
}

/// Chat templates of the repository: the `.jinja` file and/or `tokenizer_config.chat_template`.
fn templates(p: &Prov) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(t) = p.chat_template_text {
        v.push(t.to_string());
    }
    match p.tok_cfg.and_then(|t| t.get("chat_template")) {
        Some(Value::String(s)) => v.push(s.clone()),
        Some(Value::Array(a)) => v.extend(
            a.iter()
                .filter_map(|x| x.get("template").and_then(Value::as_str))
                .map(String::from),
        ),
        _ => {}
    }
    let mut seen = BTreeSet::new();
    v.retain(|t| seen.insert(t.clone()));
    v
}

fn csv<I: IntoIterator<Item = String>>(it: I) -> String {
    it.into_iter().collect::<Vec<_>>().join(",")
}

// ---- 66: training artifacts ----

const ARTIFACTS: [&str; 9] = [
    "trainer_state.json",
    "training_args.bin",
    "all_results.json",
    "train_results.json",
    "eval_results.json",
    "adapter_config.json",
    "optimizer.pt",
    "scheduler.pt",
    "rng_state.pth",
];

fn from_tree(tree: &Value, out: &mut Vec<Out>) {
    let paths: Vec<&str> = tree
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("path")?.as_str())
        .collect();
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    let bases: Vec<String> = paths.iter().map(|p| base(p)).collect();
    let mut found: Vec<String> = ARTIFACTS
        .iter()
        .copied()
        .filter(|n| bases.iter().any(|b| b.as_str() == *n))
        .map(String::from)
        .collect();
    if bases.iter().any(|b| b.starts_with("events.out.tfevents")) {
        found.push("tensorboard".into());
    }
    let steps: BTreeSet<u64> = paths
        .iter()
        .copied()
        .flat_map(|p| p.split('/'))
        .filter_map(|c| c.strip_prefix("checkpoint-")?.parse::<u64>().ok())
        .collect();
    if !steps.is_empty() {
        found.push("checkpoints".into());
    }
    let shipped = bases.iter().any(|b| {
        matches!(b.as_str(), "optimizer.pt" | "scheduler.pt" | "optimizer.bin")
            || (b.starts_with("rng_state") && b.ends_with(".pth"))
    });
    if !found.is_empty() {
        put(
            out,
            "train_artifacts",
            json!(csv(found)),
            Raw::Tree,
            "file_header",
            0.95,
        );
    }
    put(
        out,
        "train_optimizer_state_shipped",
        json!(shipped),
        Raw::Tree,
        "file_header",
        0.95,
    );
    if let Some(max) = steps.last() {
        put(
            out,
            "train_checkpoints_count",
            json!(steps.len()),
            Raw::Tree,
            "file_header",
            0.95,
        );
        put(
            out,
            "train_checkpoint_max_step",
            json!(max),
            Raw::Tree,
            "file_header",
            0.95,
        );
    }
}

/// (peak position, schedule name, warmup step) of a learning-rate series given as (step, lr).
fn classify_lr(pts: &[(f64, f64)], max_steps: Option<f64>) -> Option<(&'static str, Option<f64>)> {
    const TOL: f64 = 0.03;
    if pts.len() < 4 {
        return None;
    }
    let peak = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    if peak <= 0.0 {
        return None;
    }
    let pi = pts.iter().position(|p| p.1 >= peak * 0.999)?;
    let warm = pi > 0 && pts[0].1 < 0.95 * peak;
    let warm_step = warm.then_some(pts[pi].0);
    let tail = &pts[pi..];
    let name = |plain: &'static str, with: &'static str| if warm { with } else { plain };
    if tail.iter().all(|p| (p.1 / peak - 1.0).abs() < 0.02) {
        return Some((name("constant", "warmup+constant"), warm_step));
    }
    let x0 = tail[0].0;
    let last = tail[tail.len() - 1].0;
    let end = max_steps.filter(|m| *m >= last).unwrap_or(last);
    let span = end - x0;
    if tail.len() < 3 || span <= 0.0 {
        return Some(("other", warm_step));
    }
    let n = tail.len() as f64;
    let (mut lin, mut cos) = (0.0, 0.0);
    for (x, y) in tail {
        let t = (x - x0) / span;
        let y = y / peak;
        lin += (y - (1.0 - t)).abs();
        cos += (y - 0.5 * (1.0 + (std::f64::consts::PI * t).cos())).abs();
    }
    let (lin, cos) = (lin / n, cos / n);
    let kind = if lin <= cos && lin <= TOL {
        name("linear", "warmup+linear")
    } else if cos <= TOL {
        name("cosine", "warmup+cosine")
    } else {
        "other"
    };
    Some((kind, warm_step))
}

fn from_trainer(t: &Value, out: &mut Vec<Out>) {
    let r = Raw::Trainer;
    let int = |k: &str| t.get(k).and_then(Value::as_i64);
    if let Some(v) = int("global_step") {
        put(out, "train_global_step", json!(v), r, "config", 0.95);
    }
    let max_steps = int("max_steps").filter(|m| *m > 0);
    if let Some(v) = max_steps {
        put(out, "train_max_steps", json!(v), r, "config", 0.95);
    }
    let epochs = t
        .get("num_train_epochs")
        .and_then(Value::as_f64)
        .or_else(|| t.get("epoch").and_then(Value::as_f64));
    if let Some(v) = epochs {
        put(out, "train_epochs", json!(v), r, "config", 0.9);
    }
    if let Some(v) = int("train_batch_size") {
        put(out, "train_batch_size", json!(v), r, "config", 0.95);
    }
    let hist: Vec<&Value> = t
        .get("log_history")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    if !hist.is_empty() {
        put(out, "train_log_points", json!(hist.len()), r, "config", 0.95);
    }
    let losses: Vec<f64> = hist.iter().filter_map(|h| h.get("loss")?.as_f64()).collect();
    if let (Some(first), Some(last)) = (losses.first(), losses.last()) {
        let min = losses.iter().copied().fold(f64::INFINITY, f64::min);
        put(out, "train_loss_first", json!(first), r, "config", 0.95);
        put(out, "train_loss_last", json!(last), r, "config", 0.95);
        put(out, "train_loss_min", json!(min), r, "config", 0.95);
    }
    if let Some(v) = hist.iter().rev().find_map(|h| h.get("eval_loss")?.as_f64()) {
        put(out, "train_eval_loss_last", json!(v), r, "config", 0.95);
    }
    let lrs: Vec<(f64, f64)> = hist
        .iter()
        .filter_map(|h| Some((h.get("step")?.as_f64()?, h.get("learning_rate")?.as_f64()?)))
        .collect();
    if let Some(peak) = lrs.iter().map(|p| p.1).reduce(f64::max) {
        put(out, "train_lr_peak_logged", json!(peak), r, "config", 0.95);
    }
    if let Some((kind, warm)) = classify_lr(&lrs, max_steps.map(|m| m as f64)) {
        put(out, "train_lr_schedule", json!(kind), r, "calc", 0.8);
        if let Some(w) = warm {
            put(out, "train_warmup_steps", json!(w as i64), r, "calc", 0.8);
        }
    }
}

fn from_results(res: &Value, out: &mut Vec<Out>) {
    for (src, key) in [
        ("train_runtime", "train_runtime_s"),
        ("train_samples_per_second", "train_samples_per_second"),
        ("train_loss", "train_loss_reported"),
        ("eval_loss", "eval_loss_reported"),
    ] {
        if let Some(v) = res.get(src).and_then(Value::as_f64) {
            put(out, key, json!(v), Raw::Results, "config", 0.95);
        }
    }
}

fn from_adapter(a: &Value, out: &mut Vec<Out>) {
    let s = |k: &str| a.get(k).and_then(Value::as_str).filter(|x| !x.is_empty());
    if let Some(v) = s("peft_type") {
        put(out, "adapter_type", json!(v), Raw::Adapter, "config", 0.95);
    }
    if let Some(v) = a.get("r").and_then(Value::as_i64) {
        put(out, "adapter_rank", json!(v), Raw::Adapter, "config", 0.95);
    }
    if let Some(v) = a.get("lora_alpha").and_then(Value::as_f64) {
        put(out, "adapter_alpha", json!(v), Raw::Adapter, "config", 0.95);
    }
    let mods: Vec<String> = match a.get("target_modules") {
        Some(Value::Array(m)) => m.iter().filter_map(Value::as_str).map(String::from).collect(),
        Some(Value::String(m)) => vec![m.clone()],
        _ => Vec::new(),
    };
    if !mods.is_empty() {
        put(
            out,
            "adapter_target_modules",
            json!(csv(mods)),
            Raw::Adapter,
            "config",
            0.95,
        );
    }
    if let Some(v) = s("base_model_name_or_path") {
        put(out, "adapter_base_model", json!(v), Raw::Adapter, "config", 0.95);
    }
}

// ---- 67: config leaks ----

/// `hub_repo`, `local_path`, `self` or `other`.
pub fn name_kind(name: &str, repo: &str) -> &'static str {
    let n = name.trim();
    if n == repo {
        return "self";
    }
    let b = n.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\');
    let slashes = n.matches('/').count();
    if n.starts_with('/')
        || n.starts_with("./")
        || n.starts_with("../")
        || n.starts_with('~')
        || drive
        || n.contains('\\')
        || slashes > 1
    {
        return "local_path";
    }
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
    match n.split_once('/') {
        Some((o, m)) if ok(o) && ok(m) => "hub_repo",
        _ => "other",
    }
}

fn from_config(p: &Prov, out: &mut Vec<Out>) {
    let nonempty = |v: &Value| v.as_str().filter(|s| !s.trim().is_empty()).map(String::from);
    let from_cfg = p
        .config
        .and_then(|c| c.get("_name_or_path").or_else(|| c.get("name_or_path")))
        .and_then(nonempty);
    let from_tok = p.tok_cfg.and_then(|t| t.get("name_or_path")).and_then(nonempty);
    let named = from_cfg
        .map(|n| (n, Raw::Config))
        .or_else(|| from_tok.map(|n| (n, Raw::TokCfg)));
    if let Some((name, raw)) = named {
        let kind = name_kind(&name, p.repo);
        put(out, "cfg_name_or_path", json!(name), raw, "config", 0.95);
        put(out, "cfg_name_or_path_kind", json!(kind), raw, "calc", 0.85);
        if kind == "hub_repo" {
            put(out, "cfg_leaked_base_repo", json!(name), raw, "calc", 0.85);
        }
    }
    let Some(c) = p.config else { return };
    if let Some(v) = c.get("transformers_version").and_then(Value::as_str) {
        put(out, "cfg_transformers_version", json!(v), Raw::Config, "config", 0.95);
    }
    if let Some(v) = c.get("torch_dtype").or_else(|| c.get("dtype")).and_then(Value::as_str) {
        put(out, "cfg_torch_dtype", json!(v), Raw::Config, "config", 0.95);
    }
    let map = c.get("auto_map").and_then(Value::as_object).filter(|m| !m.is_empty());
    let custom = map.is_some();
    put(out, "cfg_auto_map", json!(custom), Raw::Config, "config", 0.95);
    put(out, "cfg_architectures_custom", json!(custom), Raw::Config, "calc", 0.9);
    if let Some(m) = map {
        let classes: BTreeSet<String> = m
            .values()
            .flat_map(|v| match v {
                Value::String(s) => vec![s.clone()],
                Value::Array(a) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
                _ => Vec::new(),
            })
            .collect();
        if !classes.is_empty() {
            put(
                out,
                "cfg_auto_map_classes",
                json!(csv(classes)),
                Raw::Config,
                "config",
                0.95,
            );
        }
    }
}

// ---- 69: GGUF quantizer metadata ----

/// Reads the keys proposed for `gguf::summarize`: `quantized_by`, `base_model_repo`, `base_model_name`,
/// `imatrix_dataset`, `imatrix_chunks`, `source_url`. (`gguf_file_type` is already emitted by `files.rs`.)
fn from_gguf(s: &Value, out: &mut Vec<Out>) {
    let st = |k: &str| s.get(k).and_then(Value::as_str).filter(|x| !x.is_empty());
    let mut fh = |key: &str, v: Value| put(out, key, v, Raw::Gguf, "file_header", 0.98);
    if let Some(v) = st("quantized_by") {
        fh("gguf_quantized_by", json!(v));
    }
    if let Some(v) = st("base_model_repo").or_else(|| st("base_model_name")) {
        fh("gguf_base_model", json!(v));
    }
    if let Some(v) = st("imatrix_dataset") {
        fh("gguf_imatrix_dataset", json!(v));
    }
    if let Some(v) = s.get("imatrix_chunks").and_then(Value::as_i64) {
        fh("gguf_imatrix_chunks", json!(v));
    }
    if let Some(v) = st("source_url") {
        fh("gguf_source_url", json!(v));
    }
}
