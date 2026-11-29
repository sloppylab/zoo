use anyhow::Result;

/// `zoo init` creates every table of schema/pg.sql in the schema the connection points at.
#[test]
fn init_creates_every_table_of_the_schema() -> Result<()> {
    let db = crate::Scratch::empty()?;
    crate::zoo(&db, &["init"])?;
    let tables: i64 = db.conn()?.query_row(
        "select count(*) from pg_tables where schemaname = ?1",
        [db.schema.as_str()],
        |r| r.get(0),
    )?;
    let expected = include_str!("../../schema/pg.sql").matches("CREATE TABLE").count();
    assert!(
        tables as usize >= expected,
        "{tables} tables, schema/pg.sql has {expected}"
    );
    Ok(())
}
