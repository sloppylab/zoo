//! `--source openalex-refs` and `--source openalex-venues`: OpenAlex works.
//! refs: for papers with fetch_tier 'linked', the work by arXiv DOI, its referenced works and the first page of the works
//! citing it (computer science only). venues: works of the venues in seeds/paper_venues.csv, per year, cursor pagination.
//! Politeness: >= 0.25 s between requests; `mailto` is sent only when OPENALEX_MAILTO is set, `api_key` only when
//! OPENALEX_API_KEY is set (OpenAlex now meters keyless use per IP).

use crate::db::params;
use anyhow::{Context, Result};
use serde_json::Value;

use super::util::{enc, file_safe, norm_doi};
use super::{Ctx, Opts, Store, Work};

const CS_FIELD: &str = "https://openalex.org/fields/17";
/// Fields of a work in lists of references and citations.
const SEL_LITE: &str = "id,doi,title,publication_year,ids,primary_topic";
const SEL_SEED: &str =
    "id,doi,title,publication_year,ids,primary_topic,primary_location,referenced_works,cited_by_count";
const SEL_VENUE: &str = "id,doi,title,publication_year,ids,primary_location";
const CITES_PAGE: usize = 200;
const REFS_BATCH: usize = 100;

/// One OpenAlex work, reduced to what the registry keeps.
#[derive(Debug)]
pub struct OaWork {
    /// `W123`.
    pub oa_id: String,
    pub work: Work,
    pub referenced: Vec<String>,
}

fn short(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// ACL Anthology and OpenReview ids out of a landing page URL.
fn landing_ids(w: &mut Work, url: &str) {
    if let Some(rest) = url
        .strip_prefix("https://aclanthology.org/")
        .or_else(|| url.strip_prefix("http://aclanthology.org/"))
    {
        let id = rest.trim_end_matches(".pdf").trim_matches('/');
        if !id.is_empty() && !id.contains('/') {
            w.add_id("acl", id);
        }
    } else if let Some(q) = url.strip_prefix("https://openreview.net/forum?id=")
        && let Some(id) = q.split('&').next()
    {
        w.add_id("openreview", id);
    }
}

/// A work object; `None` without id or title, or (with `cs_only`) outside the Computer Science field.
pub fn to_work(v: &Value, cs_only: bool) -> Option<OaWork> {
    if cs_only && v["primary_topic"]["field"]["id"].as_str() != Some(CS_FIELD) {
        return None;
    }
    let oa_id = short(v["id"].as_str()?).to_string();
    let title = v["title"]
        .as_str()
        .or_else(|| v["display_name"].as_str())
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())?;
    let mut w = Work::with_id("openalex", &oa_id);
    for d in [v["doi"].as_str(), v["ids"]["doi"].as_str()].into_iter().flatten() {
        w.add_id("doi", d);
    }
    if let Some(a) = v["ids"]["arxiv"].as_str() {
        w.add_id("arxiv", a);
    }
    w.title = Some(title);
    w.year = v["publication_year"].as_i64();
    w.citations = v["cited_by_count"].as_i64();
    let loc = &v["primary_location"];
    w.venue = loc["source"]["display_name"].as_str().map(str::to_string);
    if let Some(u) = loc["landing_page_url"].as_str() {
        landing_ids(&mut w, u);
    }
    if let Some(d) = loc["doi"].as_str().and_then(norm_doi) {
        w.add_id("doi", &d);
    }
    let referenced = v["referenced_works"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.as_str().map(|s| short(s).to_string()))
        .collect();
    Some(OaWork {
        oa_id,
        work: w,
        referenced,
    })
}

/// A list response: its works and the next cursor.
pub fn parse_list(body: &str, cs_only: bool) -> Result<(Vec<OaWork>, Option<String>)> {
    let v: Value = serde_json::from_str(body).context("OpenAlex list is not JSON")?;
    if let Some(e) = v["error"].as_str() {
        anyhow::bail!("OpenAlex error: {e}: {}", v["message"].as_str().unwrap_or(""));
    }
    let results = v["results"].as_array().context("OpenAlex list has no results")?;
    let next = v["meta"]["next_cursor"].as_str().map(str::to_string);
    Ok((results.iter().filter_map(|r| to_work(r, cs_only)).collect(), next))
}

/// A single-work response.
pub fn parse_one(body: &str) -> Result<Option<OaWork>> {
    let v: Value = serde_json::from_str(body).context("OpenAlex work is not JSON")?;
    if let Some(e) = v["error"].as_str() {
        anyhow::bail!("OpenAlex error: {e}: {}", v["message"].as_str().unwrap_or(""));
    }
    Ok(to_work(&v, false))
}

pub fn url(path_query: &str) -> String {
    let mut u = format!("https://api.openalex.org/{path_query}");
    if let Ok(m) = std::env::var("OPENALEX_MAILTO")
        && !m.trim().is_empty()
    {
        u.push_str(&format!("&mailto={}", enc(m.trim())));
    }
    if let Ok(k) = std::env::var("OPENALEX_API_KEY")
        && !k.trim().is_empty()
    {
        u.push_str(&format!("&api_key={}", enc(k.trim())));
    }
    u
}

fn cite(store: &Store, citing: i64, cited: i64, oa_id: &str) -> Result<()> {
    if citing == cited {
        return Ok(());
    }
    store.tx().execute(
        "insert into citations(citing_id, cited_id, cited_raw, bib_key, chunk_id)
         select ?1, ?2, ?3, 'openalex', null
         where not exists (select 1 from citations where citing_id=?1 and cited_id=?2 and bib_key='openalex')",
        params![citing, cited, oa_id],
    )?;
    Ok(())
}

pub fn run_refs(ctx: &mut Ctx, store: &mut Store, opts: &Opts) -> Result<()> {
    let seeds: Vec<String> = {
        let mut st = store
            .tx()
            .prepare("select arxiv_id from papers where fetch_tier='linked' and arxiv_id is not null order by id")?;
        st.query_map((), |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    let mut fetched = 0;
    for a in seeds {
        let base = file_safe(&a);
        let work_name = format!("work_{base}.json");
        // --limit counts papers that need the network; cached ones are always re-read (they rebuild the DB).
        if !ctx.cached("openalex-refs", &work_name) {
            if opts.limit.is_some_and(|n| fetched >= n) {
                continue;
            }
            fetched += 1;
        }
        let u = url(&format!("works/doi:10.48550/arXiv.{a}?select={SEL_SEED}"));
        let Some(body) = ctx.get("openalex-refs", &work_name, &u, false)? else {
            continue;
        };
        let Some(seed) = parse_one(&body).with_context(|| format!("openalex work of {a}"))? else {
            continue;
        };
        let mut w = seed.work.clone();
        w.add_id("arxiv", &a);
        w.detail = Some("seed".into());
        let Some(pid) = store.add(&w)? else { continue };

        for (k, batch) in seed.referenced.chunks(REFS_BATCH).enumerate() {
            let u = url(&format!(
                "works?filter=openalex:{},primary_topic.field.id:17&per-page={REFS_BATCH}&select={SEL_LITE}",
                batch.join("|")
            ));
            let Some(body) = ctx.get("openalex-refs", &format!("refs_{base}_{k}.json"), &u, false)? else {
                continue;
            };
            let (works, _) = parse_list(&body, true).with_context(|| format!("references of {a}"))?;
            for r in works {
                let mut rw = r.work;
                rw.detail = Some(format!("ref_of:{a}"));
                if let Some(rid) = store.add(&rw)? {
                    cite(store, pid, rid, &r.oa_id)?;
                }
            }
        }

        let u = url(&format!(
            "works?filter=cites:{},primary_topic.field.id:17&per-page={CITES_PAGE}&select={SEL_LITE}",
            seed.oa_id
        ));
        let name = format!("cites_{base}_p1_n{CITES_PAGE}.json");
        if let Some(body) = ctx.get("openalex-refs", &name, &u, false)? {
            let (works, _) = parse_list(&body, true).with_context(|| format!("citations of {a}"))?;
            for c in works {
                let mut cw = c.work;
                cw.detail = Some(format!("cites:{a}"));
                if let Some(cid) = store.add(&cw)? {
                    cite(store, cid, pid, &c.oa_id)?;
                }
            }
        }
    }
    Ok(())
}

/// A row of seeds/paper_venues.csv.
#[derive(Debug, PartialEq)]
pub struct Venue {
    pub name: String,
    pub source_id: String,
}

/// Venues with an OpenAlex source id; rows without one (not in OpenAlex) are left out.
pub fn read_venues(csv_text: &str) -> Result<Vec<Venue>> {
    let mut rd = csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .from_reader(csv_text.as_bytes());
    let mut out = Vec::new();
    for rec in rd.records() {
        let rec = rec?;
        let (name, id) = (rec.get(0).unwrap_or("").trim(), rec.get(1).unwrap_or("").trim());
        if !name.is_empty() && !id.is_empty() {
            out.push(Venue {
                name: name.to_string(),
                source_id: id.to_string(),
            });
        }
    }
    Ok(out)
}

pub fn run_venues(ctx: &mut Ctx, store: &mut Store, opts: &Opts) -> Result<()> {
    let path = opts.root.join("seeds/paper_venues.csv");
    let text = std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let this_year: i64 = opts.today[..4].parse().context("bad today")?;
    let first_year: i64 = match &opts.since {
        Some(s) => s
            .get(..4)
            .and_then(|y| y.parse().ok())
            .with_context(|| format!("--since {s}"))?,
        None => this_year,
    };
    let mut left = opts.limit.unwrap_or(usize::MAX);
    for v in read_venues(&text)? {
        if let Some(only) = &opts.venue
            && !v.name.to_lowercase().contains(&only.to_lowercase())
        {
            continue;
        }
        for year in first_year..=this_year {
            let slug = file_safe(&v.name.to_lowercase());
            let mut cursor = "*".to_string();
            for page in 0.. {
                if left == 0 {
                    return Ok(());
                }
                let per = left.min(200);
                let u = url(&format!(
                    "works?filter=primary_location.source.id:{},publication_year:{year}&per-page={per}&cursor={}&select={SEL_VENUE}",
                    v.source_id,
                    enc(&cursor)
                ));
                // The current year is open-ended: its pages are asked again.
                let name = format!("{slug}_{year}_n{per}_p{page}.json");
                let Some(body) = ctx.get("openalex-venues", &name, &u, year == this_year)? else {
                    break;
                };
                let (works, next) = parse_list(&body, false).with_context(|| format!("{} {year}", v.name))?;
                let n = works.len();
                for mut w in works {
                    w.work.detail = Some(format!("{} {year}", v.name));
                    store.add(&w.work)?;
                }
                left = left.saturating_sub(n);
                match next {
                    Some(c) if n > 0 => cursor = c,
                    _ => break,
                }
            }
        }
    }
    Ok(())
}
