use anyhow::Result;

const FIXTURE: &str = "tests/fixtures/openrouter/models.json";

fn count(db: &crate::Scratch, sql: &str) -> Result<i64> {
    Ok(db.conn()?.query_row(sql, (), |r| r.get(0))?)
}

fn counts(db: &crate::Scratch) -> Result<[i64; 5]> {
    Ok([
        count(db, "select count(*) from models where access_type='api_only'")?,
        count(db, "select count(*) from api_offerings")?,
        count(db, "select count(*) from api_prices")?,
        count(db, "select count(*) from model_orgs")?,
        count(db, "select count(*) from external_ids")?,
    ])
}

#[test]
fn add_api_registers_closed_models_idempotently_and_spares_open_ones() -> Result<()> {
    let db = crate::Scratch::new()?;
    // An open-weights model imported earlier from HF whose slug collides with a closed one.
    db.conn()?.execute(
        "insert into models(slug,name,access_type,context_length) values ('grok-4.20','HF grok','open_weights',1)",
        (),
    )?;

    crate::zoo(&db, &["add", "--api", "--list", FIXTURE])?;
    // gpt-5.5, claude-opus-5.5, gemini-3.1-flash-lite, its -preview, gpt-4o, codestral-2508, nova-lite-v1 (grok-4.20 is skipped)
    let first = counts(&db)?;
    assert_eq!(first[0], 7);
    assert_eq!(first[1], 7 + 2); // one list-pricing offering each + batch of gpt-5.5 and opus-5.5
    assert_eq!(first[3], 7);
    assert_eq!(first[4], 7);
    assert!(first[2] > 0);
    assert_eq!(
        count(
            &db,
            "select count(*) from organizations where name in ('OpenAI','Anthropic','Google DeepMind')"
        )?,
        3
    );

    let (name, ctx, at): (String, i64, String) = db.conn()?.query_row(
        "select name, context_length, access_type from models where slug='grok-4.20'",
        (),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!((name.as_str(), ctx, at.as_str()), ("HF grok", 1, "open_weights"));
    assert_eq!(
        count(
            &db,
            "select count(*) from api_offerings o join models m on m.id=o.model_id where m.slug='grok-4.20'"
        )?,
        0
    );

    crate::zoo(&db, &["add", "--api", "--list", FIXTURE])?;
    assert_eq!(counts(&db)?, first);
    Ok(())
}

#[test]
fn add_without_api_is_refused() -> Result<()> {
    let db = crate::Scratch::new()?;
    let err = crate::zoo(&db, &["add"])
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("only --api is implemented"), "{err}");
    Ok(())
}
