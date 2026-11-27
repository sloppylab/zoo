use std::process::Command;

use anyhow::Result;

fn sql(db: &std::path::Path, q: &str) -> Result<()> {
    let st = Command::new("sqlite3").arg(db).arg(q).status()?;
    anyhow::ensure!(st.success(), "sqlite3 {q}");
    Ok(())
}

/// A tiny GQA model (32 layers, 8 kv heads x 128) on one 80 GB device: hand-checked numbers.
#[test]
fn fit_reports_kv_and_fit_for_a_tiny_db() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("r.db");
    crate::zoo(&db, &["init"])?;
    sql(
        &db,
        "insert into models(id,slug,name,is_moe,params_total,params_active,context_length) values (1,'tiny','Tiny',0,8000000000,8000000000,131072);
         insert into model_params(model_id,key,stage,value_int) values (1,'num_layers','',32),(1,'num_key_value_heads','',8),(1,'head_dim','',128),(1,'num_attention_heads','',32);
         insert into hardware(id,name,memory_gb,mem_bandwidth_tbs) values (1,'Dev80',80,2.0);",
    )?;
    let out = crate::zoo(&db, &["report", "fit", "tiny", "--ctx", "1000"])?;
    assert!(out.contains("131.1 KB"), "KV per token:\n{out}"); // 131072 B/token bf16
    assert!(out.contains("131.1 MB"), "KV at 1000 tokens:\n{out}");
    assert!(out.contains("16.0 GB"), "bf16 weights:\n{out}");
    assert!(out.contains("Dev80"), "{out}");
    // bf16 on one device: 16 GB weights + 0.13 GB KV; bytes/token = 16.131 GB -> 2e12/16.131e9 = 124 tok/s.
    assert!(out.contains("1x 124"), "{out}");

    let json = crate::zoo(&db, &["report", "fit", "tiny", "--ctx", "1000", "--json"])?;
    assert!(
        json.contains("\"slug\":\"tiny\"") && json.contains("\"devices\":1"),
        "{json}"
    );

    let all = crate::zoo(&db, &["report", "fit", "--all"])?;
    assert!(all.contains("over 1 models"), "{all}");
    Ok(())
}
