//! `zoo paper load`, data and evals passes: verified items of `extract/data.*.json` and `extract/evals.*.json` become rows of
//! the catalogue, always as one more source (`sources.name='paper'`), never replacing another source's value:
//! - training datasets of a model: `field_provenance(entity='models', field='training_dataset')` with the quote in `raw_value`;
//!   when the dataset is in the registry and the model has no such `model_datasets` row, one is added (marked in `raw_value`
//!   so the next load removes it);
//! - composition of a dataset (dataset papers): `dataset_components` with `source_id` = paper;
//! - benchmark scores: `eval_results` with `source_id` = paper, `paper_id`, `paper_anchor` and the quote in `notes`.
//!
//! Names are matched exactly after normalisation (lowercase alphanumerics) against names, aliases and slugs; a name that
//! matches two registry rows, or none, is not loaded. Unverified items are never loaded.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde_json::{Value, json};

use super::Library;
use super::specs_load::{Cand, resolve_model};
use crate::db::{Transaction, params};

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// normalised name -> id, `None` when two rows share it.
#[derive(Default)]
pub struct NameMap(HashMap<String, Option<i64>>);

impl NameMap {
    fn add(&mut self, name: &str, id: i64) {
        let k = norm(name);
        if k.len() < 3 {
            return;
        }
        match self.0.get(&k) {
            Some(Some(o)) if *o != id => {
                self.0.insert(k, None);
            }
            Some(_) => {}
            None => {
                self.0.insert(k, Some(id));
            }
        }
    }

    fn get(&self, name: &str) -> Option<i64> {
        self.0.get(&norm(name)).copied().flatten()
    }
}

/// Registry names loaded once per `zoo paper load`.
#[derive(Default)]
pub struct Lookups {
    pub models: NameMap,
    pub datasets: NameMap,
    pub benchmarks: NameMap,
}

impl Lookups {
    pub fn load(tx: &Transaction) -> Result<Self> {
        let mut lk = Lookups::default();
        for (sql, which) in [
            (
                "select id, name from models union select id, slug from models union select model_id, alias from model_aliases where model_id is not null",
                0,
            ),
            (
                "select id, name from datasets union select id, hf_id from datasets where hf_id is not null union select id, replace(hf_id, split_part(hf_id, '/', 1) || '/', '') from datasets where hf_id like '%/%'",
                1,
            ),
            (
                "select id, name from benchmarks where merged_into is null union select benchmark_id, alias from benchmark_aliases where benchmark_id is not null",
                2,
            ),
        ] {
            let mut st = tx.prepare(sql)?;
            let rows: Vec<(i64, String)> = st
                .query_map((), |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<crate::db::Result<_>>()?;
            for (id, n) in rows {
                match which {
                    0 => lk.models.add(&n, id),
                    1 => lk.datasets.add(&n, id),
                    _ => lk.benchmarks.add(&n, id),
                }
            }
        }
        Ok(lk)
    }
}

#[derive(Default)]
pub struct FactStats {
    pub train_loaded: usize,
    pub train_rows: usize,
    pub comps: usize,
    pub evals: usize,
    pub evals_unmatched: usize,
}

/// Removes what the previous load added outside `field_provenance` (called before `delete from field_provenance`).
pub fn clear(tx: &Transaction, source: i64) -> Result<()> {
    tx.execute(
        "delete from model_datasets md using field_provenance fp
         where fp.method='paper' and fp.field='training_dataset' and (fp.raw_value::jsonb->>'model_datasets_row')='1'
           and md.model_id=fp.entity_id and md.dataset_id=(fp.raw_value::jsonb->>'dataset_id')::bigint
           and md.role=(fp.raw_value::jsonb->>'role')",
        (),
    )?;
    tx.execute("delete from dataset_components where source_id=?1", [source])?;
    tx.execute("delete from eval_results where source_id=?1", [source])?;
    Ok(())
}

fn newest<'a>(files: &'a [(String, Value)], pass: &str) -> Option<&'a Value> {
    files
        .iter()
        .filter(|(_, v)| v["pass"] == pass && v["model"] == "haiku")
        .max_by_key(|(_, v)| v["run_at_unix"].as_i64().unwrap_or(0))
        .map(|(_, v)| v)
}

fn stage_role(stage: &str) -> Option<&'static str> {
    match stage {
        "pretrain" => Some("pretrain"),
        "midtrain" | "context_extension" => Some("midtrain"),
        "sft" | "distill" => Some("sft"),
        "preference" | "dpo" => Some("preference"),
        "rl" => Some("rl"),
        _ => None,
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches('%').parse().ok()))
}

fn n_shot(setting: &str) -> Option<i64> {
    let s = setting.to_lowercase();
    let i = s.find("-shot").or_else(|| s.find(" shot"))?;
    s[..i].trim().rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn dataset_cands(tx: &Transaction, paper_id: i64) -> Result<Vec<i64>> {
    let mut st = tx.prepare("select dataset_id from dataset_papers where paper_id=?1")?;
    Ok(st
        .query_map([paper_id], |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?)
}

fn introduced_benchmarks(tx: &Transaction, paper_id: i64) -> Result<Vec<i64>> {
    let mut st = tx.prepare(
        "select distinct target_id from paper_links where paper_id=?1 and target_kind='benchmark' and role='introduces' and target_id is not null",
    )?;
    Ok(st
        .query_map([paper_id], |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?)
}

#[allow(clippy::too_many_arguments)]
pub fn load_paper(
    tx: &Transaction,
    lib: &Library,
    id: &str,
    paper_id: i64,
    source: i64,
    cands: &[Cand],
    lk: &Lookups,
    st: &mut FactStats,
) -> Result<()> {
    let dir = lib.dir(id).join("extract");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(()) };
    let mut files: Vec<(String, Value)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.ends_with(".json")
            && name.contains(".haiku.")
            && let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(e.path())?)
        {
            files.push((name, v));
        }
    }
    let own_ids: HashSet<i64> = cands.iter().map(|c| c.id).collect();
    let dsets = dataset_cands(tx, paper_id)?;
    // models the paper introduces (tech report); a paper that merely mentions models gives them no training data
    let introduced: Vec<i64> = {
        let mut q =
            tx.prepare("select model_id from model_papers where paper_id=?1 and role in ('tech_report','introduces')")?;
        q.query_map([paper_id], |r| r.get(0))?
            .collect::<crate::db::Result<_>>()?
    };
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(f) = newest(&files, "data") {
        let at = f["run_at_unix"].as_i64().unwrap_or(0);
        for it in f["datasets"].as_array().into_iter().flatten() {
            if it["verified"] != true {
                continue;
            }
            let (Some(name), role) = (it["dataset"].as_str(), it["role"].as_str().unwrap_or("")) else {
                continue;
            };
            let stage = it["stage"].as_str().unwrap_or("");
            let share = num(&it["share"]);
            let tokens = num(&it["tokens"]).map(|t| t as i64);
            let ds = lk.datasets.get(name);
            let raw = json!({"paper": id, "anchor": it["anchor"], "quote": it["quote"], "stage": stage, "role": role, "note": it["note"], "pass_version": f["version"]});
            if role == "trains_on" {
                // a fact that names no model is about all the paper's own models (the prompt leaves the model empty then)
                let named = it["model"].as_str().map(str::trim).filter(|m| !m.is_empty());
                let targets: Vec<i64> = match named {
                    Some(m) => resolve_model(Some(m), cands).into_iter().collect(),
                    None if introduced.len() <= 12 => introduced.clone(),
                    None => Vec::new(),
                };
                for mid in targets {
                    let dedupe = format!("t|{mid}|{name}|{stage}");
                    if !seen.insert(dedupe) {
                        continue;
                    }
                    let mut raw = raw.clone();
                    let mut row_added = false;
                    if let (Some(d), Some(r)) = (ds, stage_role(stage)) {
                        let have: i64 = tx.query_row(
                            "select count(*) from model_datasets where model_id=?1 and dataset_id=?2 and role=?3",
                            params![mid, d, r],
                            |x| x.get(0),
                        )?;
                        if have == 0 {
                            tx.execute(
                                "insert into model_datasets(model_id, dataset_id, role, tokens, weight) values (?1,?2,?3,?4,?5)",
                                params![mid, d, r, tokens, share.map(|s| s / 100.0)],
                            )?;
                            row_added = true;
                            st.train_rows += 1;
                        }
                        raw["dataset_id"] = json!(d);
                        raw["role"] = json!(r);
                    }
                    if row_added {
                        raw["model_datasets_row"] = json!("1");
                    }
                    let value = json!({"dataset": name, "stage": stage, "share_pct": share, "tokens": tokens, "dataset_id": ds});
                    tx.execute(
                        "insert into field_provenance(entity, entity_id, field, value, raw_value, source_id, method, confidence, is_override, is_selected, fetched_at)
                         values ('models', ?1, 'training_dataset', ?2, ?3, ?4, 'paper', 0.8, 0, 0, to_char(to_timestamp(?5) at time zone 'utc', 'YYYY-MM-DD HH24:MI:SS'))",
                        params![mid, value.to_string(), raw.to_string(), source, at],
                    )?;
                    st.train_loaded += 1;
                }
            } else if !dsets.is_empty()
                && (role == "filtered_from" || (role == "introduces" && (share.is_some() || tokens.is_some())))
            {
                // composition of the paper's own dataset: a source or a part of it
                let parent = if dsets.len() == 1 { dsets[0] } else { continue };
                if Some(parent) == ds || !seen.insert(format!("c|{parent}|{name}")) {
                    continue;
                }
                tx.execute(
                    "insert into dataset_components(parent_id, child_id, name, share_pct, tokens, note, source_id) values (?1,?2,?3,?4,?5,?6,?7)",
                    params![parent, ds, name, share, tokens, format!("{}: {}", id, it["quote"].as_str().unwrap_or("")), source],
                )?;
                st.comps += 1;
            }
        }
    }
    if let Some(f) = newest(&files, "evals") {
        let at = f["run_at_unix"].as_i64().unwrap_or(0);
        let intro = introduced_benchmarks(tx, paper_id)?;
        let intro_one: Option<(i64, String)> = if intro.len() == 1 {
            tx.query_row("select name from benchmarks where id=?1", [intro[0]], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .map(|n| (intro[0], norm(&n)))
        } else {
            None
        };
        for it in f["results"].as_array().into_iter().flatten() {
            if it["verified"] != true {
                continue;
            }
            let (Some(model), Some(bench), Some(score)) =
                (it["model"].as_str(), it["benchmark"].as_str(), num(&it["score"]))
            else {
                continue;
            };
            // exact registry name, slug or alias only: a size match would turn "OLMo-3-7B-Base" into the Instruct model
            let mid = lk.models.get(model).or_else(|| {
                let m = norm(model);
                let hit: Vec<&Cand> = cands
                    .iter()
                    .filter(|c| norm(&c.name) == m || norm(&c.slug) == m)
                    .collect();
                (hit.len() == 1).then(|| hit[0].id)
            });
            let (parent, sub) = match bench.split_once(" / ") {
                Some((p, s)) => (p, Some(s)),
                None => (bench, None),
            };
            let generic = |b: &str| {
                matches!(
                    norm(b).as_str(),
                    "average"
                        | "avg"
                        | "score"
                        | "mean"
                        | "overall"
                        | "accuracy"
                        | "total"
                        | "alltasks"
                        | "all"
                        | "f1"
                        | "ram"
                        | "ramusage"
                )
            };
            let bid = if generic(bench) || generic(parent) {
                None
            } else {
                lk.benchmarks.get(bench).or_else(|| lk.benchmarks.get(parent))
            }
            .or_else(|| {
                // the paper's own benchmark: a generic row (Average), a subtask of it, or a label that contains its name
                let (id, name) = intro_one.as_ref()?;
                let (n, p) = (norm(bench), norm(parent));
                let hit = generic(bench)
                    || generic(parent)
                    || sub.is_some() && (p.contains(name.as_str()) || name.contains(p.as_str()))
                    || n.contains(name.as_str())
                    || name.contains(n.as_str());
                hit.then_some(*id)
            });
            let (Some(mid), Some(bid)) = (mid, bid) else {
                st.evals_unmatched += 1;
                continue;
            };
            let setting = it["setting"].as_str().unwrap_or("");
            let unit = it["unit"].as_str().unwrap_or("");
            if !seen.insert(format!("e|{mid}|{bid}|{bench}|{setting}|{score}")) {
                continue;
            }
            let own = own_ids.contains(&mid);
            let pct = (unit == "%" || (0.0..=100.0).contains(&score) && unit.is_empty()).then_some(score);
            tx.execute(
                "insert into eval_results(model_id, benchmark_id, subset, metric, value, value_pct, n_shot, source_kind, trust_tier, verified,
                                          source_id, origin, url, raw_model_label, notes, paper_id, paper_anchor, variant, eval_date)
                 values (?1,?2,?3,?4,?5,?6,?7,?8,'C',0,?9,?10,?11,?12,?13,?14,?15,?16,to_char(to_timestamp(?17) at time zone 'utc', 'YYYY-MM-DD'))",
                params![
                    mid,
                    bid,
                    sub,
                    if unit.is_empty() { "score" } else { unit },
                    score,
                    pct,
                    n_shot(setting),
                    if own { "self_reported" } else { "third_party_paper" },
                    source,
                    format!("arXiv {id} {}", it["anchor"].as_str().unwrap_or("")),
                    format!("https://arxiv.org/abs/{id}"),
                    model,
                    format!("setting: {setting}; quote: {}", it["quote"].as_str().unwrap_or("")),
                    paper_id,
                    it["anchor"].as_str().unwrap_or(""),
                    if setting.is_empty() { None } else { Some(setting) },
                    at
                ],
            )?;
            st.evals += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_after_normalisation_and_ambiguous_ones_do_not() {
        let mut m = NameMap::default();
        m.add("FineWeb-Edu", 1);
        m.add("fineweb_edu", 1);
        m.add("C4", 2);
        m.add("Mix A", 3);
        m.add("mix-a", 4);
        assert_eq!(m.get("Fineweb Edu"), Some(1));
        assert_eq!(m.get("mix a"), None);
        assert_eq!(m.get("c4"), None); // shorter than 3 characters
    }

    #[test]
    fn shots_and_numbers_are_read() {
        assert_eq!(n_shot("5-shot"), Some(5));
        assert_eq!(n_shot("0-shot CoT"), Some(0));
        assert_eq!(n_shot("pass@1"), None);
        assert_eq!(num(&json!("91.5%")), Some(91.5));
        assert_eq!(num(&json!(null)), None);
    }

    #[test]
    fn stages_map_to_roles() {
        assert_eq!(stage_role("distill"), Some("sft"));
        assert_eq!(stage_role(""), None);
    }
}
