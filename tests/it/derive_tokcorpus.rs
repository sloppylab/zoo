//! Tokenizer corpus model, parent diff, normaliser lossiness and decode-speed bound: hand-built inputs, hand-computed
//! expectations. The modules are compiled straight from `src/` (the crate is a binary), with the two types they share
//! with `derive::specs` declared here.

use serde_json::{Value, json};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Raw {
    TokCfg,
    TokSummary,
    Tensors,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Out {
    pub key: String,
    pub value: Value,
    pub raw: Option<Value>,
    pub method: &'static str,
    pub source: &'static str,
    pub from: Raw,
    pub conf: f64,
}

impl Out {
    pub fn new(
        key: &str,
        value: Value,
        raw: Option<Value>,
        method: &'static str,
        source: &'static str,
        from: Raw,
        conf: f64,
    ) -> Self {
        Self {
            key: key.into(),
            value,
            raw,
            method,
            source,
            from,
            conf,
        }
    }
}

#[allow(dead_code, unused_imports)]
#[path = "../../src/derive/specs/speed.rs"]
pub mod speed;
#[allow(dead_code, unused_imports)]
#[path = "../../src/derive/specs/tokcorpus.rs"]
pub mod tokcorpus;
#[allow(dead_code, unused_imports)]
#[path = "../../src/derive/specs/tokstats.rs"]
pub mod tokstats;

fn get<'a>(o: &'a [Out], k: &str) -> Option<&'a Value> {
    o.iter().find(|x| x.key == k).map(|x| &x.value)
}

fn num(o: &[Out], k: &str) -> f64 {
    get(o, k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn unigram_tokenizer() -> Value {
    let ln = f64::ln;
    json!({
        "model": {"type": "Unigram", "unk_id": 0, "vocab": [
            ["<unk>", 0.0],
            ["\u{2581}the", ln(0.4)],
            ["\u{2581}при", ln(0.2)],
            ["();", ln(0.15)],
            ["12", ln(0.1)],
            ["世界", ln(0.1)],
            ["a", ln(0.05)]]},
        "added_tokens": [{"content": "<unk>", "special": true}]
    })
}

#[test]
fn unigram_mass_per_script_entropy_and_chars_per_token() {
    let c = tokcorpus::corpus(&unigram_tokenizer(), false);
    assert_eq!(c["kind"], json!("unigram_scores"));
    assert_eq!(c["n"], json!(6), "<unk> is left out");
    let s = &c["shares"];
    assert!(close(s["latin"].as_f64().unwrap_or(-1.0), 0.45, 1e-3), "{s}");
    assert!(close(s["cyrillic"].as_f64().unwrap_or(-1.0), 0.2, 1e-3));
    assert!(close(s["symbol"].as_f64().unwrap_or(-1.0), 0.15, 1e-3));
    assert!(close(s["digit"].as_f64().unwrap_or(-1.0), 0.1, 1e-3));
    assert!(close(s["han"].as_f64().unwrap_or(-1.0), 0.1, 1e-3));
    assert!(close(c["code_mass"].as_f64().unwrap_or(-1.0), 0.15, 1e-3), "only `();`");
    // -sum p log2 p = 0.528771 + 0.464386 + 0.410545 + 2 x 0.332193 + 0.216096
    assert!(close(c["entropy_bits"].as_f64().unwrap_or(-1.0), 2.284, 1e-3));
    assert!(close(c["top100_mass"].as_f64().unwrap_or(-1.0), 1.0, 1e-3));
    // 4 x 0.4 + 4 x 0.2 + 3 x 0.15 + 2 x 0.1 + 2 x 0.1 + 1 x 0.05, the space marker counted as a character
    assert!(close(c["chars_per_token"].as_f64().unwrap_or(-1.0), 3.3, 1e-3));

    let rows = tokcorpus::derive(&json!({"corpus": c}));
    assert_eq!(get(&rows, "tokc_kind"), Some(&json!("unigram_scores")));
    assert!(close(num(&rows, "tokc_latin_share"), 0.45, 1e-3));
    assert!(close(num(&rows, "tokc_cyrillic_share"), 0.2, 1e-3));
    assert!(close(num(&rows, "tokc_cjk_share"), 0.1, 1e-3));
    assert!(close(num(&rows, "tokc_digit_share"), 0.1, 1e-3));
    assert!(close(num(&rows, "tokc_code_share"), 0.15, 1e-3));
    assert!(close(num(&rows, "tokc_entropy_bits"), 2.284, 1e-3));
    assert!(close(num(&rows, "tokc_chars_per_token_est"), 3.3, 1e-3));
    assert_eq!(get(&rows, "tokc_dominant_script"), Some(&json!("latin")));
    assert_eq!(
        get(&rows, "tokc_multilingual_scripts"),
        Some(&json!(3)),
        "latin, cyrillic, han"
    );
    assert!(
        get(&rows, "tokc_first_code_merge_rank").is_none(),
        "no merge order for Unigram"
    );
}

fn bpe_tokenizer(merges: &[&str], extra_vocab: &[&str]) -> Value {
    let mut vocab = serde_json::Map::new();
    for (i, m) in merges.iter().enumerate() {
        let (a, b) = m.split_once(' ').unwrap_or(("", ""));
        vocab.insert(format!("{a}{b}"), json!(i));
    }
    for (i, t) in extra_vocab.iter().enumerate() {
        vocab.insert((*t).to_string(), json!(1000 + i));
    }
    json!({"model": {"type": "BPE", "vocab": vocab, "merges": merges}})
}

#[test]
fn bpe_windows_and_first_ranks_follow_merge_order() {
    let t = bpe_tokenizer(
        &["t h", "th e", "п р", "( )", "пр и", "i n", "in g", "= ="],
        &["t", "h", "e"],
    );
    let c = tokcorpus::corpus(&t, false);
    assert_eq!(c["kind"], json!("bpe_merge_order"));
    let w = &c["early_1k"];
    assert_eq!(w["n"], json!(8));
    assert!(
        close(w["shares"]["latin"].as_f64().unwrap_or(-1.0), 0.5, 1e-4),
        "th the in ing"
    );
    assert!(
        close(w["shares"]["cyrillic"].as_f64().unwrap_or(-1.0), 0.25, 1e-4),
        "пр при"
    );
    assert!(
        close(w["shares"]["symbol"].as_f64().unwrap_or(-1.0), 0.25, 1e-4),
        "() =="
    );
    assert!(
        close(w["code"].as_f64().unwrap_or(-1.0), 0.25, 1e-4),
        "() and == are code-like"
    );
    assert_eq!(c["all"], c["early_10k"]);
    assert_eq!(c["first_merge_rank"]["latin"], json!(0));
    assert_eq!(c["first_merge_rank"]["cyrillic"], json!(2));
    assert_eq!(c["first_merge_rank"]["han"], Value::Null);
    assert_eq!(c["first_code_merge_rank"], json!(3));
    assert_eq!(c["rank_script_profile"], json!([]), "fewer than 20 merges");

    let rows = tokcorpus::derive(&json!({"corpus": c}));
    assert_eq!(get(&rows, "tokc_kind"), Some(&json!("bpe_merge_order")));
    assert_eq!(get(&rows, "tokc_first_code_merge_rank"), Some(&json!(3)));
    assert_eq!(get(&rows, "tokc_first_cyrillic_merge_rank"), Some(&json!(2)));
    assert!(
        get(&rows, "tokc_first_cjk_merge_rank").is_none(),
        "no CJK merge: no row"
    );
    assert!(close(num(&rows, "tokc_code_share"), 0.25, 1e-4));
    assert_eq!(get(&rows, "tokc_dominant_script"), Some(&json!("latin")));
    assert!(get(&rows, "tokc_entropy_bits").is_none());
}

#[test]
fn bpe_early_windows_differ_when_cyrillic_comes_late() {
    // 1000 Latin merges, then 5 Cyrillic ones
    let mut merges: Vec<String> = (0..1000).map(|i| format!("x y{i}")).collect();
    merges.extend((0..5).map(|i| format!("п р{i}")));
    let refs: Vec<&str> = merges.iter().map(String::as_str).collect();
    let c = tokcorpus::corpus(&bpe_tokenizer(&refs, &[]), false);
    assert_eq!(c["early_1k"]["n"], json!(1000));
    assert_eq!(
        c["early_1k"]["shares"]["cyrillic"],
        Value::Null,
        "none in the first 1000"
    );
    assert_eq!(c["early_10k"]["n"], json!(1005));
    assert!(close(
        c["early_10k"]["shares"]["cyrillic"].as_f64().unwrap_or(-1.0),
        5.0 / 1005.0,
        1e-4
    ));
    assert_eq!(c["first_merge_rank"]["cyrillic"], json!(1000));
    assert_eq!(c["first_code_merge_rank"], Value::Null);
    let p = c["rank_script_profile"].as_array().map_or(0, Vec::len);
    assert_eq!(p, 20);
    assert_eq!(c["rank_script_profile"][0][0], json!("latin"));
    let rows = tokcorpus::derive(&json!({"corpus": c}));
    assert!(get(&rows, "tokc_first_code_merge_rank").is_none());
    assert_eq!(
        get(&rows, "tokc_multilingual_scripts"),
        Some(&json!(1)),
        "cyrillic is 0.5%, below 1%"
    );
}

#[test]
fn analyze_stores_corpus_and_normalizer_facts_in_a_small_summary() {
    let mut t = bpe_tokenizer(&["t h", "th e"], &["t", "h", "e"]);
    t["normalizer"] = json!({"type": "NFKC"});
    let a = tokstats::analyze(&t);
    assert_eq!(a["corpus"]["kind"], json!("bpe_merge_order"));
    assert_eq!(a["normalizer_facts"]["desc"], json!("NFKC"));
    assert!(a["corpus"].to_string().len() < 4096);
    let rows = tokcorpus::derive(&a);
    assert!(get(&rows, "tokc_kind").is_some());
    // WordPiece: only the vocabulary order, flagged as assumed
    let wp = tokcorpus::corpus(
        &json!({"model": {"type": "WordPiece", "vocab": {"[UNK]": 0, "the": 1, "при": 2}},
                "added_tokens": [{"content": "[UNK]", "special": true}]}),
        false,
    );
    assert_eq!(wp["kind"], json!("wordpiece_order"));
    assert_eq!(wp["order_is_frequency"], json!("assumed"));
    assert_eq!(wp["first_merge_rank"]["cyrillic"], json!(1));
}

#[test]
fn added_tokens_diff_lists_kinds_and_template_change() {
    let parent = json!({
        "added_tokens_decoder": {
            "0": {"content": "<pad>", "special": true},
            "1": {"content": "<|im_start|>", "special": true}},
        "chat_template": "{{ a }}"});
    let child = json!({
        "added_tokens_decoder": {
            "0": {"content": "<pad>", "special": true},
            "2": {"content": "<|fim_prefix|>", "special": false},
            "3": {"content": "<think>", "special": false},
            "4": {"content": "<tool_call>", "special": false},
            "5": {"content": "<|image_pad|>", "special": true},
            "6": {"content": "<|endoftext|>", "special": true}},
        "chat_template": "{{ b }}"});
    let d = tokcorpus::added_vs_parent(&child, &parent);
    assert_eq!(d["added_count"], json!(5));
    assert_eq!(d["removed_count"], json!(1), "<|im_start|> is gone");
    assert_eq!(d["template_changed"], json!(true));
    let rows = tokcorpus::derive_diff(&child, &parent, "acme/base");
    assert_eq!(get(&rows, "tok_added_vs_parent_count"), Some(&json!(5)));
    assert_eq!(get(&rows, "tok_removed_vs_parent_count"), Some(&json!(1)));
    assert_eq!(
        get(&rows, "tok_added_vs_parent"),
        Some(&json!("<|fim_prefix|>,<think>,<tool_call>,<|image_pad|>,<|endoftext|>"))
    );
    assert_eq!(
        get(&rows, "tok_added_kinds"),
        Some(&json!("fim,tool,reasoning,media,other"))
    );
    assert_eq!(get(&rows, "tok_template_changed_vs_parent"), Some(&json!(true)));
    assert_eq!(get(&rows, "tok_parent_repo"), Some(&json!("acme/base")));
    // no template on one side: unknown, no row
    let rows = tokcorpus::derive_diff(&json!({"added_tokens_decoder": {}}), &parent, "acme/base");
    assert!(get(&rows, "tok_template_changed_vs_parent").is_none());
    assert_eq!(get(&rows, "tok_added_vs_parent_count"), Some(&json!(0)));
}

fn flags(t: &Value) -> Vec<Out> {
    tokcorpus::derive_normalizer(&json!({"normalizer_facts": tokcorpus::normalizer_facts(t)}))
}

#[test]
fn normalizer_flags_for_nfkc_lowercase_and_a_sequence() {
    let nl = json!({"normalizer": {"type": "Sequence", "normalizers": [{"type": "NFKC"}, {"type": "Lowercase"}]},
                    "model": {"type": "BPE"}});
    let r = flags(&nl);
    assert_eq!(get(&r, "tok_normalizer"), Some(&json!("NFKC+Lowercase")));
    assert_eq!(get(&r, "tok_lossy_lowercase"), Some(&json!(true)));
    assert_eq!(get(&r, "tok_lossy_unicode_form"), Some(&json!(true)));
    assert_eq!(get(&r, "tok_lossy_strip_accents"), Some(&json!(false)));
    assert_eq!(get(&r, "tok_lossy_whitespace"), Some(&json!(false)));
    assert_eq!(get(&r, "tok_roundtrip_safe"), Some(&json!(false)));

    // Llama-style: Prepend + Replace of one space is lossless; NFC is not lossy
    let ll = json!({"normalizer": {"type": "Sequence", "normalizers": [
        {"type": "NFC"}, {"type": "Prepend", "prepend": "\u{2581}"},
        {"type": "Replace", "pattern": {"String": " "}, "content": "\u{2581}"}]},
        "model": {"type": "BPE"}});
    let r = flags(&ll);
    assert_eq!(get(&r, "tok_normalizer"), Some(&json!("NFC+Prepend+Replace")));
    assert_eq!(get(&r, "tok_roundtrip_safe"), Some(&json!(true)));

    // whitespace runs collapsed, accents stripped by the Bert normaliser (lowercase on, strip_accents unset)
    let ws = json!({"normalizer": {"type": "Sequence", "normalizers": [
        {"type": "Replace", "pattern": {"Regex": " {2,}"}, "content": " "},
        {"type": "BertNormalizer", "lowercase": true, "strip_accents": null}]},
        "model": {"type": "BPE"}});
    let r = flags(&ws);
    assert_eq!(get(&r, "tok_lossy_whitespace"), Some(&json!(true)));
    assert_eq!(get(&r, "tok_lossy_strip_accents"), Some(&json!(true)));
    assert_eq!(get(&r, "tok_lossy_lowercase"), Some(&json!(true)));

    // none; Metaspace "always" loses the leading space; WordPiece loses all whitespace
    let none = flags(&json!({"model": {"type": "BPE"}}));
    assert_eq!(get(&none, "tok_normalizer"), Some(&json!("none")));
    assert_eq!(get(&none, "tok_roundtrip_safe"), Some(&json!(true)));
    let ms =
        flags(&json!({"pre_tokenizer": {"type": "Metaspace", "prepend_scheme": "always"}, "model": {"type": "BPE"}}));
    assert_eq!(get(&ms, "tok_lossy_whitespace"), Some(&json!(true)));
    let wp = flags(&json!({"model": {"type": "WordPiece"}}));
    assert_eq!(get(&wp, "tok_lossy_whitespace"), Some(&json!(true)));
}

#[test]
fn decode_speed_bound_on_the_4090_is_bandwidth_over_bytes() {
    let o = speed::derive(1e9, 1e9, &speed::BITS, None, None);
    // bf16: 2e9 bytes per token; 1008e9 / 2e9 = 504; int4 at 4.5 bits: 0.5625e9 bytes, 1008e9 / 0.5625e9 = 1792
    assert!(close(num(&o, "speed_bound_tps_4090_bf16"), 504.0, 0.05));
    assert!(close(num(&o, "speed_bound_tps_4090_int4"), 1792.0, 0.05));
    assert!(
        close(num(&o, "speed_est_tps_4090_bf16"), 302.4, 0.05),
        "x EFFICIENCY 0.6"
    );
    assert!(close(num(&o, "speed_bound_tps_mac_bf16"), 200.0, 0.05), "400e9 / 2e9");
    assert!(close(num(&o, "speed_bound_tps_ddr5_int4"), 80e9 / 0.5625e9, 0.05));
    assert!(
        get(&o, "speed_bound_tps_ddr5_bf16").is_none(),
        "ddr5 is only emitted for int4"
    );
    assert_eq!(
        get(&o, "speed_active_bytes_per_token_bf16"),
        Some(&json!(2_000_000_000))
    );
    assert_eq!(o.iter().filter(|x| x.key.starts_with("speed_bound_tps_")).count(), 5);
    assert_eq!(o.iter().filter(|x| x.key.starts_with("speed_est_tps_")).count(), 5);
    assert!(o.iter().all(|x| x.method == "calc" && x.from == Raw::Tensors));
}

#[test]
fn decode_speed_adds_the_kv_read_and_skips_devices_the_weights_do_not_fit() {
    // 100 kB of KV per token x 4096 = 409.6 MB on top of 2 GB of bf16 weights
    let o = speed::derive(1e9, 1e9, &speed::BITS, Some(100_000.0), Some(131_072.0));
    assert!(close(num(&o, "speed_bound_tps_4090_bf16"), 1008e9 / 2.4096e9, 0.05));
    // a short-context model caps the reference context
    let o = speed::derive(1e9, 1e9, &speed::BITS, Some(100_000.0), Some(1000.0));
    assert!(close(num(&o, "speed_bound_tps_4090_bf16"), 1008e9 / 2.1e9, 0.05));
    // 8e10 parameters: 45 GB at int4 fits none of the 24 / 32 / 32 GiB devices
    let o = speed::derive(8e10, 8e10, &speed::BITS, None, None);
    assert!(
        o.iter()
            .all(|x| !x.key.starts_with("speed_bound_tps_") && !x.key.starts_with("speed_est_tps_"))
    );
    // 5e10 parameters: 28 GB at int4 does not fit 24 GiB but fits a 32 GiB Mac; bf16 fits nowhere
    let o = speed::derive(5e10, 5e10, &speed::BITS, None, None);
    assert!(get(&o, "speed_bound_tps_4090_int4").is_none());
    assert!(get(&o, "speed_bound_tps_mac_int4").is_some());
    assert!(get(&o, "speed_bound_tps_mac_bf16").is_none());
    // MoE: 1e9 active of 5e10 total still needs all weights in memory
    let o = speed::derive(1e9, 5e10, &speed::BITS, None, None);
    assert!(get(&o, "speed_bound_tps_4090_int4").is_none());
    assert!(close(num(&o, "speed_bound_tps_mac_int4"), 400e9 / 0.5625e9, 0.05));
}
