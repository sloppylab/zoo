//! A throwaway schema per test: `CREATE SCHEMA test_<pid>_<n>`, the tables of schema/pg.sql in it, dropped on `Drop`.
//! Shared with tests/it through `#[path]`, so it only uses `crate::db`.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};

use crate::db::{self, Connection};

static N: AtomicUsize = AtomicUsize::new(0);
/// Creating ~100 tables in one statement batch takes many locks; one test at a time keeps Postgres under its lock table size.
static CREATING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Scratch {
    pub schema: String,
    /// Connection URL whose `search_path` is the scratch schema (pass it to child processes as `ZOO_DB_URL`).
    pub url: String,
    admin: Connection,
}

impl Scratch {
    /// A new schema with every table, index, view and FK of the registry, empty.
    pub fn new() -> Result<Self> {
        let _one_at_a_time = CREATING.lock();
        let s = Self::empty()?;
        s.conn()?.execute_batch(db::SCHEMA).context("apply schema/pg.sql")?;
        Ok(s)
    }

    /// A new schema without tables.
    pub fn empty() -> Result<Self> {
        let schema = format!("test_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst));
        let base = db::url();
        let admin = Connection::open_url(&base).context("connect to Postgres (ZOO_DB_URL)")?;
        sweep_dead(&admin);
        admin.execute_batch(&format!("CREATE SCHEMA {schema}"))?;
        let sep = if base.contains('?') { '&' } else { '?' };
        let url = format!("{base}{sep}options=-csearch_path%3D{schema},public");
        Ok(Scratch { schema, url, admin })
    }

    pub fn conn(&self) -> Result<Connection> {
        Ok(Connection::open_url(&self.url)?)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop_schema(&self.admin, &self.schema);
    }
}

/// `DROP SCHEMA ... CASCADE` takes a lock per table and can fail on the lock table (`max_locks_per_transaction`), which used to leak the schema
/// silently: on failure drop the tables one statement at a time, then the schema.
fn drop_schema(admin: &Connection, schema: &str) {
    if admin
        .execute_batch(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"))
        .is_ok()
    {
        return;
    }
    let tables: Vec<String> = admin
        .prepare("select tablename from pg_tables where schemaname = ?")
        .and_then(|mut st| {
            st.query_map([schema], |r| r.get::<_, String>(0))
                .map(|it| it.flatten().collect())
        })
        .unwrap_or_default();
    for t in tables {
        let _ = admin.execute_batch(&format!("DROP TABLE IF EXISTS {schema}.\"{t}\" CASCADE"));
    }
    let _ = admin.execute_batch(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"));
}

/// Once per process: drops `test_<pid>_<n>` schemas whose test process is gone (killed, timed out, aborted: `Drop` never ran).
fn sweep_dead(admin: &Connection) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let names: Vec<String> = admin
            .prepare("select nspname from pg_namespace where nspname ~ '^test_[0-9]+_[0-9]+$'")
            .and_then(|mut st| {
                st.query_map((), |r| r.get::<_, String>(0))
                    .map(|it| it.flatten().collect())
            })
            .unwrap_or_default();
        for n in names {
            let pid = n.split('_').nth(1).unwrap_or("0");
            let alive = std::process::Command::new("kill")
                .args(["-0", pid])
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !alive {
                drop_schema(admin, &n);
            }
        }
    });
}

/// After rows were inserted with explicit ids: moves every identity sequence past the largest id (schema/pg_seq.sql).
pub fn resync(conn: &Connection) -> Result<()> {
    conn.execute_batch(include_str!("../schema/pg_seq.sql"))?;
    Ok(())
}
