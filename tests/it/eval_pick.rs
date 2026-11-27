use anyhow::Result;
use rusqlite::Connection;

/// The view `v_eval_pick` keeps one row per condition, normalises effort and picks by source rank.
#[test]
fn eval_pick_is_unique_per_condition() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("r.db");
    crate::zoo(&db, &["init"])?;
    let c = Connection::open(&db)?;
    c.execute_batch(
        "ALTER TABLE eval_results ADD COLUMN dup_of INTEGER; ALTER TABLE eval_results ADD COLUMN mirror_of INTEGER;
         ALTER TABLE benchmarks ADD COLUMN merged_into INTEGER;
         INSERT INTO sources(id,name,priority) VALUES (9001,'a',1),(9002,'b',1);
         INSERT INTO benchmarks(id,name) VALUES (1,'Alpha'),(2,'Alpha twin');
         UPDATE benchmarks SET merged_into=1 WHERE id=2;
         INSERT INTO models(id,slug,name) VALUES (1,'m','m');
         INSERT INTO eval_results(id,model_id,benchmark_id,value_pct,source_id,reasoning_effort,source_kind,trust_tier) VALUES
           (1,1,1,10,9001,'high','self_reported','C'),
           (2,1,2,20,9002,'HIGH','leaderboard','B'),
           (3,1,1,30,9001,'low','leaderboard','B'),
           (4,1,1,40,9001,NULL,'leaderboard','B'),
           (5,1,1,50,9001,'high','independent_run','A'),
           (6,1,1,60,9001,'minimal','leaderboard','B'),
           (7,1,1,NULL,9001,'max','leaderboard','B');
         UPDATE eval_results SET dup_of=1 WHERE id=5;",
    )?;
    c.execute_batch(&std::fs::read_to_string("sql/views/v_eval_pick.sql")?)?;
    let dups: i64 = c.query_row(
        "SELECT COUNT(*) FROM (SELECT 1 FROM v_eval_pick GROUP BY model_id,bench_id,subset,effort,checkpoint,variant,harness,n_shot,cot,tools HAVING COUNT(*)>1)",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(dups, 0);
    let rows: Vec<(String, i64)> = c
        .prepare("SELECT effort, eval_id FROM v_eval_pick ORDER BY eval_id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    // id 5 is a dup, id 7 has no value; id 2 (merged bench, leaderboard) beats id 1 (self-reported) in the same group
    assert_eq!(
        rows,
        vec![
            ("high".into(), 2),
            ("low".into(), 3),
            ("default".into(), 4),
            ("minimal".into(), 6)
        ]
    );
    Ok(())
}
