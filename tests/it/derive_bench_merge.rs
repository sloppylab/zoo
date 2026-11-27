use anyhow::Result;
use rusqlite::{Connection, params};

/// Six models; Alpha spelled three ways, Beta a harder sibling (same ranking, 20 pts lower), Gamma unrelated, Old already merged.
fn tiny_db(path: &std::path::Path) -> Result<()> {
    crate::zoo(path, &["init"])?;
    let c = Connection::open(path)?;
    c.execute_batch(
        "ALTER TABLE eval_results ADD COLUMN dup_of INTEGER; ALTER TABLE eval_results ADD COLUMN mirror_of INTEGER;
         ALTER TABLE eval_results ADD COLUMN qa_flag TEXT; ALTER TABLE benchmarks ADD COLUMN merged_into INTEGER;
         INSERT INTO sources(id,name,priority) VALUES (9001,'a',1);
         INSERT INTO benchmarks(id,name,merged_into) VALUES (1,'org/Alpha_Verified',NULL),(2,'alpha verified',NULL),
           (3,'Alpha-Verified',NULL),(4,'Beta',NULL),(5,'Gamma',NULL),(6,'Old Alpha',1);",
    )?;
    for m in 0..6_i64 {
        c.execute(
            "INSERT INTO models(id,slug,name) VALUES (?1,?2,?2)",
            params![m + 1, format!("m{m}")],
        )?;
        let v = 30.0 + 8.0 * m as f64;
        let gamma = [50.0, 10.0, 70.0, 20.0, 60.0, 40.0][m as usize];
        // Alpha: id1 has 6 models, id2 has 5 (+0.5), id3 only name-matches (2 models); Beta is 20 pts lower
        for (b, val, take) in [
            (1, v, true),
            (2, v + 0.5, m < 5),
            (3, v, m < 2),
            (4, v - 20.0, true),
            (5, gamma, true),
            (6, v, true),
        ] {
            if take {
                c.execute(
                    "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id) VALUES (?1,?2,?3,9001)",
                    params![m + 1, b, val],
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn lists_name_and_score_twins_but_not_harder_siblings_or_merged_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("r.db");
    tiny_db(&db)?;
    let out = crate::zoo(&db, &["derive", "bench-merge-candidates"])?;
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[0],
        "canon_id,canon_name,dup_id,dup_name,reason,n_shared,rho,median_abs_diff"
    );
    assert!(
        lines.contains(&"1,org/Alpha_Verified,2,alpha verified,name+score,5,1.00,0.50"),
        "{out}"
    );
    // too few shared models for a score match, but the names are the same
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("1,org/Alpha_Verified,3,Alpha-Verified,name,2,")),
        "{out}"
    );
    // Beta ranks models like Alpha but 20 points lower: a different test
    assert!(!out.contains("Beta"), "{out}");
    assert!(!out.contains("Gamma"), "{out}");
    assert!(!out.contains("Old Alpha"), "{out}"); // merged_into set: out of scope
    Ok(())
}
