//! `zoo paper discover | load | report | migrate` on recorded fixtures (tests/fixtures/papers/). No network.

use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;

const ARXIV: &str = include_str!("../fixtures/papers/arxiv_2611.20218.xml");
const HF: &str = include_str!("../fixtures/papers/hf_2611.20218.json");
const HF_REPOS: &str = include_str!("../fixtures/papers/hf_repos_2611.20218.json");

const DOC: &str = r#"{"version":"latex-1","input_sha":"abc123","title":"t","abstract":"a",
 "chunks":[{"anchor":"abstract","kind":"abstract","section":null,"text":"We introduce a benchmark."},
           {"anchor":"s2p1","kind":"para","section":"2 Related","text":"SWE-bench is the closest prior work."}],
 "bib":[{"key":"known","raw":"Known et al.","arxiv_id":"2402.14905","doi":null,"title":"Known"},
        {"key":"other","raw":"Other et al. 2020","arxiv_id":null,"doi":null,"title":"Other"}],
 "cites":[{"key":"known","anchor":"s2p1"},{"key":"other","anchor":"s2p1"}],
 "urls":[{"url":"https://github.com/tokenwave-ai/swe-cowork-bench","anchor":"abstract"},
         {"url":"https://huggingface.co/someorg/some-model","anchor":"s2p1"},
         {"url":"https://huggingface.co/papers/2611.20218","anchor":"s2p1"}]}"#;

fn write(path: &Path, body: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    Ok(std::fs::write(path, body)?)
}

/// The `<entry>` of the recorded feed, as `fetch` stores it.
fn entry() -> &'static str {
    let a = ARXIV.find("<entry>").unwrap_or(0);
    let b = ARXIV.find("</entry>").map_or(ARXIV.len(), |i| i + "</entry>".len());
    &ARXIV[a..b]
}

struct Env {
    _dir: tempfile::TempDir,
    db: std::path::PathBuf,
    root: std::path::PathBuf,
    lib: std::path::PathBuf,
}

fn env() -> Result<Env> {
    let dir = tempfile::tempdir()?;
    let (db, root, lib) = (
        dir.path().join("r.db"),
        dir.path().join("repo"),
        dir.path().join("library"),
    );
    crate::zoo(&db, &["init"])?;
    write(
        &root.join("data/oss_research/x.json"),
        r#"{"papers":[{"title":"T","arxiv_id":"2611.20218","url":"https://arxiv.org/abs/2611.20218v2"}],"note":"see arXiv:2402.14905v2"}"#,
    )?;
    write(
        &root.join("seeds/arch_concepts.csv"),
        "a,b\n1,https://arxiv.org/pdf/2402.14905.pdf\n",
    )?;
    write(
        &root.join("data/research/lit.md"),
        "[x](https://arxiv.org/abs/hep-th/9901001)\n",
    )?;
    let d = lib.join("arxiv/2611/2611.20218");
    write(&d.join("meta/arxiv.xml"), entry())?;
    write(&d.join("meta/hf.json"), HF)?;
    write(&d.join("meta/hf_repos.json"), HF_REPOS)?;
    write(&d.join("parsed/doc.json"), DOC)?;
    Ok(Env {
        _dir: dir,
        db,
        root,
        lib,
    })
}

fn paper_cmd<'a>(e: &'a Env, sub: &'a [&'a str]) -> Result<String> {
    let (lib, root) = (e.lib.display().to_string(), e.root.display().to_string());
    let mut args = vec!["paper", "--library", lib.as_str()];
    args.extend_from_slice(sub);
    if sub[0] == "discover" {
        args.extend(["--root", root.as_str()]);
    }
    crate::zoo(&e.db, &args)
}

fn counts(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let names: Vec<String> = conn
        .prepare("select name from sqlite_master where type='table' and name not like 'chunks_fts_%' order by name")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    names
        .into_iter()
        .map(|n| {
            Ok((
                n.clone(),
                conn.query_row(&format!("select count(*) from \"{n}\""), [], |r| r.get(0))?,
            ))
        })
        .collect()
}

fn q<T: rusqlite::types::FromSql>(conn: &Connection, sql: &str) -> Result<T> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

#[test]
fn discover_collects_ids_from_every_source_once() -> Result<()> {
    let e = env()?;
    let conn = Connection::open(&e.db)?;
    conn.execute("insert into papers(title, arxiv_id) values ('Known', '2402.14905')", [])?;
    conn.execute("insert into benchmarks(id, name) values (1, 'B')", [])?;
    conn.execute(
        "insert into benchmark_info(benchmark_id, arxiv_id) values (1, 'arXiv:2310.06770v1')",
        [],
    )?;
    drop(conn);
    paper_cmd(&e, &["discover"])?;
    let first = counts(&Connection::open(&e.db)?)?;
    paper_cmd(&e, &["discover"])?;
    assert_eq!(
        first,
        counts(&Connection::open(&e.db)?)?,
        "second discover changes nothing"
    );
    let conn = Connection::open(&e.db)?;
    let ids: Vec<String> = conn
        .prepare("select value from paper_ids where scheme='arxiv' order by value")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    assert_eq!(ids, ["2310.06770", "2402.14905", "2611.20218", "hep-th/9901001"]);
    assert_eq!(
        q::<String>(&conn, "select title from papers where arxiv_id='2611.20218'")?,
        "arXiv:2611.20218"
    );
    assert_eq!(q::<i64>(&conn, "select count(*) from papers where title='Known'")?, 1);
    Ok(())
}

#[test]
fn load_is_idempotent_and_links_by_registry_ids() -> Result<()> {
    let e = env()?;
    paper_cmd(&e, &["discover"])?;
    let conn = Connection::open(&e.db)?;
    conn.execute(
        "insert into code_repos(id, url) values (9, 'https://github.com/TokenWave-AI/swe-cowork-bench/')",
        [],
    )?;
    conn.execute(
        "insert into benchmarks(id, name, hf_dataset_id) values (1, 'SWE-CoWork', 'tokenwave-ai/SWE-CoWork')",
        [],
    )?;
    conn.execute(
        "insert into benchmark_info(benchmark_id, arxiv_id) values (1, '2611.20218')",
        [],
    )?;
    conn.execute("insert into models(id, slug, name) values (5, 'm', 'M')", [])?;
    conn.execute("insert into model_papers(model_id, paper_id, role) select 5, id, 'tech_report' from papers where arxiv_id='2402.14905'", [])?;
    drop(conn);

    paper_cmd(&e, &["load"])?;
    let first = counts(&Connection::open(&e.db)?)?;
    paper_cmd(&e, &["load"])?;
    let conn = Connection::open(&e.db)?;
    assert_eq!(first, counts(&conn)?, "second load changes no row count");

    // metadata replaces the placeholder
    assert_eq!(
        q::<String>(&conn, "select title from papers where arxiv_id='2611.20218'")?,
        "SWE-CoWork: Benchmarking Coding Agents as Digital Employees in Organizations"
    );
    assert_eq!(
        q::<String>(&conn, "select primary_category from papers where arxiv_id='2611.20218'")?,
        "cs.SE"
    );
    assert_eq!(
        q::<String>(&conn, "select categories from papers where arxiv_id='2611.20218'")?,
        r#"["cs.SE","cs.AI"]"#
    );
    assert_eq!(
        q::<i64>(&conn, "select hf_upvotes from papers where arxiv_id='2611.20218'")?,
        53
    );
    assert_eq!(
        q::<i64>(&conn, "select year from papers where arxiv_id='2611.20218'")?,
        2026
    );
    // authors: HF list, with the HF user where claimed
    assert_eq!(q::<i64>(&conn, "select count(*) from paper_authors")?, 26);
    assert_eq!(
        q::<String>(&conn, "select hf_user from authors where name='Enduo Zhao'")?,
        "daltonlovegood0812"
    );
    // chunks and FTS
    assert_eq!(q::<i64>(&conn, "select count(*) from paper_chunks")?, 2);
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from chunks_fts where chunks_fts match 'closest'"
        )?,
        1
    );
    // extractions
    assert_eq!(
        q::<i64>(&conn, "select count(*) from extractions where step in ('meta','parse')")?,
        2
    );

    let link = |kind: &str, role: &str, method: &str| -> Result<(Option<i64>, Option<String>)> {
        Ok(conn.query_row(
            "select target_id, target_raw from paper_links l join papers p on p.id=l.paper_id
             where p.arxiv_id='2611.20218' and target_kind=?1 and role=?2 and method=?3",
            [kind, role, method],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    };
    // HF repos: a dataset id that is a registered benchmark links to it (case-insensitively) as its data
    assert_eq!(link("benchmark", "data_for", "hf_repos")?.0, Some(1));
    // HF githubRepo matches code_repos.url despite the trailing slash and case
    assert_eq!(link("code_repo", "code_for", "hf_paper")?.0, Some(9));
    // LaTeX urls: github matches, an unknown HF repo stays raw, huggingface.co/papers is no link
    assert_eq!(link("code_repo", "mentions", "latex_url")?.0, Some(9));
    assert_eq!(
        link("hf_repo", "mentions", "latex_url")?,
        (None, Some("model:someorg/some-model".into()))
    );
    assert_eq!(
        q::<i64>(&conn, "select count(*) from paper_links where method='latex_url'")?,
        2
    );
    // benchmark_info.arxiv_id
    assert_eq!(link("benchmark", "introduces", "benchmark_info")?.0, Some(1));
    // model_papers mirror keeps the role
    assert_eq!(
        q::<String>(
            &conn,
            "select role from paper_links where target_kind='model' and target_id=5 and method='hf_tag'"
        )?,
        "tech_report"
    );
    // tier: every paper has one after load, linked or count_only
    assert_eq!(
        q::<i64>(&conn, "select count(*) from papers where fetch_tier='linked'")?,
        2
    );
    assert_eq!(
        q::<i64>(&conn, "select count(*) from papers where fetch_tier is null")?,
        0
    );
    assert_eq!(
        q::<i64>(&conn, "select count(*) from papers where fetch_tier='count_only'")?,
        q::<i64>(&conn, "select count(*) from papers")? - 2
    );
    // citations: the known arXiv id resolves to a paper, the other stays raw
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from citations c join papers p on p.id=c.cited_id where p.arxiv_id='2402.14905' and c.bib_key='known'"
        )?,
        1
    );
    assert_eq!(
        q::<String>(&conn, "select cited_raw from citations where bib_key='other'")?,
        "Other et al. 2020"
    );
    Ok(())
}

#[test]
fn load_keeps_manual_links_and_reparse_keeps_chunk_ids() -> Result<()> {
    let e = env()?;
    paper_cmd(&e, &["discover"])?;
    paper_cmd(&e, &["load"])?;
    let conn = Connection::open(&e.db)?;
    let chunk: i64 = q(&conn, "select id from paper_chunks where anchor='s2p1'")?;
    conn.execute(
        "insert into paper_links(paper_id, target_kind, target_raw, role, method) select id, 'url', 'x', 'mentions', 'manual' from papers where arxiv_id='2611.20218'",
        [],
    )?;
    drop(conn);
    // a new parse drops the abstract chunk
    write(
        &e.lib.join("arxiv/2611/2611.20218/parsed/doc.json"),
        &DOC.replace(
            r#"{"anchor":"abstract","kind":"abstract","section":null,"text":"We introduce a benchmark."},"#,
            "",
        ),
    )?;
    paper_cmd(&e, &["load"])?;
    let conn = Connection::open(&e.db)?;
    assert_eq!(
        q::<i64>(&conn, "select count(*) from paper_links where method='manual'")?,
        1
    );
    assert_eq!(q::<i64>(&conn, "select count(*) from paper_chunks")?, 1);
    assert_eq!(
        q::<i64>(&conn, "select id from paper_chunks where anchor='s2p1'")?,
        chunk
    );
    Ok(())
}

#[test]
fn migrate_upgrades_an_old_database_and_is_idempotent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("old.db");
    // the schema as the live database had it before the papers subsystem
    let conn = Connection::open(&db)?;
    conn.execute_batch(include_str!("../../sql/schema.sql"))?;
    conn.execute_batch(include_str!("../../sql/schema_ext.sql"))?;
    drop(conn);
    crate::zoo(&db, &["paper", "migrate"])?;
    let first = counts(&Connection::open(&db)?)?;
    crate::zoo(&db, &["paper", "migrate"])?;
    assert_eq!(first, counts(&Connection::open(&db)?)?);
    let conn = Connection::open(&db)?;
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from pragma_table_info('papers') where name='abstract'"
        )?,
        1
    );
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from pragma_table_info('eval_results') where name='scaffold'"
        )?,
        1
    );
    assert_eq!(
        q::<i64>(&conn, "select count(*) from sqlite_master where name='chunks_fts'")?,
        1
    );
    Ok(())
}

#[test]
fn report_prints_coverage() -> Result<()> {
    let e = env()?;
    paper_cmd(&e, &["discover"])?;
    paper_cmd(&e, &["load"])?;
    let out = paper_cmd(&e, &["report"])?;
    assert!(out.contains("total              3"), "{out}");
    assert!(out.contains("parsed             1"), "{out}");
    assert!(out.contains("models"), "{out}");
    Ok(())
}

#[test]
fn load_turns_verified_spec_facts_into_unselected_paper_provenance() -> Result<()> {
    let e = env()?;
    paper_cmd(&e, &["discover"])?;
    let conn = Connection::open(&e.db)?;
    conn.execute("insert into models(id, slug, name) values (5, 'm-7b', 'M 7B')", [])?;
    conn.execute(
        "insert into paper_links(paper_id, target_kind, target_id, role, method) select id, 'model', 5, 'tech_report', 'manual' from papers where arxiv_id='2611.20218'",
        [],
    )?;
    conn.execute(
        "insert into field_provenance(entity, entity_id, field, value, method, confidence, is_selected) values ('model_params', 5, 'num_layers', '32', 'file_header', 0.95, 1)",
        [],
    )?;
    drop(conn);
    let facts = r#"{"pass":"specs","version":"deepseek-v4.1-flash.abcd","input_sha":"s","run_at_unix":1700000000,"complete":true,
      "usage":{"prompt_tokens":10,"completion_tokens":5},
      "facts":[
       {"model":null,"key":"training_tokens","value":36000000000000,"unit":"tokens","stage":"pretrain","anchor":"s2p1","quote":"36T tokens","source":"rule","rule":"text_tokens","verified":true},
       {"model":"M 7B","key":"num_layers","value":31,"unit":"count","stage":"","anchor":"T1","quote":"Layers | 31","source":"rule","rule":"table_params_by_row","verified":true},
       {"model":"M 7B","key":"other:warmup","value":5,"unit":"","stage":"","anchor":"s2p1","quote":"invented","verified":false},
       {"model":"Other 70B","key":"num_layers","value":80,"unit":"","stage":"","anchor":"T1","quote":"Layers | 80","verified":true}]}"#;
    write(
        &e.lib
            .join("arxiv/2611/2611.20218/extract/specs.deepseek-v4.1-flash.abcd.json"),
        facts,
    )?;
    paper_cmd(&e, &["load"])?;
    paper_cmd(&e, &["load"])?;
    let conn = Connection::open(&e.db)?;
    assert_eq!(
        q::<i64>(&conn, "select count(*) from field_provenance where method='paper'")?,
        2,
        "unverified and unresolved facts are not loaded; a reload does not duplicate"
    );
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from field_provenance where method='paper' and is_selected=1"
        )?,
        0
    );
    let (v, raw, conf): (String, String, f64) = conn.query_row(
        "select cast(value as text), raw_value, confidence from field_provenance where method='paper' and field='num_layers'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(v, "31");
    assert!(
        raw.contains("Layers | 31") && raw.contains("\"anchor\":\"T1\""),
        "{raw}"
    );
    assert!((conf - 0.9).abs() < 1e-9);
    assert_eq!(
        q::<i64>(
            &conn,
            "select count(*) from field_provenance where method='file_header' and is_selected=1"
        )?,
        1,
        "other sources' rows are untouched"
    );
    assert_eq!(
        q::<i64>(&conn, "select count(*) from extractions where step='specs'")?,
        1
    );
    let out = paper_cmd(&e, &["report"])?;
    assert!(out.contains("specs"), "{out}");
    Ok(())
}
