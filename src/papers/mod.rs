//! Papers subsystem: every paper the registry touches is an entity, stored once in `library/`, loaded into the DB.
//! Design: docs/PAPERS.md. No Python script is replaced; `zoo paper load` is the new DB importer.
//!
//! `discover` (DB + checked-in files -> papers) -> `fetch` (network -> library/) -> `load` (library/ -> DB) -> `report`.

mod counts;
mod discover;
mod extract;
mod fetch;
mod ideas;
pub mod latex;
mod load;
mod pace;
mod parse;
mod priority;
mod report;
pub mod sources;
mod specs_load;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::{Args as ClapArgs, Subcommand};
use rusqlite::Connection;

use crate::db;

#[derive(ClapArgs)]
pub struct Args {
    /// Paper library directory (default: $ZOO_LIBRARY, else `library/` next to the database).
    #[arg(long, global = true)]
    library: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Apply sql/schema_papers.sql to an existing database (idempotent; skips ALTERs whose column exists).
    Migrate,
    /// Collect papers into `papers` + `paper_ids`: from the DB and checked-in files (`--source local`, no network) or
    /// from an external source. Raw responses are kept in library/_discovery/<source>/ and never fetched twice.
    Discover {
        /// Repository root holding seeds/ and data/ (default: the directory of the database).
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long, value_enum, default_value = "local")]
        source: sources::Source,
        /// First day (YYYY-MM-DD). Default per source: hf-daily 30 days ago, arxiv 7 days ago, openalex-venues this year.
        #[arg(long)]
        since: Option<String>,
        /// Stop after about this many papers (arxiv, hf-daily, hf-cards: papers; openalex-refs: papers needing the
        /// network; openalex-venues: works).
        #[arg(long)]
        limit: Option<usize>,
        /// openalex-venues: only venues whose name contains this text.
        #[arg(long)]
        venue: Option<String>,
    },
    /// Write paper metadata (arXiv Atom, HF paper, HF repos) into the library; skips what already exists.
    Fetch {
        /// Also fetch the LaTeX source and the PDF (large: use wifi).
        #[arg(long)]
        bulk: bool,
        /// Handle at most this many papers (the highest-priority ones).
        #[arg(long)]
        limit: Option<usize>,
        /// Print the top 30 of the queue with score breakdowns and counts per tier, then stop (no network).
        #[arg(long)]
        dry_run: bool,
        /// Parallel HF requests; also the most HF requests per second.
        #[arg(long, default_value_t = 3)]
        hf_workers: usize,
        /// Stop below this priority score.
        #[arg(long)]
        min_score: Option<f64>,
        /// Repository root holding seeds/ and data/ for the priority score (default: the directory of the database).
        #[arg(long)]
        root: Option<PathBuf>,
        /// arXiv ids or URLs (default: every id in the database).
        ids: Vec<String>,
    },
    /// Parse LaTeX sources in the library into parsed/doc.json; skips papers already parsed by this parser version.
    Parse {
        /// Parse again even when the input sha and parser version match (for parser development).
        #[arg(long)]
        force: bool,
        /// arXiv ids (default: every paper in the library).
        ids: Vec<String>,
    },
    /// Extraction passes (OpenCode Go, deepseek-v4.1-flash) into extract/<pass>.<ver>.json. Each pass reads the chunks
    /// of its roles, sends them in requests under a size budget and is skipped when its file exists for the same input.
    /// Rules run first and are free. Does not touch the database.
    Extract {
        /// Handle at most this many (paper, pass) runs (skipped ones do not count).
        #[arg(long)]
        limit: Option<usize>,
        /// Passes, comma separated: ideas, specs, data, evals, or all.
        #[arg(long = "pass", value_delimiter = ',', default_value = "ideas")]
        passes: Vec<String>,
        /// Print the requests each pass would send (count, size) and stop; nothing is sent.
        #[arg(long)]
        dry_run: bool,
        /// Run only the deterministic rules (no LLM, no key); a later full run still fills the file.
        #[arg(long)]
        rules_only: bool,
        /// arXiv ids (default: every parsed paper in the library).
        ids: Vec<String>,
    },
    /// OpenAlex citation counts (total, FWCI, percentile, per year) of the papers with an arXiv id, cached under
    /// library/_discovery/openalex-counts/; `load` puts them into the DB. Papers asked less than 7 days ago are skipped.
    Counts {
        /// Ask for at most this many papers (never-asked first, then the longest ago).
        #[arg(long)]
        limit: Option<usize>,
        /// Ask again even papers whose counts are younger than 7 days.
        #[arg(long)]
        force: bool,
        /// Print the number of papers and requests, then stop (no network).
        #[arg(long)]
        dry_run: bool,
    },
    /// Load library/ and the existing link tables into the DB, idempotently (no network).
    Load,
    /// Coverage counts: papers, links, entities without papers, unresolved links (stdout).
    Report,
}

pub fn run(db_path: &Path, args: Args) -> Result<()> {
    let lib = Library::new(library_dir(db_path, args.library));
    match args.cmd {
        Cmd::Migrate => migrate(&db::open(db_path)?),
        Cmd::Discover {
            root,
            source,
            since,
            limit,
            venue,
        } => {
            let root = root.unwrap_or_else(|| db_path.parent().map(Path::to_path_buf).unwrap_or_default());
            if source == sources::Source::Local {
                return discover::run(&mut db::open(db_path)?, &root);
            }
            if let Some(s) = &since {
                sources::days_from_ymd(s).with_context(|| format!("--since {s}: want YYYY-MM-DD"))?;
            }
            let opts = sources::Opts {
                since,
                limit,
                venue,
                today: sources::today(),
                root,
            };
            sources::run(db_path, &lib, source, &opts)
        }
        Cmd::Fetch {
            bulk,
            limit,
            dry_run,
            hf_workers,
            min_score,
            root,
            ids,
        } => {
            let root = root.or_else(|| db_path.parent().map(Path::to_path_buf));
            let opts = fetch::Opts {
                bulk,
                limit,
                ids,
                dry_run,
                hf_workers,
                min_score,
                root,
            };
            fetch::run(db_path, &lib, &opts)
        }
        Cmd::Parse { force, ids } => parse::run(&lib, &ids, force),
        Cmd::Extract {
            limit,
            passes,
            dry_run,
            rules_only,
            ids,
        } => {
            let mut chosen = Vec::new();
            for p in &passes {
                if p == "all" {
                    chosen.extend_from_slice(extract::ALL_PASSES);
                } else {
                    chosen.push(
                        <extract::Pass as clap::ValueEnum>::from_str(p, true)
                            .map_err(|e| anyhow::anyhow!("--pass {p}: {e}"))?,
                    );
                }
            }
            chosen.dedup();
            extract::run(
                db_path,
                &lib,
                &ids,
                limit,
                &chosen,
                extract::Mode { dry_run, rules_only },
            )
        }
        Cmd::Counts { limit, force, dry_run } => counts::run(db_path, &lib, limit, force, dry_run),
        Cmd::Load => load::run(&mut db::open(db_path)?, &lib),
        Cmd::Report => report::run(&db::open_ro(db_path)?, &lib),
    }
}

fn library_dir(db_path: &Path, flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| std::env::var_os("ZOO_LIBRARY").map(PathBuf::from))
        .unwrap_or_else(|| db_path.parent().unwrap_or(Path::new("")).join("library"))
}

// ---------------------------------------------------------------------------------------------------------------
// Schema migration

const SCHEMA_PAPERS: &str = include_str!("../../sql/schema_papers.sql");

/// Statements of a schema file: `--` comments removed, split at `;`.
fn statements(sql: &str) -> Vec<String> {
    let no_comments: String = sql
        .lines()
        .map(|l| l.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    no_comments
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `ALTER TABLE t ADD COLUMN c ...` -> (t, c).
fn parse_add_column(stmt: &str) -> Option<(&str, &str)> {
    let mut w = stmt.split_whitespace();
    let (alter, table, t, add, col, name) = (w.next()?, w.next()?, w.next()?, w.next()?, w.next()?, w.next()?);
    (alter.eq_ignore_ascii_case("alter")
        && table.eq_ignore_ascii_case("table")
        && add.eq_ignore_ascii_case("add")
        && col.eq_ignore_ascii_case("column"))
    .then_some((t, name))
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut st = conn.prepare(&format!("select name from pragma_table_info('{table}')"))?;
    let names = st.query_map([], |r| r.get::<_, String>(0))?;
    for n in names {
        if n? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn migrate(conn: &Connection) -> Result<()> {
    let (mut applied, mut skipped) = (0, 0);
    for stmt in statements(SCHEMA_PAPERS) {
        if let Some((t, c)) = parse_add_column(&stmt)
            && has_column(conn, t, c)?
        {
            skipped += 1;
            continue;
        }
        conn.execute_batch(&stmt)
            .with_context(|| format!("schema_papers.sql: {stmt}"))?;
        applied += 1;
    }
    eprintln!("paper migrate: {applied} statements applied, {skipped} columns already there");
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// arXiv ids

fn is_month(yymm: &str) -> bool {
    matches!(yymm[2..4].parse::<u32>(), Ok(1..=12))
}

/// Reads an arXiv id at the start of `s`: `YYMM.NNNN[N]` or old style `archive[.XX]/YYMMNNN`. Returns the id without
/// version and the number of bytes consumed (version included).
fn id_prefix(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let end = if digits(0) == 4 && b.get(4) == Some(&b'.') {
        let n = digits(5);
        if !(4..=5).contains(&n) || !is_month(&s[..4]) {
            return None;
        }
        5 + n
    } else {
        let arch = b.iter().take_while(|c| c.is_ascii_lowercase() || **c == b'-').count();
        if arch < 2 {
            return None;
        }
        let mut i = arch;
        if b.get(i) == Some(&b'.')
            && b.get(i + 1..i + 3)
                .is_some_and(|x| x.iter().all(u8::is_ascii_uppercase))
        {
            i += 3;
        }
        if b.get(i) != Some(&b'/') || digits(i + 1) != 7 || !is_month(&s[i + 1..i + 5]) {
            return None;
        }
        i + 8
    };
    if b.get(end).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let id = s[..end].to_string();
    let mut used = end;
    if b.get(end) == Some(&b'v') {
        let n = digits(end + 1);
        if n > 0 {
            used = end + 1 + n;
        }
    }
    Some((id, used))
}

/// Normalises a user-given id: strips an `arXiv:` prefix, an arxiv.org abs/pdf URL, `.pdf` and the version.
/// `None` when it is not an arXiv id.
pub fn normalize_id(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    let lower = s.to_ascii_lowercase();
    for p in [
        "https://arxiv.org/abs/",
        "http://arxiv.org/abs/",
        "https://www.arxiv.org/abs/",
        "https://arxiv.org/pdf/",
        "http://arxiv.org/pdf/",
        "https://export.arxiv.org/abs/",
        "arxiv.org/abs/",
        "arxiv.org/pdf/",
        "arxiv:",
    ] {
        if lower.starts_with(p) {
            s = &s[p.len()..];
            break;
        }
    }
    let (id, used) = id_prefix(s)?;
    matches!(&s[used..], "" | ".pdf").then_some(id)
}

/// Every arXiv id mentioned in free text: `arxiv.org/abs/<id>`, `arxiv.org/pdf/<id>`, `arXiv:<id>`.
pub fn scan_ids(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase(); // same byte offsets as `text`
    let mut out = Vec::new();
    for marker in ["arxiv.org/abs/", "arxiv.org/pdf/", "arxiv:"] {
        for (at, _) in lower.match_indices(marker) {
            if let Some((id, _)) = text.get(at + marker.len()..).and_then(id_prefix) {
                out.push(id);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Library layout

/// `library/arxiv/<yymm>/<id>/`; old-style ids `hep-th/9901001` live in `arxiv/9901/hep-th_9901001`.
#[derive(Clone)]
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        let (yymm, name) = match id.split_once('/') {
            Some((arch, num)) => (num.get(..4).unwrap_or(num), format!("{arch}_{num}")),
            None => (id.get(..4).unwrap_or(id), id.to_string()),
        };
        self.root.join("arxiv").join(yymm).join(name)
    }

    /// Ids of every paper directory present.
    pub fn ids(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        let top = self.root.join("arxiv");
        if !top.is_dir() {
            return Ok(out);
        }
        for month in std::fs::read_dir(&top).with_context(|| format!("read {}", top.display()))? {
            let month = month?.path();
            if !month.is_dir() {
                continue;
            }
            for p in std::fs::read_dir(&month)? {
                let p = p?.path();
                if let Some(name) = p.file_name().and_then(|n| n.to_str())
                    && p.is_dir()
                {
                    out.push(name.replacen('_', "/", 1));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// True when a source tarball or PDF of any version is present.
    pub fn has_body(&self, id: &str) -> bool {
        let Ok(rd) = std::fs::read_dir(self.dir(id)) else {
            return false;
        };
        rd.flatten().any(|e| {
            let p = e.path();
            p.is_dir()
                && e.file_name().to_string_lossy().starts_with('v')
                && (p.join("source.tar.gz").exists() || p.join("paper.pdf").exists())
        })
    }
}

/// Minimum gap between requests to one host.
pub struct Throttle {
    gap: Duration,
    last: Option<Instant>,
}

impl Throttle {
    pub fn new(gap: Duration) -> Self {
        Self { gap, last: None }
    }

    pub fn wait(&mut self) {
        if let Some(t) = self.last {
            let since = t.elapsed();
            if since < self.gap {
                std::thread::sleep(self.gap - since);
            }
        }
        self.last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_every_spelling_of_an_arxiv_id() {
        let cases = [
            ("2611.20218", Some("2611.20218")),
            ("2611.20218v3", Some("2611.20218")),
            ("arXiv:2611.20218", Some("2611.20218")),
            ("ARXIV:2611.20218v2", Some("2611.20218")),
            ("https://arxiv.org/abs/2611.20218v1", Some("2611.20218")),
            ("https://arxiv.org/pdf/2611.20218v1.pdf", Some("2611.20218")),
            ("http://arxiv.org/pdf/2611.20218", Some("2611.20218")),
            ("1706.03762", Some("1706.03762")),
            ("hep-th/9901001", Some("hep-th/9901001")),
            ("arXiv:hep-th/9901001v2", Some("hep-th/9901001")),
            ("math.GT/0309136", Some("math.GT/0309136")),
            ("https://arxiv.org/abs/cond-mat/0102536v1", Some("cond-mat/0102536")),
            ("2613.12345", None), // month 13
            ("2611.2021", Some("2611.2021")),
            ("2611.202", None),
            ("2611.202189", None),
            ("10.1000/xyz", None),
            ("hello", None),
            ("", None),
        ];
        for (raw, want) in cases {
            assert_eq!(normalize_id(raw).as_deref(), want, "{raw}");
        }
    }

    #[test]
    fn scans_ids_out_of_free_text() {
        let t = "See arXiv:2402.14905v2, https://arxiv.org/abs/2411.04905, [pdf](https://arxiv.org/pdf/2409.12186.pdf), \
                 old arxiv.org/abs/hep-th/9901001. Not ids: 2402.14905 alone, arXiv:9999.99999 (month).";
        assert_eq!(
            scan_ids(t),
            ["2411.04905", "hep-th/9901001", "2409.12186", "2402.14905"]
        );
    }

    #[test]
    fn library_dirs_round_trip_for_new_and_old_ids() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let lib = Library::new(tmp.path().to_path_buf());
        assert!(lib.dir("2611.20218").ends_with("arxiv/2611/2611.20218"));
        assert!(lib.dir("hep-th/9901001").ends_with("arxiv/9901/hep-th_9901001"));
        for id in ["2611.20218", "hep-th/9901001"] {
            std::fs::create_dir_all(lib.dir(id))?;
        }
        assert_eq!(lib.ids()?, ["2611.20218", "hep-th/9901001"]);
        Ok(())
    }

    #[test]
    fn statement_splitter_ignores_comments_and_semicolons_in_them() {
        let s = statements("-- a; b\nCREATE TABLE t (a INTEGER); -- tail; more\nALTER TABLE t ADD COLUMN c TEXT;\n");
        assert_eq!(s, ["CREATE TABLE t (a INTEGER)", "ALTER TABLE t ADD COLUMN c TEXT"]);
        assert_eq!(parse_add_column(&s[1]), Some(("t", "c")));
        assert_eq!(parse_add_column(&s[0]), None);
    }
}
