use std::process::Command;

use anyhow::Result;

/// Parity with build.sh before the port: `sqlite3 db < sql/schema.sql; sqlite3 db < sql/schema_ext.sql; sqlite3 db < sql/schema_papers.sql; sqlite3 db < sql/schema_lang.sql`.
#[test]
fn init_schema_matches_sqlite3_cli() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (py, rs) = (dir.path().join("py.db"), dir.path().join("rs.db"));
    for f in ["sql/schema.sql", "sql/schema_ext.sql"] {
        let status = Command::new("sqlite3")
            .arg(&py)
            .stdin(std::fs::File::open(f)?)
            .status()?;
        anyhow::ensure!(status.success(), "sqlite3 < {f}");
    }
    // The system sqlite3 CLI may lack FTS5, which schema_papers.sql needs: apply that file with the bundled SQLite.
    rusqlite::Connection::open(&py)?.execute_batch(include_str!("../../sql/schema_papers.sql"))?;
    rusqlite::Connection::open(&py)?.execute_batch(include_str!("../../sql/schema_lang.sql"))?;
    crate::zoo(&rs, &["init"])?;
    let schema = |db: &std::path::Path| -> Result<Vec<u8>> {
        Ok(Command::new("sqlite3").arg(db).arg(".schema").output()?.stdout)
    };
    assert_eq!(String::from_utf8(schema(&py)?)?, String::from_utf8(schema(&rs)?)?);
    Ok(())
}
