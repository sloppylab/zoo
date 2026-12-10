//! What a `tokenizer.json` says about the vocabulary, computed once while the megabytes are in memory (`zoo fetch-files --big`)
//! and kept in the small `#tokenizer.json.summary` payload; `files.rs` turns the summary into spec rows.
//!
//! Pure: JSON in, JSON out. Covers: script shares of the vocabulary, code / digit / whitespace tokens, the pre-tokenizer
//! (regex and style), a MinHash of the vocabulary (tokenizer lineage), and tokens per word on a built-in reference text.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};

/// MinHash signature length: Jaccard error is about 1/sqrt(128) = 9% worst case, 3% near 0 or 1.
pub const MINHASH_K: usize = 128;

/// GPT-2 `bytes_to_unicode`: byte-level BPE writes every byte as one printable character.
fn byte_chars() -> [char; 256] {
    let mut out = ['\0'; 256];
    let mut n = 0u32;
    for b in 0u32..256 {
        let direct = (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
        let cp = if direct {
            b
        } else {
            n += 1;
            255 + n
        };
        out[b as usize] = char::from_u32(cp).unwrap_or('?');
    }
    out
}

/// Text of a byte-level token; `None` when the bytes are not valid UTF-8 on their own (a fragment of a character).
fn decode_byte_level(tok: &str, inv: &HashMap<char, u8>) -> Option<String> {
    let bytes: Option<Vec<u8>> = tok.chars().map(|c| inv.get(&c).copied()).collect();
    String::from_utf8(bytes?).ok()
}

/// Unicode block of a letter.
pub(super) fn script_of(c: char) -> &'static str {
    match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => "latin",
        0x370..=0x3FF | 0x1F00..=0x1FFF => "greek",
        0x400..=0x52F => "cyrillic",
        0x590..=0x5FF => "hebrew",
        0x600..=0x6FF | 0x750..=0x77F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => "arabic",
        0x900..=0x97F => "devanagari",
        0x980..=0x9FF => "bengali",
        0xE00..=0xE7F => "thai",
        0x3040..=0x30FF => "kana",
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => "hangul",
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF => "han",
        _ => "other_script",
    }
}

/// One category per token: a script, `digit`, `whitespace`, `symbol` or `byte_fragment`.
pub fn category(s: &str) -> &'static str {
    if s.chars().all(char::is_whitespace) {
        return "whitespace";
    }
    let t = s.trim_start();
    if t.chars().all(|c| c.is_numeric()) {
        return "digit";
    }
    s.chars().find(|c| c.is_alphabetic()).map_or("symbol", script_of)
}

const KEYWORDS: [&str; 24] = [
    "def", "return", "function", "class", "import", "public", "void", "const", "self", "static", "int", "string",
    "var", "let", "elif", "else", "while", "for", "struct", "impl", "fn", "true", "false", "null",
];

/// Heuristic: looks like source code (keyword, snake_case, or a bracket/operator cluster such as `){` or `();`).
pub fn is_code_like(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    if KEYWORDS.contains(&t) && s.starts_with(char::is_whitespace) {
        return true;
    }
    let has_letter = t.chars().any(char::is_alphabetic);
    if has_letter {
        return t.contains('_') && t.chars().any(|c| c.is_ascii_lowercase());
    }
    t.chars().count() >= 2 && t.chars().any(|c| "{}()[];=<>".contains(c)) && t.chars().all(|c| c.is_ascii_punctuation())
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// MinHash of a set of strings: per seed, the smallest hash (32 bits kept).
pub fn minhash<'a>(items: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut sig = vec![u32::MAX; MINHASH_K];
    for it in items {
        let h = fnv(it);
        for (i, s) in sig.iter_mut().enumerate() {
            let v = (splitmix(h ^ splitmix(i as u64)) >> 32) as u32;
            if v < *s {
                *s = v;
            }
        }
    }
    sig
}

/// Estimated Jaccard similarity of two vocabularies from their signatures.
pub fn jaccard(a: &[u32], b: &[u32]) -> Option<f64> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let eq = a.iter().zip(b).filter(|(x, y)| x == y).count();
    Some(eq as f64 / a.len() as f64)
}

/// Family a stored repository's tokenizer is filed under, from its name.
pub fn family_of(repo: &str) -> String {
    let l = repo.to_lowercase();
    const FAMILIES: [(&str, &str); 24] = [
        ("qwen", "Qwen"),
        ("llama", "Llama"),
        ("gemma", "Gemma"),
        ("mixtral", "Mistral"),
        ("mistral", "Mistral"),
        ("deepseek", "DeepSeek"),
        ("phi-", "Phi"),
        ("olmo", "OLMo"),
        ("smollm", "SmolLM"),
        ("glm", "GLM"),
        ("kimi", "Kimi"),
        ("moonshot", "Kimi"),
        ("minimax", "MiniMax"),
        ("nemotron", "Nemotron"),
        ("falcon", "Falcon"),
        ("granite", "Granite"),
        ("pythia", "GPT-NeoX"),
        ("gpt-neox", "GPT-NeoX"),
        ("gpt2", "GPT-2"),
        ("bert", "BERT"),
        ("t5", "T5"),
        ("yi-", "Yi"),
        ("starcoder", "StarCoder"),
        ("command-r", "Command"),
    ];
    FAMILIES
        .iter()
        .find(|(k, _)| l.contains(k))
        .map_or_else(|| repo.to_string(), |(_, f)| (*f).to_string())
}

/// Pre-tokenizer facts from the `pre_tokenizer` node (single, or nested in a `Sequence`).
pub fn pretok_facts(t: &Value) -> Value {
    fn walk(n: &Value, regex: &mut Vec<String>, f: &mut BTreeMap<&'static str, Value>) {
        match n.get("type").and_then(Value::as_str) {
            Some("Sequence") => {
                for c in n.get("pretokenizers").and_then(Value::as_array).into_iter().flatten() {
                    walk(c, regex, f);
                }
            }
            Some("Split") => {
                if let Some(r) = n.pointer("/pattern/Regex").and_then(Value::as_str) {
                    regex.push(r.to_string());
                }
            }
            Some("ByteLevel") => {
                f.insert("byte_level", json!(true));
                f.insert(
                    "byte_level_use_regex",
                    json!(n.get("use_regex").and_then(Value::as_bool).unwrap_or(true)),
                );
            }
            Some("Digits") => {
                f.insert(
                    "digits_individual",
                    json!(n.get("individual_digits").and_then(Value::as_bool).unwrap_or(false)),
                );
            }
            Some("Metaspace") => {
                f.insert("metaspace", json!(true));
            }
            _ => {}
        }
    }
    let mut regex = Vec::new();
    let mut f = BTreeMap::new();
    if let Some(p) = t.get("pre_tokenizer").filter(|p| !p.is_null()) {
        walk(p, &mut regex, &mut f);
    }
    let mut o = serde_json::Map::new();
    o.insert("regex".into(), json!(regex));
    for (k, v) in f {
        o.insert(k.into(), v);
    }
    Value::Object(o)
}

/// `gpt2`, `llama3`, `qwen`, `sentencepiece`, `other` or `none`, from the facts in the summary.
pub fn pretok_style(p: &Value) -> &'static str {
    let regex: Vec<&str> = p
        .get("regex")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let all = regex.join("\n");
    let flag = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
    if all.contains("\\p{N}{1,3}") {
        "llama3"
    } else if all.contains("(?i:'s|'t|'re|'ve|'m|'ll|'d)") && all.contains("|\\p{N}|") {
        "qwen"
    } else if all.contains("'s|'t|'re|'ve|'m|'ll|'d") && all.contains("?\\p{L}+") {
        "gpt2"
    } else if !all.is_empty() {
        "other"
    } else if flag("byte_level") && p.get("byte_level_use_regex").and_then(Value::as_bool) != Some(false) {
        "gpt2"
    } else if flag("metaspace") {
        "sentencepiece"
    } else {
        "none"
    }
}

/// How numbers are split: from the pre-tokenizer when it says, else from the longest all-digit token in the vocabulary.
pub fn digit_splitting(p: &Value, max_digit_len: i64) -> String {
    if p.get("digits_individual").and_then(Value::as_bool) == Some(true) {
        return "single digits".into();
    }
    match pretok_style(p) {
        "llama3" => "groups of up to 3".into(),
        "qwen" => "single digits".into(),
        _ if max_digit_len <= 1 => "single digits".into(),
        _ => format!("merged digits (longest token {max_digit_len})"),
    }
}

/// Vocabulary as (token, decoded text); decoded is `None` for incomplete byte fragments. Special tokens are left out.
pub(super) fn vocab_texts(t: &Value, byte_level: bool) -> Vec<(String, Option<String>)> {
    let model = &t["model"];
    let toks: Vec<String> = match model.get("vocab") {
        Some(Value::Object(o)) => o.keys().cloned().collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|e| e.get(0).and_then(Value::as_str).or_else(|| e.as_str()))
            .map(str::to_string)
            .collect(),
        _ => return Vec::new(),
    };
    let special: HashSet<&str> = t
        .get("added_tokens")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|a| a.get("special").and_then(Value::as_bool) == Some(true))
        .filter_map(|a| a.get("content").and_then(Value::as_str))
        .collect();
    let chars = byte_chars();
    let inv: HashMap<char, u8> = chars.iter().enumerate().map(|(b, c)| (*c, b as u8)).collect();
    toks.into_iter()
        .filter(|s| !special.contains(s.as_str()))
        .map(|s| {
            let text = if byte_level {
                decode_byte_level(&s, &inv)
            } else {
                Some(s.replace('\u{2581}', " "))
            };
            (s, text)
        })
        .collect()
}

const REFERENCE: [(&str, &str); 5] = [
    (
        "en",
        "the quick brown fox jumps over the lazy dog while the sun sets slowly behind the old stone bridge and a small boat drifts down the river carrying fresh bread to the village market where people gather every morning to talk about the weather and the news",
    ),
    (
        "de",
        "der schnelle braune fuchs springt über den faulen hund während die sonne langsam hinter der alten steinbrücke untergeht und ein kleines boot den fluss hinunter treibt und frisches brot zum dorfmarkt bringt wo sich die menschen jeden morgen versammeln",
    ),
    (
        "fr",
        "le renard brun et rapide saute par dessus le chien paresseux pendant que le soleil se couche lentement derrière le vieux pont de pierre et qu un petit bateau descend la rivière en portant du pain frais au marché du village",
    ),
    (
        "es",
        "el rápido zorro marrón salta sobre el perro perezoso mientras el sol se pone lentamente detrás del viejo puente de piedra y un pequeño barco baja por el río llevando pan fresco al mercado del pueblo donde la gente se reúne cada mañana",
    ),
    (
        "ru",
        "быстрая коричневая лиса прыгает через ленивую собаку пока солнце медленно садится за старым каменным мостом и маленькая лодка плывёт по реке и везёт свежий хлеб на деревенский рынок где люди собираются каждое утро",
    ),
];

/// BPE merge ranks from `model.merges` (`"a b"` strings or `["a","b"]` pairs).
pub(super) fn merge_ranks(model: &Value) -> HashMap<(String, String), usize> {
    let mut m = HashMap::new();
    for (i, e) in model
        .get("merges")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let pair = match e {
            Value::String(s) => s.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())),
            Value::Array(a) => match (a.first().and_then(Value::as_str), a.get(1).and_then(Value::as_str)) {
                (Some(x), Some(y)) => Some((x.to_string(), y.to_string())),
                _ => None,
            },
            _ => None,
        };
        if let Some(p) = pair {
            m.entry(p).or_insert(i);
        }
    }
    m
}

/// Tokens a BPE gives one word (already prefixed with its space marker). Symbols missing from the vocabulary count as
/// their UTF-8 bytes (byte fallback) or one token.
fn bpe_count(word: &str, ranks: &HashMap<(String, String), usize>, vocab: &HashSet<&str>, fallback: bool) -> usize {
    let mut sym: Vec<String> = word.chars().map(String::from).collect();
    loop {
        let best = (0..sym.len().saturating_sub(1))
            .filter_map(|i| ranks.get(&(sym[i].clone(), sym[i + 1].clone())).map(|r| (*r, i)))
            .min();
        let Some((_, i)) = best else { break };
        let merged = format!("{}{}", sym[i], sym[i + 1]);
        sym.splice(i..=i + 1, [merged]);
    }
    sym.iter()
        .map(|s| {
            if vocab.contains(s.as_str()) || !fallback {
                1
            } else {
                s.len()
            }
        })
        .sum()
}

/// Tokens per whitespace-separated word on the built-in reference sentences. BPE only (byte-level or `▁` metaspace);
/// `None` for Unigram and WordPiece, where this method would not be the tokenizer's own algorithm.
fn tokens_per_word(t: &Value, byte_level: bool) -> Option<Value> {
    let model = &t["model"];
    if model.get("type").and_then(Value::as_str) != Some("BPE") {
        return None;
    }
    let vocab: HashSet<&str> = model.get("vocab")?.as_object()?.keys().map(String::as_str).collect();
    let metaspace = !byte_level && vocab.iter().any(|k| k.starts_with('\u{2581}'));
    if !byte_level && !metaspace {
        return None;
    }
    let ranks = merge_ranks(model);
    if ranks.is_empty() {
        return None;
    }
    let chars = byte_chars();
    let fallback = model.get("byte_fallback").and_then(Value::as_bool) == Some(true);
    let mut out = serde_json::Map::new();
    for (lang, text) in REFERENCE {
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut total = 0usize;
        for (i, w) in words.iter().enumerate() {
            let w = if byte_level {
                let prefixed = if i == 0 { (*w).to_string() } else { format!(" {w}") };
                prefixed.bytes().map(|b| chars[b as usize]).collect::<String>()
            } else {
                format!("\u{2581}{w}")
            };
            total += bpe_count(&w, &ranks, &vocab, fallback);
        }
        out.insert(
            lang.into(),
            json!((total as f64 / words.len() as f64 * 1000.0).round() / 1000.0),
        );
    }
    Some(Value::Object(out))
}

/// Everything the summary keeps beyond type and sizes. Keys: `pretok`, `vocab_stats`, `minhash`, `tokens_per_word`,
/// `corpus` (frequency model of the training corpus, `tokcorpus::corpus`), `normalizer_facts` (`tokcorpus::normalizer_facts`).
pub fn analyze(t: &Value) -> Value {
    let pre = pretok_facts(t);
    let byte_level = pre.get("byte_level").and_then(Value::as_bool) == Some(true);
    let vocab = vocab_texts(t, byte_level);
    let mut o = serde_json::Map::new();
    o.insert("pretok".into(), pre);
    if !vocab.is_empty() {
        let n = vocab.len() as f64;
        let mut cats: BTreeMap<&str, usize> = BTreeMap::new();
        let (mut code, mut digit, mut max_digit, mut ws, mut indent) = (0usize, 0usize, 0i64, 0usize, 0usize);
        for (_, text) in &vocab {
            let Some(s) = text else {
                *cats.entry("byte_fragment").or_default() += 1;
                continue;
            };
            let c = category(s);
            *cats.entry(c).or_default() += 1;
            match c {
                "digit" => {
                    digit += 1;
                    max_digit = max_digit.max(s.trim_start().chars().count() as i64);
                }
                "whitespace" => {
                    ws += 1;
                    if s.chars().count() >= 2 {
                        indent += 1;
                    }
                }
                _ => {}
            }
            if is_code_like(s) {
                code += 1;
            }
        }
        let shares: serde_json::Map<String, Value> = cats
            .iter()
            .map(|(k, v)| ((*k).to_string(), json!((*v as f64 / n * 10000.0).round() / 10000.0)))
            .collect();
        o.insert(
            "vocab_stats".into(),
            json!({"n": vocab.len(), "scripts": shares, "code_like": code, "digit_tokens": digit,
                   "max_digit_len": max_digit, "whitespace_tokens": ws, "indent_tokens": indent}),
        );
        let texts: Vec<&str> = vocab.iter().filter_map(|(_, t)| t.as_deref()).collect();
        o.insert("minhash".into(), json!(minhash(texts.iter().copied())));
    }
    if let Some(v) = tokens_per_word(t, byte_level) {
        o.insert("tokens_per_word".into(), v);
    }
    let corpus = super::tokcorpus::corpus(t, byte_level);
    if !corpus.is_null() {
        o.insert("corpus".into(), corpus);
    }
    o.insert("normalizer_facts".into(), super::tokcorpus::normalizer_facts(t));
    Value::Object(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bl(s: &str) -> String {
        let c = byte_chars();
        s.bytes().map(|b| c[b as usize]).collect()
    }

    #[test]
    fn byte_level_roundtrip_and_script_categories() {
        assert_eq!(bl(" a"), "\u{120}a", "space is Ġ");
        let inv: HashMap<char, u8> = byte_chars().iter().enumerate().map(|(b, c)| (*c, b as u8)).collect();
        assert_eq!(decode_byte_level(&bl(" привет"), &inv).as_deref(), Some(" привет"));
        let half: String = bl("я").chars().take(1).collect();
        assert_eq!(decode_byte_level(&half, &inv), None, "half a character");
        assert_eq!(category(" the"), "latin");
        assert_eq!(category(" привет"), "cyrillic");
        assert_eq!(category("世界"), "han");
        assert_eq!(category("123"), "digit");
        assert_eq!(category("    "), "whitespace");
        assert_eq!(category("=="), "symbol");
        assert!(is_code_like("){") && is_code_like(" return") && is_code_like("snake_case") && !is_code_like(" the"));
    }

    #[test]
    fn minhash_estimates_overlap() {
        let a: Vec<String> = (0..2000).map(|i| format!("tok{i}")).collect();
        let b: Vec<String> = (1000..3000).map(|i| format!("tok{i}")).collect(); // true Jaccard 1/3
        let sa = minhash(a.iter().map(String::as_str));
        let sb = minhash(b.iter().map(String::as_str));
        let j = jaccard(&sa, &sb).unwrap_or(0.0);
        assert!((j - 1.0 / 3.0).abs() < 0.12, "{j}");
        assert_eq!(jaccard(&sa, &sa), Some(1.0));
        assert_eq!(family_of("Qwen/Qwen3-8B"), "Qwen");
        assert_eq!(family_of("acme/unknown-1b"), "acme/unknown-1b");
    }

    #[test]
    fn pretokenizer_styles_from_real_patterns() {
        let llama3 = json!({"pre_tokenizer": {"type": "Sequence", "pretokenizers": [
            {"type": "Split", "pattern": {"Regex": "(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\\r\\n\\p{L}\\p{N}]?\\p{L}+|\\p{N}{1,3}| ?[^\\s\\p{L}\\p{N}]+[\\r\\n]*"}},
            {"type": "ByteLevel", "use_regex": false}]}});
        let qwen = json!({"pre_tokenizer": {"type": "Sequence", "pretokenizers": [
            {"type": "Split", "pattern": {"Regex": "(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\\r\\n\\p{L}\\p{N}]?\\p{L}+|\\p{N}| ?[^\\s\\p{L}\\p{N}]+[\\r\\n]*"}},
            {"type": "ByteLevel", "use_regex": false}]}});
        let gpt2 = json!({"pre_tokenizer": {"type": "ByteLevel", "add_prefix_space": false}});
        let sp = json!({"pre_tokenizer": {"type": "Metaspace"}});
        let digits = json!({"pre_tokenizer": {"type": "Sequence", "pretokenizers": [{"type": "Digits", "individual_digits": true}]}});
        assert_eq!(pretok_style(&pretok_facts(&llama3)), "llama3");
        assert_eq!(pretok_style(&pretok_facts(&qwen)), "qwen");
        assert_eq!(pretok_style(&pretok_facts(&gpt2)), "gpt2");
        assert_eq!(pretok_style(&pretok_facts(&sp)), "sentencepiece");
        assert_eq!(pretok_style(&pretok_facts(&json!({}))), "none");
        assert_eq!(digit_splitting(&pretok_facts(&llama3), 3), "groups of up to 3");
        assert_eq!(digit_splitting(&pretok_facts(&qwen), 1), "single digits");
        assert_eq!(digit_splitting(&pretok_facts(&digits), 9), "single digits");
        assert_eq!(
            digit_splitting(&pretok_facts(&gpt2), 5),
            "merged digits (longest token 5)"
        );
    }

    #[test]
    fn analyze_counts_vocab_and_tokens_per_word() {
        let g = |s: &str| bl(s);
        // tiny byte-level BPE: " the" is one token, everything else falls to single characters
        let mut vocab = serde_json::Map::new();
        let mut i = 0;
        for c in byte_chars() {
            vocab.insert(c.to_string(), json!(i));
            i += 1;
        }
        for t in [g(" t") + "h", g(" th") + "e", g(" the")] {
            vocab.insert(t, json!(i));
            i += 1;
        }
        vocab.insert(g(" 12345"), json!(i));
        vocab.insert("<|end|>".into(), json!(i + 1));
        let tj = json!({"model": {"type": "BPE", "vocab": vocab,
                                  "merges": [format!("{} h", g(" t")), format!("{} e", g(" th"))]},
                        "added_tokens": [{"content": "<|end|>", "special": true}],
                        "pre_tokenizer": {"type": "ByteLevel"}});
        let a = analyze(&tj);
        assert_eq!(a["vocab_stats"]["max_digit_len"], json!(5));
        assert_eq!(
            a["vocab_stats"]["digit_tokens"].as_i64().map(|x| x >= 11),
            Some(true),
            "0-9 and ' 12345'"
        );
        assert!(a["minhash"].as_array().map(Vec::len) == Some(MINHASH_K));
        let en = a["tokens_per_word"]["en"].as_f64().unwrap_or(0.0);
        assert!(en > 3.0, "mostly single characters: {en}");
        assert_eq!(a["pretok"]["byte_level"], json!(true));
        // Unigram: no tokens-per-word, no panic
        let u = analyze(&json!({"model": {"type": "Unigram", "vocab": [["▁a", -1.0], ["b", -2.0]]}}));
        assert!(u.get("tokens_per_word").is_none());
        assert_eq!(u["vocab_stats"]["n"], json!(2));
    }
}
