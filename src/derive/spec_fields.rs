//! The spec catalogue: `seeds/spec_fields.csv` loaded into `param_definitions` (one row per spec a researcher wants per model).
//!
//! New command, no Python original. The CSV is the human decision; `param_definitions` gets the columns `spec_group`,
//! `spec_order`, `label`, `store`, `sources`, `derivable`, `spec_applies`, `needs` (added here for databases built before
//! they were in `sql/schema.sql`). Existing definitions keep their `hf_keys`, `st_rule` and `calc_rule`.

use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde::Deserialize;

const FIELDS: &str = include_str!("../../seeds/spec_fields.csv");
const GROUPS: &str = include_str!("../../seeds/spec_groups.csv");

/// Methods a value can come from, best first by default. `legacy` = recorded before provenance existed.
pub const METHOD_ORDER: [&str; 8] = [
    "file_header",
    "config",
    "calc",
    "api",
    "legacy",
    "card",
    "paper",
    "manual",
];

#[derive(Debug, Clone, Deserialize)]
pub struct Field {
    pub key: String,
    pub group: String,
    pub ord: i64,
    pub label: String,
    pub unit: String,
    #[serde(rename = "type")]
    pub vtype: String,
    pub store: String,
    pub sources: String,
    pub derivable: String,
    pub applies: String,
    pub needs: String,
    pub hf_keys: String,
    pub description: String,
}

impl Field {
    /// Ordered methods from the `sources` column (`file_header|config`).
    pub fn source_order(&self) -> Vec<&str> {
        self.sources
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect()
    }
    pub fn needs_list(&self) -> Vec<&str> {
        self.needs.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Group {
    pub group: String,
    pub title: String,
    pub description: String,
}

fn read<T: for<'de> Deserialize<'de>>(text: &str, what: &str) -> Result<Vec<T>> {
    csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes())
        .deserialize()
        .collect::<std::result::Result<Vec<T>, _>>()
        .with_context(|| format!("parse {what}"))
}

pub fn fields() -> Result<Vec<Field>> {
    read(FIELDS, "seeds/spec_fields.csv")
}

pub fn groups() -> Result<Vec<Group>> {
    read(GROUPS, "seeds/spec_groups.csv")
}

const NEW_COLUMNS: [(&str, &str); 8] = [
    ("spec_group", "TEXT"),
    ("spec_order", "INTEGER"),
    ("label", "TEXT"),
    ("store", "TEXT"),
    ("sources", "TEXT"),
    ("derivable", "TEXT"),
    ("spec_applies", "TEXT"),
    ("needs", "TEXT"),
];

/// Adds the catalogue columns to a `param_definitions` that predates them.
pub fn ensure_columns(conn: &Connection) -> Result<()> {
    let have: Vec<String> = conn
        .prepare("select name from pragma_table_info('param_definitions')")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for (name, ty) in NEW_COLUMNS {
        if !have.iter().any(|h| h == name) {
            conn.execute(&format!("alter table param_definitions add column {name} {ty}"), [])?;
        }
    }
    Ok(())
}

fn json_list(pipe: &str) -> Option<String> {
    let v: Vec<&str> = pipe.split('|').map(str::trim).filter(|s| !s.is_empty()).collect();
    (!v.is_empty()).then(|| serde_json::to_string(&v).unwrap_or_default())
}

/// Upserts the catalogue into `param_definitions`. Returns (inserted, updated).
pub fn sync(conn: &Connection) -> Result<(usize, usize)> {
    ensure_columns(conn)?;
    let (mut ins, mut upd) = (0, 0);
    for f in fields()? {
        let exists: bool = conn.query_row("select count(*) from param_definitions where key=?1", [&f.key], |r| {
            r.get::<_, i64>(0).map(|n| n > 0)
        })?;
        let (unit, desc) = (non_empty(&f.unit), non_empty(&f.description));
        if exists {
            // Metadata always follows the seed; hf_keys only fills a gap (import_hf maps through them, so never change a working map).
            conn.execute(
                "update param_definitions set spec_group=?2, spec_order=?3, label=?4, store=?5, sources=?6, derivable=?7,
                   spec_applies=?8, needs=?9, value_type=?10, unit=coalesce(?11,unit), description=coalesce(?12,description),
                   hf_keys=coalesce(hf_keys,?13) where key=?1",
                params![
                    f.key, f.group, f.ord, f.label, f.store, f.sources, f.derivable, f.applies, f.needs, f.vtype, unit, desc,
                    json_list(&f.hf_keys)
                ],
            )?;
            upd += 1;
        } else {
            conn.execute(
                "insert into param_definitions(key,section,value_type,unit,description,hf_keys,spec_group,spec_order,label,store,
                   sources,derivable,spec_applies,needs) values (?1,?2,?3,?4,?5,?6,?2,?7,?8,?9,?10,?11,?12,?13)",
                params![
                    f.key, f.group, f.vtype, unit, desc, json_list(&f.hf_keys), f.ord, f.label, f.store, f.sources, f.derivable,
                    f.applies, f.needs
                ],
            )?;
            ins += 1;
        }
    }
    Ok((ins, upd))
}

fn non_empty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

/// `zoo derive spec-fields`.
pub fn run(db: &std::path::Path) -> Result<()> {
    let mut conn = crate::db::open(db)?;
    let tx = conn.transaction()?;
    let (i, u) = sync(&tx)?;
    tx.commit()?;
    eprintln!(
        "spec-fields: {} fields ({i} new, {u} updated), {} groups",
        i + u,
        groups()?.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_parses_with_unique_keys_and_known_groups() -> Result<()> {
        let f = fields()?;
        let g = groups()?;
        let mut keys: Vec<&str> = f.iter().map(|x| x.key.as_str()).collect();
        keys.sort_unstable();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len(), "duplicate key in seeds/spec_fields.csv");
        for x in &f {
            assert!(
                g.iter().any(|y| y.group == x.group),
                "{} has unknown group {}",
                x.key,
                x.group
            );
            assert!(
                matches!(x.vtype.as_str(), "int" | "real" | "text" | "bool" | "json"),
                "{}: type {}",
                x.key,
                x.vtype
            );
            assert!(
                x.store == "param" || x.store.starts_with("models:") || x.store.starts_with("sql:"),
                "{}: store {}",
                x.key,
                x.store
            );
            for m in x.source_order() {
                assert!(METHOD_ORDER.contains(&m), "{}: unknown source method {m}", x.key);
            }
        }
        assert!(f.len() > 200);
        Ok(())
    }

    #[test]
    fn sync_fills_new_columns_and_keeps_existing_hf_keys() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("r.db");
        crate::db::init(&path)?;
        let conn = crate::db::open(&path)?;
        let before: String = conn.query_row(
            "select hf_keys from param_definitions where key='hidden_size'",
            [],
            |r| r.get(0),
        )?;
        sync(&conn)?;
        let (g, hf): (String, String) = conn.query_row(
            "select spec_group, hf_keys from param_definitions where key='hidden_size'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(g, "architecture");
        assert_eq!(hf, before);
        let rope: String = conn.query_row("select hf_keys from param_definitions where key='rope_type'", [], |r| {
            r.get(0)
        })?;
        assert!(rope.contains("rope_scaling.type"));
        Ok(())
    }
}
