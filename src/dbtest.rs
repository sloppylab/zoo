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
        let _ = self
            .admin
            .execute_batch(&format!("DROP SCHEMA IF EXISTS {} CASCADE", self.schema));
    }
}

/// After rows were inserted with explicit ids: moves every identity sequence past the largest id (schema/pg_seq.sql).
pub fn resync(conn: &Connection) -> Result<()> {
    conn.execute_batch(include_str!("../schema/pg_seq.sql"))?;
    Ok(())
}
