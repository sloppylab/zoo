//! `zoo paper fetch`: writes paper metadata into the library (arXiv Atom entry, HF paper, HF repos), and with `--bulk`
//! the LaTeX source and the PDF. Skips what exists. arXiv requests are 3 s apart, HF requests 1 s apart.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use rusqlite::params;
use serde_json::{Map, Value, json};

use super::{Library, Throttle, normalize_id};
use crate::{db, http};

const ARXIV_BATCH: usize = 100;
/// Written to `hf.json` / `hf_repos.json` when HF answered 404, so the id is not asked again.
const MISSING: &str = "{\"missing\":true}\n";

/// One arXiv Atom `<entry>`.
#[derive(Debug, PartialEq)]
pub struct ArxivMeta {
    pub id: String,
    pub version: u32,
    pub title: String,
    pub summary: String,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub authors: Vec<String>,
    pub categories: Vec<String>,
    pub primary_category: Option<String>,
    pub doi: Option<String>,
    pub journal_ref: Option<String>,
}

/// The `<entry>...</entry>` slices of an Atom feed.
pub fn split_entries(feed: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = feed;
    while let Some(a) = rest.find("<entry>") {
        let Some(len) = rest[a..].find("</entry>") else { break };
        let end = a + len + "</entry>".len();
        out.push(&rest[a..end]);
        rest = &rest[end..];
    }
    out
}

/// First `<name ...>inner</name>` in `s`: (attribute text, inner text). Self-closing tags have empty inner text.
fn element<'a>(s: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{name}");
    let mut from = 0;
    while let Some(i) = s[from..].find(&open) {
        let at = from + i + open.len();
        let next = s.as_bytes().get(at).copied();
        if matches!(next, Some(b'>' | b' ' | b'/' | b'\n' | b'\t')) {
            let gt = at + s[at..].find('>')?;
            let attrs = &s[at..gt];
            if let Some(attrs) = attrs.strip_suffix('/') {
                return Some((attrs, ""));
            }
            let close = format!("</{name}>");
            let end = gt + 1 + s[gt + 1..].find(&close)?;
            return Some((attrs, &s[gt + 1..end]));
        }
        from = at;
    }
    None
}

fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let i = attrs.find(&key)? + key.len();
    Some(&attrs[i..i + attrs[i..].find('"')?])
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Entity-decoded text with runs of whitespace collapsed (arXiv wraps titles and abstracts).
fn text(s: &str) -> String {
    unescape(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses one entry. Errors for arXiv's error entries (`.../api/errors#...`) and entries without an id.
pub fn parse_entry(entry: &str) -> Result<ArxivMeta> {
    let (_, raw_id) = element(entry, "id").context("entry has no <id>")?;
    let id_url = text(raw_id);
    let tail = id_url
        .split_once("/abs/")
        .map(|(_, t)| t)
        .with_context(|| format!("entry id is not an abs URL: {id_url}"))?;
    let id = normalize_id(tail).with_context(|| format!("entry id is not an arXiv id: {id_url}"))?;
    let version = tail.get(id.len() + 1..).and_then(|v| v.parse().ok()).unwrap_or(1);
    let field = |name: &str| element(entry, name).map(|(_, t)| text(t)).filter(|t| !t.is_empty());
    let mut authors = Vec::new();
    let mut rest = entry;
    while let Some((_, a)) = element(rest, "author") {
        if let Some((_, n)) = element(a, "name") {
            authors.push(text(n));
        }
        let at = rest.find("</author>").map_or(rest.len(), |i| i + "</author>".len());
        rest = &rest[at..];
    }
    let categories = entry
        .match_indices("<category ")
        .filter_map(|(i, _)| attr(&entry[i..entry[i..].find('>').map_or(entry.len(), |j| i + j)], "term"))
        .map(unescape)
        .collect();
    Ok(ArxivMeta {
        id,
        version,
        title: field("title").unwrap_or_default(),
        summary: field("summary").unwrap_or_default(),
        published: field("published"),
        updated: field("updated"),
        authors,
        categories,
        primary_category: element(entry, "arxiv:primary_category")
            .and_then(|(a, _)| attr(a, "term"))
            .map(unescape),
        doi: field("arxiv:doi"),
        journal_ref: field("arxiv:journal_ref"),
    })
}

// ---------------------------------------------------------------------------------------------------------------

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Merges `{"fetched": {key: value}}` into the paper's status.json.
fn mark(dir: &Path, key: &str, value: Value) -> Result<()> {
    let path = dir.join("status.json");
    let mut status: Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let fetched = status.entry("fetched").or_insert_with(|| json!({}));
    if let Some(m) = fetched.as_object_mut() {
        m.insert(key.into(), value);
    }
    std::fs::write(&path, serde_json::to_string_pretty(&status)? + "\n")
        .with_context(|| format!("write {}", path.display()))
}

pub fn write_meta(path: &Path, body: impl AsRef<[u8]>) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("create {}", d.display()))?;
    }
    std::fs::write(path, body).with_context(|| format!("write {}", path.display()))
}

#[derive(Default)]
struct Counts {
    arxiv: usize,
    hf: usize,
    hf_missing: usize,
    repos: usize,
    bulk: usize,
    skipped: usize,
}

pub fn run(db_path: &Path, lib: &Library, bulk: bool, limit: Option<usize>, explicit: &[String]) -> Result<()> {
    let candidates: Vec<String> = if explicit.is_empty() {
        let conn = db::open_ro(db_path)?;
        let mut st = conn.prepare(
            "select pi.value from paper_ids pi join papers p on p.id = pi.paper_id where pi.scheme = 'arxiv' order by p.id",
        )?;
        st.query_map(params![], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?
    } else {
        explicit
            .iter()
            .map(|s| normalize_id(s).with_context(|| format!("not an arXiv id: {s}")))
            .collect::<Result<_>>()?
    };
    let exists = |id: &str, f: &str| lib.dir(id).join(f).exists();
    let mut todo: Vec<String> = candidates
        .into_iter()
        .filter(|id| {
            !exists(id, "meta/arxiv.xml")
                || !exists(id, "meta/hf.json")
                || !exists(id, "meta/hf_repos.json")
                || (bulk && !lib.has_body(id))
        })
        .collect();
    if let Some(n) = limit {
        todo.truncate(n);
    }
    eprintln!("paper fetch: {} papers to do (bulk: {bulk})", todo.len());

    let client = http::Client::new();
    let mut c = Counts::default();
    let mut failed = false;

    // arXiv metadata in batches of 100.
    let mut arxiv_gate = Throttle::new(Duration::from_secs(3));
    let need: Vec<&String> = todo.iter().filter(|id| !exists(id, "meta/arxiv.xml")).collect();
    for batch in need.chunks(ARXIV_BATCH) {
        let ids: Vec<&str> = batch.iter().map(|s| s.as_str()).collect();
        let url = format!(
            "https://export.arxiv.org/api/query?id_list={}&max_results={ARXIV_BATCH}",
            ids.join(",")
        );
        arxiv_gate.wait();
        let feed = match client.get_text(&url) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("paper fetch: arxiv batch failed: {e:#}");
                failed = true;
                continue;
            }
        };
        let mut got = std::collections::HashSet::new();
        for entry in split_entries(&feed) {
            let Ok(meta) = parse_entry(entry) else { continue };
            if !ids.contains(&meta.id.as_str()) {
                continue;
            }
            let dir = lib.dir(&meta.id);
            write_meta(&dir.join("meta/arxiv.xml"), format!("{entry}\n"))?;
            mark(&dir, "arxiv", json!(now()))?;
            got.insert(meta.id);
            c.arxiv += 1;
        }
        for id in ids.iter().filter(|i| !got.contains(**i)) {
            eprintln!("paper fetch: arxiv has no entry for {id}");
            c.skipped += 1;
        }
    }

    // HF paper page and linked repos, one request each, 1 s apart.
    let mut hf_gate = Throttle::new(Duration::from_secs(1));
    for id in &todo {
        let dir = lib.dir(id);
        for (file, key, url) in [
            ("meta/hf.json", "hf", format!("https://huggingface.co/api/papers/{id}")),
            (
                "meta/hf_repos.json",
                "hf_repos",
                format!("https://huggingface.co/api/arxiv/{id}/repos"),
            ),
        ] {
            if dir.join(file).exists() {
                continue;
            }
            hf_gate.wait();
            match client.get_text_opt(&url) {
                Ok(Some(body)) => {
                    write_meta(&dir.join(file), body)?;
                    mark(&dir, key, json!(now()))?;
                    if key == "hf" {
                        c.hf += 1;
                    } else {
                        c.repos += 1;
                    }
                }
                Ok(None) => {
                    write_meta(&dir.join(file), MISSING)?;
                    mark(&dir, key, json!("missing"))?;
                    c.hf_missing += 1;
                }
                Err(e) => {
                    eprintln!("paper fetch: {e:#}");
                    c.skipped += 1;
                }
            }
        }
    }

    if bulk {
        for id in &todo {
            if let Err(e) = fetch_body(&client, &mut arxiv_gate, lib, id, &mut c) {
                eprintln!("paper fetch: bulk {id}: {e:#}");
                c.skipped += 1;
            }
        }
    }

    eprintln!(
        "paper fetch: arxiv {}, hf {} ({} missing on HF), hf repos {}, bulk {}, skipped {}",
        c.arxiv, c.hf, c.hf_missing, c.repos, c.bulk, c.skipped
    );
    if failed {
        bail!("some arXiv batches failed (see above); fetched data was kept");
    }
    Ok(())
}

/// LaTeX source and PDF of the latest version known from the Atom entry (v1 without one).
fn fetch_body(client: &http::Client, gate: &mut Throttle, lib: &Library, id: &str, c: &mut Counts) -> Result<()> {
    let dir = lib.dir(id);
    let version = std::fs::read_to_string(dir.join("meta/arxiv.xml"))
        .ok()
        .and_then(|x| parse_entry(&x).ok())
        .map_or(1, |m| m.version);
    let vdir = dir.join(format!("v{version}"));
    for (file, url) in [
        ("source.tar.gz", format!("https://arxiv.org/e-print/{id}")),
        ("paper.pdf", format!("https://arxiv.org/pdf/{id}v{version}")),
    ] {
        if vdir.join(file).exists() {
            continue;
        }
        gate.wait();
        match client.get_bytes_opt(&url)? {
            Some(bytes) => {
                write_meta(&vdir.join(file), bytes)?;
                mark(&dir, file, json!(now()))?;
                c.bulk += 1;
            }
            None => eprintln!("paper fetch: 404 for {url}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = include_str!("../../tests/fixtures/papers/arxiv_2611.20218.xml");

    #[test]
    fn parses_the_recorded_arxiv_entry() -> Result<()> {
        let entries = split_entries(FEED);
        assert_eq!(entries.len(), 1);
        let m = parse_entry(entries[0])?;
        assert_eq!(m.id, "2611.20218");
        assert_eq!(m.version, 1);
        assert_eq!(
            m.title,
            "SWE-CoWork: Benchmarking Coding Agents as Digital Employees in Organizations"
        );
        assert!(
            m.summary
                .starts_with("A coding agent working within a software organization")
        );
        assert_eq!(m.published.as_deref(), Some("2026-11-15T19:39:01Z"));
        assert_eq!(m.categories, ["cs.SE", "cs.AI"]);
        assert_eq!(m.primary_category.as_deref(), Some("cs.SE"));
        assert_eq!(m.authors.len(), 26);
        assert_eq!(
            (m.authors[0].as_str(), m.authors[25].as_str()),
            ("Xinping Lei", "Weihao Xuan")
        );
        assert_eq!(m.doi, None);
        Ok(())
    }

    #[test]
    fn decodes_entities_and_old_style_ids() -> Result<()> {
        let entry = "<entry><id>http://arxiv.org/abs/hep-th/9901001v3</id><title>A &amp; B\n  &lt;x&gt; &#946;</title>\
                     <arxiv:doi xmlns:arxiv=\"x\">10.1/abc</arxiv:doi><author><name>J. Doe</name></author></entry>";
        let m = parse_entry(entry)?;
        assert_eq!((m.id.as_str(), m.version), ("hep-th/9901001", 3));
        assert_eq!(m.title, "A & B <x> \u{3b2}");
        assert_eq!(m.doi.as_deref(), Some("10.1/abc"));
        assert_eq!(m.authors, ["J. Doe"]);
        Ok(())
    }

    #[test]
    fn rejects_arxiv_error_entries() {
        let entry =
            "<entry><id>http://arxiv.org/api/errors#incorrect_id_format_for_1234</id><title>Error</title></entry>";
        assert!(parse_entry(entry).is_err());
    }
}
