//! `zoo paper load`, extraction files: mirrors `extract/*.json` into `extractions` and turns verified `specs` facts
//! into `field_provenance` rows. Rebuilt from files on every load (no network, no LLM).
//!
//! Contract of the rows (kept simple so the spec-catalogue agent can merge it with the selection rule):
//! `entity='model_params'`, `entity_id` = the model, `field` = the fact's key as extracted (a `param_definitions` key,
//! an extra such as `training_tokens`, or `other:<name>`), `value` = JSON value, `method='paper'`, `source_id` = the
//! `paper` source, `confidence` (0.9 verified table rule, 0.8 verified LLM fact, 0.7 verified text rule),
//! `is_selected=0` always, `is_override=0`, and `raw_value` = JSON `{paper, anchor, quote, stage, unit, model, source,
//! rule, pass_version}`. Unverified facts and facts whose model cannot be resolved are not loaded.

use std::collections::HashSet;

use crate::db::{Transaction, params};
use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::Library;

#[derive(Default)]
pub struct SpecStats {
    pub files: usize,
    pub facts: usize,
    pub loaded: usize,
    pub unverified: usize,
    pub unresolved: usize,
    pub facts2: super::facts_load::FactStats,
}

/// Source row of the facts (created on first use).
pub fn paper_source(tx: &Transaction) -> Result<i64> {
    if let Ok(id) = tx.query_row("select id from sources where name='paper'", (), |r| r.get(0)) {
        return Ok(id);
    }
    Ok(tx.insert(
        "insert into sources(name, priority, default_trust_tier, notes) values ('paper', 45, 'C',
         'Facts extracted from a paper by zoo paper extract (rules and Claude Haiku); quote and anchor in raw_value; never selected by the loader')",
        (),
    )?)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cand {
    pub id: i64,
    pub name: String,
    pub slug: String,
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Size tokens of a name: "22B", "1.7B", "135M", "a3b" (lowercase, dot kept).
fn sizes(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .filter(|w| {
            let w = w.trim_start_matches('a');
            w.len() >= 2
                && w.ends_with(['b', 'm'])
                && w[..w.len() - 1].chars().all(|c| c.is_ascii_digit() || c == '.')
                && w[..w.len() - 1].chars().any(|c| c.is_ascii_digit())
        })
        .map(str::to_string)
        .collect()
}

/// The paper's model a fact is about. `None` name (a fact about the paper's single model) resolves only when the
/// paper has exactly one candidate; a name resolves when exactly one candidate matches by size token (when the name
/// has one) or by containment of normalised names.
pub fn resolve_model(name: Option<&str>, cands: &[Cand]) -> Option<i64> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let Some(name) = name else {
        return (cands.len() == 1).then(|| cands[0].id);
    };
    let ns = sizes(name);
    let nn = norm(name);
    let hits: Vec<&Cand> = cands
        .iter()
        .filter(|c| {
            if ns.is_empty() {
                let cn = norm(&c.name);
                !cn.is_empty() && !nn.is_empty() && (cn.contains(&nn) || nn.contains(&cn))
            } else {
                let cs = sizes(&format!("{} {}", c.name, c.slug));
                ns.iter().any(|s| cs.contains(s))
            }
        })
        .collect();
    (hits.len() == 1).then(|| hits[0].id)
}

pub fn candidates(tx: &Transaction, paper_id: i64) -> Result<Vec<Cand>> {
    let mut st = tx.prepare(
        "select distinct m.id, m.name, m.slug, l.role from paper_links l join models m on m.id=l.target_id
         where l.paper_id=?1 and l.target_kind='model' order by m.id",
    )?;
    let rows: Vec<(Cand, String)> = st
        .query_map([paper_id], |r| {
            Ok((
                Cand {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                },
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<crate::db::Result<_>>()?;
    // Models the paper merely references do not count when it has a model of its own.
    let own: Vec<Cand> = rows
        .iter()
        .filter(|(_, r)| r != "references")
        .map(|(c, _)| c.clone())
        .collect();
    Ok(if own.is_empty() {
        rows.into_iter().map(|(c, _)| c).collect()
    } else {
        own
    })
}

fn confidence(f: &Value) -> f64 {
    match (f["source"].as_str(), f["rule"].as_str()) {
        (Some("rule"), Some(r)) if r.starts_with("table") => 0.9,
        (Some("rule"), _) => 0.7,
        _ => 0.8,
    }
}

/// Mirrors the paper's extraction files and loads its verified spec facts. Called once per paper by `load::run`.
pub fn load_paper(
    tx: &Transaction,
    lib: &Library,
    id: &str,
    paper_id: i64,
    source: i64,
    lk: &super::facts_load::Lookups,
    st: &mut SpecStats,
) -> Result<()> {
    let dir = lib.dir(id).join("extract");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(()) };
    let mut files: Vec<(String, Value)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".json") {
            continue;
        }
        let v: Value = serde_json::from_str(&std::fs::read_to_string(e.path())?)
            .with_context(|| format!("parse {}", e.path().display()))?;
        files.push((name, v));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, v) in &files {
        let (Some(pass), Some(sha), Some(ver)) = (
            v["pass"].as_str().or(Some("ideas")),
            v["input_sha"].as_str(),
            v["version"].as_str(),
        ) else {
            continue;
        };
        st.files += 1;
        let tokens = v.pointer("/usage/prompt_tokens").and_then(Value::as_i64).unwrap_or(0)
            + v.pointer("/usage/completion_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0);
        tx.execute(
            "INSERT INTO extractions(paper_id, step, input_sha, version, file, run_at, tokens)
             values (?1, ?2, ?3, ?4, ?5, to_char(to_timestamp(?6) at time zone 'utc', 'YYYY-MM-DD HH24:MI:SS'), ?7) ON CONFLICT DO NOTHING",
            params![
                paper_id,
                pass,
                sha,
                ver,
                format!("extract/{name}"),
                v["run_at_unix"].as_i64().unwrap_or(0),
                tokens
            ],
        )?;
    }
    let cands = candidates(tx, paper_id)?;
    super::facts_load::load_paper(tx, lib, id, paper_id, source, &cands, lk, &mut st.facts2)?;
    // Facts: the newest specs file only.
    let Some((_, specs)) = files
        .iter()
        .filter(|(_, v)| v["pass"] == "specs")
        .max_by_key(|(_, v)| v["run_at_unix"].as_i64().unwrap_or(0))
    else {
        return Ok(());
    };
    let mut seen: HashSet<String> = HashSet::new();
    for f in specs["facts"].as_array().into_iter().flatten() {
        st.facts += 1;
        if f["verified"] != true {
            st.unverified += 1;
            continue;
        }
        let (Some(key), value) = (f["key"].as_str(), &f["value"]) else {
            continue;
        };
        let Some(model_id) = resolve_model(f["model"].as_str(), &cands) else {
            st.unresolved += 1;
            continue;
        };
        let stage = f["stage"].as_str().unwrap_or("");
        if !seen.insert(format!("{model_id}|{key}|{stage}|{value}")) {
            continue;
        }
        let raw = json!({
            "paper": id, "anchor": f["anchor"], "quote": f["quote"], "stage": stage, "unit": f["unit"],
            "model": f["model"], "source": f["source"].as_str().unwrap_or("llm"), "rule": f["rule"],
            "pass_version": specs["version"],
        });
        tx.execute(
            "insert into field_provenance(entity, entity_id, field, value, raw_value, source_id, method, confidence,
                                          is_override, is_selected, fetched_at)
             values ('model_params', ?1, ?2, ?3, ?4, ?5, 'paper', ?6, 0, 0, to_char(to_timestamp(?7) at time zone 'utc', 'YYYY-MM-DD HH24:MI:SS'))",
            params![
                model_id,
                key,
                value.to_string(),
                raw.to_string(),
                source,
                confidence(f),
                specs["run_at_unix"].as_i64().unwrap_or(0)
            ],
        )?;
        st.loaded += 1;
        if key == "knowledge_cutoff" {
            // the catalogue's own field: one more row beside the other sources, never selected
            tx.execute(
                "insert into field_provenance(entity, entity_id, field, value, raw_value, source_id, method, confidence,
                                              is_override, is_selected, fetched_at)
                 values ('models', ?1, 'knowledge_cutoff', ?2, ?3, ?4, 'paper', ?5, 0, 0, to_char(to_timestamp(?6) at time zone 'utc', 'YYYY-MM-DD HH24:MI:SS'))",
                params![model_id, value.to_string(), raw.to_string(), source, confidence(f), specs["run_at_unix"].as_i64().unwrap_or(0)],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i64, name: &str, slug: &str) -> Cand {
        Cand {
            id,
            name: name.into(),
            slug: slug.into(),
        }
    }

    #[test]
    fn sizes_are_found_in_names() {
        assert_eq!(sizes("EuroLLM-22B"), ["22b"]);
        assert_eq!(sizes("Olmo 3 7B Instruct"), ["7b"]);
        assert_eq!(sizes("Nemotron 3 Nano 30B-A3B"), ["30b", "a3b"]);
        assert_eq!(sizes("SmolLM2 1.7B"), ["1.7b"]);
        assert!(sizes("Apertus Instruct").is_empty());
    }

    #[test]
    fn model_resolution_is_conservative() {
        let apertus = [
            c(1, "Apertus-8B", "swiss-ai-apertus-8b"),
            c(2, "Apertus-70B", "swiss-ai-apertus-70b"),
        ];
        assert_eq!(resolve_model(Some("Apertus 70B"), &apertus), Some(2));
        assert_eq!(resolve_model(Some("8B"), &apertus), Some(1));
        assert_eq!(resolve_model(Some("Apertus"), &apertus), None);
        assert_eq!(resolve_model(None, &apertus), None);
        assert_eq!(resolve_model(Some("Qwen3 32B"), &apertus), None);
        let one = [c(7, "OWSM v4 medium 1B", "espnet-owsm-v4-medium-1b")];
        assert_eq!(resolve_model(None, &one), Some(7));
        assert_eq!(resolve_model(Some(""), &one), Some(7));
        assert_eq!(resolve_model(Some("OWSM v4"), &one), Some(7));
        assert_eq!(resolve_model(Some("Whisper"), &one), None);
    }
}
