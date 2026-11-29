//! `--source hf-cards`: arXiv ids mentioned in model and dataset text already in the DB (dataset cards and descriptions,
//! benchmark descriptions, source URLs and evidence, raw HF payloads). No network.

use crate::db::params;
use anyhow::Result;

use super::{Opts, Store, Work};
use crate::papers::scan_ids;

/// `(table, column)` pairs scanned. A missing table or column (older database) is skipped.
const COLUMNS: [(&str, &str); 14] = [
    ("datasets", "card_text"),
    ("datasets", "description"),
    ("benchmark_info", "description"),
    ("benchmarks", "url"),
    ("training_stages", "extra"),
    ("training_compute", "source_url"),
    ("model_openness_items", "url"),
    ("model_openness_items", "evidence"),
    ("oss_family_status", "evidence"),
    ("raw_imports", "payload"),
    ("benchmark_links", "url"),
    ("eval_results", "url"),
    ("dataset_quality_evals", "url"),
    ("pipeline_steps", "url"),
];

pub fn run(store: &mut Store, opts: &Opts) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(String, String)> = Vec::new();
    for (table, col) in COLUMNS {
        let sql = format!("select \"{col}\"::text from \"{table}\" where \"{col}\"::text ilike '%arxiv%'");
        if !crate::papers::has_column(store.tx(), table, col)? {
            eprintln!("paper discover: hf-cards: no {table}.{col}, skipped");
            continue;
        }
        let mut st = store.tx().prepare(&sql)?;
        let rows = st.query_map(params![], |r| r.get::<_, Option<String>>(0))?;
        for text in rows.flatten().flatten() {
            for id in scan_ids(&text) {
                if seen.insert(id.clone()) {
                    found.push((id, format!("{table}.{col}")));
                }
            }
        }
    }
    found.sort();
    for (id, detail) in found.into_iter().take(opts.limit.unwrap_or(usize::MAX)) {
        let mut w = Work::with_id("arxiv", &id);
        w.detail = Some(detail);
        store.add(&w)?;
    }
    Ok(())
}
