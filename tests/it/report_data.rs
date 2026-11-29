//! `zoo report data` on a tiny database: `zoo init` plus hand-inserted ablation rows.

#![allow(clippy::expect_used)]

use super::zoo;

fn ins(c: &crate::db::Connection, label: &str, tokens: f64, bench: &str, v: f64) -> crate::db::Result<()> {
    c.execute(
        "insert into dataset_quality_evals(dataset_label, paper, setup_ref, model_params, train_tokens, benchmark, metric, value)
         values (?1, 'Paper X', 'Table 1', 1e9, ?2, ?3, 'acc', ?4)",
        crate::db::params![label, tokens, bench, v],
    )
    .map(|_| ())
}

#[test]
fn ranks_inside_groups_and_never_across_budgets() -> anyhow::Result<()> {
    let db = crate::Scratch::new()?;
    {
        let c = db.conn()?;
        // Budget 1e9: A > B. Budget 2e9: B > A, but with huge absolute scores that must not leak into the 1e9 group.
        ins(&c, "A", 1e9, "MMLU", 30.0)?;
        ins(&c, "B", 1e9, "MMLU", 25.0)?;
        ins(&c, "A", 2e9, "MMLU", 50.0)?;
        ins(&c, "B", 2e9, "MMLU", 60.0)?;
        ins(&c, "A", 1e9, "PIQA", 70.0)?;
        ins(&c, "B", 1e9, "PIQA", 65.0)?;
    }
    let out = zoo(&db, &["report", "data"])?;
    // A wins 2 of 3 comparisons: stronger than B, 3 comparisons each, so no "<3" flag.
    let a = out.lines().find(|l| l.contains(" A ")).expect("row for A");
    let b = out.lines().find(|l| l.contains(" B ")).expect("row for B");
    assert!(a.starts_with("1 "), "{a}");
    assert!(b.starts_with("2 "), "{b}");
    assert!(a.trim_end().ends_with('3') && !a.contains("!<3"), "{a}");
    assert!(out.contains("2/3") || out.contains("2/3"), "{out}");

    let json = zoo(&db, &["report", "data", "--json", "--bench", "mmlu"])?;
    assert!(json.contains("\"benchmark\": \"mmlu\""), "{json}");
    assert!(!json.contains("piqa"), "{json}");
    Ok(())
}
