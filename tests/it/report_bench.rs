use anyhow::Result;
use rusqlite::{Connection, params};

/// `zoo init` has no dup_of/mirror_of/qa_flag/merged_into (later steps of build.sh add them): add them like build does.
fn tiny_db(path: &std::path::Path) -> Result<()> {
    crate::zoo(path, &["init"])?;
    let c = Connection::open(path)?;
    c.execute_batch(
        "ALTER TABLE eval_results ADD COLUMN dup_of INTEGER; ALTER TABLE eval_results ADD COLUMN mirror_of INTEGER;
         ALTER TABLE eval_results ADD COLUMN qa_flag TEXT; ALTER TABLE benchmarks ADD COLUMN merged_into INTEGER;
         INSERT INTO sources(id,name,priority) VALUES (9001,'a',1),(9002,'b',1);
         INSERT INTO benchmarks(id,name) VALUES (1,'Alpha'),(2,'Beta');",
    )?;
    for m in 0..10_i64 {
        c.execute(
            "INSERT INTO models(id,slug,name,release_date,params_active) VALUES (?1,?2,?2,'2026-06-01',?3)",
            params![m + 1, format!("m{m}"), 2.0e9],
        )?;
        let v = 20.0 + 6.0 * m as f64;
        for (b, scale) in [(1, 1.0), (2, 0.5)] {
            c.execute(
                "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id) VALUES (?1,?2,?3,9001)",
                params![m + 1, b, v * scale],
            )?;
        }
        // second source disagrees by 1 pt on Alpha; a flagged row and a 120% row must be ignored
        c.execute(
            "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id) VALUES (?1,1,?2,9002)",
            params![m + 1, v + 1.0],
        )?;
        c.execute(
            "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id,qa_flag) VALUES (?1,1,99,9002,'junk')",
            params![m + 1],
        )?;
        c.execute(
            "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id) VALUES (?1,1,120,9002)",
            params![m + 1],
        )?;
    }
    Ok(())
}

#[test]
fn bench_card_uses_clean_rows_and_reports_noise_and_redundancy() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("r.db");
    tiny_db(&db)?;
    let card = crate::zoo(&db, &["report", "bench", "alpha"])?;
    assert!(card.contains("10 models, 2 sources"), "{card}");
    assert!(card.contains("best 75.0"), "{card}"); // 20+54+1, not the flagged 99 or the 120
    assert!(card.contains("median source disagreement 1.0 pts"), "{card}");
    assert!(card.contains("rho 1.00 with Beta"), "{card}");
    assert!(card.contains("small (<=3B active): 10 models"), "{card}");
    assert!(card.contains("contamination: unknown"), "{card}");
    let json = crate::zoo(&db, &["report", "bench", "Alpha", "--json"])?;
    assert!(json.contains("\"name\":\"Alpha\""), "{json}");
    let overview = crate::zoo(&db, &["report", "bench", "--min-models", "8"])?;
    assert_eq!(overview.lines().count(), 3, "{overview}"); // header + two benchmarks
    let few = crate::zoo(&db, &["report", "bench", "--min-models", "11"])?;
    assert_eq!(few.lines().count(), 1, "{few}");
    Ok(())
}
