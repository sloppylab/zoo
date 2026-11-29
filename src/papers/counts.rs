//! `zoo paper counts`: OpenAlex citation counts for papers with an arXiv id, cached raw under
//! `library/_discovery/openalex-counts/` (one JSON file per request batch); `load` (called by `zoo paper load`)
//! reads the newest value per paper into `papers` and `paper_citation_years`.
//!
//! OpenAlex often merges the arXiv preprint with the journal version, so the returned `doi` is not always the arXiv
//! DOI: a returned work is matched to a requested id through any arXiv DOI, `ids` entry or arXiv URL it carries.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use crate::db::{Connection, Transaction};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Library;
use super::pace::Host;
use super::sources::{Fetcher, days_from_ymd, file_safe, openalex_url, today};
use crate::db;
use crate::http::{Client, Reply};

const DIR: &str = "_discovery/openalex-counts";
const BATCH: usize = 100;
const FRESH_DAYS: i64 = 7;
const SELECT: &str = "id,doi,ids,locations,cited_by_count,counts_by_year,fwci,citation_normalized_percentile";

/// One cache file: the raw response plus what was asked and when.
#[derive(Serialize, Deserialize)]
struct Entry {
    fetched: String,
    ids: Vec<String>,
    response: Value,
}

/// Counts of one work.
#[derive(Debug, PartialEq)]
pub struct Counts {
    pub cited: i64,
    pub fwci: Option<f64>,
    pub pct: Option<f64>,
    pub by_year: Vec<(i64, i64)>,
}

/// Lower-case arXiv id out of an id-like tail: strips `.pdf`, query, fragment and the version.
fn canon(tail: &str) -> String {
    let t = tail.split(['?', '#']).next().unwrap_or("");
    let t = t.trim_end_matches(".pdf").trim_end_matches('/');
    let t = match t.rfind('v') {
        Some(i) if i > 0 && t.len() > i + 1 && t[i + 1..].bytes().all(|b| b.is_ascii_digit()) => &t[..i],
        _ => t,
    };
    t.to_string()
}

/// Every arXiv id (lower case, no version) a string mentions as DOI, `arXiv:` or abs/pdf URL.
fn arxiv_in(s: &str) -> Vec<String> {
    let l = s.to_lowercase();
    let mut out = Vec::new();
    for m in ["10.48550/arxiv.", "arxiv.org/abs/", "arxiv.org/pdf/", "arxiv:"] {
        if let Some(i) = l.find(m) {
            let c = canon(&l[i + m.len()..]);
            if !c.is_empty() {
                out.push(c);
            }
        }
    }
    out
}

/// The requested id (value of `want`; keys are lower case) a returned work stands for.
pub fn match_work(work: &Value, want: &HashMap<String, String>) -> Option<String> {
    let mut strs: Vec<&str> = vec![
        work["doi"].as_str().unwrap_or(""),
        work["ids"]["doi"].as_str().unwrap_or(""),
        work["ids"]["arxiv"].as_str().unwrap_or(""),
    ];
    for l in work["locations"].as_array().into_iter().flatten() {
        strs.push(l["landing_page_url"].as_str().unwrap_or(""));
        strs.push(l["pdf_url"].as_str().unwrap_or(""));
    }
    strs.into_iter().flat_map(arxiv_in).find_map(|c| want.get(&c).cloned())
}

pub fn parse_counts(work: &Value) -> Option<Counts> {
    let by_year = work["counts_by_year"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|y| Some((y["year"].as_i64()?, y["cited_by_count"].as_i64()?)))
        .collect();
    Some(Counts {
        cited: work["cited_by_count"].as_i64()?,
        fwci: work["fwci"].as_f64(),
        pct: work["citation_normalized_percentile"]["value"].as_f64(),
        by_year,
    })
}

fn want_map(ids: &[String]) -> HashMap<String, String> {
    ids.iter().map(|i| (i.to_lowercase(), i.clone())).collect()
}

/// Matched works of one response as (id, counts), and the number of returned works that matched no requested id.
fn matched(e: &Entry) -> (Vec<(String, Counts)>, usize) {
    let want = want_map(&e.ids);
    let (mut out, mut unmatched) = (Vec::new(), 0);
    for w in e.response["results"].as_array().into_iter().flatten() {
        match (match_work(w, &want), parse_counts(w)) {
            (Some(id), Some(c)) => out.push((id, c)),
            _ => unmatched += 1,
        }
    }
    (out, unmatched)
}

fn cache_dir(lib: &Library) -> PathBuf {
    lib.root().join(DIR)
}

/// Every cache file (`*.json`; the old `*.jsonl` is ignored), oldest fetch first.
fn read_entries(lib: &Library) -> Result<Vec<Entry>> {
    let Ok(rd) = std::fs::read_dir(cache_dir(lib)) else {
        return Ok(Vec::new());
    };
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for p in paths {
        let text = std::fs::read_to_string(&p).with_context(|| format!("read {}", p.display()))?;
        out.push(serde_json::from_str(&text).with_context(|| format!("parse {}", p.display()))?);
    }
    out.sort_by(|a: &Entry, b| a.fetched.cmp(&b.fetched));
    Ok(out)
}

/// Date each requested id was last asked (found or not).
fn last_asked(entries: &[Entry]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for e in entries {
        for id in &e.ids {
            m.insert(id.clone(), e.fetched.clone());
        }
    }
    m
}

/// Ids to ask: never-asked first, then the longest ago; those asked less than 7 days ago are left out unless `force`.
fn plan(
    mut ids: Vec<String>,
    asked: &HashMap<String, String>,
    today: &str,
    force: bool,
    limit: Option<usize>,
) -> Vec<String> {
    let now = days_from_ymd(today).unwrap_or(0);
    ids.retain(|i| {
        force
            || asked
                .get(i)
                .and_then(|d| days_from_ymd(d))
                .is_none_or(|d| now - d >= FRESH_DAYS)
    });
    ids.sort_by(|a, b| (asked.get(a), a).cmp(&(asked.get(b), b)));
    if let Some(n) = limit {
        ids.truncate(n);
    }
    ids
}

fn request_url(ids: &[String]) -> String {
    let filter: Vec<String> = ids.iter().map(|i| format!("10.48550/arXiv.{i}")).collect();
    openalex_url(&format!(
        "works?filter=doi:{}&select={SELECT}&per-page=100",
        filter.join("|")
    ))
}

/// The real OpenAlex: 0.25 s between requests, backoff on 429/503.
struct Paced {
    client: Client,
    host: Host,
}

impl Paced {
    fn new() -> Self {
        Self {
            client: Client::new(),
            host: Host::new(
                "openalex",
                Duration::from_millis(250),
                Duration::from_secs(30),
                Duration::from_secs(600),
            ),
        }
    }
}

impl Fetcher for Paced {
    fn get(&mut self, url: &str) -> Result<Option<String>> {
        match self.host.request(|| self.client.get_text_reply(url))? {
            Reply::Body(b) => Ok(Some(b)),
            _ => Ok(None),
        }
    }
}

pub fn run(lib: &Library, limit: Option<usize>, force: bool, dry_run: bool, only: &[String]) -> Result<()> {
    run_with(
        &db::open_ro()?,
        lib,
        limit,
        force,
        dry_run,
        only,
        &today(),
        &mut Paced::new(),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_with(
    conn: &Connection,
    lib: &Library,
    limit: Option<usize>,
    force: bool,
    dry_run: bool,
    only: &[String],
    today: &str,
    net: &mut dyn Fetcher,
) -> Result<()> {
    let ids: Vec<String> = {
        let mut st = conn.prepare("select distinct value from paper_ids where scheme='arxiv'")?;
        let all: Vec<String> = st.query_map((), |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        if only.is_empty() {
            all
        } else {
            all.into_iter().filter(|i| only.contains(i)).collect()
        }
    };
    let total = ids.len();
    let todo = plan(ids, &last_asked(&read_entries(lib)?), today, force, limit);
    let requests = todo.len().div_ceil(BATCH);
    eprintln!(
        "paper counts: {} of {total} papers to ask, {requests} requests",
        todo.len()
    );
    if dry_run || todo.is_empty() {
        return Ok(());
    }
    let dir = cache_dir(lib);
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let (mut found, mut unmatched, mut missing) = (0, 0, 0);
    for (k, batch) in todo.chunks(BATCH).enumerate() {
        let Some(body) = net.get(&request_url(batch))? else {
            eprintln!("paper counts: request {} answered 404, skipped", k + 1);
            continue;
        };
        let response: Value = serde_json::from_str(&body).context("OpenAlex counts: response is not JSON")?;
        if let Some(e) = response["error"].as_str() {
            bail!("OpenAlex error: {e}: {}", response["message"].as_str().unwrap_or(""));
        }
        let e = Entry {
            fetched: today.to_string(),
            ids: batch.to_vec(),
            response,
        };
        let (m, u) = matched(&e);
        let got: HashSet<&String> = m.iter().map(|(i, _)| i).collect();
        missing += batch.iter().filter(|i| !got.contains(i)).count();
        found += m.len();
        unmatched += u;
        let path = dir.join(format!("counts-{today}-{}-{}.json", file_safe(&batch[0]), batch.len()));
        std::fs::write(&path, serde_json::to_string(&e)?).with_context(|| format!("write {}", path.display()))?;
    }
    eprintln!(
        "paper counts: {found} works matched, {unmatched} returned works matched no requested id (skipped), {missing} requested ids got no work"
    );
    Ok(())
}

/// Loads the newest cached counts per paper (idempotent: a paper's year rows are deleted and inserted again).
pub fn load(tx: &Transaction, lib: &Library) -> Result<()> {
    let mut newest: HashMap<String, (String, Counts)> = HashMap::new();
    for e in read_entries(lib)? {
        for (id, c) in matched(&e).0 {
            newest.insert(id, (e.fetched.clone(), c));
        }
    }
    let (mut papers, mut years) = (0, 0);
    for (id, (at, c)) in &newest {
        let pid: Option<i64> = tx
            .query_row(
                "select paper_id from paper_ids where scheme='arxiv' and value=?1",
                [id],
                |r| r.get(0),
            )
            .ok();
        let Some(pid) = pid else { continue };
        tx.execute(
            "update papers set citations=?2, fwci=?3, cite_pct=?4, citations_at=?5 where id=?1",
            crate::db::params![pid, c.cited, c.fwci, c.pct, at],
        )?;
        tx.execute("delete from paper_citation_years where paper_id=?1", [pid])?;
        for (y, n) in &c.by_year {
            tx.execute(
                "insert into paper_citation_years(paper_id, year, n) values (?1, ?2, ?3) on conflict (paper_id, year) do update set n = excluded.n",
                crate::db::params![pid, y, n],
            )?;
            years += 1;
        }
        papers += 1;
    }
    eprintln!("paper load: citation counts for {papers} papers ({years} year rows)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BATCH_JSON: &str = include_str!("../../tests/fixtures/papers/openalex_counts_batch.json");

    fn want(ids: &[&str]) -> HashMap<String, String> {
        want_map(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn matches_arxiv_doi_journal_doi_with_arxiv_location_version_and_old_ids() {
        let w = want(&["1706.03762", "2402.14905", "hep-th/9901001", "math.GT/0309136"]);
        // arXiv DOI itself
        let a = json!({"doi": "https://doi.org/10.48550/arxiv.1706.03762"});
        assert_eq!(match_work(&a, &w).as_deref(), Some("1706.03762"));
        // journal DOI, arXiv only in a location, with a version suffix
        let b = json!({"doi": "https://doi.org/10.1000/journal.1", "locations": [
            {"landing_page_url": "https://example.org/x"},
            {"landing_page_url": "https://arxiv.org/abs/2402.14905v3", "pdf_url": null}]});
        assert_eq!(match_work(&b, &w).as_deref(), Some("2402.14905"));
        // pdf url, old-style id
        let c = json!({"doi": "https://doi.org/10.1/x",
            "locations": [{"pdf_url": "https://arxiv.org/pdf/hep-th/9901001v2.pdf"}]});
        assert_eq!(match_work(&c, &w).as_deref(), Some("hep-th/9901001"));
        // arXiv DOI of an old-style id with a subject class: maps back to the stored spelling
        let d = json!({"ids": {"doi": "https://doi.org/10.48550/arXiv.math.GT/0309136"}});
        assert_eq!(match_work(&d, &w).as_deref(), Some("math.GT/0309136"));
        // unrelated, or an arXiv id that was not asked
        assert_eq!(match_work(&json!({"doi": "https://doi.org/10.1/y"}), &w), None);
        let e = json!({"doi": "https://doi.org/10.48550/arxiv.1111.11111"});
        assert_eq!(match_work(&e, &w), None);
    }

    #[test]
    fn parses_counts() {
        let c = parse_counts(&json!({"cited_by_count": 7, "fwci": 1.5,
            "citation_normalized_percentile": {"value": 0.9, "is_in_top_1_percent": false},
            "counts_by_year": [{"year": 2026, "cited_by_count": 5}, {"year": 2025, "cited_by_count": 2}]}));
        assert_eq!(
            c,
            Some(Counts {
                cited: 7,
                fwci: Some(1.5),
                pct: Some(0.9),
                by_year: vec![(2026, 5), (2025, 2)]
            })
        );
        let n = parse_counts(&json!({"cited_by_count": 0, "fwci": null, "citation_normalized_percentile": null}));
        assert_eq!(
            n,
            Some(Counts {
                cited: 0,
                fwci: None,
                pct: None,
                by_year: vec![]
            })
        );
    }

    #[test]
    fn plan_skips_fresh_orders_unseen_first_and_limits() {
        let asked: HashMap<String, String> = [("a", "2026-11-25"), ("b", "2026-11-01"), ("c", "2026-10-01")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let ids: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        assert_eq!(plan(ids.clone(), &asked, "2026-11-29", false, None), ["d", "c", "b"]);
        assert_eq!(plan(ids.clone(), &asked, "2026-11-29", false, Some(2)), ["d", "c"]);
        assert_eq!(plan(ids, &asked, "2026-11-29", true, None), ["d", "c", "b", "a"]);
    }

    struct Mock(Vec<String>, String);
    impl Fetcher for Mock {
        fn get(&mut self, url: &str) -> Result<Option<String>> {
            self.0.push(url.to_string());
            Ok(Some(self.1.clone()))
        }
    }

    fn setup() -> Result<(tempfile::TempDir, crate::dbtest::Scratch, Library)> {
        let dir = tempfile::tempdir()?;
        let scratch = crate::dbtest::Scratch::new()?;
        let conn = scratch.conn()?;
        for (id, aid) in [(1, "1706.03762"), (2, "2402.14905"), (3, "9999.00001")] {
            conn.execute(
                "insert into papers(id, title) values (?1, ?2)",
                crate::db::params![id, aid],
            )?;
            conn.execute(
                "insert into paper_ids(paper_id, scheme, value) values (?1, 'arxiv', ?2)",
                crate::db::params![id, aid],
            )?;
        }
        let lib = Library::new(dir.path().join("library"));
        Ok((dir, scratch, lib))
    }

    #[test]
    fn fetch_caches_then_loads_idempotently_and_skips_fresh() -> Result<()> {
        let (_d, scratch, lib) = setup()?;
        let conn = scratch.conn()?;
        let mut net = Mock(Vec::new(), BATCH_JSON.to_string());
        run_with(&conn, &lib, None, false, false, &[], "2026-11-29", &mut net)?;
        assert_eq!(net.0.len(), 1);
        assert!(
            net.0[0]
                .contains("filter=doi:10.48550/arXiv.1706.03762|10.48550/arXiv.2402.14905|10.48550/arXiv.9999.00001")
        );
        // within 7 days: nothing to ask
        run_with(&conn, &lib, None, false, false, &[], "2026-12-01", &mut net)?;
        assert_eq!(net.0.len(), 1);
        // the file of the old quick script is ignored
        std::fs::write(cache_dir(&lib).join("counts-old.jsonl"), "not json\n")?;
        for _ in 0..2 {
            let tx = conn.transaction()?;
            load(&tx, &lib)?;
            tx.commit()?;
        }
        let (c, f, p, at): (i64, Option<f64>, Option<f64>, Option<String>) = conn.query_row(
            "select citations, fwci, cite_pct, citations_at from papers where id=1",
            (),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        assert!(c > 0 && f.is_some() && p.is_some());
        assert_eq!(at.as_deref(), Some("2026-11-29"));
        let years: i64 = conn.query_row("select count(*) from paper_citation_years where paper_id=1", (), |r| {
            r.get(0)
        })?;
        assert!(years > 0);
        // the journal-DOI work of paper 2 matched through its arXiv location
        let c2: Option<String> = conn.query_row("select citations_at from papers where id=2", (), |r| r.get(0))?;
        assert!(c2.is_some());
        // paper 3 had no work: untouched
        let c3: Option<String> = conn.query_row("select citations_at from papers where id=3", (), |r| r.get(0))?;
        assert_eq!(c3, None);
        // dry run sends nothing; after 8 days the papers are asked again
        run_with(&conn, &lib, None, false, true, &[], "2026-12-07", &mut net)?;
        assert_eq!(net.0.len(), 1);
        run_with(&conn, &lib, None, false, false, &[], "2026-12-07", &mut net)?;
        assert_eq!(net.0.len(), 2);
        Ok(())
    }
}
