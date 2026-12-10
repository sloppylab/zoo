//! The selection rule: which of several recorded values for one field is the one the registry shows.
//!
//! 1. A manual override (`is_override`) wins outright (latest first).
//! 2. Otherwise the method order of the field (`param_definitions.sources`, then the global order) decides:
//!    file_header > config > calc > api > legacy > card > paper > manual.
//! 3. Guard: card, paper and plain manual values never beat a file, config, calc, api or legacy value, whatever the
//!    per-field list says. They fill gaps only.
//! 4. Ties: higher confidence, then newer `fetched_at`, then lower row id.
//!
//! Disagreement is not hidden: `conflict` lists the distinct values (numbers within 0.5 % count as equal).

use serde_json::Value;

use crate::derive::spec_fields::METHOD_ORDER;

#[derive(Debug, Clone)]
pub struct Row {
    pub id: i64,
    pub method: String,
    pub source: Option<String>,
    pub value: Value,
    pub confidence: f64,
    pub is_override: bool,
    pub fetched_at: String,
}

/// Methods that describe the model itself; the others only report what somebody wrote about it.
fn is_evidence(method: &str) -> bool {
    matches!(
        method,
        "file_header" | "config" | "calc" | "measured" | "api" | "legacy"
    )
}

fn rank(method: &str, order: &[&str]) -> usize {
    if let Some(i) = order.iter().position(|m| *m == method) {
        return i;
    }
    order.len()
        + METHOD_ORDER
            .iter()
            .position(|m| *m == method)
            .unwrap_or(METHOD_ORDER.len())
}

/// Index of the winning row, or `None` when `rows` is empty.
pub fn pick(rows: &[Row], order: &[&str]) -> Option<usize> {
    let overrides = rows.iter().enumerate().filter(|(_, r)| r.is_override);
    if let Some((i, _)) = overrides.max_by(|a, b| a.1.fetched_at.cmp(&b.1.fetched_at).then(b.1.id.cmp(&a.1.id))) {
        return Some(i);
    }
    let any_evidence = rows.iter().any(|r| is_evidence(&r.method));
    rows.iter()
        .enumerate()
        .filter(|(_, r)| !any_evidence || is_evidence(&r.method))
        .min_by(|a, b| {
            rank(&a.1.method, order)
                .cmp(&rank(&b.1.method, order))
                .then(b.1.confidence.total_cmp(&a.1.confidence))
                .then(b.1.fetched_at.cmp(&a.1.fetched_at))
                .then(a.1.id.cmp(&b.1.id))
        })
        .map(|(i, _)| i)
}

/// Same value for our purposes: equal strings (case-insensitive), numbers within 0.5 %, equal arrays/objects.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => x == y || (x - y).abs() <= 0.005 * x.abs().max(y.abs()),
            _ => false,
        },
        (Value::String(x), Value::String(y)) => x.trim().eq_ignore_ascii_case(y.trim()),
        (Value::Bool(x), Value::Number(n)) | (Value::Number(n), Value::Bool(x)) => n.as_i64() == Some(i64::from(*x)),
        _ => a == b,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// Distinct values with the methods that recorded them, selected value first.
    pub groups: Vec<(Value, Vec<String>)>,
}

/// Distinct values among the rows (paper and card claims included), or `None` when all agree.
pub fn conflict(rows: &[Row], winner: usize) -> Option<Conflict> {
    let mut groups: Vec<(Value, Vec<String>)> = Vec::new();
    let order: Vec<usize> = std::iter::once(winner)
        .chain((0..rows.len()).filter(|i| *i != winner))
        .collect();
    for i in order {
        let r = &rows[i];
        match groups.iter_mut().find(|(v, _)| same(v, &r.value)) {
            Some((_, ms)) => {
                if !ms.contains(&r.method) {
                    ms.push(r.method.clone());
                }
            }
            None => groups.push((r.value.clone(), vec![r.method.clone()])),
        }
    }
    (groups.len() > 1).then_some(Conflict { groups })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn row(id: i64, method: &str, value: Value) -> Row {
        Row {
            id,
            method: method.into(),
            source: None,
            value,
            confidence: 0.9,
            is_override: false,
            fetched_at: "2026-11-28".into(),
        }
    }

    #[test]
    fn file_header_beats_config_beats_api() {
        let rows = [
            row(1, "api", json!(664944)),
            row(2, "file_header", json!(35107181936u64)),
            row(3, "config", json!(1)),
        ];
        assert_eq!(pick(&rows, &["file_header", "config", "api"]), Some(1));
    }

    #[test]
    fn a_paper_never_beats_evidence_even_if_the_field_lists_it_first() {
        let rows = [row(1, "paper", json!(774)), row(2, "config", json!(100))];
        assert_eq!(pick(&rows, &["paper", "config"]), Some(1));
    }

    #[test]
    fn a_paper_fills_a_gap_when_nothing_else_exists() {
        let rows = [row(1, "manual", json!(1)), row(2, "paper", json!(2))];
        assert_eq!(pick(&rows, &["paper", "manual"]), Some(1));
    }

    #[test]
    fn override_wins_over_everything() {
        let mut o = row(5, "manual", json!("decoder_only"));
        o.is_override = true;
        let rows = [row(1, "file_header", json!("encoder_decoder")), o];
        assert_eq!(pick(&rows, &["file_header"]), Some(1));
    }

    #[test]
    fn ties_go_to_confidence_then_lowest_id() {
        let mut a = row(2, "config", json!(1));
        a.confidence = 0.6;
        let b = row(3, "config", json!(2));
        let c = row(4, "config", json!(3));
        assert_eq!(pick(&[a, b, c], &["config"]), Some(1));
    }

    #[test]
    fn near_equal_numbers_are_not_a_conflict_but_a_wrong_total_is() {
        let ok = [
            row(1, "file_header", json!(27781427952u64)),
            row(2, "api", json!(27781427952u64)),
            row(3, "paper", json!(27.8e9)),
        ];
        assert!(conflict(&ok, 0).is_none());
        let bad = [
            row(1, "file_header", json!(35107181936u64)),
            row(2, "api", json!(664944)),
        ];
        let c = conflict(&bad, 0).expect("conflict");
        assert_eq!(c.groups.len(), 2);
        assert_eq!(c.groups[0].1, vec!["file_header".to_string()]);
    }

    #[test]
    fn strings_compare_case_insensitively_and_bools_match_flags() {
        assert!(same(&json!("RMSNorm"), &json!("rmsnorm")));
        assert!(same(&json!(true), &json!(1)));
        assert!(!same(&json!("decoder_only"), &json!("encoder_decoder")));
    }
}
