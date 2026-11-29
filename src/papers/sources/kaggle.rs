//! `--source kaggle-arxiv`: the Kaggle arXiv metadata dump (`library/_discovery/kaggle-arxiv/*.zip`, one JSON object
//! per line) imported as metadata for every `cs.*` paper plus `stat.ML`. The zip is streamed through `unzip -p`, never
//! unpacked. Imports title, abstract, dates, version count, categories and DOI; new rows get `fetch_tier = 'count_only'`,
//! existing rows only fill empty fields and keep their tier. Own short transactions (not the shared `Store`
//! transaction) so a concurrent writer is never blocked for long. Idempotent: papers already tagged with this source
//! are skipped. Abstracts go into `papers_fts`.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, ErrorCode, TransactionBehavior, params};
use serde::Deserialize;

use super::Opts;
use super::util::norm_doi;
use crate::papers::{Library, normalize_id};

const SOURCE: &str = "kaggle-arxiv";
const BATCH: usize = 20_000;

#[derive(Deserialize)]
struct Version {
    created: String,
}

#[derive(Deserialize)]
struct Rec {
    id: String,
    title: Option<String>,
    #[serde(rename = "abstract")]
    abstract_text: Option<String>,
    categories: Option<String>,
    doi: Option<String>,
    #[serde(default)]
    versions: Vec<Version>,
}

/// A record ready to write.
struct Row {
    id: String,
    title: String,
    abstract_text: Option<String>,
    doi: Option<String>,
    published: Option<String>,
    updated: Option<String>,
    version: i64,
    primary: String,
    categories: String,
}

/// `cs.*` or `stat.ML` among the space-separated categories.
fn in_scope(categories: &str) -> bool {
    categories
        .split_whitespace()
        .any(|c| c.starts_with("cs.") || c == "stat.ML")
}

/// "Mon, 2 Apr 2007 19:18:42 GMT" -> "2007-04-02T19:18:42Z".
fn iso(created: &str) -> Option<String> {
    let w: Vec<&str> = created.split_whitespace().collect();
    let [_, day, mon, year, time, _] = w[..] else {
        return None;
    };
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|x| *x == mon)?
        + 1;
    Some(format!("{year}-{m:02}-{:02}T{time}Z", day.parse::<u32>().ok()?))
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn to_row(r: Rec) -> Option<Row> {
    let cats = r.categories.as_deref()?;
    if !in_scope(cats) {
        return None;
    }
    let id = normalize_id(&r.id)?;
    let list: Vec<&str> = cats.split_whitespace().collect();
    Some(Row {
        title: r.title.as_deref().map(squash).filter(|t| !t.is_empty())?,
        abstract_text: r.abstract_text.as_deref().map(squash).filter(|t| !t.is_empty()),
        doi: r
            .doi
            .as_deref()
            .and_then(|d| norm_doi(d.split_whitespace().next().unwrap_or(""))),
        published: r.versions.first().and_then(|v| iso(&v.created)),
        updated: r.versions.last().and_then(|v| iso(&v.created)),
        version: r.versions.len().max(1) as i64,
        primary: list[0].to_string(),
        categories: serde_json::to_string(&list).ok()?,
        id,
    })
}

fn zip_path(lib: &Library) -> Result<PathBuf> {
    let dir = lib.root().join("_discovery").join(SOURCE);
    let mut zips: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("read {}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "zip"))
        .collect();
    zips.sort();
    zips.pop().with_context(|| format!("no .zip in {}", dir.display()))
}

fn busy(e: &anyhow::Error) -> bool {
    e.downcast_ref::<rusqlite::Error>().is_some_and(|e| {
        matches!(
            e.sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        )
    })
}

/// Writes one batch in a short immediate transaction; returns the new arxiv id -> paper id pairs and counts.
fn write_batch(
    conn: &mut Connection,
    rows: &[Row],
    known: &HashMap<String, i64>,
    today: &str,
) -> Result<(Vec<(String, i64)>, usize)> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut added = Vec::new();
    let mut updated = 0;
    {
        let mut ins = tx.prepare_cached(
            "insert into papers(title, arxiv_id, doi, year, url, abstract, published, updated, latest_version,
               primary_category, categories, fetch_tier) values (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'count_only')",
        )?;
        let mut upd = tx.prepare_cached(
            "update papers set
               title = case when title like 'arXiv:%' or title = '' then ?2 else title end,
               abstract = coalesce(abstract, ?3), doi = coalesce(doi, ?4), year = coalesce(year, ?5),
               published = coalesce(published, ?6),
               updated = case when updated is null or updated < ?7 then ?7 else updated end,
               latest_version = case when latest_version is null or latest_version < ?8 then ?8 else latest_version end,
               primary_category = coalesce(primary_category, ?9), categories = coalesce(categories, ?10),
               url = coalesce(url, ?11), fetch_tier = coalesce(fetch_tier, 'count_only')
             where id = ?1",
        )?;
        let mut fts = tx.prepare_cached("insert into papers_fts(rowid, title, abstract) values (?1,?2,?3)")?;
        let mut fts_del =
            tx.prepare_cached("insert into papers_fts(papers_fts, rowid, title, abstract) values ('delete',?1,?2,?3)")?;
        let mut old = tx.prepare_cached("select title, abstract from papers where id=?1")?;
        let mut pid_ins =
            tx.prepare_cached("insert or ignore into paper_ids(paper_id, scheme, value) values (?1,?2,?3)")?;
        let mut src = tx.prepare_cached(
            "insert or ignore into paper_sources(paper_id, source, first_seen, detail) values (?1,?2,?3,?4)",
        )?;
        for r in rows {
            let year = r.published.as_deref().and_then(|p| p[..4].parse::<i64>().ok());
            let url = format!("https://arxiv.org/abs/{}", r.id);
            let pid = if let Some(&pid) = known.get(&r.id) {
                let (t0, a0): (String, Option<String>) = old.query_row([pid], |x| Ok((x.get(0)?, x.get(1)?)))?;
                upd.execute(params![
                    pid,
                    r.title,
                    r.abstract_text,
                    r.doi,
                    year,
                    r.published,
                    r.updated,
                    r.version,
                    r.primary,
                    r.categories,
                    url
                ])?;
                let (t1, a1): (String, Option<String>) = old.query_row([pid], |x| Ok((x.get(0)?, x.get(1)?)))?;
                if (t0.as_str(), &a0) != (t1.as_str(), &a1) {
                    fts_del.execute(params![pid, t0, a0])?;
                    fts.execute(params![pid, t1, a1])?;
                }
                updated += 1;
                pid
            } else {
                ins.execute(params![
                    r.title,
                    r.id,
                    r.doi,
                    year,
                    url,
                    r.abstract_text,
                    r.published,
                    r.updated,
                    r.version,
                    r.primary,
                    r.categories
                ])?;
                let pid = tx.last_insert_rowid();
                fts.execute(params![pid, r.title, r.abstract_text])?;
                added.push((r.id.clone(), pid));
                pid
            };
            pid_ins.execute(params![pid, "arxiv", r.id])?;
            if let Some(d) = &r.doi {
                pid_ins.execute(params![pid, "doi", d])?;
            }
            src.execute(params![pid, SOURCE, today, r.updated])?;
        }
    }
    tx.commit()?;
    Ok((added, updated))
}

pub fn run(db_path: &Path, lib: &Library, opts: &Opts) -> Result<()> {
    let mut conn = crate::db::open(db_path)?;
    crate::papers::migrate(&conn)?; // papers_fts, index
    let zip = zip_path(lib)?;
    let t0 = Instant::now();

    // An index that never saw the old rows is filled once from `papers` (small before the first import).
    let indexed: i64 = conn.query_row("select count(*) from papers_fts_docsize", [], |r| r.get(0))?;
    if indexed == 0 {
        conn.execute("insert into papers_fts(papers_fts) values ('rebuild')", [])?;
    }

    let mut known: HashMap<String, i64> = HashMap::new();
    for sql in [
        "select arxiv_id, id from papers where arxiv_id is not null",
        "select value, paper_id from paper_ids where scheme='arxiv'",
    ] {
        let mut st = conn.prepare(sql)?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (a, id) = r?;
            known.entry(a).or_insert(id);
        }
    }
    let done: HashSet<i64> = {
        let mut st = conn.prepare("select paper_id from paper_sources where source=?1")?;
        st.query_map([SOURCE], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    eprintln!(
        "paper discover: kaggle-arxiv: {} known ids, {} already imported, reading {}",
        known.len(),
        done.len(),
        zip.display()
    );

    let mut child = Command::new("unzip")
        .arg("-p")
        .arg(&zip)
        .arg("arxiv-metadata-oai-snapshot.json")
        .stdout(Stdio::piped())
        .spawn()
        .context("run unzip")?;
    let out = child.stdout.take().context("unzip stdout")?;
    let (mut lines, mut scoped, mut skipped, mut added, mut updated) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut batch: Vec<Row> = Vec::with_capacity(BATCH);
    let limit = opts.limit.unwrap_or(usize::MAX);
    let flush =
        |batch: &mut Vec<Row>, conn: &mut Connection, known: &mut HashMap<String, i64>| -> Result<(usize, usize)> {
            if batch.is_empty() {
                return Ok((0, 0));
            }
            let mut tries = 0;
            let (new, upd) = loop {
                match write_batch(conn, batch, known, &opts.today) {
                    Err(e) if busy(&e) && tries < 20 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    r => break r?,
                }
            };
            let n = new.len();
            known.extend(new);
            batch.clear();
            Ok((n, upd))
        };
    for line in BufReader::with_capacity(1 << 20, out).lines() {
        let line = line?;
        lines += 1;
        if lines.is_multiple_of(500_000) {
            eprintln!(
                "paper discover: kaggle-arxiv: {lines} lines, {scoped} in scope, {added} added, {updated} updated, {:.0}s",
                t0.elapsed().as_secs_f64()
            );
        }
        let Ok(rec) = serde_json::from_str::<Rec>(&line) else {
            skipped += 1;
            continue;
        };
        let Some(row) = to_row(rec) else {
            continue;
        };
        scoped += 1;
        if known.get(&row.id).is_some_and(|p| done.contains(p)) {
            continue;
        }
        batch.push(row);
        if batch.len() >= BATCH {
            let (a, u) = flush(&mut batch, &mut conn, &mut known)?;
            added += a;
            updated += u;
        }
        if scoped >= limit {
            break;
        }
    }
    let (a, u) = flush(&mut batch, &mut conn, &mut known)?;
    added += a;
    updated += u;
    if scoped >= limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    if scoped < limit && !status.success() {
        bail!("unzip failed: {status}");
    }
    eprintln!(
        "paper discover: kaggle-arxiv: {lines} lines ({skipped} unparsable), {scoped} in scope, {added} new papers, {updated} existing updated, {:.0}s",
        t0.elapsed().as_secs_f64()
    );
    Ok(())
}
