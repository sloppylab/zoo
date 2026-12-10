use crate::db::params;
use anyhow::Result;

/// Residual pattern (a permutation of 0..16, Spearman 0.17 with the size index) and an unrelated one.
const R: [i64; 16] = [7, 2, 12, 5, 15, 0, 9, 3, 13, 6, 1, 11, 4, 14, 8, 10];
const Q: [i64; 16] = [3, 11, 6, 14, 1, 9, 12, 0, 5, 15, 2, 8, 13, 4, 10, 7];

/// 16 open models of growing size; three benchmarks = size trend + 2*R + a little noise.
/// rope_theta tracks R, qk_norm is R >= 8, norm_eps is unrelated, num_layers is pure size.
fn fill(db: &crate::Scratch) -> Result<()> {
    let c = db.conn()?;
    c.execute_batch(
        "ALTER TABLE eval_results ADD COLUMN IF NOT EXISTS dup_of INTEGER; ALTER TABLE eval_results ADD COLUMN IF NOT EXISTS mirror_of INTEGER;
         ALTER TABLE eval_results ADD COLUMN IF NOT EXISTS qa_flag TEXT; ALTER TABLE benchmarks ADD COLUMN IF NOT EXISTS merged_into INTEGER;
         INSERT INTO sources(id,name,priority) VALUES (9001,'a',1);
         INSERT INTO benchmarks(id,name) VALUES (1,'Alpha'),(2,'Beta'),(3,'Gamma');
         INSERT INTO param_definitions(key,section,value_type) VALUES ('rope_theta','attention','real'),('qk_norm','attention','bool'),
           ('norm_eps','architecture','real'),('num_layers','architecture','int') ON CONFLICT DO NOTHING;",
    )?;
    for i in 0..16_usize {
        let id = i as i64 + 1;
        let lg = i as f64 * 0.1;
        let total = (1.0e9 * 10f64.powf(lg)).round() as i64;
        let date = format!("{}-{:02}-01", 2024 + i / 12, 1 + i % 12);
        c.execute(
            "INSERT INTO models(id,slug,name,access_type,params_total,release_date) VALUES (?1,?2,?2,'open_weights',?3,?4)",
            params![id, format!("m{i}"), total, date],
        )?;
        let r = R[i];
        for (key, int, real) in [
            ("rope_theta", None, Some(10000.0 + 500.0 * r as f64)),
            ("qk_norm", Some(i64::from(r >= 8)), None),
            ("norm_eps", None, Some(1e-6 + 1e-7 * Q[i] as f64)),
            ("num_layers", Some(12 + 2 * i as i64), None),
        ] {
            c.execute(
                "INSERT INTO model_params(model_id,key,stage,value_int,value_real) VALUES (?1,?2,'',?3,?4)",
                params![id, key, int, real],
            )?;
        }
        for (b, (slope, scale)) in [(25.0, 1.5), (18.0, 2.0), (30.0, 1.2)].into_iter().enumerate() {
            let v = 30.0 + slope * lg + scale * r as f64 + 0.4 * (i as f64 * (b as f64 + 2.0)).sin();
            c.execute(
                "INSERT INTO eval_results(model_id,benchmark_id,value_pct,source_id) VALUES (?1,?2,?3,9001)",
                params![id, b as i64 + 1, v],
            )?;
        }
    }
    Ok(())
}

#[test]
fn reports_the_feature_that_tracks_quality_and_drops_the_size_proxy() -> Result<()> {
    let db = crate::Scratch::new()?;
    fill(&db)?;
    let out = crate::zoo(&db, &["report", "static-quality"])?;
    assert!(out.contains("16 models"), "{out}");
    assert!(out.contains("not a causal claim"), "{out}");
    assert!(out.contains("rope_theta"), "{out}");

    let json = crate::zoo(&db, &["report", "static-quality", "--json", "--all"])?;
    let v: serde_json::Value = serde_json::from_str(&json)?;
    let dropped = v["size_proxies"].as_array().cloned().unwrap_or_default();
    assert!(dropped.iter().any(|k| k == "num_layers"), "{json}");
    let rows = v["rows"].as_array().cloned().unwrap_or_default();
    let top = rows
        .iter()
        .find(|r| r["feature"] == "rope_theta" && r["target"] == "pooled")
        .ok_or_else(|| anyhow::anyhow!("no pooled rope_theta row: {json}"))?;
    assert!(top["rho"].as_f64().unwrap_or(0.0).abs() > 0.8, "{top}");
    assert!(top["q"].as_f64().unwrap_or(1.0) < 0.05, "{top}");
    assert!(
        rows.iter().all(|r| r["feature"] != "num_layers"),
        "size proxy must not be tested: {json}"
    );
    let flag = rows
        .iter()
        .find(|r| r["feature"] == "qk_norm" && r["target"] == "pooled")
        .ok_or_else(|| anyhow::anyhow!("no qk_norm row: {json}"))?;
    assert!(
        flag["mean_diff_true_minus_false"].as_f64().unwrap_or(0.0) > 0.5,
        "{flag}"
    );
    assert_eq!(
        flag["n_true"].as_u64().unwrap_or(0) + flag["n_false"].as_u64().unwrap_or(0),
        16
    );
    // 3 kept features x (3 benchmarks + pooled)
    assert_eq!(v["tests"], 12, "{json}");
    assert!(v["year"]["n"].as_u64().unwrap_or(0) == 16, "{json}");

    let few = crate::zoo(&db, &["report", "static-quality", "--min-n", "17"])?;
    assert!(few.contains("0 features kept"), "{few}");
    Ok(())
}
