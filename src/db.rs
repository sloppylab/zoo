//! Opening and creating `registry.db`. Replaces build.sh's `rm -f registry.db; sqlite3 < sql/schema*.sql`.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;

/// Schema files, applied in this order. Embedded so the binary works from any cwd.
const SCHEMA: [(&str, &str); 4] = [
    ("sql/schema.sql", include_str!("../sql/schema.sql")),
    ("sql/schema_ext.sql", include_str!("../sql/schema_ext.sql")),
    ("sql/schema_papers.sql", include_str!("../sql/schema_papers.sql")),
    ("sql/schema_lang.sql", include_str!("../sql/schema_lang.sql")),
];

/// Opens an existing database with the settings every command relies on.
pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    Ok(conn)
}

/// Opens an existing database read-only (reports must never write the registry).
pub fn open_ro(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open {} read-only", path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    Ok(conn)
}

/// Deletes `path` (and its -wal/-shm) and creates an empty database from the schema.
pub fn init(path: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let p = format!("{}{suffix}", path.display());
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).context(format!("remove {p}")),
            _ => {}
        }
    }
    let conn = open(path)?;
    for (name, sql) in SCHEMA {
        conn.execute_batch(sql).with_context(|| format!("apply {name}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_creates_every_table_of_both_schema_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("r.db");
        std::fs::write(&path, b"not a database")?; // init must replace, not open, an old file
        init(&path)?;
        // FTS5 virtual tables add shadow tables (chunks_fts_data, ...): count the virtual table, not its shadows.
        let tables: i64 = open(&path)?.query_row(
            "select count(*) from sqlite_master where type='table' and name not glob 'chunks_fts_*' and name not glob 'papers_fts_*'",
            [],
            |r| r.get(0),
        )?;
        let expected = SCHEMA
            .iter()
            .map(|(_, sql)| {
                let sql = sql.to_lowercase();
                sql.matches("create table").count() + sql.matches("create virtual table").count()
            })
            .sum::<usize>();
        assert_eq!(tables as usize, expected);
        Ok(())
    }
}
