//! `zoo import analysis <slug> <json>...` on trimmed real ckpt.py / probe.py output (tests/fixtures/analysis/). Every test runs
//! in its own scratch schema, dropped at the end.

use anyhow::Result;

use crate::db::{Connection, params};

const FILES: [(&str, &str); 5] = [
    ("inspect.json", include_str!("../fixtures/analysis/inspect.json")),
    ("stats.json", include_str!("../fixtures/analysis/stats.json")),
    ("compress.json", include_str!("../fixtures/analysis/compress.json")),
    ("lineage.json", include_str!("../fixtures/analysis/lineage.json")),
    ("probe.json", include_str!("../fixtures/analysis/probe.json")),
];

fn model(db: &crate::Scratch) -> Result<()> {
    db.conn()?
        .execute_batch("INSERT INTO models(id,slug,name) VALUES (1,'tiny','Tiny')")?;
    Ok(())
}

/// Writes the fixtures to a temp dir and runs the importer on all of them for `slug`.
fn import(db: &crate::Scratch, slug: &str) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let mut paths = Vec::new();
    for (name, body) in FILES {
        let p = dir.path().join(name);
        std::fs::write(&p, body)?;
        paths.push(p.to_string_lossy().into_owned());
    }
    let mut args = vec!["import", "analysis", slug];
    args.extend(paths.iter().map(String::as_str));
    crate::zoo(db, &args)
}

fn real(c: &Connection, key: &str) -> Result<f64> {
    Ok(c.query_row(
        "SELECT value_real FROM model_params WHERE model_id=1 AND key=?1 AND stage=''",
        params![key],
        |r| r.get(0),
    )?)
}

fn count(c: &Connection, table: &str) -> Result<i64> {
    Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), (), |r| r.get(0))?)
}

#[test]
fn measurements_land_in_model_params_with_calc_provenance_and_their_context() -> Result<()> {
    let db = crate::Scratch::new()?;
    model(&db)?;
    import(&db, "tiny")?;
    let c = db.conn()?;
    assert!((real(&c, "meas_alpha_median")? - 5.680605).abs() < 1e-6);
    assert!((real(&c, "meas_decode_tok_s")? - 32.82).abs() < 1e-9);
    assert!((real(&c, "meas_int4_ppl_ratio")? - 1.8991).abs() < 1e-9);
    assert!((real(&c, "meas_lineage_cos")? - 0.99731234).abs() < 1e-9);
    let parent: String = c.query_row(
        "SELECT value_text FROM model_params WHERE model_id=1 AND key='meas_lineage_parent'",
        (),
        |r| r.get(0),
    )?;
    assert_eq!(parent, "base-1b");
    let sink: i64 = c.query_row(
        "SELECT value_int FROM model_params WHERE model_id=1 AND key='meas_sink_heads'",
        (),
        |r| r.get(0),
    )?;
    assert_eq!(sink, 91);

    let (method, source, selected, raw): (String, String, i64, String) = c.query_row(
        "SELECT f.method, s.name, f.is_selected, f.raw_value::text FROM field_provenance f JOIN sources s ON s.id=f.source_id
          WHERE f.entity='model_params' AND f.entity_id=1 AND f.field='meas_decode_tok_s'",
        (),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(
        (method.as_str(), source.as_str(), selected),
        ("measured", "probe_mps", 1)
    );
    let raw: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!(raw["device"], "mps");
    assert_eq!(raw["dtype"], "bfloat16");
    assert_eq!(raw["n"], 32, "decoded tokens");
    let raw: String = c.query_row(
        "SELECT raw_value::text FROM field_provenance WHERE entity_id=1 AND field='meas_alpha_median'",
        (),
        |r| r.get(0),
    )?;
    let raw: serde_json::Value = serde_json::from_str(&raw)?;
    assert_eq!((raw["device"].as_str(), raw["n"].as_i64()), (Some("cpu"), Some(4)));

    let mut st = c.prepare("SELECT external_id FROM raw_imports ORDER BY external_id")?;
    let ids = st
        .query_map((), |r| r.get::<_, String>(0))?
        .collect::<crate::db::Result<Vec<_>>>()?;
    assert_eq!(
        ids,
        [
            "tiny#ckpt.compress.json",
            "tiny#ckpt.inspect.json",
            "tiny#ckpt.lineage.json",
            "tiny#ckpt.stats.json",
            "tiny#probe.json"
        ]
    );
    Ok(())
}

#[test]
fn importing_the_same_files_twice_changes_nothing() -> Result<()> {
    let db = crate::Scratch::new()?;
    model(&db)?;
    import(&db, "tiny")?;
    let c = db.conn()?;
    let before = (
        count(&c, "field_provenance")?,
        count(&c, "raw_imports")?,
        count(&c, "model_params")?,
    );
    import(&db, "tiny")?;
    let after = (
        count(&c, "field_provenance")?,
        count(&c, "raw_imports")?,
        count(&c, "model_params")?,
    );
    assert_eq!(before, after);
    assert!(
        before.0 >= 20,
        "about two dozen measurements expected, got {}",
        before.0
    );
    Ok(())
}

#[test]
fn an_unknown_slug_fails_and_writes_nothing() -> Result<()> {
    let db = crate::Scratch::new()?;
    model(&db)?;
    let err = import(&db, "nope").err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("no model with slug"), "{err}");
    assert_eq!(count(&db.conn()?, "raw_imports")?, 0);
    Ok(())
}
