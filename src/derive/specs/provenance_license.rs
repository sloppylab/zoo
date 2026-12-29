//! Item 74: classifies the repository's LICENSE file by distinctive phrases and compares it with the card's license tag.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Prov, csv, put};
use crate::derive::specs::{Out, Raw};

/// Lowercase, straight quotes, single spaces.
pub(super) fn normalise(text: &str) -> String {
    let t: String = text
        .chars()
        .map(|c| match c {
            '\u{201c}' | '\u{201d}' => '"',
            '\u{2018}' | '\u{2019}' => '\'',
            c => c,
        })
        .collect();
    t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Restriction phrases found in the normalised text.
pub(super) fn restrictions(n: &str) -> Vec<&'static str> {
    let any = |ps: &[&str]| ps.iter().any(|p| n.contains(p));
    let table: [(&str, bool); 7] = [
        (
            "non-commercial",
            any(&[
                "non-commercial",
                "noncommercial",
                "non commercial",
                "not for commercial",
            ]),
        ),
        (
            "research-only",
            any(&[
                "research purposes only",
                "research use only",
                "for research only",
                "solely for research",
            ]),
        ),
        (
            "no-derivatives",
            any(&["noderivatives", "no derivatives", "no-derivatives"]),
        ),
        (
            "acceptable-use-policy",
            any(&["acceptable use policy", "prohibited use policy", "acceptable use"]),
        ),
        (
            "attribution-required",
            any(&[
                "appropriate credit",
                "provide attribution",
                "attribution notice",
                "built with",
            ]),
        ),
        (
            "share-alike",
            any(&["sharealike", "share-alike", "share alike", "copyleft"]),
        ),
        (
            "naming-requirement",
            any(&[
                "built with llama",
                "built with meta llama",
                "at the beginning of any such ai model name",
            ]),
        ),
    ];
    table.iter().filter(|(_, hit)| *hit).map(|(k, _)| *k).collect()
}

/// License kind of a normalised text; `other` when no phrase matches.
pub(super) fn classify(n: &str) -> &'static str {
    let has = |s: &str| n.contains(s);
    if has("llama 4 community license") {
        "llama4"
    } else if has("llama 3.1 community license")
        || has("llama 3.2 community license")
        || has("llama 3.3 community license")
    {
        "llama3.1"
    } else if has("llama 3 community license") {
        "llama3"
    } else if has("llama 2 community license") {
        "llama2"
    } else if has("gemma terms of use") || has("gemma prohibited use policy") {
        "gemma"
    } else if has("openrail") || has("open rail") || has("responsible ai license") {
        "openrail"
    } else if has("attribution-noncommercial-sharealike 4.0") {
        "cc-by-nc-sa-4.0"
    } else if has("attribution-noncommercial-noderivatives 4.0") {
        "cc-by-nc-nd-4.0"
    } else if has("attribution-noncommercial 4.0") {
        "cc-by-nc-4.0"
    } else if has("attribution-noderivatives 4.0") {
        "cc-by-nd-4.0"
    } else if has("attribution-sharealike 4.0") {
        "cc-by-sa-4.0"
    } else if has("attribution 4.0 international") {
        "cc-by-4.0"
    } else if has("cc0 1.0") {
        "cc0-1.0"
    } else if has("gnu lesser general public license version 3") {
        "lgpl-3.0"
    } else if has("gnu affero general public license version 3") {
        "agpl-3.0"
    } else if has("gnu general public license version 3") {
        "gpl-3.0"
    } else if has("apache license") && has("version 2.0") {
        "apache-2.0"
    } else if has("mozilla public license") && has("2.0") {
        "mpl-2.0"
    } else if has("redistribution and use in source and binary forms") {
        if has("neither the name of") || has("names of its contributors") {
            "bsd-3-clause"
        } else {
            "bsd-2-clause"
        }
    } else if has("permission is hereby granted, free of charge, to any person obtaining a copy") {
        "mit"
    } else if restrictions(n)
        .iter()
        .any(|r| matches!(*r, "non-commercial" | "research-only"))
    {
        "custom_noncommercial"
    } else {
        "other"
    }
}

/// Maps both a detected kind and a card tag onto one spelling.
fn canon(s: &str) -> String {
    let s = s.trim().to_lowercase();
    if s.contains("openrail") {
        "openrail".into()
    } else if matches!(s.as_str(), "llama3.2" | "llama3.3") {
        "llama3.1".into()
    } else {
        s
    }
}

fn card_license(v: &Value) -> Option<String> {
    let c = v.get("cardData").and_then(|c| c.get("license"));
    match c {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(a)) => a.first().and_then(Value::as_str).map(String::from),
        _ => v
            .get("tags")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find_map(|t| t.strip_prefix("license:").map(String::from)),
    }
}

fn declared(p: &Prov) -> Option<String> {
    let d = p
        .declared_license
        .map(String::from)
        .or_else(|| p.full.and_then(card_license))
        .or_else(|| p.info.and_then(card_license))?;
    let d = d.trim().to_lowercase();
    (!d.is_empty() && d != "other" && d != "unknown").then_some(d)
}

pub(super) fn derive(p: &Prov, out: &mut Vec<Out>) {
    let Some(text) = p.license_text.filter(|t| !t.trim().is_empty()) else {
        return;
    };
    let n = normalise(text);
    let kind = classify(&n);
    let r = Raw::License;
    put(out, "license_file_kind", json!(kind), r, "calc", 0.85);
    put(
        out,
        "license_file_sha256",
        json!(
            Sha256::digest(n.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ),
        r,
        "calc",
        0.99,
    );
    if kind != "other"
        && let Some(d) = declared(p)
    {
        put(
            out,
            "license_file_matches_declared",
            json!(canon(&d) == canon(kind)),
            r,
            "calc",
            0.8,
        );
    }
    let rs = restrictions(&n);
    if !rs.is_empty() {
        put(
            out,
            "license_file_restrictions",
            json!(csv(rs.iter().map(|s| s.to_string()))),
            r,
            "calc",
            0.75,
        );
    }
}
