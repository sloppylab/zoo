//! Deterministic spec extraction: facts the text and the tables state in a fixed shape ("we train on 36T tokens",
//! "supports 119 languages", "context length of 128K", hyperparameter tables with one row per parameter or one row per
//! model). They cost nothing, so they run before the LLM, and the LLM is not shown tables they covered completely.
//! Every fact carries its anchor and a verbatim quote (a whole table row for table facts), checked like the LLM's.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::verify::chunk_has_quote;
use crate::papers::latex::table::{Cell, Span, number, row_text};
use crate::papers::latex::{Chunk, ChunkKind, Table};

/// Bump when a rule changes: the specs pass file is keyed by it.
pub const VERSION: &str = "r1";

/// Keys always allowed besides `param_definitions` (docs/PAPERS.md "Spec keys").
pub const EXTRA_KEYS: &[&str] = &[
    "training_tokens",
    "languages",
    "tokenizer",
    "vocab_size",
    "context_length",
    "batch_size_tokens",
    "lr_schedule",
    "optimizer",
    "hardware",
    "gpu_hours",
    "carbon_kgco2e",
    "knowledge_cutoff",
];

#[derive(Default)]
pub struct RuleOut {
    pub facts: Vec<Value>,
    /// Anchors of tables the rules read completely: the LLM does not need them.
    pub covered: HashSet<String>,
}

fn resolve_key(key: &str, known: &HashSet<String>) -> String {
    if key.starts_with("other:") || known.contains(key) || EXTRA_KEYS.contains(&key) {
        key.to_string()
    } else {
        format!("other:{key}")
    }
}

fn num_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

#[allow(clippy::too_many_arguments)] // flat record
fn fact(
    model: Option<&str>,
    key: &str,
    value: Value,
    unit: &str,
    stage: &str,
    c: &Chunk,
    quote: &str,
    rule: &str,
) -> Value {
    json!({
        "model": model, "key": key, "value": value, "unit": unit, "stage": stage,
        "anchor": c.anchor, "quote": quote, "source": "rule", "rule": rule,
        "verified": chunk_has_quote(c, quote),
    })
}

// ---------------------------------------------------------------------------------------------------------------
// text

/// `128K`, `36T`, `4,096`, `1.5B` as a number; `k1024` makes K and M binary (context lengths).
fn count_word(w: &str, k1024: bool) -> Option<f64> {
    let w = w
        .trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | ':' | '~' | '≈' | '"' | '\'' | '*' | '+'))
        .trim_end_matches('.');
    let w = w
        .strip_suffix("-tokens")
        .or_else(|| w.strip_suffix("-token"))
        .unwrap_or(w);
    let last = w.chars().last()?;
    let (digits, mult) = match last {
        'T' | 't' => (&w[..w.len() - 1], 1e12),
        'B' | 'b' => (&w[..w.len() - 1], 1e9),
        'M' => (&w[..w.len() - 1], if k1024 { 1_048_576.0 } else { 1e6 }),
        'K' | 'k' => (&w[..w.len() - 1], if k1024 { 1024.0 } else { 1e3 }),
        _ => (w, 1.0),
    };
    let digits = digits.replace(',', "");
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '.') || digits.matches('.').count() > 1 {
        return None;
    }
    digits.parse::<f64>().ok().map(|v| v * mult)
}

/// Words with byte ranges.
fn words(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(st)) => {
                out.push((st, i));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(st) = start {
        out.push((st, s.len()));
    }
    out
}

fn bare(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
        .to_ascii_lowercase()
}

/// Start of the sentence containing `at`.
fn sentence_start(s: &str, at: usize) -> usize {
    s[..at].rfind(". ").map_or(0, |p| p + 2)
}

/// First-person or "the model" subject in the sentence head: the claim is about the paper's own models.
fn own_subject(sentence_head: &str) -> bool {
    let l = format!(" {} ", sentence_head.to_ascii_lowercase());
    [
        " we ",
        " our ",
        " this model",
        " these models",
        " the model",
        " the models",
        " this paper",
    ]
    .iter()
    .any(|k| l.contains(k))
}

fn stage_of(s: &str) -> &'static str {
    let l = s.to_ascii_lowercase();
    if l.contains("mid-train") || l.contains("midtrain") || l.contains("anneal") {
        "midtrain"
    } else if l.contains("pre-train") || l.contains("pretrain") {
        "pretrain"
    } else if l.contains("post-train") || l.contains("fine-tun") || l.contains("sft") || l.contains("instruction") {
        "sft"
    } else if l.contains("reinforcement") {
        "rl"
    } else {
        ""
    }
}

/// The context length stated around the word "context" (index `i`): `context length of 128K` (number after) or
/// `128K context window` (number before). Returns the value (K and M binary) and the quote's byte range.
fn context_span(text: &str, ws: &[(usize, usize)], i: usize) -> Option<(f64, usize, usize)> {
    let (s, e) = ws[i];
    let next = ws.get(i + 1).map(|&(a, b)| bare(&text[a..b]));
    if matches!(next.as_deref(), Some("length" | "window" | "size")) {
        let mut j = i + 2;
        while j < ws.len() && j < i + 7 {
            let (a, b) = ws[j];
            if matches!(
                bare(&text[a..b]).as_str(),
                "of" | "to"
                    | "up"
                    | "is"
                    | "at"
                    | "from"
                    | "extended"
                    | "by"
                    | "a"
                    | "the"
                    | "maximum"
                    | "max"
                    | "extend"
                    | "with"
            ) {
                j += 1;
                continue;
            }
            if let Some(v) = count_word(&text[a..b], true).filter(|v| (512.0..=1.0e8).contains(v)) {
                return Some((v, s, b));
            }
            break;
        }
    }
    let (a, b) = ws.get(i.checked_sub(1)?).copied()?;
    let v = count_word(&text[a..b], true).filter(|v| (2048.0..=1.0e8).contains(v))?;
    (text[a..b].chars().any(|ch| ch.is_ascii_digit())
        && matches!(
            next.as_deref(),
            Some("window" | "length" | "size" | "lengths" | "support")
        ))
    .then_some((v, a, e))
}

fn text_facts(c: &Chunk, out: &mut Vec<Value>) {
    let text = c.text.as_str();
    let lower = text.to_ascii_lowercase();
    let ws = words(text);
    let mut seen: HashSet<String> = HashSet::new();
    for (i, &(s, e)) in ws.iter().enumerate() {
        let w = bare(&text[s..e]);
        // training tokens: "trained on 36T tokens", "trained on a 15T-token corpus", "on 2 trillion tokens"
        let (num, num_start, end) = if w == "tokens" || w == "token" {
            let prev = i.checked_sub(1).map(|p| ws[p]);
            let prev2 = i.checked_sub(2).map(|p| ws[p]);
            match (prev, prev2) {
                (Some((ps, pe)), Some((qs, qe)))
                    if matches!(bare(&text[ps..pe]).as_str(), "trillion" | "billion" | "million") =>
                {
                    let m = match bare(&text[ps..pe]).as_str() {
                        "trillion" => 1e12,
                        "billion" => 1e9,
                        _ => 1e6,
                    };
                    (count_word(&text[qs..qe], false).map(|v| v * m), qs, e)
                }
                (Some((ps, pe)), _) => (count_word(&text[ps..pe], false), ps, e),
                _ => (None, 0, 0),
            }
        } else if w.ends_with("-token") || w.ends_with("-tokens") {
            (count_word(&text[s..e], false), s, e)
        } else {
            (None, 0, 0)
        };
        if let Some(v) = num.filter(|v| *v >= 1e8) {
            let from = num_start.saturating_sub(80);
            let from = (from..=num_start)
                .find(|&p| text.is_char_boundary(p))
                .unwrap_or(num_start);
            let window = &lower[from..num_start];
            // the last word containing "train" (trained, pre-train, training), then a preposition before the number
            let verb = window
                .rfind("train")
                .map(|p| window[..p].rfind(char::is_whitespace).map_or(0, |w| w + 1));
            let verb = verb.filter(|&w| {
                let after = &window[w..];
                [" on ", " for ", " with ", " over "].iter().any(|k| after.contains(k))
            });
            if let Some(p) = verb {
                let vstart = from + p;
                let between = &lower[vstart..num_start];
                let head = &text[sentence_start(text, vstart)..vstart];
                if !between.contains("context")
                    && !between.contains("vocab")
                    && own_subject(&format!("{head} {between}"))
                {
                    let quote = text[vstart..end].trim_end_matches([',', ';', '.']);
                    let stage = stage_of(&text[vstart..num_start]);
                    let stage = if stage.is_empty() { stage_of(head) } else { stage };
                    if seen.insert(format!("t{v}{stage}")) {
                        out.push(fact(
                            None,
                            "training_tokens",
                            num_json(v),
                            "tokens",
                            stage,
                            c,
                            quote,
                            "text_tokens",
                        ));
                    }
                }
            }
        }
        // "supports 119 languages"
        if w == "languages" && i > 0 {
            let (ps, pe) = ws[i - 1];
            let n = text[ps..pe].trim_matches(|ch: char| !ch.is_ascii_digit());
            if let Ok(n) = n.parse::<u32>()
                && (2..=2000).contains(&n)
                && text[ps..pe]
                    .trim_matches(['(', '"'])
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || ch == '+')
            {
                let from = ps.saturating_sub(60);
                let from = (from..=ps).find(|&p| text.is_char_boundary(p)).unwrap_or(ps);
                let window = &lower[from..ps];
                let verb = [
                    "support",
                    "cover",
                    "span",
                    "includ",
                    "multilingual",
                    "trained on",
                    "comprising",
                    "across",
                    "in over",
                    "in more than",
                ]
                .iter()
                .filter_map(|k| window.rfind(k).map(|p| from + p))
                .max();
                if let Some(vs) = verb {
                    let head = &text[sentence_start(text, vs)..vs];
                    if own_subject(head) || own_subject(&text[vs..ps]) || head.trim().is_empty() {
                        let quote = text[vs..e].trim_end_matches([',', ';', '.']);
                        if seen.insert(format!("l{n}")) {
                            out.push(fact(
                                None,
                                "languages",
                                json!(n),
                                "count",
                                "",
                                c,
                                quote,
                                "text_languages",
                            ));
                        }
                    }
                }
            }
        }
        // "context length of 128K", "128K context window"
        if w == "context"
            && let Some((v, qs, qe)) = context_span(text, &ws, i)
        {
            let head = &text[sentence_start(text, qs)..qs];
            if own_subject(head) && seen.insert(format!("c{v}")) {
                let quote = text[qs..qe].trim_end_matches([',', ';', '.']);
                out.push(fact(
                    None,
                    "context_length",
                    num_json(v),
                    "tokens",
                    "",
                    c,
                    quote,
                    "text_context",
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// tables

/// (key, unit, binary K/M, text-valued) for a parameter label in a hyperparameter table.
fn alias(label: &str) -> Option<(&'static str, &'static str, bool, bool)> {
    let n: String = label
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let has = |s: &str| n.contains(s);
    let eq = |l: &[&str]| l.contains(&n.as_str());
    Some(if has("kv head") || has("key value head") || has("kv group") {
        ("num_key_value_heads", "count", false, false)
    } else if has("head dim") {
        ("head_dim", "count", false, false)
    } else if has("head") && !has("dim") && !has("lm head") && !has("output") {
        ("num_attention_heads", "count", false, false)
    } else if eq(&[
        "layers",
        "layer",
        "number of layers",
        "num layers",
        "n layers",
        "transformer layers",
        "decoder layers",
        "depth",
        "blocks",
        "number of blocks",
        "total layers",
    ]) || n == "number of transformer layers"
    {
        ("num_layers", "count", false, false)
    } else if eq(&[
        "hidden size",
        "hidden dim",
        "hidden dimension",
        "d model",
        "model dimension",
        "embedding size",
        "embedding dim",
        "embedding dimension",
        "model dim",
        "width",
        "model width",
        "model size d",
    ]) {
        ("hidden_size", "count", false, false)
    } else if (has("ffn") || has("intermediate") || has("mlp") || has("feed forward") || n == "d ff")
        && (has("size") || has("dim") || has("hidden") || n == "d ff")
        && !has("expert")
    {
        ("intermediate_size", "count", false, false)
    } else if has("vocab") && !has("param") {
        ("vocab_size", "count", false, false)
    } else if has("context length") || has("context window") || eq(&["max context", "context"]) {
        ("context_length", "tokens", true, false)
    } else if has("sequence length") || has("seq length") || has("seq len") {
        ("other:sequence_length", "tokens", true, false)
    } else if has("experts per tok") || has("top k") || has("active experts") || has("experts active") {
        ("num_experts_per_tok", "count", false, false)
    } else if eq(&[
        "experts",
        "number of experts",
        "routed experts",
        "num experts",
        "total experts",
    ]) {
        ("num_experts", "count", false, false)
    } else if has("min") && (has("learning rate") || has(" lr")) {
        ("other:learning_rate_min", "", false, false)
    } else if (has("learning rate") || eq(&["lr", "max lr", "peak lr"]))
        && !has("schedule")
        && !has("warmup")
        && !has("decay")
    {
        ("other:learning_rate_max", "", false, false)
    } else if has("batch size") {
        ("other:batch_size", "", false, false)
    } else if n == "optimizer" || n == "optimiser" {
        ("optimizer", "", false, true)
    } else if has("weight decay") {
        ("other:weight_decay", "", false, false)
    } else if has("warmup") {
        ("other:warmup", "", false, false)
    } else if has("tied embedding") || has("tie embedding") || has("weight tying") || has("tied word") {
        ("tie_word_embeddings", "", false, true)
    } else if has("activation") {
        ("other:activation_function", "", false, true)
    } else if has("position encoding") || has("positional") || has("position embedding") {
        ("other:position_encoding", "", false, true)
    } else if has("layer norm") || n == "normalization" || n == "norm" {
        ("other:normalization", "", false, true)
    } else if eq(&["parameters", "params", "total parameters", "total params", "model size"]) {
        ("params_total", "count", false, false)
    } else {
        return None;
    })
}

fn is_generic_col(c: &str) -> bool {
    let l = c.trim().to_lowercase();
    l.is_empty()
        || matches!(
            l.as_str(),
            "value"
                | "values"
                | "setting"
                | "settings"
                | "configuration"
                | "hyperparameter"
                | "hyperparameters"
                | "parameter"
                | "parameters"
                | "config"
                | "model"
        )
}

fn cell_value(cell: &Cell, k1024: bool, text_valued: bool, key: &str) -> Option<Value> {
    let t = cell.text.trim();
    if cell.is_empty() || cell.span == Some(Span::Col) {
        return None;
    }
    if key.trim_start_matches("other:") == "tie_word_embeddings" {
        return match t.to_lowercase().as_str() {
            "yes" | "true" | "✓" => Some(json!(true)),
            "no" | "false" | "✗" => Some(json!(false)),
            _ => None,
        };
    }
    if text_valued {
        return Some(json!(t));
    }
    if let Some(v) = count_word(t, k1024) {
        return Some(num_json(v));
    }
    number(t)
        .filter(|_| {
            t.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '-' | '+' | ',' | ' '))
        })
        .map(num_json)
        .or_else(|| Some(json!(t)))
}

fn table_stage(c: &Chunk) -> &'static str {
    stage_of(c.caption.as_deref().unwrap_or(""))
}

fn table_facts(c: &Chunk, t: &Table, known: &HashSet<String>, out: &mut RuleOut) {
    let ncols = t.columns.len();
    if ncols < 2 || t.rows.len() < 2 {
        return;
    }
    let stage = table_stage(c);
    let mut facts = Vec::new();
    // Orientation A: a row per parameter, a column per model.
    let mapped: Vec<_> = t
        .rows
        .iter()
        .map(|r| alias(&r[0].text).filter(|_| !r[0].is_empty() && r[0].span.is_none()))
        .collect();
    let hits = mapped.iter().flatten().count();
    if hits >= 3 && hits * 10 >= t.rows.len() * 4 {
        for (r, a) in t.rows.iter().zip(&mapped) {
            let Some((key, unit, k1024, textual)) = a else { continue };
            let key = resolve_key(key, known);
            let quote = row_text(r);
            for (ci, cell) in r.iter().enumerate().skip(1) {
                let Some(v) = cell_value(cell, *k1024, *textual, &key) else {
                    continue;
                };
                let col = t.columns[ci].trim();
                let model = (!is_generic_col(col)).then_some(col);
                facts.push(fact(model, &key, v, unit, stage, c, &quote, "table_params_by_row"));
            }
        }
        if hits * 10 >= t.rows.len() * 6 {
            out.covered.insert(c.anchor.clone());
        }
        out.facts.append(&mut facts);
        return;
    }
    // Orientation B: a column per parameter, a row per model.
    let cols: Vec<_> = t
        .columns
        .iter()
        .map(|h| alias(h).filter(|_| !h.trim().is_empty()))
        .collect();
    let chits = cols.iter().skip(1).flatten().count();
    if chits >= 3 && chits * 2 >= ncols - 1 {
        for r in &t.rows {
            let model = r[0].text.trim();
            if model.is_empty() || r[0].is_empty() || is_generic_col(model) {
                continue;
            }
            let quote = row_text(r);
            for (ci, a) in cols.iter().enumerate().skip(1) {
                let Some((key, unit, k1024, textual)) = a else { continue };
                let key = resolve_key(key, known);
                let Some(v) = cell_value(&r[ci], *k1024, *textual, &key) else {
                    continue;
                };
                facts.push(fact(
                    Some(model),
                    &key,
                    v,
                    unit,
                    stage,
                    c,
                    &quote,
                    "table_params_by_column",
                ));
            }
        }
        out.covered.insert(c.anchor.clone());
        out.facts.append(&mut facts);
    }
}

/// Deterministic spec facts of all `chunks` (text rules on prose, shape rules on tables).
pub fn specs(chunks: &[&Chunk], known: &HashSet<String>) -> RuleOut {
    let mut out = RuleOut::default();
    for c in chunks {
        match (c.kind, &c.table) {
            (ChunkKind::Table, Some(t)) => table_facts(c, t, known, &mut out),
            (ChunkKind::Footnote, _) => {}
            _ => text_facts(c, &mut out.facts),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::latex::Table;

    fn para(a: &str, t: &str) -> Chunk {
        Chunk::new(a, ChunkKind::Para, Some("1 Intro".into()), t.into())
    }

    fn cell(t: &str) -> Cell {
        Cell {
            text: t.into(),
            ..Cell::default()
        }
    }

    fn table(header: &[&str], rows: &[&[&str]]) -> Chunk {
        let h: Vec<Cell> = header.iter().map(|t| cell(t)).collect();
        let t = Table {
            columns: header.iter().map(|s| s.to_string()).collect(),
            header: vec![h],
            rows: rows.iter().map(|r| r.iter().map(|t| cell(t)).collect()).collect(),
        };
        let mut c = Chunk::new("T1", ChunkKind::Table, Some("3 Model".into()), t.render());
        c.caption = Some("Hyperparameters for pre-training.".into());
        c.table = Some(t);
        c
    }

    fn run(c: &Chunk) -> RuleOut {
        specs(
            &[c],
            &HashSet::from(["num_layers".to_string(), "hidden_size".to_string()]),
        )
    }

    #[test]
    fn counts_with_suffixes() {
        assert_eq!(count_word("36T", false), Some(36e12));
        assert_eq!(count_word("4,096", false), Some(4096.0));
        assert_eq!(count_word("128K", true), Some(131072.0));
        assert_eq!(count_word("128k,", false), Some(128000.0));
        assert_eq!(count_word("15T-token", false), Some(15e12));
        assert_eq!(count_word("Qwen3", false), None);
        assert_eq!(count_word("1.5.2", false), None);
    }

    #[test]
    fn training_tokens_need_a_train_verb_and_an_own_subject() {
        let c = para(
            "s1p1",
            "We pre-train the model on 36T tokens of text, then anneal. Qwen3 was trained on 36 trillion tokens.",
        );
        let o = run(&c);
        let f: Vec<_> = o.facts.iter().filter(|f| f["key"] == "training_tokens").collect();
        assert_eq!(f.len(), 1, "{:?}", o.facts);
        assert_eq!(f[0]["value"], 36_000_000_000_000_i64);
        assert_eq!(f[0]["stage"], "pretrain");
        assert_eq!(f[0]["quote"], "pre-train the model on 36T tokens");
        assert_eq!(f[0]["verified"], true);
        // a corpus size or a vocabulary is not a training budget
        let c = para(
            "s1p2",
            "The corpus has 36T tokens. Our vocabulary is trained on 128K tokens.",
        );
        assert!(run(&c).facts.is_empty());
        let c = para("s1p3", "Our models are trained on a 15T-token corpus.");
        assert_eq!(run(&c).facts[0]["value"], 15_000_000_000_000_i64);
    }

    #[test]
    fn languages_and_context() {
        let c = para(
            "s1p1",
            "Our model supports 119 languages and a context length of 128K tokens.",
        );
        let o = run(&c);
        let by = |k: &str| o.facts.iter().find(|f| f["key"] == k).cloned();
        assert_eq!(by("languages").map(|f| f["value"].clone()), Some(json!(119)));
        assert_eq!(
            by("languages").map(|f| f["quote"].clone()),
            Some(json!("supports 119 languages"))
        );
        assert_eq!(by("context_length").map(|f| f["value"].clone()), Some(json!(131072)));
        assert!(o.facts.iter().all(|f| f["verified"] == true));
        let c = para("s1p2", "Qwen supports 29 languages.");
        assert!(run(&c).facts.is_empty());
        let c = para("s1p3", "We extend to a 1M context window.");
        assert_eq!(run(&c).facts[0]["value"], 1_048_576);
    }

    #[test]
    fn hyperparameter_table_one_row_per_parameter() {
        let c = table(
            &["", "1.7B", "9B"],
            &[
                &["Number of Layers", "24", "42"],
                &["Embedding Size", "2,048", "4,096"],
                &["Number of KV Heads (GQA)", "8", "8"],
                &["Sequence Length", "4,096", "4,096"],
                &["Position Encodings", "RoPE", "RoPE"],
                &["Tied Embeddings", "No", "No"],
            ],
        );
        let o = run(&c);
        assert!(o.covered.contains("T1"));
        let f = |m: &str, k: &str| o.facts.iter().find(|f| f["model"] == m && f["key"] == k).cloned();
        assert_eq!(f("9B", "num_layers").map(|f| f["value"].clone()), Some(json!(42)));
        assert_eq!(f("1.7B", "hidden_size").map(|f| f["value"].clone()), Some(json!(2048)));
        assert_eq!(
            f("9B", "other:num_key_value_heads").map(|f| f["value"].clone()),
            Some(json!(8))
        );
        assert_eq!(
            f("9B", "other:sequence_length").map(|f| f["value"].clone()),
            Some(json!(4096))
        );
        assert_eq!(
            f("9B", "other:tie_word_embeddings").map(|f| f["value"].clone()),
            Some(json!(false))
        );
        assert_eq!(
            f("9B", "other:position_encoding").map(|f| f["value"].clone()),
            Some(json!("RoPE"))
        );
        let q = f("9B", "num_layers").map(|f| f["quote"].clone());
        assert_eq!(q, Some(json!("Number of Layers | 24 | 42")));
        assert!(
            o.facts
                .iter()
                .all(|f| f["verified"] == true && f["stage"] == "pretrain")
        );
    }

    #[test]
    fn hyperparameter_table_one_row_per_model() {
        let c = table(
            &["Model", "Optimizer", "Sequence", "Max LR", "Layers"],
            &[
                &["Apertus 8B", "AdEMAMix", "4096", "1.1e-4", "32"],
                &["Apertus 70B", "AdEMAMix", "4096", "1.0e-5", "80"],
            ],
        );
        let o = run(&c);
        let f = o
            .facts
            .iter()
            .find(|f| f["model"] == "Apertus 70B" && f["key"] == "other:learning_rate_max")
            .cloned();
        assert_eq!(f.as_ref().map(|f| f["value"].clone()), Some(json!(1.0e-5)));
        assert_eq!(
            f.map(|f| f["quote"].clone()),
            Some(json!("Apertus 70B | AdEMAMix | 4096 | 1.0e-5 | 80"))
        );
        assert!(
            o.facts
                .iter()
                .any(|f| f["model"] == "Apertus 8B" && f["key"] == "optimizer" && f["value"] == "AdEMAMix")
        );
        assert!(
            o.facts
                .iter()
                .any(|f| f["model"] == "Apertus 8B" && f["key"] == "num_layers" && f["value"] == 32)
        );
    }

    #[test]
    fn result_tables_are_left_to_the_llm() {
        let c = table(
            &["Benchmark", "A", "B"],
            &[
                &["MMLU", "70.1", "71.2"],
                &["GSM8K", "80.0", "81.0"],
                &["Layers study", "1", "2"],
            ],
        );
        let o = run(&c);
        assert!(o.facts.is_empty() && o.covered.is_empty());
    }
}
