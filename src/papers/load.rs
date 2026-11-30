//! `zoo paper load`: loads `library/` and the existing link tables into the DB, idempotently. No network.
//! Metadata, authors, ids, chunks + FTS, citations and `paper_links` (HF repos, LaTeX URLs, model/dataset mirrors).

use std::collections::HashMap;
use std::path::Path;

use crate::db::{OptionalExt, Transaction, params};
use anyhow::{Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::fetch::{ArxivMeta, parse_entry};
use super::{Library, normalize_id};

// ---------------------------------------------------------------------------------------------------------------
// Files as the library stores them. Own structs: the parser (latex.rs) is a separate module.

#[derive(Deserialize, Default)]
struct HfPaper {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    upvotes: Option<i64>,
    #[serde(default, rename = "githubRepo")]
    github_repo: Option<String>,
    #[serde(default)]
    ai_summary: Option<String>,
    #[serde(default)]
    authors: Vec<HfAuthor>,
}

#[derive(Deserialize)]
struct HfAuthor {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    user: Option<HfUser>,
}

#[derive(Deserialize)]
struct HfUser {
    #[serde(default)]
    user: Option<String>,
}

#[derive(Deserialize, Default)]
struct HfRepos {
    #[serde(default)]
    models: Vec<HfRepo>,
    #[serde(default)]
    datasets: Vec<HfRepo>,
    #[serde(default)]
    spaces: Vec<HfRepo>,
}

#[derive(Deserialize)]
struct HfRepo {
    id: String,
}

#[derive(Deserialize)]
struct Doc {
    #[serde(default)]
    version: String,
    #[serde(default)]
    input_sha: String,
    #[serde(default)]
    chunks: Vec<Chunk>,
    #[serde(default)]
    bib: Vec<Bib>,
    #[serde(default)]
    cites: Vec<Cite>,
    #[serde(default)]
    urls: Vec<UrlRef>,
}

#[derive(Deserialize)]
struct Chunk {
    anchor: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    section: Option<String>,
    text: String,
}

#[derive(Deserialize)]
struct Bib {
    key: String,
    #[serde(default)]
    raw: Option<String>,
    #[serde(default)]
    arxiv_id: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
struct Cite {
    key: String,
    #[serde(default)]
    anchor: Option<String>,
}

#[derive(Deserialize)]
struct UrlRef {
    url: String,
    #[serde(default)]
    anchor: Option<String>,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(
            serde_json::from_str(&s).with_context(|| format!("parse {}", path.display()))?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// URL matching (pure)

#[derive(Debug, PartialEq)]
pub enum HfKind {
    Model,
    Dataset,
    Space,
}

const HF_RESERVED: [&str; 14] = [
    "papers",
    "docs",
    "blog",
    "collections",
    "spaces",
    "datasets",
    "models",
    "api",
    "organizations",
    "settings",
    "join",
    "login",
    "pricing",
    "chat",
];

/// `https://huggingface.co/datasets/o/n/tree/main` -> (Dataset, "o/n"). Pages that are not a repo give `None`.
pub fn parse_hf_url(url: &str) -> Option<(HfKind, String)> {
    let rest = url.split_once("huggingface.co/")?.1;
    let rest = rest.split(['?', '#']).next()?;
    let mut seg: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    let kind = match seg.first().copied() {
        Some("datasets") => HfKind::Dataset,
        Some("spaces") => HfKind::Space,
        _ => HfKind::Model,
    };
    if matches!(seg.first().copied(), Some("datasets" | "spaces" | "models")) {
        seg.remove(0);
    } else if seg.first().is_some_and(|s| HF_RESERVED.contains(s)) {
        return None;
    }
    let (owner, name) = (seg.first()?, seg.get(1)?);
    let clean = |s: &str| s.trim_end_matches(['.', ',', ')', ';']).to_string();
    Some((kind, format!("{}/{}", clean(owner), clean(name))))
}

/// Normal form of a code repository URL for matching: lower case, no scheme, `www.`, `.git` or trailing slash; for
/// github.com only `github.com/owner/repo`.
pub fn repo_key(url: &str) -> String {
    let u = url.trim().to_lowercase();
    let u = u.split(['?', '#']).next().unwrap_or("");
    let u = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .unwrap_or(u);
    let u = u.strip_prefix("www.").unwrap_or(u).trim_end_matches('/');
    let u = u.strip_suffix(".git").unwrap_or(u);
    if let Some(p) = u.strip_prefix("github.com/") {
        let seg: Vec<&str> = p.split('/').take(2).collect();
        return format!("github.com/{}", seg.join("/").trim_end_matches(['.', ',', ')', ';']));
    }
    u.to_string()
}

/// Canonical `https://github.com/owner/repo` (case kept) of a URL, `None` for other hosts or bare profiles.
pub fn github_repo_url(url: &str) -> Option<String> {
    let at = url.to_ascii_lowercase().find("github.com/")? + "github.com/".len();
    let path = url[at..].split(['?', '#']).next()?;
    let mut seg = path.split('/');
    let clean = |s: &str| {
        let s = s.trim_end_matches(['.', ',', ')', ';']);
        s.strip_suffix(".git").unwrap_or(s).to_string()
    };
    let (o, r) = (clean(seg.next()?), clean(seg.next()?));
    (!o.is_empty() && !r.is_empty()).then(|| format!("https://github.com/{o}/{r}"))
}

// ---------------------------------------------------------------------------------------------------------------
// Registry lookups

struct Registry {
    models: HashMap<String, i64>,
    datasets: HashMap<String, i64>,
    /// HF dataset ids that are registered as benchmarks (`benchmarks.hf_dataset_id`, or a `org/name` benchmark name).
    benchmarks: HashMap<String, i64>,
    repos: HashMap<String, i64>,
}

impl Registry {
    fn load(tx: &Transaction) -> Result<Self> {
        // Models: HF repo ids sit in external_ids as `org/name` (no '#' variants). Lowest model id wins a tie.
        let mut models = HashMap::new();
        let mut st = tx.prepare(
            "select lower(external_id), model_id from external_ids where external_id ilike '%/%' and external_id not ilike '%#%' order by model_id desc",
        )?;
        for r in st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, v) = r?;
            models.insert(k, v);
        }
        let mut datasets = HashMap::new();
        let mut st = tx.prepare("select lower(hf_id), id from datasets where hf_id is not null order by id desc")?;
        for r in st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, v) = r?;
            datasets.insert(k, v);
        }
        // Benchmarks that live on HF as datasets. The lowest id wins a tie.
        let mut benchmarks = HashMap::new();
        let mut st = tx.prepare(
            "select lower(coalesce(hf_dataset_id, name)), id from benchmarks
             where (hf_dataset_id is not null or name ilike '%/%') order by id desc",
        )?;
        for r in st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, v) = r?;
            benchmarks.insert(k, v);
        }
        let mut repos = HashMap::new();
        let mut st = tx.prepare("select url, id from code_repos order by id desc")?;
        for r in st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (k, v) = r?;
            repos.insert(repo_key(&k), v);
        }
        Ok(Self {
            models,
            datasets,
            benchmarks,
            repos,
        })
    }

    /// (target_kind, target_id, target_raw) of an HF repo.
    fn hf_target(&self, kind: &HfKind, id: &str) -> (&'static str, Option<i64>, String) {
        let key = id.to_lowercase();
        match kind {
            HfKind::Model => match self.models.get(&key) {
                Some(m) => ("model", Some(*m), id.to_string()),
                None => ("hf_repo", None, format!("model:{id}")),
            },
            HfKind::Dataset => match self.datasets.get(&key) {
                Some(d) => ("dataset", Some(*d), id.to_string()),
                None => match self.benchmarks.get(&key) {
                    Some(b) => ("benchmark", Some(*b), id.to_string()),
                    None => ("hf_repo", None, format!("dataset:{id}")),
                },
            },
            HfKind::Space => ("hf_repo", None, format!("space:{id}")),
        }
    }

    fn code_target(&self, url: &str) -> (&'static str, Option<i64>, String) {
        let id = self.repos.get(&repo_key(url)).copied();
        ("code_repo", id, github_repo_url(url).unwrap_or_else(|| url.to_string()))
    }
}

struct Link<'a> {
    paper_id: i64,
    target: (&'static str, Option<i64>, String),
    role: &'a str,
    method: &'a str,
    chunk_id: Option<i64>,
}

fn insert_link(tx: &Transaction, l: &Link) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO paper_links(paper_id, target_kind, target_id, target_raw, role, method, chunk_id)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
    )?
    .execute(params![
        l.paper_id, l.target.0, l.target.1, l.target.2, l.role, l.method, l.chunk_id
    ])?;
    Ok(())
}

/// Methods this command owns: its rows are rebuilt on every run. `llm` and `manual` rows are never touched.
const OWN_METHODS: &str = "'hf_tag','hf_repos','hf_paper','latex_url','dictionary','oss_research','benchmark_info'";

#[derive(Default)]
struct Stats {
    papers: usize,
    meta: usize,
    hf: usize,
    docs: usize,
    chunks: usize,
    not_in_db: usize,
}

pub fn run(conn: &mut crate::db::Connection, lib: &Library) -> Result<()> {
    let tx = conn.transaction()?;
    // Scheduled runs may overlap: queue behind the other loader (released at commit) instead of deadlocking on the same rows.
    tx.execute("select pg_advisory_xact_lock(hashtext('paper_load'))", ())?;
    let reg = Registry::load(&tx)?;
    tx.execute(&format!("delete from paper_links where method in ({OWN_METHODS})"), ())?;
    // OpenAlex rows (bib_key 'openalex') come from `paper discover`, not from library/: keep them.
    tx.execute("delete from citations where bib_key is distinct from 'openalex'", ())?;

    // Facts from papers are rebuilt from extract/*.json like the links above.
    let paper_src = super::specs_load::paper_source(&tx)?;
    super::facts_load::clear(&tx, paper_src)?;
    tx.execute("delete from field_provenance where method='paper'", ())?;
    let lookups = super::facts_load::Lookups::load(&tx)?;
    let mut specs = super::specs_load::SpecStats::default();
    let mut st = Stats::default();
    for id in lib.ids()? {
        let Some(paper_id): Option<i64> = tx
            .query_row(
                "select paper_id from paper_ids where scheme='arxiv' and value=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?
        else {
            st.not_in_db += 1;
            continue;
        };
        st.papers += 1;
        load_paper(&tx, &reg, lib, &id, paper_id, &mut st).with_context(|| format!("paper {id}"))?;
        super::specs_load::load_paper(&tx, lib, &id, paper_id, paper_src, &lookups, &mut specs)
            .with_context(|| format!("extract files of {id}"))?;
    }

    mirror_links(&tx)?;
    benchmark_links(&tx)?;
    let ideas = super::ideas::load_seed(&tx)?;
    // Every paper gets a tier: `linked` when anything in the registry points at it, else `count_only`.
    tx.execute(
        "update papers set fetch_tier='linked' where fetch_tier is distinct from 'linked' and id in (
           select paper_id from paper_links union select paper_id from model_papers union select paper_id from dataset_papers)",
        (),
    )?;
    tx.execute("update papers set fetch_tier='count_only' where fetch_tier is null", ())?;
    let links: i64 = tx.query_row("select count(*) from paper_links", (), |r| r.get(0))?;
    super::counts::load(&tx, lib)?;
    tx.commit()?;
    eprintln!(
        "paper load: {} library papers ({} not in DB), {} with metadata, {} with HF, {} parsed, {} chunks, {links} links",
        st.papers, st.not_in_db, st.meta, st.hf, st.docs, st.chunks
    );
    eprintln!(
        "paper load: {} extract files, {} spec facts ({} loaded to field_provenance, {} unverified, {} without a resolved model)",
        specs.files, specs.facts, specs.loaded, specs.unverified, specs.unresolved
    );
    eprintln!(
        "paper load: data {} training facts ({} new model_datasets rows), {} dataset components; evals {} results ({} without a registry model or benchmark)",
        specs.facts2.train_loaded,
        specs.facts2.train_rows,
        specs.facts2.comps,
        specs.facts2.evals,
        specs.facts2.evals_unmatched
    );
    eprintln!(
        "paper load: {} ideas ({} with a parent), {} proposes links, {} seed source papers not in DB",
        ideas.ideas, ideas.with_parent, ideas.proposes, ideas.papers_missing
    );
    Ok(())
}

fn load_paper(tx: &Transaction, reg: &Registry, lib: &Library, id: &str, paper_id: i64, st: &mut Stats) -> Result<()> {
    let dir = lib.dir(id);
    let xml = std::fs::read_to_string(dir.join("meta/arxiv.xml")).ok();
    let arxiv: Option<ArxivMeta> = match &xml {
        Some(x) => Some(parse_entry(x).context("meta/arxiv.xml")?),
        None => None,
    };
    let hf: Option<HfPaper> = read_json::<HfPaper>(&dir.join("meta/hf.json"))?.filter(|h| h.id.is_some());
    let repos: Option<HfRepos> = read_json(&dir.join("meta/hf_repos.json"))?;

    tx.execute(
        "delete from extractions where paper_id=?1 and step in ('meta','parse')",
        [paper_id],
    )?;
    if let (Some(a), Some(x)) = (&arxiv, &xml) {
        st.meta += 1;
        tx.execute(
            "update papers set
               title = case when title ilike 'arXiv:%' then ?2 else title end,
               abstract = ?3, published = ?4, updated = ?5, latest_version = ?6, primary_category = ?7, categories = ?8,
               doi = coalesce(doi, ?9), venue = coalesce(venue, ?10), year = coalesce(year, ?11), url = coalesce(url, ?12)
             where id = ?1",
            params![
                paper_id,
                a.title,
                a.summary,
                a.published,
                a.updated,
                a.version,
                a.primary_category,
                serde_json::to_string(&a.categories)?,
                a.doi,
                a.journal_ref,
                a.published.as_deref().and_then(|p| p.get(..4)).and_then(|y| y.parse::<i64>().ok()),
                format!("https://arxiv.org/abs/{id}"),
            ],
        )?;
        if let Some(doi) = &a.doi {
            tx.execute(
                "INSERT INTO paper_ids(paper_id, scheme, value) values (?1, 'doi', ?2) ON CONFLICT DO NOTHING",
                params![paper_id, doi],
            )?;
        }
        tx.execute(
            "INSERT INTO extractions(paper_id, step, input_sha, version, file) values (?1, 'meta', ?2, 'arxiv-atom-1', 'meta/arxiv.xml') ON CONFLICT DO NOTHING",
            params![paper_id, sha256_hex(x.as_bytes())],
        )?;
    }
    if let Some(h) = &hf {
        st.hf += 1;
        // HF fills only what arXiv did not (title, abstract); its own columns are always set.
        tx.execute(
            "update papers set
               title = case when title ilike 'arXiv:%' and ?2 is not null then ?2 else title end,
               abstract = coalesce(abstract, ?3), hf_upvotes = ?4, hf_summary = ?5
             where id = ?1",
            params![paper_id, h.title, h.summary, h.upvotes, h.ai_summary],
        )?;
    }

    // Authors: HF list (carries the HF user), else arXiv names.
    let names: Vec<(String, Option<String>)> = match (&hf, &arxiv) {
        (Some(h), _) if h.authors.iter().any(|a| a.name.is_some()) => h
            .authors
            .iter()
            .filter_map(|a| {
                let user = a.user.as_ref().and_then(|u| u.user.clone());
                a.name.clone().map(|n| (n, user))
            })
            .collect(),
        (_, Some(a)) => a.authors.iter().map(|n| (n.clone(), None)).collect(),
        _ => Vec::new(),
    };
    if !names.is_empty() {
        tx.execute("delete from paper_authors where paper_id=?1", [paper_id])?;
        for (pos, (name, user)) in names.iter().enumerate() {
            let author_id = author(tx, name, user.as_deref())?;
            tx.execute(
                "INSERT INTO paper_authors(paper_id, author_id, pos) values (?1, ?2, ?3) ON CONFLICT DO NOTHING",
                params![paper_id, author_id, pos as i64],
            )?;
        }
    }

    // Links from HF.
    if let Some(r) = &repos {
        for (kind, list) in [
            (HfKind::Model, &r.models),
            (HfKind::Dataset, &r.datasets),
            (HfKind::Space, &r.spaces),
        ] {
            for repo in list {
                let target = reg.hf_target(&kind, &repo.id);
                // The paper supplies the benchmark's data; ordinary models and datasets are only referenced.
                let role = if target.0 == "benchmark" {
                    "data_for"
                } else {
                    "references"
                };
                insert_link(
                    tx,
                    &Link {
                        paper_id,
                        target,
                        role,
                        method: "hf_repos",
                        chunk_id: None,
                    },
                )?;
            }
        }
    }
    if let Some(gh) = hf
        .as_ref()
        .and_then(|h| h.github_repo.as_deref())
        .filter(|g| !g.is_empty())
    {
        insert_link(
            tx,
            &Link {
                paper_id,
                target: reg.code_target(gh),
                role: "code_for",
                method: "hf_paper",
                chunk_id: None,
            },
        )?;
    }

    // Parsed body.
    if let Some(doc) = read_json::<Doc>(&dir.join("parsed/doc.json"))? {
        st.docs += 1;
        let sha = if doc.input_sha.is_empty() {
            sha256_hex(&std::fs::read(dir.join("parsed/doc.json"))?)
        } else {
            doc.input_sha.clone()
        };
        tx.execute(
            "INSERT INTO extractions(paper_id, step, input_sha, version, file) values (?1, 'parse', ?2, ?3, 'parsed/doc.json') ON CONFLICT DO NOTHING",
            params![paper_id, sha, doc.version],
        )?;
        let anchors = load_chunks(tx, paper_id, &doc)?;
        st.chunks += doc.chunks.len();
        load_citations(tx, paper_id, &doc, &anchors)?;
        for u in &doc.urls {
            let chunk_id = u.anchor.as_ref().and_then(|a| anchors.get(a)).copied();
            let target = if let Some((kind, repo)) = parse_hf_url(&u.url) {
                reg.hf_target(&kind, &repo)
            } else if github_repo_url(&u.url).is_some() {
                reg.code_target(&u.url)
            } else {
                continue;
            };
            insert_link(
                tx,
                &Link {
                    paper_id,
                    target,
                    role: "mentions",
                    method: "latex_url",
                    chunk_id,
                },
            )?;
        }
    }
    Ok(())
}

/// Existing author by HF user, else by name when it has no HF user; created when missing.
fn author(tx: &Transaction, name: &str, user: Option<&str>) -> Result<i64> {
    let found: Option<i64> = match user {
        Some(u) => tx
            .query_row(
                "select id from authors where hf_user=?1 order by id limit 1",
                [u],
                |r| r.get(0),
            )
            .optional()?,
        None => tx
            .query_row(
                "select id from authors where name=?1 and hf_user is null order by id limit 1",
                [name],
                |r| r.get(0),
            )
            .optional()?,
    };
    if let Some(id) = found {
        return Ok(id);
    }
    Ok(tx.insert(
        "insert into authors(name, hf_user) values (?1, ?2)",
        params![name, user],
    )?)
}

/// Upserts the chunks (ids stay stable), drops the ones the new parse no longer has, returns anchor -> chunk id.
fn load_chunks(tx: &Transaction, paper_id: i64, doc: &Doc) -> Result<HashMap<String, i64>> {
    let mut ids = HashMap::new();
    for c in &doc.chunks {
        tx.prepare_cached(
            "insert into paper_chunks(paper_id, anchor, kind, section, text) values (?1, ?2, ?3, ?4, ?5)
             on conflict(paper_id, anchor) do update set kind=excluded.kind, section=excluded.section, text=excluded.text",
        )?
        .execute(params![paper_id, c.anchor, c.kind, c.section, c.text])?;
        let id: i64 = tx.query_row(
            "select id from paper_chunks where paper_id=?1 and anchor=?2",
            params![paper_id, c.anchor],
            |r| r.get(0),
        )?;
        ids.insert(c.anchor.clone(), id);
    }
    let stale: Vec<i64> = {
        let mut st = tx.prepare("select id, anchor from paper_chunks where paper_id=?1")?;
        let rows = st.query_map([paper_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            let (id, anchor) = r?;
            if !ids.contains_key(&anchor) {
                out.push(id);
            }
        }
        out
    };
    for id in stale {
        tx.execute("update paper_links set chunk_id=null where chunk_id=?1", [id])?;
        tx.execute("update idea_links set chunk_id=null where chunk_id=?1", [id])?;
        tx.execute("update findings set chunk_id=null where chunk_id=?1", [id])?;
        tx.execute("delete from paper_chunks where id=?1", [id])?;
    }
    Ok(ids)
}

/// One citations row per (bib key, citing chunk); bib entries never cited get one row without a chunk.
fn load_citations(tx: &Transaction, paper_id: i64, doc: &Doc, anchors: &HashMap<String, i64>) -> Result<()> {
    let bib: HashMap<&str, &Bib> = doc.bib.iter().map(|b| (b.key.as_str(), b)).collect();
    let mut cited_keys = std::collections::HashSet::new();
    let mut rows: Vec<(&str, Option<i64>)> = Vec::new();
    for c in &doc.cites {
        cited_keys.insert(c.key.as_str());
        rows.push((&c.key, c.anchor.as_ref().and_then(|a| anchors.get(a)).copied()));
    }
    for b in &doc.bib {
        if !cited_keys.contains(b.key.as_str()) {
            rows.push((&b.key, None));
        }
    }
    for (key, chunk_id) in rows {
        let b = bib.get(key);
        let arxiv = b.and_then(|b| b.arxiv_id.as_deref()).and_then(normalize_id);
        let cited_id: Option<i64> = match &arxiv {
            Some(a) => tx
                .query_row(
                    "select paper_id from paper_ids where scheme='arxiv' and value=?1",
                    [a],
                    |r| r.get(0),
                )
                .optional()?,
            None => None,
        };
        let raw = if cited_id.is_some() {
            None
        } else {
            match (&arxiv, b) {
                (Some(a), _) => Some(format!("arXiv:{a}")),
                (None, Some(b)) => b.raw.clone().or_else(|| b.title.clone()),
                (None, None) => None,
            }
        };
        tx.execute(
            "INSERT INTO citations(citing_id, cited_id, cited_raw, bib_key, chunk_id) values (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
            params![paper_id, cited_id, raw, key, chunk_id],
        )?;
    }
    Ok(())
}

/// model_papers / dataset_papers (written by Python scripts) -> paper_links, keeping their role.
fn mirror_links(tx: &Transaction) -> Result<()> {
    tx.execute(
        "INSERT INTO paper_links(paper_id, target_kind, target_id, role, method)
         select paper_id, 'model', model_id, coalesce(role, 'references'), 'hf_tag' from model_papers
         where paper_id is not null and model_id is not null ON CONFLICT DO NOTHING",
        (),
    )?;
    tx.execute(
        "INSERT INTO paper_links(paper_id, target_kind, target_id, role, method)
         select paper_id, 'dataset', dataset_id, 'references', 'hf_tag' from dataset_papers
         where paper_id is not null and dataset_id is not null ON CONFLICT DO NOTHING",
        (),
    )?;
    Ok(())
}

/// A benchmark's own arXiv id (benchmark_info.arxiv_id): that paper introduces the benchmark.
fn benchmark_links(tx: &Transaction) -> Result<()> {
    let rows: Vec<(i64, String)> = {
        let mut st = tx.prepare("select benchmark_id, arxiv_id from benchmark_info where arxiv_id is not null")?;
        st.query_map((), |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?
    };
    for (bench, raw) in rows {
        let Some(id) = normalize_id(&raw) else { continue };
        let paper: Option<i64> = tx
            .query_row(
                "select paper_id from paper_ids where scheme='arxiv' and value=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(p) = paper {
            tx.execute(
                "INSERT INTO paper_links(paper_id, target_kind, target_id, role, method) values (?1, 'benchmark', ?2, 'introduces', 'benchmark_info') ON CONFLICT DO NOTHING",
                params![p, bench],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hf_urls_map_to_repo_kinds() {
        let cases = [
            (
                "https://huggingface.co/allenai/Olmo-3-7B",
                Some((HfKind::Model, "allenai/Olmo-3-7B")),
            ),
            (
                "https://huggingface.co/datasets/allenai/dolma3/tree/main",
                Some((HfKind::Dataset, "allenai/dolma3")),
            ),
            ("https://huggingface.co/spaces/a/b?x=1", Some((HfKind::Space, "a/b"))),
            ("https://huggingface.co/models/a/b.", Some((HfKind::Model, "a/b"))),
            ("https://huggingface.co/papers/2611.20218", None),
            ("https://huggingface.co/docs/transformers", None),
            ("https://huggingface.co/allenai", None),
            ("https://example.com/a/b", None),
        ];
        for (url, want) in cases {
            assert_eq!(parse_hf_url(url), want.map(|(k, s)| (k, s.to_string())), "{url}");
        }
    }

    #[test]
    fn github_urls_normalise_to_one_key() {
        for u in [
            "https://github.com/TokenWave-AI/swe-cowork-bench",
            "http://www.github.com/tokenwave-ai/swe-cowork-bench.git",
            "https://github.com/TokenWave-AI/swe-cowork-bench/tree/main/src).",
        ] {
            assert_eq!(repo_key(u), "github.com/tokenwave-ai/swe-cowork-bench", "{u}");
        }
        assert_eq!(
            github_repo_url("https://github.com/Foo/Bar/issues/3").as_deref(),
            Some("https://github.com/Foo/Bar")
        );
        assert_eq!(github_repo_url("https://github.com/Foo"), None);
        assert_eq!(github_repo_url("https://gitlab.com/a/b"), None);
    }
}
