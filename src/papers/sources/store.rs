//! Writing discovered works into `papers` + `paper_ids` + `paper_sources`, deduplicated on any shared id.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Transaction, params};

use super::util::{arxiv_from_doi, norm_doi};

/// One discovered work, whatever the source. Every field is optional except that some id must be present.
#[derive(Default, Debug, Clone)]
pub struct Work {
    /// `(scheme, value)`: arxiv|doi|openalex|openreview|acl|url.
    pub ids: Vec<(String, String)>,
    pub title: Option<String>,
    pub venue: Option<String>,
    pub year: Option<i64>,
    pub abstract_text: Option<String>,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub version: Option<i64>,
    pub primary_category: Option<String>,
    /// JSON array.
    pub categories: Option<String>,
    pub upvotes: Option<i64>,
    pub citations: Option<i64>,
    /// Free text for `paper_sources.detail`.
    pub detail: Option<String>,
}

impl Work {
    pub fn with_id(scheme: &str, value: &str) -> Self {
        let mut w = Self::default();
        w.add_id(scheme, value);
        w
    }

    /// Adds an id; a DOI is normalised, and an arXiv DOI also yields the arxiv id.
    pub fn add_id(&mut self, scheme: &str, value: &str) {
        let (scheme, value) = match scheme {
            "doi" => match norm_doi(value) {
                Some(d) => {
                    if let Some(a) = arxiv_from_doi(&d) {
                        self.add_id("arxiv", &a);
                    }
                    ("doi", d)
                }
                None => return,
            },
            "arxiv" => match super::super::normalize_id(value) {
                Some(a) => ("arxiv", a),
                None => return,
            },
            s => (s, value.trim().to_string()),
        };
        if !value.is_empty() && !self.ids.iter().any(|(s, v)| s == scheme && *v == value) {
            self.ids.push((scheme.to_string(), value));
        }
    }

    pub fn id(&self, scheme: &str) -> Option<&str> {
        self.ids.iter().find(|(s, _)| s == scheme).map(|(_, v)| v.as_str())
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Works offered to the store.
    pub found: usize,
    pub created: usize,
    /// Created without an arXiv id.
    pub created_non_arxiv: usize,
    /// Existing rows folded into another row because a new work tied them together.
    pub merged: usize,
    /// Works without any usable id or title.
    pub skipped: usize,
}

pub struct Store<'a> {
    tx: &'a Transaction<'a>,
    source: String,
    today: String,
    tally: Tally,
}

/// Tables with a `paper_id` column that move to the surviving row on a merge (leftover duplicates are dropped).
const MOVE: [(&str, &str); 10] = [
    ("paper_ids", "paper_id"),
    ("paper_sources", "paper_id"),
    ("paper_authors", "paper_id"),
    ("paper_chunks", "paper_id"),
    ("paper_links", "paper_id"),
    ("extractions", "paper_id"),
    ("findings", "paper_id"),
    ("eval_results", "paper_id"),
    ("model_papers", "paper_id"),
    ("dataset_papers", "paper_id"),
];

impl<'a> Store<'a> {
    pub fn new(tx: &'a Transaction<'a>, source: &str, today: &str) -> Self {
        Self {
            tx,
            source: source.to_string(),
            today: today.to_string(),
            tally: Tally::default(),
        }
    }

    pub fn tally(&self) -> Tally {
        self.tally
    }

    pub fn tx(&self) -> &Transaction<'a> {
        self.tx
    }

    /// Inserts or updates the paper behind `w`, merging every existing row that shares one of its ids. Returns the paper id,
    /// or `None` when the work has no id (skipped).
    pub fn add(&mut self, w: &Work) -> Result<Option<i64>> {
        self.tally.found += 1;
        if w.ids.is_empty() {
            self.tally.skipped += 1;
            return Ok(None);
        }
        let tx = self.tx;
        let mut found = BTreeSet::new();
        for (scheme, value) in &w.ids {
            if let Some(id) = tx
                .query_row(
                    "select paper_id from paper_ids where scheme=?1 and value=?2",
                    [scheme, value],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
            {
                found.insert(id);
            }
            let by_col = match scheme.as_str() {
                "arxiv" => Some("select id from papers where arxiv_id=?1"),
                "doi" => Some("select id from papers where lower(doi) in (?1, 'https://doi.org/' || ?1)"),
                _ => None,
            };
            if let Some(sql) = by_col {
                for id in tx.prepare_cached(sql)?.query_map([value], |r| r.get::<_, i64>(0))? {
                    found.insert(id?);
                }
            }
        }

        let arxiv = w.id("arxiv");
        let doi = w.id("doi");
        // A row holding another arXiv id is another paper, even when a DOI is shared.
        if let Some(a) = arxiv {
            found.retain(|id| {
                tx.query_row("select arxiv_id from papers where id=?1", [id], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .ok()
                .flatten()
                .is_none_or(|x| x == a)
            });
        }
        let pid = if found.is_empty() {
            let Some(title) = w
                .title
                .clone()
                .or_else(|| arxiv.map(|a| format!("arXiv:{a}")))
                .or_else(|| w.id("openalex").map(|o| format!("openalex:{o}")))
            else {
                self.tally.skipped += 1;
                return Ok(None);
            };
            let url = arxiv
                .map(|a| format!("https://arxiv.org/abs/{a}"))
                .or_else(|| doi.map(|d| format!("https://doi.org/{d}")))
                .or_else(|| w.id("openalex").map(|o| format!("https://openalex.org/{o}")));
            tx.execute(
                "insert into papers(title, arxiv_id, doi, venue, year, url, citations, abstract, published, updated,
                   latest_version, primary_category, categories, hf_upvotes, fetch_tier)
                 values (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,'count_only')",
                params![
                    title,
                    arxiv,
                    doi,
                    w.venue,
                    w.year,
                    url,
                    w.citations,
                    w.abstract_text,
                    w.published,
                    w.updated,
                    w.version,
                    w.primary_category,
                    w.categories,
                    w.upvotes
                ],
            )
            .with_context(|| format!("insert paper {:?}", w.ids))?;
            self.tally.created += 1;
            if arxiv.is_none() {
                self.tally.created_non_arxiv += 1;
            }
            tx.last_insert_rowid()
        } else {
            let (winner, losers) = pick_winner(tx, &found)?;
            for l in losers {
                merge(tx, winner, l)?;
                self.tally.merged += 1;
            }
            let new_arxiv = arxiv.filter(|a| {
                tx.query_row("select 1 from papers where id=?1 and arxiv_id is null", [winner], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()
                .ok()
                .flatten()
                .is_some()
                    && tx
                        .query_row("select 1 from papers where arxiv_id=?1", [a], |r| r.get::<_, i64>(0))
                        .optional()
                        .ok()
                        .flatten()
                        .is_none()
            });
            tx.execute(
                "update papers set
                   title = case when ?2 is not null and (title like 'arXiv:%' or title like 'openalex:%' or title = '') then ?2 else title end,
                   arxiv_id = coalesce(arxiv_id, ?3), doi = coalesce(doi, ?4), venue = coalesce(venue, ?5),
                   year = coalesce(year, ?6), citations = coalesce(?7, citations), abstract = coalesce(abstract, ?8),
                   published = coalesce(published, ?9), updated = coalesce(?10, updated),
                   latest_version = coalesce(?11, latest_version), primary_category = coalesce(primary_category, ?12),
                   categories = coalesce(categories, ?13), hf_upvotes = coalesce(?14, hf_upvotes),
                   fetch_tier = coalesce(fetch_tier, 'count_only')
                 where id = ?1",
                params![
                    winner,
                    w.title,
                    new_arxiv,
                    doi,
                    w.venue,
                    w.year,
                    w.citations,
                    w.abstract_text,
                    w.published,
                    w.updated,
                    w.version,
                    w.primary_category,
                    w.categories,
                    w.upvotes
                ],
            )?;
            winner
        };

        for (scheme, value) in &w.ids {
            tx.execute(
                "insert or ignore into paper_ids(paper_id, scheme, value) values (?1,?2,?3)",
                params![pid, scheme, value],
            )?;
        }
        tx.execute(
            "insert or ignore into paper_sources(paper_id, source, first_seen, detail) values (?1,?2,?3,?4)",
            params![pid, self.source, self.today, w.detail],
        )?;
        if found.is_empty() {
            // A paper that links to a registry entity is `linked`, not `count_only`.
            tx.execute(
                "update papers set fetch_tier='linked' where id=?1 and (
                   exists (select 1 from model_papers where paper_id=?1) or exists (select 1 from dataset_papers where paper_id=?1)
                   or exists (select 1 from paper_links where paper_id=?1))",
                [pid],
            )?;
        }
        Ok(Some(pid))
    }
}

/// The row that survives: the one holding an arXiv id, else the oldest. Rows with a different arXiv id are different
/// papers and are not merged.
fn pick_winner(tx: &Transaction, found: &BTreeSet<i64>) -> Result<(i64, Vec<i64>)> {
    let mut with_arxiv = None;
    let mut rows = Vec::new();
    for &id in found {
        let a: Option<String> = tx.query_row("select arxiv_id from papers where id=?1", [id], |r| r.get(0))?;
        if a.is_some() && with_arxiv.is_none() {
            with_arxiv = Some(id);
        }
        rows.push((id, a));
    }
    let winner = with_arxiv.or_else(|| found.iter().next().copied()).unwrap_or_default();
    let losers = rows
        .into_iter()
        .filter(|(id, a)| *id != winner && a.is_none())
        .map(|(id, _)| id)
        .collect();
    Ok((winner, losers))
}

/// Folds paper `loser` into `winner`: its ids, sources, links and results move over, then the row goes.
fn merge(tx: &Transaction, winner: i64, loser: i64) -> Result<()> {
    for (table, col) in MOVE {
        tx.execute(
            &format!("update or ignore {table} set {col}=?1 where {col}=?2"),
            [winner, loser],
        )
        .with_context(|| format!("merge {table}"))?;
    }
    tx.execute(
        "update or ignore citations set citing_id=?1 where citing_id=?2",
        [winner, loser],
    )?;
    tx.execute(
        "update or ignore citations set cited_id=?1 where cited_id=?2",
        [winner, loser],
    )?;
    tx.execute("delete from citations where cited_id=?1", [loser])?;
    tx.execute(
        "update or ignore idea_links set from_id=?1 where from_kind='paper' and from_id=?2",
        [winner, loser],
    )?;
    // Fill the winner's empty fields from the loser before it goes.
    tx.execute(
        "update papers set
           doi = coalesce(doi, (select doi from papers where id=?2)), venue = coalesce(venue, (select venue from papers where id=?2)),
           year = coalesce(year, (select year from papers where id=?2)), citations = coalesce(citations, (select citations from papers where id=?2)),
           abstract = coalesce(abstract, (select abstract from papers where id=?2))
         where id=?1",
        [winner, loser],
    )?;
    tx.execute("delete from model_papers where paper_id=?1", [loser])?;
    tx.execute("delete from dataset_papers where paper_id=?1", [loser])?;
    tx.execute("delete from papers where id=?1", [loser])?;
    Ok(())
}
