//! Ideas seed (docs/PAPERS.md): `seeds/ideas.csv` -> `ideas` (upserted by slug, parents resolved by slug), then the
//! seed's `idea_links`: idea -> source paper, role `proposes`. Called from `paper load`; no network.
//! Model -> idea `uses` links are not made here: the concept detectors live in web/js/facets.js, not in the DB.

use std::collections::HashSet;

use anyhow::{Context, Result, bail};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;

use super::normalize_id;

const SEED: &str = include_str!("../../seeds/ideas.csv");

#[derive(Debug, Deserialize)]
struct Row {
    slug: String,
    name: String,
    area: String,
    kind: String,
    #[serde(default)]
    parent_slug: String,
    #[serde(default)]
    aliases: String,
    #[serde(default)]
    summary: String,
    status: String,
    #[serde(default)]
    source_paper_arxiv: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct SeedStats {
    /// Rows in the seed (parents included).
    pub ideas: usize,
    /// Rows that have a parent.
    pub with_parent: usize,
    /// Seed `proposes` links in the database after the load.
    pub proposes: usize,
    /// Source papers that are not in `paper_ids`, so no link was made.
    pub papers_missing: usize,
}

/// Loads the embedded `seeds/ideas.csv`. Idempotent: the same seed gives the same rows and the same link ids.
pub fn load_seed(tx: &Transaction) -> Result<SeedStats> {
    load_rows(tx, &parse(SEED)?)
}

/// CSV with a header row; lines starting with `#` are comments.
fn parse(text: &str) -> Result<Vec<Row>> {
    csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes())
        .deserialize()
        .collect::<std::result::Result<Vec<Row>, _>>()
        .context("parse seeds/ideas.csv")
}

fn opt(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

fn load_rows(tx: &Transaction, rows: &[Row]) -> Result<SeedStats> {
    let mut slugs = HashSet::new();
    for r in rows {
        if !slugs.insert(r.slug.as_str()) {
            bail!("seeds/ideas.csv: duplicate slug {}", r.slug);
        }
        if !matches!(r.status.as_str(), "accepted" | "merged") {
            bail!(
                "seeds/ideas.csv: {}: status {:?} (want accepted|merged)",
                r.slug,
                r.status
            );
        }
    }

    for r in rows {
        tx.execute(
            "insert into ideas(slug, name, area, kind, aliases, summary, status) values (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             on conflict(slug) do update set name=excluded.name, area=excluded.area, kind=excluded.kind,
               aliases=excluded.aliases, summary=excluded.summary, status=excluded.status",
            params![
                r.slug,
                r.name,
                r.area,
                r.kind,
                opt(&r.aliases),
                opt(&r.summary),
                r.status
            ],
        )?;
    }

    // Parents after every row exists, so a parent may come later in the file.
    for r in rows {
        let parent: Option<i64> = match opt(&r.parent_slug) {
            None => None,
            Some(p) if p == r.slug => bail!("seeds/ideas.csv: {} is its own parent", r.slug),
            Some(p) => Some(
                tx.query_row("select id from ideas where slug=?1", [p], |x| x.get(0))
                    .optional()?
                    .with_context(|| format!("seeds/ideas.csv: {}: parent {p} is not a row", r.slug))?,
            ),
        };
        tx.execute("update ideas set parent_id=?1 where slug=?2", params![parent, r.slug])?;
    }

    // Seed-owned links are the ones without an extraction. Upsert the wanted ones, then drop the seed-owned rows that
    // are no longer wanted, so link ids stay stable across runs.
    let mut wanted = HashSet::new();
    let mut papers_missing = 0;
    for r in rows {
        let Some(raw) = opt(&r.source_paper_arxiv) else {
            continue;
        };
        let Some(arxiv) = normalize_id(raw) else {
            bail!(
                "seeds/ideas.csv: {}: source_paper_arxiv {raw:?} is not an arXiv id",
                r.slug
            );
        };
        let paper: Option<i64> = tx
            .query_row(
                "select paper_id from paper_ids where scheme='arxiv' and value=?1",
                [&arxiv],
                |x| x.get(0),
            )
            .optional()?;
        let Some(paper) = paper else {
            papers_missing += 1;
            continue;
        };
        tx.execute(
            "insert or ignore into idea_links(idea_id, from_kind, from_id, role)
             select id, 'paper', ?1, 'proposes' from ideas where slug=?2",
            params![paper, r.slug],
        )?;
        let id: i64 = tx.query_row(
            "select l.id from idea_links l join ideas i on i.id=l.idea_id
             where i.slug=?1 and l.from_kind='paper' and l.from_id=?2 and l.role='proposes'",
            params![r.slug, paper],
            |x| x.get(0),
        )?;
        wanted.insert(id);
    }
    let stale: Vec<i64> = {
        let mut st = tx.prepare(
            "select id from idea_links where extraction_id is null and from_kind='paper' and role='proposes'",
        )?;
        st.query_map([], |x| x.get(0))?.collect::<std::result::Result<_, _>>()?
    };
    for id in stale.into_iter().filter(|id| !wanted.contains(id)) {
        tx.execute("delete from idea_links where id=?1", [id])?;
    }
    let proposes: i64 = tx.query_row(
        "select count(*) from idea_links where extraction_id is null and from_kind='paper' and role='proposes'",
        [],
        |x| x.get(0),
    )?;

    Ok(SeedStats {
        ideas: rows.len(),
        with_parent: rows.iter().filter(|r| !r.parent_slug.is_empty()).count(),
        proposes: proposes as usize,
        papers_missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "slug,name,area,kind,parent_slug,aliases,summary,status,source_paper_arxiv
attention,Attention,arch,method,,,,accepted,
grouped-query-attention,Grouped-query attention,arch,method,attention,GQA|num_key_value_heads,Shares KV heads.,accepted,2305.13245
no-paper,No paper,arch,design,,,,accepted,2401.00001
";

    fn db_with_papers(dir: &std::path::Path) -> Result<std::path::PathBuf> {
        let path = dir.join("r.db");
        crate::db::init(&path)?;
        let conn = crate::db::open(&path)?;
        conn.execute("insert into papers(id, title) values (1, 'GQA')", [])?;
        conn.execute(
            "insert into paper_ids(paper_id, scheme, value) values (1, 'arxiv', '2305.13245')",
            [],
        )?;
        Ok(path)
    }

    fn dump(conn: &rusqlite::Connection) -> Result<String> {
        let mut out = String::new();
        for sql in [
            "select id, slug, name, area, kind, parent_id, aliases, summary, status from ideas order by id",
            "select id, idea_id, from_kind, from_id, role, extraction_id from idea_links order by id",
        ] {
            let mut st = conn.prepare(sql)?;
            let n = st.column_count();
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                for i in 0..n {
                    out.push_str(&format!("{:?}|", r.get::<_, rusqlite::types::Value>(i)?));
                }
                out.push('\n');
            }
        }
        Ok(out)
    }

    #[test]
    fn fixture_loads_parents_and_proposes_links() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = db_with_papers(dir.path())?;
        let mut conn = crate::db::open(&path)?;
        let tx = conn.transaction()?;
        let st = load_rows(&tx, &parse(FIXTURE)?)?;
        tx.commit()?;
        assert_eq!(
            st,
            SeedStats {
                ideas: 3,
                with_parent: 1,
                proposes: 1,
                papers_missing: 1
            }
        );
        let parent: Option<String> = conn.query_row(
            "select p.slug from ideas c join ideas p on p.id=c.parent_id where c.slug='grouped-query-attention'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(parent.as_deref(), Some("attention"));
        let (role, from_kind): (String, String) = conn.query_row(
            "select l.role, l.from_kind from idea_links l join ideas i on i.id=l.idea_id where i.slug='grouped-query-attention'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!((role.as_str(), from_kind.as_str()), ("proposes", "paper"));
        Ok(())
    }

    #[test]
    fn loading_twice_gives_identical_rows_and_ids() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = db_with_papers(dir.path())?;
        let mut conn = crate::db::open(&path)?;
        let mut seen = Vec::new();
        for _ in 0..2 {
            let tx = conn.transaction()?;
            let st = load_rows(&tx, &parse(FIXTURE)?)?;
            tx.commit()?;
            seen.push((st, dump(&conn)?));
        }
        assert_eq!(seen[0], seen[1]);
        Ok(())
    }

    #[test]
    fn dropped_seed_link_is_removed_and_extraction_links_survive() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = db_with_papers(dir.path())?;
        let mut conn = crate::db::open(&path)?;
        let tx = conn.transaction()?;
        load_rows(&tx, &parse(FIXTURE)?)?;
        tx.commit()?;
        conn.execute(
            "insert into idea_links(idea_id, from_kind, from_id, role, quote) select id, 'paper', 1, 'improves', 'q' from ideas where slug='attention'",
            [],
        )?;
        let no_source = FIXTURE.replace("2305.13245", "");
        let tx = conn.transaction()?;
        let st = load_rows(&tx, &parse(&no_source)?)?;
        tx.commit()?;
        assert_eq!(st.proposes, 0);
        let n: i64 = conn.query_row("select count(*) from idea_links", [], |r| r.get(0))?;
        assert_eq!(n, 1, "the non-seed link stays");
        Ok(())
    }

    #[test]
    fn shipped_seed_is_consistent() -> Result<()> {
        let rows = parse(SEED)?;
        assert_eq!(rows.len(), 67);
        let slugs: HashSet<&str> = rows.iter().map(|r| r.slug.as_str()).collect();
        for r in &rows {
            if !r.parent_slug.is_empty() {
                assert!(slugs.contains(r.parent_slug.as_str()), "{}", r.slug);
            }
            if !r.source_paper_arxiv.is_empty() {
                assert!(normalize_id(&r.source_paper_arxiv).is_some(), "{}", r.slug);
            }
        }
        Ok(())
    }
}
