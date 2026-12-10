//! Items 68 and 73: identity claims and parent-family reserved tokens in the chat template and tokenizer config, and
//! the sanity scan of the template for Jinja constructs that have no business in a chat template.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{Prov, csv, put, templates};
use crate::derive::specs::{Out, Raw};

/// Families whose name alone is a claim wherever it appears as a word.
const STRONG: &[(&str, &[&str])] = &[
    ("qwen", &["qwen", "tongyi", "alibaba"]),
    ("llama", &["llama"]),
    ("mistral", &["mistral", "mistralai"]),
    ("gemma", &["gemma"]),
    ("deepseek", &["deepseek"]),
    ("openai", &["chatgpt"]),
    ("claude", &["anthropic"]),
    ("internlm", &["internlm"]),
    ("glm", &["chatglm", "zhipu"]),
    ("smollm", &["smollm"]),
    ("baichuan", &["baichuan"]),
    ("minimax", &["minimax"]),
    ("kimi", &["moonshot", "kimi"]),
    ("cohere", &["cohere"]),
    ("yi", &["01.ai"]),
];

/// Ambiguous words: a claim only after "you are", "created by", "developed by", "trained by" and the like.
const AMBIGUOUS: &[(&str, &[&str])] = &[
    ("llama", &["meta"]),
    ("gemma", &["gemini", "google"]),
    ("phi", &["phi", "microsoft"]),
    ("openai", &["gpt", "openai"]), // templates name "OpenAI" for the tool-call format
    ("claude", &["claude"]),
    ("yi", &["yi"]),
    ("glm", &["glm"]),
    ("granite", &["granite", "ibm"]),
    ("smollm", &["huggingface", "hugging face"]),
    ("hermes", &["hermes", "nous research", "nous"]),
    ("cohere", &["command"]),
];

const CONTEXT: [&str; 11] = [
    "you are",
    "you're",
    "i am",
    "i'm",
    "created by",
    "developed by",
    "trained by",
    "built by",
    "made by",
    "named",
    "called",
];

/// Start offsets of `word` in `hay` (both lowercase) that stand alone: no letter or digit before, no letter after.
fn find_words(hay: &str, word: &str) -> Vec<usize> {
    let mut res = Vec::new();
    let mut from = 0;
    while let Some(i) = hay[from..].find(word) {
        let s = from + i;
        let e = s + word.len();
        let before = hay[..s].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = hay[e..].chars().next().is_none_or(|c| !c.is_alphabetic());
        if before && after {
            res.push(s);
        }
        from = e;
    }
    res
}

fn has_context(hay: &str, at: usize) -> bool {
    let pre = hay[..at].trim_end_matches(|c: char| c.is_whitespace() || "\"'*_(`".contains(c));
    CONTEXT.iter().any(|c| pre.ends_with(c))
}

/// Families a text claims to be.
fn claims(text: &str) -> BTreeSet<&'static str> {
    let t = text.to_lowercase();
    let mut set = BTreeSet::new();
    for (fam, words) in STRONG {
        if words.iter().any(|w| !find_words(&t, w).is_empty()) {
            set.insert(*fam);
        }
    }
    for (fam, words) in AMBIGUOUS {
        if words
            .iter()
            .any(|w| find_words(&t, w).into_iter().any(|at| has_context(&t, at)))
        {
            set.insert(*fam);
        }
    }
    set
}

fn numbered(c: &str, pre: &str, post: &str) -> bool {
    c.strip_prefix(pre)
        .and_then(|r| r.strip_suffix(post))
        .is_some_and(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit()))
}

/// (family hinted by reserved tokens, count of reserved tokens) from `added_tokens_decoder` contents.
fn token_family(contents: &[&str]) -> (Option<&'static str>, usize) {
    let count = |f: &dyn Fn(&str) -> bool| contents.iter().filter(|c| f(c)).count();
    let llama = count(&|c: &str| numbered(c, "<|reserved_special_token_", "|>"));
    let gemma = count(&|c: &str| numbered(c, "<unused", ">"));
    let phi = count(&|c: &str| numbered(c, "<|dummy_", "|>") || numbered(c, "<|placeholder", "|>"));
    let mistral = count(&|c: &str| numbered(c, "[control_", "]"));
    let has = |s: &str| contents.contains(&s);
    let qwen = usize::from(
        has("<|im_start|>")
            && has("<|endoftext|>")
            && (has("<|fim_prefix|>") || has("<|repo_name|>") || has("<|file_sep|>")),
    );
    let best = [
        ("llama", llama),
        ("gemma", gemma),
        ("phi", phi),
        ("mistral", mistral),
        ("qwen", qwen),
    ]
    .into_iter()
    .filter(|(_, n)| *n > 0)
    .fold(None::<(&str, usize)>, |b, x| match b {
        Some(y) if y.1 >= x.1 => Some(y),
        _ => Some(x),
    });
    (best.map(|b| b.0), llama + gemma + phi + mistral)
}

/// (family, whole-word name prefixes, short names that may be followed only by digits)
const OWN: &[(&str, &[&str], &[&str])] = &[
    ("qwen", &["qwen"], &[]),
    ("llama", &["llama"], &[]),
    ("mistral", &["mistral", "mixtral", "ministral"], &[]),
    ("gemma", &["gemma"], &[]),
    ("phi", &[], &["phi"]),
    ("deepseek", &["deepseek"], &[]),
    ("yi", &[], &["yi"]),
    ("internlm", &["internlm"], &[]),
    ("glm", &["chatglm"], &["glm"]),
    ("granite", &["granite"], &[]),
    ("smollm", &["smollm"], &[]),
    ("hermes", &["hermes"], &[]),
    ("cohere", &[], &["command"]),
    ("baichuan", &["baichuan"], &[]),
    ("minimax", &["minimax"], &[]),
    ("kimi", &["kimi"], &[]),
];

const ORGS: &[(&str, &str)] = &[
    ("qwen", "qwen"),
    ("meta-llama", "llama"),
    ("mistralai", "mistral"),
    ("deepseek-ai", "deepseek"),
    ("01-ai", "yi"),
    ("internlm", "internlm"),
    ("thudm", "glm"),
    ("zai-org", "glm"),
    ("ibm-granite", "granite"),
    ("huggingfacetb", "smollm"),
    ("cohereforai", "cohere"),
    ("coherelabs", "cohere"),
    ("baichuan-inc", "baichuan"),
    ("minimaxai", "minimax"),
    ("moonshotai", "kimi"),
];

/// The families a repository belongs to by its organisation and name (a distill may belong to two).
fn own_families(repo: &str) -> BTreeSet<&'static str> {
    let lower = repo.to_lowercase();
    let (org, name) = lower.split_once('/').unwrap_or(("", lower.as_str()));
    let mut set = BTreeSet::new();
    for (o, f) in ORGS {
        if org == *o {
            set.insert(*f);
        }
    }
    for t in name.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()) {
        for (fam, long, short) in OWN {
            let digits = |k: &&str| {
                t.strip_prefix(*k)
                    .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit()))
            };
            if long.iter().any(|k| t.starts_with(k)) || short.iter().any(digits) {
                set.insert(*fam);
            }
        }
    }
    set
}

/// Identity claims, token hints and the mismatch with the repository's own family.
pub(super) fn derive(p: &Prov, out: &mut Vec<Out>) {
    let mut texts = templates(p);
    if let Some(t) = p.tok_cfg {
        for k in ["default_system_prompt", "system_prompt", "default_system_message"] {
            if let Some(s) = t.get(k).and_then(Value::as_str) {
                texts.push(s.to_string());
            }
        }
    }
    let mut found: BTreeSet<&'static str> = BTreeSet::new();
    for t in &texts {
        found.extend(claims(t));
    }
    if !found.is_empty() {
        put(
            out,
            "identity_claims",
            json!(csv(found.iter().map(|s| s.to_string()))),
            Raw::TokCfg,
            "calc",
            0.8,
        );
    }
    let decoder = p
        .tok_cfg
        .and_then(|t| t.get("added_tokens_decoder"))
        .and_then(Value::as_object);
    let mut token_fam = None;
    if let Some(d) = decoder {
        let contents: Vec<&str> = d.values().filter_map(|v| v.get("content")?.as_str()).collect();
        let (fam, n) = token_family(&contents);
        token_fam = fam;
        put(out, "reserved_tokens_count", json!(n), Raw::TokCfg, "calc", 0.9);
        if let Some(f) = fam {
            put(out, "identity_token_family", json!(f), Raw::TokCfg, "calc", 0.75);
        }
    }
    let own = own_families(p.repo);
    if !own.is_empty() && (!texts.is_empty() || decoder.is_some()) {
        let mismatch = found.iter().copied().chain(token_fam).any(|f| !own.contains(f));
        put(out, "identity_mismatch", json!(mismatch), Raw::TokCfg, "calc", 0.7);
    }
}

/// True when `pat` occurs in `hay` with no letter, digit, `_` or `.` before it.
fn bounded(hay: &str, pat: &str) -> bool {
    let mut from = 0;
    while let Some(i) = hay[from..].find(pat) {
        let s = from + i;
        if hay[..s]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'))
        {
            return true;
        }
        from = s + pat.len();
    }
    false
}

/// Item 73: Jinja constructs that reach Python internals, and embedded URLs.
pub(super) fn sanity(p: &Prov, out: &mut Vec<Out>) {
    let ts = templates(p);
    let Some(first) = ts.first() else { return };
    let lower = ts.join("\n").to_lowercase();
    let compact: String = lower.split_whitespace().collect();
    let mut reasons: Vec<String> = Vec::new();
    for pat in [
        "__class__",
        "__globals__",
        "__subclasses__",
        "__import__",
        "__builtins__",
        "__mro__",
        "subprocess",
        "popen",
    ] {
        if lower.contains(pat) {
            reasons.push(pat.into());
        }
    }
    for pat in ["os.", "eval(", "exec(", "open("] {
        if bounded(&lower, pat) {
            reasons.push(pat.into());
        }
    }
    if compact.contains("|attr(") {
        reasons.push("attr".into());
    }
    if lower.contains("http://") || lower.contains("https://") {
        reasons.push("url".into());
    }
    put(
        out,
        "template_suspicious",
        json!(!reasons.is_empty()),
        Raw::TokCfg,
        "calc",
        0.85,
    );
    if !reasons.is_empty() {
        put(
            out,
            "template_suspicious_reasons",
            json!(csv(reasons)),
            Raw::TokCfg,
            "calc",
            0.85,
        );
    }
    put(out, "template_bytes", json!(first.len()), Raw::TokCfg, "calc", 0.99);
}
