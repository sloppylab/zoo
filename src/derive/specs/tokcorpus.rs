//! The tokenizer as a frequency model of its own training corpus, the tokenizer diff against the parent, and how lossy
//! the normaliser is (issue #1, items 70 and 71). Pure: JSON in, JSON / `Vec<Out>` out.
//!
//! `corpus` and `normalizer_facts` run at fetch time on the full tokenizer.json (called from `tokstats::analyze`) and the
//! small results live in the `#tokenizer.json.summary` payload; `derive` and `derive_normalizer` turn them into spec rows.
//! `added_vs_parent` / `derive_diff` compare two `tokenizer_config.json` files.
//!
//! Frequency evidence by model type: Unigram scores are log probabilities (exact); the BPE merge order is a frequency
//! ranking (the pair merged first was the most frequent in the training corpus); WordPiece vocab order is only assumed to
//! follow frequency. Ranks below are 0-based positions in that order.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};

use super::tokstats::{category, is_code_like, merge_ranks, vocab_texts};
use super::{Out, Raw};

/// Categories of `tokstats::category` that are not a script.
const NON_SCRIPT: [&str; 4] = ["digit", "whitespace", "symbol", "byte_fragment"];
/// Scripts that always get a `first_merge_rank` entry (null when no merge produces them).
const TRACKED_SCRIPTS: [&str; 7] = ["latin", "cyrillic", "han", "kana", "hangul", "arabic", "devanagari"];
const BUCKETS: usize = 20;
const EARLY_1K: usize = 1000;
const EARLY_10K: usize = 10_000;

struct Item {
    cat: &'static str,
    code: bool,
}

fn item(text: Option<&str>) -> Item {
    match text {
        Some(s) => Item {
            cat: category(s),
            code: is_code_like(s),
        },
        None => Item {
            cat: "byte_fragment",
            code: false,
        },
    }
}

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

/// Share per category and code-like share of a slice of tokens.
fn window(items: &[Item]) -> Value {
    let n = items.len();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for it in items {
        *counts.entry(it.cat).or_default() += 1;
    }
    let code = items.iter().filter(|i| i.code).count();
    let div = n.max(1) as f64;
    let shares: serde_json::Map<String, Value> = counts
        .iter()
        .map(|(k, v)| ((*k).to_string(), json!(r4(*v as f64 / div))))
        .collect();
    json!({"n": n, "shares": shares, "code": r4(code as f64 / div)})
}

/// Position of the first token of each category (null for the tracked scripts that never occur).
fn first_ranks(items: &[Item]) -> Value {
    let mut m: BTreeMap<String, Option<usize>> = TRACKED_SCRIPTS.iter().map(|s| ((*s).to_string(), None)).collect();
    for (i, it) in items.iter().enumerate() {
        let e = m.entry(it.cat.to_string()).or_insert(None);
        if e.is_none() {
            *e = Some(i);
        }
    }
    json!(m)
}

/// 20 equal rank buckets: dominant script and its share of the bucket. Empty when there are fewer than 20 tokens.
fn profile(items: &[Item]) -> Value {
    if items.len() < BUCKETS {
        return json!([]);
    }
    let mut out = Vec::new();
    for b in 0..BUCKETS {
        let slice = &items[b * items.len() / BUCKETS..(b + 1) * items.len() / BUCKETS];
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for it in slice.iter().filter(|i| !NON_SCRIPT.contains(&i.cat)) {
            *counts.entry(it.cat).or_default() += 1;
        }
        let mut best: (&str, usize) = ("none", 0);
        for (k, v) in &counts {
            if *v > best.1 {
                best = (*k, *v);
            }
        }
        let share = if best.1 == 0 {
            0.0
        } else {
            (best.1 as f64 / slice.len().max(1) as f64 * 1000.0).round() / 1000.0
        };
        out.push(json!([best.0, share]));
    }
    json!(out)
}

fn special_set(t: &Value) -> HashSet<String> {
    t.get("added_tokens")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|a| a.get("special").and_then(Value::as_bool) == Some(true))
        .filter_map(|a| a.get("content").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

fn unigram(t: &Value) -> Value {
    let Some(arr) = t.pointer("/model/vocab").and_then(Value::as_array) else {
        return Value::Null;
    };
    let special = special_set(t);
    let unk = t.pointer("/model/unk_id").and_then(Value::as_u64).map(|u| u as usize);
    // (probability before normalising, text)
    let mut pieces: Vec<(f64, String)> = Vec::new();
    for (i, e) in arr.iter().enumerate() {
        let (Some(p), Some(s)) = (e.get(0).and_then(Value::as_str), e.get(1).and_then(Value::as_f64)) else {
            continue;
        };
        if special.contains(p) || unk == Some(i) {
            continue;
        }
        pieces.push((s.exp(), p.replace('\u{2581}', " ")));
    }
    let z: f64 = pieces.iter().map(|(p, _)| p).sum();
    if pieces.is_empty() || !z.is_finite() || z <= 0.0 {
        return Value::Null;
    }
    pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut mass: BTreeMap<&str, f64> = BTreeMap::new();
    let (mut code, mut entropy, mut top100, mut chars) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut items = Vec::with_capacity(pieces.len());
    for (i, (raw, text)) in pieces.iter().enumerate() {
        let p = raw / z;
        let it = item(Some(text.as_str()));
        *mass.entry(it.cat).or_default() += p;
        if it.code {
            code += p;
        }
        if p > 0.0 {
            entropy -= p * p.log2();
        }
        if i < 100 {
            top100 += p;
        }
        chars += p * text.chars().count() as f64;
        items.push(it);
    }
    let shares: serde_json::Map<String, Value> = mass.iter().map(|(k, v)| ((*k).to_string(), json!(r4(*v)))).collect();
    json!({"kind": "unigram_scores", "n": pieces.len(), "shares": shares, "code_mass": r4(code),
           "entropy_bits": r4(entropy), "top100_mass": r4(top100), "chars_per_token": r4(chars),
           "rank_script_profile": profile(&items)})
}

fn windows(kind: &str, items: &[Item]) -> Option<serde_json::Map<String, Value>> {
    if items.is_empty() {
        return None;
    }
    let mut o = serde_json::Map::new();
    o.insert("kind".into(), json!(kind));
    o.insert("n".into(), json!(items.len()));
    o.insert("early_1k".into(), window(&items[..items.len().min(EARLY_1K)]));
    o.insert("early_10k".into(), window(&items[..items.len().min(EARLY_10K)]));
    o.insert("all".into(), window(items));
    o.insert("first_merge_rank".into(), first_ranks(items));
    o.insert("first_code_merge_rank".into(), json!(items.iter().position(|i| i.code)));
    o.insert("rank_script_profile".into(), profile(items));
    Some(o)
}

fn bpe(t: &Value, byte_level: bool) -> Value {
    let texts: HashMap<String, Option<String>> = vocab_texts(t, byte_level).into_iter().collect();
    let mut ranked: Vec<((String, String), usize)> = merge_ranks(&t["model"]).into_iter().collect();
    ranked.sort_by_key(|(_, r)| *r);
    let items: Vec<Item> = ranked
        .iter()
        .filter_map(|((a, b), _)| texts.get(&format!("{a}{b}")))
        .map(|x| item(x.as_deref()))
        .collect();
    windows("bpe_merge_order", &items).map_or(Value::Null, Value::Object)
}

fn wordpiece(t: &Value, byte_level: bool) -> Value {
    let items: Vec<Item> = vocab_texts(t, byte_level)
        .iter()
        .map(|(_, x)| item(x.as_deref()))
        .collect();
    let Some(mut o) = windows("wordpiece_order", &items) else {
        return Value::Null;
    };
    o.insert("order_is_frequency".into(), json!("assumed"));
    Value::Object(o)
}

/// Frequency model of the tokenizer's training corpus, stored as the `corpus` key of the summary. `Value::Null` when the
/// model type has no usable ordering. About 2 KB of JSON.
pub fn corpus(t: &Value, byte_level: bool) -> Value {
    let model = &t["model"];
    let has_merges = model
        .get("merges")
        .and_then(Value::as_array)
        .is_some_and(|m| !m.is_empty());
    match model.get("type").and_then(Value::as_str) {
        Some("Unigram") => unigram(t),
        Some("WordPiece") => wordpiece(t, byte_level),
        Some("BPE") => bpe(t, byte_level),
        _ if has_merges => bpe(t, byte_level),
        _ => Value::Null,
    }
}

fn row(key: &str, value: Value, raw: Raw, conf: f64) -> Out {
    Out::new(key, value, None, "calc", "hf_config", raw, conf)
}

/// Spec rows from the summary's `corpus`. BPE and WordPiece shares come from the `early_10k` window, Unigram from the
/// probability mass. Ranks that are null (the script never occurs) are not emitted.
pub fn derive(summary: &Value) -> Vec<Out> {
    let mut out = Vec::new();
    let Some(c) = summary.get("corpus") else { return out };
    let Some(kind) = c.get("kind").and_then(Value::as_str) else {
        return out;
    };
    let is_uni = kind == "unigram_scores";
    let conf = match kind {
        "unigram_scores" => 0.6,
        "bpe_merge_order" => 0.5,
        _ => 0.3,
    };
    let from = Raw::TokSummary;
    out.push(row("tokc_kind", json!(kind), from, 0.9));
    let (shares, code) = if is_uni {
        (c.get("shares"), c.get("code_mass"))
    } else {
        let w = c.get("early_10k");
        (w.and_then(|w| w.get("shares")), w.and_then(|w| w.get("code")))
    };
    if let Some(shares) = shares.and_then(Value::as_object) {
        let share = |k: &str| shares.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        out.push(row("tokc_latin_share", json!(share("latin")), from, conf));
        out.push(row(
            "tokc_cjk_share",
            json!(r4(share("han") + share("kana") + share("hangul"))),
            from,
            conf,
        ));
        out.push(row("tokc_cyrillic_share", json!(share("cyrillic")), from, conf));
        out.push(row("tokc_digit_share", json!(share("digit")), from, conf));
        if let Some(code) = code.and_then(Value::as_f64) {
            out.push(row("tokc_code_share", json!(code), from, conf));
        }
        let scripts = shares
            .iter()
            .filter(|(k, _)| !NON_SCRIPT.contains(&k.as_str()))
            .filter_map(|(k, v)| v.as_f64().map(|v| (k.as_str(), v)));
        let mut best: Option<(&str, f64)> = None;
        let mut multi = 0;
        for (k, v) in scripts {
            if v >= 0.01 {
                multi += 1;
            }
            if best.is_none_or(|b| v > b.1) {
                best = Some((k, v));
            }
        }
        if let Some((k, _)) = best {
            out.push(row("tokc_dominant_script", json!(k), from, conf));
        }
        out.push(row("tokc_multilingual_scripts", json!(multi), from, conf));
    }
    if is_uni {
        for (key, k) in [
            ("tokc_entropy_bits", "entropy_bits"),
            ("tokc_chars_per_token_est", "chars_per_token"),
        ] {
            if let Some(v) = c.get(k).and_then(Value::as_f64) {
                out.push(row(key, json!(v), from, conf));
            }
        }
    } else {
        let rank = |k: &str| c.pointer(&format!("/first_merge_rank/{k}")).and_then(Value::as_u64);
        if let Some(r) = c.get("first_code_merge_rank").and_then(Value::as_u64) {
            out.push(row("tokc_first_code_merge_rank", json!(r), from, 0.8));
        }
        let cjk = ["han", "kana", "hangul"].iter().filter_map(|k| rank(k)).min();
        if let Some(r) = cjk {
            out.push(row("tokc_first_cjk_merge_rank", json!(r), from, 0.8));
        }
        if let Some(r) = rank("cyrillic") {
            out.push(row("tokc_first_cyrillic_merge_rank", json!(r), from, 0.8));
        }
    }
    out
}

// ---------------------------------------------------------------- item 71: diff against the parent

/// Contents of `added_tokens_decoder` and `additional_special_tokens`, in file order, without duplicates.
fn added_set(cfg: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut add = |s: &str| {
        if seen.insert(s.to_string()) {
            out.push(s.to_string());
        }
    };
    if let Some(d) = cfg.get("added_tokens_decoder").and_then(Value::as_object) {
        for v in d.values() {
            if let Some(c) = v.get("content").and_then(Value::as_str) {
                add(c);
            }
        }
    }
    for v in cfg
        .get("additional_special_tokens")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(c) = v.as_str().or_else(|| v.get("content").and_then(Value::as_str)) {
            add(c);
        }
    }
    out
}

const KINDS: [&str; 7] = ["fim", "tool", "reasoning", "media", "chat", "pad", "other"];

/// What an added token is for, from its text. First match wins in the order of `KINDS`.
fn kind_of(content: &str) -> &'static str {
    let l = content.to_lowercase();
    let w: Vec<&str> = l
        .split(|c: char| !c.is_alphanumeric())
        .filter(|x| !x.is_empty())
        .collect();
    let has = |xs: &[&str]| w.iter().any(|x| xs.contains(x));
    if has(&["fim"]) || matches!(l.as_str(), "<pre>" | "<suf>" | "<mid>") {
        "fim"
    } else if l.contains("tool_call") || l.contains("tool_response") || has(&["tool", "function", "functions"]) {
        "tool"
    } else if w.iter().any(|x| x.starts_with("think") || x.starts_with("reason")) {
        "reasoning"
    } else if has(&["image", "img", "audio", "video", "vision", "box", "ref", "quad"]) {
        "media"
    } else if l.contains("im_start")
        || l.contains("im_end")
        || l.contains("start_header")
        || l.contains("end_header")
        || l.contains("eot")
        || has(&["turn"])
    {
        "chat"
    } else if has(&["pad"]) {
        "pad"
    } else {
        "other"
    }
}

/// Tokens the child's tokenizer config adds over the parent's. Keys: `added_count`, `added` (all, file order), `kinds`
/// (distinct, in the order of fim, tool, reasoning, media, chat, pad, other), `removed_count`, `template_changed`
/// (null unless both have a `chat_template`).
pub fn added_vs_parent(child_tok_cfg: &Value, parent_tok_cfg: &Value) -> Value {
    let child = added_set(child_tok_cfg);
    let parent: HashSet<String> = added_set(parent_tok_cfg).into_iter().collect();
    let child_set: HashSet<&str> = child.iter().map(String::as_str).collect();
    let added: Vec<&String> = child.iter().filter(|c| !parent.contains(*c)).collect();
    let removed = parent.iter().filter(|p| !child_set.contains(p.as_str())).count();
    let present: HashSet<&str> = added.iter().map(|a| kind_of(a)).collect();
    let kinds: Vec<&str> = KINDS.iter().copied().filter(|k| present.contains(k)).collect();
    let template_changed = match (child_tok_cfg.get("chat_template"), parent_tok_cfg.get("chat_template")) {
        (Some(a), Some(b)) if !a.is_null() && !b.is_null() => json!(a != b),
        _ => Value::Null,
    };
    json!({"added_count": added.len(), "added": added, "kinds": kinds, "removed_count": removed,
           "template_changed": template_changed})
}

/// Spec rows of `added_vs_parent` (`parent_repo` is the base model the diff was taken against).
pub fn derive_diff(child: &Value, parent: &Value, parent_repo: &str) -> Vec<Out> {
    let d = added_vs_parent(child, parent);
    fn list<'a>(d: &'a Value, k: &str) -> Vec<&'a str> {
        d.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }
    let raw = Raw::TokCfg;
    let mut out = vec![
        row(
            "tok_added_vs_parent_count",
            d.get("added_count").cloned().unwrap_or(json!(0)),
            raw,
            0.9,
        ),
        row(
            "tok_removed_vs_parent_count",
            d.get("removed_count").cloned().unwrap_or(json!(0)),
            raw,
            0.9,
        ),
        row("tok_parent_repo", json!(parent_repo), raw, 0.9),
    ];
    let added = list(&d, "added");
    if !added.is_empty() {
        let capped: Vec<&str> = added.iter().copied().take(40).collect();
        out.push(row("tok_added_vs_parent", json!(capped.join(",")), raw, 0.9));
        out.push(row("tok_added_kinds", json!(list(&d, "kinds").join(",")), raw, 0.7));
    }
    if let Some(b) = d.get("template_changed").and_then(Value::as_bool) {
        out.push(row("tok_template_changed_vs_parent", json!(b), raw, 0.9));
    }
    out
}

// ---------------------------------------------------------------- item 71: normaliser lossiness

#[derive(Default)]
struct Norm {
    names: Vec<String>,
    lowercase: bool,
    strip_accents: bool,
    unicode_lossy: bool,
    ws: Vec<&'static str>,
}

impl Norm {
    fn ws(&mut self, why: &'static str) {
        if !self.ws.contains(&why) {
            self.ws.push(why);
        }
    }
}

fn walk_normalizer(n: &Value, o: &mut Norm) {
    let Some(ty) = n.get("type").and_then(Value::as_str) else {
        return;
    };
    if ty == "Sequence" {
        for c in n.get("normalizers").and_then(Value::as_array).into_iter().flatten() {
            walk_normalizer(c, o);
        }
        return;
    }
    o.names.push(ty.to_string());
    match ty {
        "Lowercase" => o.lowercase = true,
        "NFKC" | "NFKD" | "Precompiled" => o.unicode_lossy = true,
        "StripAccents" => o.strip_accents = true,
        "BertNormalizer" => {
            let lower = n.get("lowercase").and_then(Value::as_bool).unwrap_or(true);
            o.lowercase |= lower;
            o.strip_accents |= n.get("strip_accents").and_then(Value::as_bool).unwrap_or(lower);
        }
        "Strip" => o.ws("Strip removes leading or trailing whitespace"),
        "Replace" => {
            if let Some(r) = n.pointer("/pattern/Regex").and_then(Value::as_str)
                && (r.contains(' ') || r.contains("\\s"))
                && (r.contains('+') || r.contains("{2") || r.contains('*'))
            {
                o.ws("Replace collapses runs of whitespace");
            }
        }
        _ => {}
    }
}

fn walk_pipeline(n: &Value, o: &mut Norm) {
    match n.get("type").and_then(Value::as_str) {
        Some("Sequence") => {
            for k in ["pretokenizers", "decoders"] {
                for c in n.get(k).and_then(Value::as_array).into_iter().flatten() {
                    walk_pipeline(c, o);
                }
            }
        }
        Some("BertPreTokenizer" | "Whitespace" | "WhitespaceSplit") => {
            o.ws("pre-tokenizer drops all whitespace");
        }
        Some("Metaspace") => {
            let always = match n.get("prepend_scheme").and_then(Value::as_str) {
                Some(s) => s == "always",
                None => n.get("add_prefix_space").and_then(Value::as_bool).unwrap_or(true),
            };
            if always {
                o.ws("Metaspace always prepends a space, so a leading space is not preserved");
            }
        }
        _ => {}
    }
}

/// What the normaliser, pre-tokenizer and decoder destroy, from the full tokenizer.json. Stored as `normalizer_facts`:
/// `desc` (e.g. `NFKC+Lowercase`, `none`), `lowercase`, `strip_accents`, `unicode_form_lossy` (NFKC, NFKD, or a
/// precompiled SentencePiece charsmap, which is NFKC based), `whitespace_lossy`, `whitespace_reasons`.
pub fn normalizer_facts(t: &Value) -> Value {
    let mut o = Norm::default();
    if let Some(n) = t.get("normalizer").filter(|n| !n.is_null()) {
        walk_normalizer(n, &mut o);
    }
    for k in ["pre_tokenizer", "decoder"] {
        if let Some(n) = t.get(k).filter(|n| !n.is_null()) {
            walk_pipeline(n, &mut o);
        }
    }
    if t.pointer("/model/type").and_then(Value::as_str) == Some("WordPiece") {
        o.ws("WordPiece drops all whitespace");
    }
    let desc = if o.names.is_empty() {
        "none".to_string()
    } else {
        o.names.join("+")
    };
    json!({"desc": desc, "lowercase": o.lowercase, "strip_accents": o.strip_accents,
           "unicode_form_lossy": o.unicode_lossy, "whitespace_lossy": !o.ws.is_empty(), "whitespace_reasons": o.ws})
}

/// Spec rows from the summary's `normalizer_facts`; `tok_roundtrip_safe` is true when none of the lossy flags is set.
pub fn derive_normalizer(summary: &Value) -> Vec<Out> {
    let mut out = Vec::new();
    let Some(f) = summary.get("normalizer_facts") else {
        return out;
    };
    let flag = |k: &str| f.get(k).and_then(Value::as_bool).unwrap_or(false);
    let from = Raw::TokSummary;
    if let Some(d) = f.get("desc").and_then(Value::as_str) {
        out.push(row("tok_normalizer", json!(d), from, 0.9));
    }
    let flags = [
        ("tok_lossy_lowercase", flag("lowercase")),
        ("tok_lossy_strip_accents", flag("strip_accents")),
        ("tok_lossy_unicode_form", flag("unicode_form_lossy")),
        ("tok_lossy_whitespace", flag("whitespace_lossy")),
    ];
    for (k, v) in flags {
        out.push(row(k, json!(v), from, 0.8));
    }
    out.push(row(
        "tok_roundtrip_safe",
        json!(flags.iter().all(|(_, v)| !v)),
        from,
        0.7,
    ));
    out
}
