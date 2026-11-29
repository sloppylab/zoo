//! Discovery sources on recorded responses (tests/fixtures/papers/). No network: a mock `Fetcher` answers by URL.

use crate::db::Connection;
use anyhow::{Context, Result};

use super::util::add_days;
use super::*;

const DAILY: &str = include_str!("../../../tests/fixtures/papers/hf_daily_2026-11-25.json");
const LISTING: &str = include_str!("../../../tests/fixtures/papers/arxiv_listing_2026-11-25.xml");
const OA_WORK: &str = include_str!("../../../tests/fixtures/papers/openalex_work_2402.14905.json");
const OA_REFS: &str = include_str!("../../../tests/fixtures/papers/openalex_refs_2402.14905.json");
const OA_CITES: &str = include_str!("../../../tests/fixtures/papers/openalex_cites_2402.14905.json");
const OA_VENUE: &str = include_str!("../../../tests/fixtures/papers/openalex_venue_page.json");

/// Answers the first route whose key is a substring of the URL; counts requests.
struct Mock {
    routes: Vec<(&'static str, &'static str)>,
    calls: Vec<String>,
}

impl Mock {
    fn new(routes: &[(&'static str, &'static str)]) -> Self {
        Self {
            routes: routes.to_vec(),
            calls: Vec::new(),
        }
    }
}

impl Fetcher for Mock {
    fn get(&mut self, url: &str) -> Result<Option<String>> {
        self.calls.push(url.to_string());
        Ok(self
            .routes
            .iter()
            .find(|(k, _)| url.contains(k))
            .map(|(_, b)| (*b).to_string()))
    }
}

struct Env {
    _dir: tempfile::TempDir,
    scratch: crate::dbtest::Scratch,
    lib: Library,
}

fn env() -> Result<Env> {
    let dir = tempfile::tempdir()?;
    let scratch = crate::dbtest::Scratch::new()?;
    let lib = Library::new(dir.path().join("library"));
    Ok(Env {
        _dir: dir,
        scratch,
        lib,
    })
}

fn opts(since: &str, today: &str, root: &Path) -> Opts {
    Opts {
        since: Some(since.into()),
        limit: None,
        venue: None,
        today: today.into(),
        root: root.to_path_buf(),
    }
}

fn count(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.query_row(sql, (), |r| r.get(0))?)
}

#[test]
fn dates_round_trip_and_reject_garbage() {
    assert_eq!(days_from_ymd("1970-01-01"), Some(0));
    assert_eq!(ymd(days_from_ymd("2026-11-28").unwrap_or(0)), "2026-11-28");
    assert_eq!(add_days("2026-12-31", 1).as_deref(), Some("2027-01-01"));
    assert_eq!(add_days("2024-03-01", -1).as_deref(), Some("2024-02-29"));
    assert_eq!(days_from_ymd("2026-13-01"), None);
    assert_eq!(days_from_ymd("yesterday"), None);
}

#[test]
fn parses_hf_daily_entries() -> Result<()> {
    let items = hfdaily::parse(DAILY)?;
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].id, "2611.30634");
    assert_eq!(items[0].title, "Rewirable Circuits in Transformers with Loom Attention");
    assert_eq!(items[0].upvotes, Some(93));
    assert_eq!(items[0].comments, Some(3));
    assert_eq!(
        items[0].github_repo.as_deref(),
        Some("https://github.com/Caiyun-AI/LoomFormer")
    );
    assert_eq!(items[0].published.as_deref(), Some("2026-11-23"));
    Ok(())
}

#[test]
fn parses_arxiv_listing_page() -> Result<()> {
    assert_eq!(arxiv::total_results(LISTING), Some(2));
    let entries = crate::papers::fetch::split_entries(LISTING);
    assert_eq!(entries.len(), 2);
    let m = crate::papers::fetch::parse_entry(entries[0])?;
    assert_eq!(m.id, "2611.33555");
    assert_eq!(m.primary_category.as_deref(), Some("cs.AI"));
    Ok(())
}

#[test]
fn parses_openalex_work_refs_cites_and_venue_pages() -> Result<()> {
    let w = openalex::parse_one(OA_WORK)?.context("work")?;
    assert_eq!(w.oa_id, "W4392181736");
    assert_eq!(w.work.id("arxiv"), Some("2402.14905"));
    assert_eq!(w.work.id("doi"), Some("10.48550/arxiv.2402.14905"));
    assert_eq!(w.referenced.len(), 3);
    assert_eq!(
        w.work.venue.as_deref(),
        Some("International Conference on Machine Learning")
    );
    assert_eq!(w.work.citations, Some(443));

    let (refs, _) = openalex::parse_list(OA_REFS, true)?;
    assert_eq!(refs.len(), 3);
    // An arXiv DOI yields the arxiv id even when `ids.arxiv` is absent; a publisher DOI stays non-arXiv.
    assert_eq!(refs[2].work.id("arxiv"), Some("1503.02531"));
    assert_eq!(refs[0].work.id("arxiv"), None);
    assert_eq!(refs[0].work.id("doi"), Some("10.1145/3007787.3001163"));

    let (cites, _) = openalex::parse_list(OA_CITES, true)?;
    assert_eq!(cites.len(), 3);
    assert_eq!(cites[0].work.id("arxiv"), Some("2307.06435"));

    let (venue, next) = openalex::parse_list(OA_VENUE, false)?;
    assert_eq!(venue.len(), 3);
    assert!(next.is_some());
    assert_eq!(venue[0].work.id("doi"), Some("10.18653/v1/2025.naacl-long.342"));
    assert_eq!(venue[0].work.year, Some(2025));
    Ok(())
}

#[test]
fn keeps_only_computer_science_works_in_lists() -> Result<()> {
    let body = r#"{"meta":{},"results":[
      {"id":"https://openalex.org/W1","title":"A","primary_topic":{"field":{"id":"https://openalex.org/fields/17"}}},
      {"id":"https://openalex.org/W2","title":"B","primary_topic":{"field":{"id":"https://openalex.org/fields/27"}}},
      {"id":"https://openalex.org/W3","title":"C"}]}"#;
    let ids: Vec<String> = openalex::parse_list(body, true)?
        .0
        .into_iter()
        .map(|w| w.oa_id)
        .collect();
    assert_eq!(ids, ["W1"]);
    assert_eq!(openalex::parse_list(body, false)?.0.len(), 3);
    Ok(())
}

#[test]
fn reads_venues_and_skips_rows_without_a_source_id() -> Result<()> {
    let v = openalex::read_venues("name,openalex_source_id\n# c\nICML,S1\nCOLM,\n")?;
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].source_id, "S1");
    let real = openalex::read_venues(include_str!("../../../seeds/paper_venues.csv"))?;
    assert_eq!(real.len(), 8);
    Ok(())
}

#[test]
fn merges_rows_that_share_any_id() -> Result<()> {
    let e = env()?;
    let conn = e.scratch.conn()?;
    // Two rows for one work: a DOI-only paper (non-arXiv) and an arXiv placeholder.
    conn.execute(
        "insert into papers(id, title, doi) values (1, 'Same work', 'https://doi.org/10.1/abc')",
        (),
    )?;
    conn.execute("insert into paper_ids values (1, 'doi', '10.1/abc')", ())?;
    conn.execute(
        "insert into papers(id, title, arxiv_id) values (2, 'arXiv:2401.00001', '2401.00001')",
        (),
    )?;
    conn.execute("insert into paper_ids values (2, 'arxiv', '2401.00001')", ())?;
    conn.execute("insert into paper_sources values (1, 'x', '2026-01-01', null)", ())?;
    let tx = conn.transaction()?;
    let mut s = Store::new(&tx, "openalex-venues", "2026-11-28");
    // OpenAlex knows both ids for the work.
    let mut w = Work::with_id("openalex", "W9");
    w.add_id("doi", "https://doi.org/10.1/ABC");
    w.add_id("arxiv", "arXiv:2401.00001v2");
    w.title = Some("Same work".into());
    w.year = Some(2024);
    s.add(&w)?;
    assert_eq!((s.tally().created, s.tally().merged), (0, 1));
    tx.commit()?;
    assert_eq!(count(&conn, "select count(*) from papers")?, 1);
    let (title, arxiv, doi, year): (String, String, String, i64) =
        conn.query_row("select title, arxiv_id, doi, year from papers", (), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
    assert_eq!(
        (title.as_str(), arxiv.as_str(), doi.as_str(), year),
        ("Same work", "2401.00001", "https://doi.org/10.1/abc", 2024)
    );
    assert_eq!(count(&conn, "select count(*) from paper_ids")?, 3);
    assert_eq!(count(&conn, "select count(*) from paper_sources where source='x'")?, 1);
    Ok(())
}

#[test]
fn does_not_merge_two_different_arxiv_papers() -> Result<()> {
    let e = env()?;
    let conn = e.scratch.conn()?;
    let tx = conn.transaction()?;
    let mut s = Store::new(&tx, "t", "2026-11-28");
    let mut a = Work::with_id("arxiv", "2401.00001");
    a.add_id("doi", "10.1/shared");
    let mut b = Work::with_id("arxiv", "2401.00002");
    b.add_id("doi", "10.1/shared");
    s.add(&a)?;
    s.add(&b)?;
    tx.commit()?;
    assert_eq!(count(&conn, "select count(*) from papers")?, 2);
    Ok(())
}

#[test]
fn hf_daily_skips_cached_days_but_asks_today_again() -> Result<()> {
    let e = env()?;
    let root = e._dir.path().to_path_buf();
    let o = opts("2026-11-24", "2026-11-26", &root);
    let mut net = Mock::new(&[("date=2026-11-25", DAILY), ("date=", "[]")]);
    run_with(&e.scratch.conn()?, &e.lib, Source::HfDaily, &o, &mut net)?;
    assert_eq!(net.calls.len(), 3);
    let mut net = Mock::new(&[("date=", "[]")]);
    run_with(&e.scratch.conn()?, &e.lib, Source::HfDaily, &o, &mut net)?;
    assert_eq!(net.calls.len(), 1, "only today: {:?}", net.calls);
    assert!(net.calls[0].contains("date=2026-11-26"));
    let conn = e.scratch.conn()?;
    assert_eq!(
        count(&conn, "select count(*) from papers where fetch_tier='count_only'")?,
        3
    );
    assert_eq!(
        count(&conn, "select hf_upvotes from papers where arxiv_id='2611.30634'")?,
        93
    );
    assert_eq!(
        count(&conn, "select count(*) from paper_sources where source='hf-daily'")?,
        3
    );
    Ok(())
}

#[test]
fn arxiv_listing_fills_the_library_and_is_not_fetched_twice() -> Result<()> {
    let e = env()?;
    let root = e._dir.path().to_path_buf();
    let o = opts("2026-11-25", "2026-11-30", &root);
    let mut net = Mock::new(&[("submittedDate", LISTING)]);
    run_with(&e.scratch.conn()?, &e.lib, Source::Arxiv, &o, &mut net)?;
    // 11-25 and 11-26 are closed; 11-27..11-30 are still inside the API's indexing lag. One page each.
    assert_eq!(net.calls.len(), 6, "{:?}", net.calls);
    assert!(e.lib.dir("2611.33555").join("meta/arxiv.xml").exists());
    run_with(&e.scratch.conn()?, &e.lib, Source::Arxiv, &o, &mut net)?;
    assert_eq!(net.calls.len(), 10, "second run asks only for the open days");
    let conn = e.scratch.conn()?;
    assert_eq!(
        count(&conn, "select count(*) from papers where primary_category is not null")?,
        2
    );
    assert_eq!(
        count(&conn, "select count(*) from papers where title ilike 'PeerReveal%'")?,
        1
    );
    Ok(())
}

#[test]
fn openalex_refs_inserts_references_and_citations_and_reuses_the_cache() -> Result<()> {
    let e = env()?;
    let root = e._dir.path().to_path_buf();
    let conn = e.scratch.conn()?;
    conn.execute(
        "insert into papers(id, title, arxiv_id, fetch_tier) values (1, 'arXiv:2402.14905', '2402.14905', 'linked')",
        (),
    )?;
    // The cited-by paper is already known by its arXiv id (a placeholder from another source).
    conn.execute(
        "insert into papers(id, title, arxiv_id) values (2, 'arXiv:2307.06435', '2307.06435')",
        (),
    )?;
    crate::dbtest::resync(&conn)?;
    drop(conn);
    let o = opts("2026-11-01", "2026-11-28", &root);
    let routes = [
        ("filter=cites", OA_CITES),
        ("filter=openalex", OA_REFS),
        ("works/doi:10.48550", OA_WORK),
    ];
    let mut net = Mock::new(&routes);
    run_with(&e.scratch.conn()?, &e.lib, Source::OpenalexRefs, &o, &mut net)?;
    assert_eq!(net.calls.len(), 3);
    let again = |n: &mut Mock| run_with(&e.scratch.conn()?, &e.lib, Source::OpenalexRefs, &o, n);
    let mut net2 = Mock::new(&routes);
    again(&mut net2)?;
    assert!(net2.calls.is_empty(), "everything cached: {:?}", net2.calls);

    let conn = e.scratch.conn()?;
    // 1 seed + 3 refs + 3 cites, minus the known placeholder 2307.06435.
    assert_eq!(count(&conn, "select count(*) from papers")?, 7);
    assert_eq!(count(&conn, "select count(*) from papers where arxiv_id is null")?, 2);
    assert_eq!(count(&conn, "select count(*) from citations where citing_id=1")?, 3);
    assert_eq!(count(&conn, "select count(*) from citations where cited_id=1")?, 3);
    assert_eq!(count(&conn, "select citations from papers where id=1")?, 443);
    assert_eq!(
        count(
            &conn,
            "select count(*) from paper_ids where paper_id=1 and scheme='openalex'"
        )?,
        1
    );
    assert_eq!(count(&conn, "select count(*) from citations where citing_id=2")?, 1);
    Ok(())
}

#[test]
fn openalex_venues_creates_non_arxiv_papers_and_merges_arxiv_ones() -> Result<()> {
    let e = env()?;
    let root = e._dir.path().to_path_buf();
    std::fs::create_dir_all(root.join("seeds"))?;
    std::fs::write(
        root.join("seeds/paper_venues.csv"),
        "name,openalex_source_id\nNAACL,S4363608774\n",
    )?;
    let conn = e.scratch.conn()?;
    conn.execute(
        "insert into papers(title, arxiv_id) values ('arXiv:2404.07738', '2404.07738')",
        (),
    )?;
    drop(conn);
    let mut o = opts("2025-01-01", "2025-06-01", &root);
    o.limit = Some(3);
    let mut net = Mock::new(&[("cursor=", OA_VENUE)]);
    run_with(&e.scratch.conn()?, &e.lib, Source::OpenalexVenues, &o, &mut net)?;
    assert_eq!(net.calls.len(), 1, "limit reached after one page");
    let conn = e.scratch.conn()?;
    assert_eq!(count(&conn, "select count(*) from papers")?, 3);
    assert_eq!(
        count(
            &conn,
            "select count(*) from papers where title ilike 'ResearchAgent:%' and doi is not null"
        )?,
        1
    );
    assert_eq!(
        count(
            &conn,
            "select count(*) from paper_sources where source='openalex-venues'"
        )?,
        3
    );
    Ok(())
}

#[test]
fn hf_cards_finds_ids_in_db_text_once() -> Result<()> {
    let e = env()?;
    let root = e._dir.path().to_path_buf();
    let conn = e.scratch.conn()?;
    conn.execute(
        "insert into datasets(name, description) values ('d', 'See arXiv:2402.14905v2 and https://arxiv.org/abs/2402.14905.')",
        (),
    )?;
    drop(conn);
    let o = opts("2026-11-01", "2026-11-28", &root);
    let mut net = Mock::new(&[]);
    run_with(&e.scratch.conn()?, &e.lib, Source::HfCards, &o, &mut net)?;
    run_with(&e.scratch.conn()?, &e.lib, Source::HfCards, &o, &mut net)?;
    assert!(net.calls.is_empty());
    let conn = e.scratch.conn()?;
    assert_eq!(count(&conn, "select count(*) from papers")?, 1);
    assert_eq!(
        count(
            &conn,
            "select count(*) from paper_sources where detail='datasets.description'"
        )?,
        1
    );
    Ok(())
}
