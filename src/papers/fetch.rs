//! `zoo paper fetch`: writes paper metadata into the library (arXiv Atom entry, HF paper, HF repos), and with `--bulk`
//! the LaTeX source and the PDF. Skips what exists. Papers go in priority order (`priority.rs`), 100 at a time: arXiv
//! requests (batched metadata, then bodies) run on one thread 3 s apart, HF requests on `--hf-workers` threads that
//! share a limit of that many requests per second. 429/503 back off per host (`pace.rs`).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

use super::pace::Host;
use super::priority::{self, Scored};
use super::{Library, normalize_id};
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

/// Serialises the read-modify-write of status.json between the arXiv thread and the HF workers.
static STATUS: Mutex<()> = Mutex::new(());

/// Merges `{"fetched": {key: value}}` into the paper's status.json.
fn mark(dir: &Path, key: &str, value: Value) -> Result<()> {
    let _g = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join("status.json");
    let mut status: Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let fetched = status.entry("fetched").or_insert_with(|| json!({}));
    if let Some(m) = fetched.as_object_mut() {
        m.insert(key.into(), value);
    }
    write_meta(&path, serde_json::to_string_pretty(&status)? + "\n")
}

/// Writes `path` through a temporary file in the same directory and renames it, so a kill never leaves half a file.
pub fn write_meta(path: &Path, body: impl AsRef<[u8]>) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("create {}", d.display()))?;
    }
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    std::fs::write(&tmp, body).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("rename {} to {}", tmp.display(), path.display()))
}

#[derive(Default)]
struct Counts {
    arxiv: AtomicUsize,
    hf: AtomicUsize,
    hf_missing: AtomicUsize,
    repos: AtomicUsize,
    bulk: AtomicUsize,
    errors: AtomicUsize,
}

fn bump(c: &AtomicUsize) {
    c.fetch_add(1, Ordering::Relaxed);
}

fn get(c: &AtomicUsize) -> usize {
    c.load(Ordering::Relaxed)
}

pub struct Opts {
    pub bulk: bool,
    pub limit: Option<usize>,
    pub ids: Vec<String>,
    pub dry_run: bool,
    pub hf_workers: usize,
    pub min_score: Option<f64>,
    pub root: Option<PathBuf>,
}

const CHUNK: usize = 100;

/// Papers to fetch, best first: explicit ids in the order given, else the whole DB by priority score. Only papers
/// with something missing on disk are returned.
fn plan(db_path: &Path, lib: &Library, o: &Opts) -> Result<Vec<Scored>> {
    let conn = db::open_ro(db_path)?;
    let mut all = priority::score_all(&conn, o.root.as_deref())?;
    if !o.ids.is_empty() {
        let want: Vec<String> = o
            .ids
            .iter()
            .map(|s| normalize_id(s).with_context(|| format!("not an arXiv id: {s}")))
            .collect::<Result<_>>()?;
        all = want
            .into_iter()
            .map(|id| {
                all.iter().find(|p| p.id == id).cloned().unwrap_or(Scored {
                    title: String::new(),
                    tier: None,
                    score: 0.0,
                    parts: Vec::new(),
                    id,
                })
            })
            .collect();
    }
    let exists = |id: &str, f: &str| lib.dir(id).join(f).exists();
    all.retain(|p| {
        let id = p.id.as_str();
        (!exists(id, "meta/arxiv.xml")
            || !exists(id, "meta/hf.json")
            || !exists(id, "meta/hf_repos.json")
            || (o.bulk && !lib.has_body(id)))
            && o.min_score.is_none_or(|m| p.score >= m)
    });
    if let Some(n) = o.limit {
        all.truncate(n);
    }
    Ok(all)
}

pub fn run(db_path: &Path, lib: &Library, o: &Opts) -> Result<()> {
    let todo = plan(db_path, lib, o)?;
    if o.dry_run {
        dry_run(&todo);
        return Ok(());
    }
    eprintln!(
        "paper fetch: {} papers to do (bulk: {}, hf workers: {})",
        todo.len(),
        o.bulk,
        o.hf_workers
    );
    let net = Net {
        client: http::Client::new(),
        lib,
        bulk: o.bulk,
        arxiv: Host::new("arxiv", Duration::from_secs(3), BACKOFF_START, BACKOFF_MAX),
        hf: Host::new(
            "huggingface",
            Duration::from_secs_f64(1.0 / o.hf_workers.max(1) as f64),
            BACKOFF_START,
            BACKOFF_MAX,
        ),
        counts: Counts::default(),
    };
    let started = Instant::now();
    let mut arxiv_failed = false;
    let mut done = 0;
    for chunk in todo.chunks(CHUNK) {
        let ids: Vec<&str> = chunk.iter().map(|p| p.id.as_str()).collect();
        arxiv_failed |= net.run_chunk(&ids, o.hf_workers.max(1));
        done += ids.len();
        progress(&net.counts, done, todo.len(), started.elapsed());
    }
    let c = &net.counts;
    eprintln!(
        "paper fetch: arxiv {}, hf {} ({} missing on HF), hf repos {}, bulk {}, errors {}",
        get(&c.arxiv),
        get(&c.hf),
        get(&c.hf_missing),
        get(&c.repos),
        get(&c.bulk),
        get(&c.errors)
    );
    if arxiv_failed {
        bail!("some arXiv requests failed (see above); fetched data was kept");
    }
    Ok(())
}

const BACKOFF_START: Duration = Duration::from_secs(30);
const BACKOFF_MAX: Duration = Duration::from_secs(600);

fn progress(c: &Counts, done: usize, total: usize, elapsed: Duration) {
    let eta = if done == 0 {
        0.0
    } else {
        elapsed.as_secs_f64() / done as f64 * (total - done) as f64
    };
    eprintln!(
        "paper fetch: {done}/{total} arxiv ok {} hf ok {} hf missing {} errors {} elapsed {} eta {}",
        get(&c.arxiv),
        get(&c.hf),
        get(&c.hf_missing),
        get(&c.errors),
        hms(elapsed.as_secs_f64()),
        hms(eta)
    );
}

fn hms(secs: f64) -> String {
    let s = secs.round() as u64;
    if s >= 3600 {
        format!("{}h{:02}m", s / 3600, s % 3600 / 60)
    } else {
        format!("{}m{:02}s", s / 60, s % 60)
    }
}

/// Everything the worker threads share.
struct Net<'a> {
    client: http::Client,
    lib: &'a Library,
    bulk: bool,
    arxiv: Host,
    hf: Host,
    counts: Counts,
}

impl Net<'_> {
    /// One chunk: the arXiv thread (batch metadata, then bodies) and the HF workers run side by side.
    /// True when an arXiv request failed.
    fn run_chunk(&self, ids: &[&str], workers: usize) -> bool {
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            let arxiv = s.spawn(|| self.arxiv_thread(ids));
            for _ in 0..workers {
                s.spawn(|| {
                    while let Some(id) = ids.get(next.fetch_add(1, Ordering::Relaxed)) {
                        self.hf_paper(id);
                    }
                });
            }
            arxiv.join().unwrap_or(true)
        })
    }

    fn arxiv_thread(&self, ids: &[&str]) -> bool {
        let mut failed = false;
        let need: Vec<&str> = ids
            .iter()
            .copied()
            .filter(|id| !self.lib.dir(id).join("meta/arxiv.xml").exists())
            .collect();
        if !need.is_empty() {
            let url = format!(
                "https://export.arxiv.org/api/query?id_list={}&max_results={ARXIV_BATCH}",
                need.join(",")
            );
            let feed = match self.arxiv.request(|| self.client.get_text_reply(&url)) {
                Ok(http::Reply::Body(f)) => Some(f),
                Ok(_) => None,
                Err(e) => {
                    eprintln!("paper fetch: arxiv batch failed: {e:#}");
                    None
                }
            };
            match feed {
                Some(feed) => {
                    let got = self.store_feed(&feed, &need);
                    for id in need.iter().filter(|i| !got.contains(**i)) {
                        eprintln!("paper fetch: arxiv has no entry for {id}");
                        bump(&self.counts.errors);
                    }
                }
                None => {
                    failed = true;
                    self.counts.errors.fetch_add(need.len(), Ordering::Relaxed);
                }
            }
        }
        if self.bulk {
            for id in ids {
                if let Err(e) = self.fetch_body(id) {
                    eprintln!("paper fetch: bulk {id}: {e:#}");
                    bump(&self.counts.errors);
                    failed = true;
                }
            }
        }
        failed
    }

    fn store_feed(&self, feed: &str, ids: &[&str]) -> HashSet<String> {
        let mut got = HashSet::new();
        for entry in split_entries(feed) {
            let Ok(meta) = parse_entry(entry) else { continue };
            if !ids.contains(&meta.id.as_str()) {
                continue;
            }
            let dir = self.lib.dir(&meta.id);
            let wrote = write_meta(&dir.join("meta/arxiv.xml"), format!("{entry}\n"))
                .and_then(|()| mark(&dir, "arxiv", json!(now())));
            match wrote {
                Ok(()) => {
                    bump(&self.counts.arxiv);
                    got.insert(meta.id);
                }
                Err(e) => {
                    eprintln!("paper fetch: {e:#}");
                    bump(&self.counts.errors);
                    got.insert(meta.id); // reported once, as an error
                }
            }
        }
        got
    }

    /// HF paper page and linked repos of one paper.
    fn hf_paper(&self, id: &str) {
        let dir = self.lib.dir(id);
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
            let reply = self.hf.request(|| self.client.get_text_reply(&url));
            let (body, status, counter) = match reply {
                Ok(http::Reply::Body(b)) => (
                    b,
                    json!(now()),
                    if key == "hf" {
                        &self.counts.hf
                    } else {
                        &self.counts.repos
                    },
                ),
                Ok(http::Reply::NotFound) => (MISSING.to_string(), json!("missing"), &self.counts.hf_missing),
                Ok(http::Reply::Busy) => continue, // Host::request never returns Busy
                Err(e) => {
                    eprintln!("paper fetch: {e:#}");
                    bump(&self.counts.errors);
                    continue;
                }
            };
            match write_meta(&dir.join(file), body).and_then(|()| mark(&dir, key, status)) {
                Ok(()) => bump(counter),
                Err(e) => {
                    eprintln!("paper fetch: {e:#}");
                    bump(&self.counts.errors);
                }
            }
        }
    }

    /// LaTeX source and PDF of the latest version known from the Atom entry (v1 without one).
    fn fetch_body(&self, id: &str) -> Result<()> {
        let dir = self.lib.dir(id);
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
            match self.arxiv.request(|| self.client.get_bytes_reply(&url))? {
                http::Reply::Body(bytes) => {
                    write_meta(&vdir.join(file), bytes)?;
                    mark(&dir, file, json!(now()))?;
                    bump(&self.counts.bulk);
                }
                _ => eprintln!("paper fetch: 404 for {url}"),
            }
        }
        Ok(())
    }
}

/// `--dry-run`: the top of the queue with score breakdowns and counts per tier. No network.
#[allow(clippy::print_stdout)]
fn dry_run(todo: &[Scored]) {
    println!("paper fetch --dry-run: {} papers to do, top 30 by priority", todo.len());
    for p in todo.iter().take(30) {
        let title: String = p.title.chars().take(60).collect();
        println!("{:>7.1}  {:<16} {}  [{}]", p.score, p.id, title, p.breakdown());
    }
    let mut tiers: BTreeMap<&str, usize> = BTreeMap::new();
    let mut bands: BTreeMap<&str, usize> = BTreeMap::new();
    for p in todo {
        *tiers.entry(p.tier.as_deref().unwrap_or("(none)")).or_default() += 1;
        let band = match p.score {
            s if s >= 150.0 => "a  >= 150",
            s if s >= 100.0 => "b  100-149",
            s if s >= 50.0 => "c  50-99",
            s if s >= 20.0 => "d  20-49",
            s if s >= 0.0 => "e  0-19",
            _ => "f  < 0 (count_only)",
        };
        *bands.entry(band).or_default() += 1;
    }
    println!("by fetch_tier:");
    for (k, n) in &tiers {
        println!("  {k:<12} {n}");
    }
    println!("by score band:");
    for (k, n) in &bands {
        println!("  {k:<20} {n}");
    }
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
