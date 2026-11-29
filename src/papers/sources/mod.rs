//! `zoo paper discover --source <name>`: external discovery sources. Each source writes its raw responses under
//! `library/_discovery/<source>/` (one file per request, named by its parameters), skips requests whose file exists
//! (except open-ended windows such as today), then inserts what it found into `papers` + `paper_ids` + `paper_sources`.
//!
//! Papers are deduplicated on any shared id (arxiv, doi, openalex, openreview, acl, url): two rows that turn out to be
//! one work are merged, never duplicated. Bulk-discovered papers get `fetch_tier = 'count_only'` unless they link to a
//! registry entity (`linked`).

mod arxiv;
mod hfcards;
mod hfdaily;
mod kaggle;
mod openalex;
mod store;
mod util;

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use clap::ValueEnum;

use super::{Library, Throttle};
use crate::{db, http};
pub use openalex::url as openalex_url;
pub use store::{Store, Work};
pub use util::{days_from_ymd, file_safe, today, ymd};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Source {
    /// DB and checked-in files (no network; the default).
    Local,
    /// huggingface.co/api/daily_papers, one request per day.
    HfDaily,
    /// arXiv API: new submissions in the AI categories, one window per day.
    Arxiv,
    /// OpenAlex: references and citations of the `linked` papers (computer science only).
    OpenalexRefs,
    /// OpenAlex: works of the top AI venues (seeds/paper_venues.csv).
    OpenalexVenues,
    /// arXiv ids found in model and dataset text already in the DB (no network).
    HfCards,
    /// Kaggle arXiv metadata dump (local zip): cs.* and stat.ML papers, no network.
    KaggleArxiv,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Local => "local",
            Source::HfDaily => "hf-daily",
            Source::Arxiv => "arxiv",
            Source::OpenalexRefs => "openalex-refs",
            Source::OpenalexVenues => "openalex-venues",
            Source::HfCards => "hf-cards",
            Source::KaggleArxiv => "kaggle-arxiv",
        }
    }
}

/// Run options shared by the sources.
pub struct Opts {
    pub since: Option<String>,
    pub limit: Option<usize>,
    /// Only venues whose name contains this text (openalex-venues).
    pub venue: Option<String>,
    pub today: String,
    /// Repository root (seeds/).
    pub root: PathBuf,
}

/// HTTP GET returning text, `None` on 404. A trait so tests run without network.
pub trait Fetcher {
    fn get(&mut self, url: &str) -> Result<Option<String>>;
}

/// The real network: one client, a minimum gap per host (arXiv 3 s, HF 1 s, OpenAlex 0.25 s).
pub struct Net {
    client: http::Client,
    gates: Vec<(&'static str, Throttle)>,
}

impl Net {
    pub fn new() -> Self {
        Self {
            client: http::Client::new(),
            gates: vec![
                ("arxiv.org", Throttle::new(Duration::from_secs(3))),
                ("huggingface.co", Throttle::new(Duration::from_secs(1))),
                ("openalex.org", Throttle::new(Duration::from_millis(250))),
            ],
        }
    }
}

impl Fetcher for Net {
    fn get(&mut self, url: &str) -> Result<Option<String>> {
        let host = url.split('/').nth(2).unwrap_or("");
        if let Some((_, gate)) = self.gates.iter_mut().find(|(h, _)| host.ends_with(h)) {
            gate.wait();
        }
        self.client.get_text_opt(url)
    }
}

/// What 404 is stored as, so the request is not repeated.
const MISSING: &str = "{\"missing\":true}\n";

/// Network use of one run.
#[derive(Default, Debug)]
pub struct Io {
    pub requests: usize,
    pub cached: usize,
    pub bytes: usize,
}

/// The raw-response cache in `library/_discovery/` plus the network behind it.
pub struct Ctx<'a> {
    dir: PathBuf,
    net: &'a mut dyn Fetcher,
    pub io: Io,
}

impl<'a> Ctx<'a> {
    pub fn new(lib_root: &Path, net: &'a mut dyn Fetcher) -> Self {
        Self {
            dir: lib_root.join("_discovery"),
            net,
            io: Io::default(),
        }
    }

    /// True when the raw file for this request is there (and so would not be fetched again).
    pub fn cached(&self, source: &str, name: &str) -> bool {
        self.dir.join(source).join(name).exists()
    }

    /// The response for `name`: from `_discovery/<source>/<name>` when present and not `volatile`, else fetched from
    /// `url` and written there. `None` for a 404.
    pub fn get(&mut self, source: &str, name: &str, url: &str, volatile: bool) -> Result<Option<String>> {
        let path = self.dir.join(source).join(name);
        if !volatile && let Ok(body) = std::fs::read_to_string(&path) {
            self.io.cached += 1;
            return Ok((body != MISSING).then_some(body));
        }
        self.io.requests += 1;
        let got = self.net.get(url)?;
        let body = got.as_deref().unwrap_or(MISSING);
        self.io.bytes += body.len();
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).with_context(|| format!("create {}", d.display()))?;
        }
        std::fs::write(&path, body).with_context(|| format!("write {}", path.display()))?;
        Ok(got)
    }
}

pub fn run(db_path: &Path, lib: &Library, source: Source, opts: &Opts) -> Result<()> {
    run_with(db_path, lib, source, opts, &mut Net::new())
}

pub fn run_with(db_path: &Path, lib: &Library, source: Source, opts: &Opts, net: &mut dyn Fetcher) -> Result<()> {
    if source == Source::KaggleArxiv {
        return kaggle::run(db_path, lib, opts);
    }
    let mut conn = db::open(db_path)?;
    let tx = conn.transaction()?;
    let mut ctx = Ctx::new(lib.root(), net);
    let mut store = Store::new(&tx, source.name(), &opts.today);
    // A failing request ends the source, but what was found before it is kept.
    let res = match source {
        Source::Local => Ok(()),
        Source::HfDaily => hfdaily::run(&mut ctx, &mut store, opts),
        Source::Arxiv => arxiv::run(&mut ctx, &mut store, lib, opts),
        Source::OpenalexRefs => openalex::run_refs(&mut ctx, &mut store, opts),
        Source::OpenalexVenues => openalex::run_venues(&mut ctx, &mut store, opts),
        Source::HfCards => hfcards::run(&mut store, opts),
        Source::KaggleArxiv => Ok(()),
    };
    let t = store.tally();
    tx.commit()?;
    eprintln!(
        "paper discover: {}: {} requests ({} cached, {} bytes); {} ids found, {} new papers ({} not on arXiv), {} merged duplicates, {} skipped",
        source.name(),
        ctx.io.requests,
        ctx.io.cached,
        ctx.io.bytes,
        t.found,
        t.created,
        t.created_non_arxiv,
        t.merged,
        t.skipped
    );
    res.with_context(|| format!("source {}", source.name()))
}

#[cfg(test)]
mod tests;
