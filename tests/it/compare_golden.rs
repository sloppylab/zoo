//! Golden facts of docs/rules/compare.md section 7, on a slice of the live data (tests/fixtures/compare/slice.sql, rebuilt
//! by scripts/compare_slice.sh). The slice keeps every benchmark identity both models of a pair score, so sd matches live.

use std::collections::HashMap;

use anyhow::{Context, Result};
use serde_json::Value;

/// The slice is a SQLite dump with untyped tables: its rows go into the real tables, columns named from its CREATE lines.
fn slice_db() -> Result<crate::Scratch> {
    let db = crate::Scratch::new()?;
    let c = db.conn()?;
    let mut cols: HashMap<String, String> = HashMap::new();
    let mut sql = String::new();
    for line in std::fs::read_to_string("tests/fixtures/compare/slice.sql")?.lines() {
        if let Some(rest) = line.strip_prefix("CREATE TABLE ") {
            let (name, cs) = rest.split_once('(').context("create table")?;
            let names: Vec<&str> = cs
                .trim_end_matches(");")
                .split(',')
                .filter_map(|c| c.split_whitespace().next())
                .collect();
            cols.insert(name.to_string(), names.join(","));
            if name == "slice_synth" {
                // Scratch rows the dump turns into synthetic results with `rowid` ids.
                sql.push_str("CREATE TEMP TABLE slice_synth(rowid bigserial, m bigint, b bigint, v double precision, c bigint);\n");
            }
        } else if let Some(rest) = line.strip_prefix("INSERT INTO ") {
            match rest.split_once(" VALUES") {
                Some((name, values)) => sql.push_str(&format!("INSERT INTO {name}({}) VALUES{values}\n", cols[name])),
                None => sql.push_str(&format!("{line}\n")),
            }
        }
    }
    // The dump comes from a database that did not enforce foreign keys.
    c.execute_batch("SET session_replication_role = replica")?;
    c.execute_batch(&sql)?;
    Ok(db)
}

fn compare(db: &crate::Scratch, a: &str, b: &str) -> Result<Value> {
    let out = crate::zoo(db, &["report", "compare", a, b, "--json"])?;
    serde_json::from_str(&out).context("compare json")
}

fn category_score(v: &Value, cat: &str) -> Option<f64> {
    v["categories"].as_array()?.iter().find(|c| c["category"] == cat)?["score"].as_f64()
}

#[test]
fn deepseek_flash_beats_qwen_27b_overall_and_in_reasoning_agentic_math() -> Result<()> {
    let db = slice_db()?;
    let v = compare(&db, "qwen3.8-27b", "deepseek-v4.1-flash")?;
    let o = &v["overall"];
    // a = qwen, so DeepSeek ahead means a negative score with a CI entirely below 0 and DeepSeek named winner
    assert!(o["score"].as_f64().context("score")? < 0.0);
    assert!(o["ci95"][1].as_f64().context("hi")? < 0.0);
    assert_eq!(o["winner"], "deepseek-v4.1-flash");
    for cat in ["reasoning", "agentic", "math"] {
        let s = category_score(&v, cat).with_context(|| format!("category {cat} missing"))?;
        assert!(s < 0.0, "{cat}: qwen-minus-deepseek z {s} should be negative");
    }
    // the field names of section 6
    for k in ["a", "b", "policy", "overall", "categories", "families"] {
        assert!(v.get(k).is_some(), "missing {k}");
    }
    let f = &v["families"][0];
    for k in [
        "bench_id", "name", "category", "a", "b", "diff", "z", "matched", "effort_a", "effort_b", "subsets",
        "source_a", "source_b",
    ] {
        assert!(f.get(k).is_some(), "family field {k}");
    }
    Ok(())
}

#[test]
fn parsebench_is_one_family_with_its_subsets_rolled_up() -> Result<()> {
    let db = slice_db()?;
    let v = compare(&db, "qwen3.8-27b", "deepseek-v4.1-flash")?;
    let n = v["families"]
        .as_array()
        .context("families")?
        .iter()
        .filter(|f| f["name"] == "llamaindex/ParseBench")
        .count();
    assert_eq!(n, 1);
    // ...although the benchmark has many subsets in the data
    let c = db.conn()?;
    let subsets: i64 = c.query_row(
        "SELECT COUNT(DISTINCT e.subset) FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id WHERE b.name='llamaindex/ParseBench'",
        (),
        |r| r.get(0),
    )?;
    assert!(
        subsets > 1,
        "fixture should carry several ParseBench subsets, has {subsets}"
    );
    Ok(())
}

#[test]
fn gpt_6_2_astra_gpqa_diamond_resolves_to_one_identity() -> Result<()> {
    let db = slice_db()?;
    let c = db.conn()?;
    let raw: i64 = c.query_row(
        "SELECT COUNT(DISTINCT e.benchmark_id) FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id
         WHERE e.model_id=(SELECT id FROM models WHERE slug='gpt-6.2-astra') AND lower(b.name) LIKE 'gpqa%diamond%'",
        (),
        |r| r.get(0),
    )?;
    let identities: i64 = c.query_row(
        "SELECT COUNT(DISTINCT COALESCE(b.merged_into,b.id)) FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id
         WHERE e.model_id=(SELECT id FROM models WHERE slug='gpt-6.2-astra') AND lower(b.name) LIKE 'gpqa%diamond%'",
        (),
        |r| r.get(0),
    )?;
    assert!(raw >= 1);
    assert_eq!(
        identities, 1,
        "GPQA diamond spellings of gpt-6.2-astra must share one identity"
    );
    // and compare counts it once
    let v = compare(&db, "gpt-6.2-astra", "glm-5.3")?;
    let n = v["families"]
        .as_array()
        .context("families")?
        .iter()
        .filter(|f| f["name"].as_str().is_some_and(|n| n.to_lowercase().starts_with("gpqa")))
        .count();
    assert_eq!(n, 1, "GPQA diamond must be counted exactly once");
    Ok(())
}

/// Not assertions: printed so the owner can eyeball them (`cargo test compare_pairs -- --nocapture`).
#[test]
#[allow(clippy::print_stdout)]
fn compare_pairs_printed_for_eyeballing() -> Result<()> {
    let db = slice_db()?;
    for (a, b, why) in [
        ("claude-opus-5", "kimi-k3", "closed vs open"),
        ("gpt-6.2-astra", "glm-5.3", "closed vs open"),
        ("gemini-3.8-flash", "deepseek-v4.1-flash", "small closed vs small open"),
        ("llama-3.1-8b", "qwen2.5-7b", "small vs small"),
        ("gemma-2-9b", "llama-3.1-8b", "small vs small"),
    ] {
        let out = crate::zoo(&db, &["report", "compare", a, b])?;
        println!("===== {a} vs {b} ({why}) =====\n{out}");
    }
    Ok(())
}
