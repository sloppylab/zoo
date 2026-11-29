//! `zoo paper discover`: collects arXiv ids from the DB and the checked-in files into `papers` + `paper_ids`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::db::{Connection, OptionalExt, params};
use anyhow::{Context, Result};

use super::{normalize_id, scan_ids};

/// Ids found per source, in the order the sources are tried.
struct Found {
    source: String,
    ids: Vec<String>,
}

pub fn run(conn: &mut Connection, root: &Path) -> Result<()> {
    let tx = conn.transaction()?;
    let mut sources = vec![
        Found {
            source: "papers".into(),
            ids: column_ids(&tx, "select arxiv_id from papers where arxiv_id is not null")?,
        },
        Found {
            source: "benchmark_info".into(),
            ids: column_ids(&tx, "select arxiv_id from benchmark_info where arxiv_id is not null")?,
        },
    ];
    let files = [
        ("seeds/arch_concepts.csv", vec![root.join("seeds/arch_concepts.csv")]),
        ("data/research", walk(&root.join("data/research"))?),
        ("data/oss_research", walk(&root.join("data/oss_research"))?),
    ];
    for (name, paths) in files {
        let mut ids = Vec::new();
        for p in paths {
            // A missing or non-UTF-8 file is skipped: this is a scan, not an import.
            if let Ok(text) = std::fs::read_to_string(&p) {
                ids.extend(scan_ids(&text));
            }
        }
        sources.push(Found {
            source: name.into(),
            ids,
        });
    }

    let mut seen = HashSet::new();
    let mut total_new = 0;
    for f in &sources {
        let distinct: HashSet<&String> = f.ids.iter().collect();
        let mut new = 0;
        for id in distinct {
            if add_paper(&tx, id)? {
                new += 1;
            }
            seen.insert(id.clone());
        }
        total_new += new;
        eprintln!(
            "paper discover: {}: {} ids, {} new",
            f.source,
            f.ids.iter().collect::<HashSet<_>>().len(),
            new
        );
    }
    // Every paper row with an arxiv_id gets its paper_ids row (also papers whose id was written by Python scripts).
    tx.execute(
        "INSERT INTO paper_ids(paper_id, scheme, value) select id, 'arxiv', arxiv_id from papers where arxiv_id is not null ON CONFLICT DO NOTHING",
        (),
    )?;
    tx.commit()?;
    eprintln!("paper discover: {} distinct ids, {total_new} new papers", seen.len());
    Ok(())
}

/// Normalised ids of one column; values that are not arXiv ids are dropped.
fn column_ids(conn: &Connection, sql: &str) -> Result<Vec<String>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map((), |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for raw in rows {
        if let Some(id) = normalize_id(&raw?) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Inserts a placeholder paper and its `paper_ids` row when the id is unknown. True when a paper was created.
fn add_paper(conn: &Connection, id: &str) -> Result<bool> {
    let existing: Option<i64> = conn
        .query_row("select id from papers where arxiv_id = ?1", [id], |r| r.get(0))
        .optional()?;
    let (pid, created) = match existing {
        Some(p) => (p, false),
        None => {
            // Another paper may already own this id through paper_ids (e.g. a DOI-first paper).
            if conn
                .query_row("select 1 from paper_ids where scheme='arxiv' and value=?1", [id], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
                .is_some()
            {
                return Ok(false);
            }
            let new_id = conn
                .insert(
                    "insert into papers(title, arxiv_id, url) values (?1, ?2, ?3)",
                    params![format!("arXiv:{id}"), id, format!("https://arxiv.org/abs/{id}")],
                )
                .with_context(|| format!("insert paper {id}"))?;
            (new_id, true)
        }
    };
    conn.execute(
        "INSERT INTO paper_ids(paper_id, scheme, value) values (?1, 'arxiv', ?2) ON CONFLICT DO NOTHING",
        params![pid, id],
    )?;
    Ok(created)
}

/// All files below `dir`, sorted. A missing directory is empty.
fn walk(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for e in rd {
        let p = e?.path();
        if p.is_dir() {
            out.extend(walk(&p)?);
        } else {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}
