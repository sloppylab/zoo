//! `--source arxiv`: arXiv API listing of new submissions in the AI categories, one `submittedDate` window per day
//! (default: the last 7 days), paginated with `start=`. The Atom of every page is kept; each entry is also written to the
//! paper's `meta/arxiv.xml` when absent, so `paper fetch` need not ask for it again.

use anyhow::{Context, Result};

use super::util::{add_days, days_from_ymd};
use super::{Ctx, Opts, Store, Work};
use crate::papers::Library;
use crate::papers::fetch::{ArxivMeta, parse_entry, split_entries, write_meta};

const CATEGORIES: [&str; 9] = [
    "cs.AI", "cs.LG", "cs.CL", "cs.CV", "stat.ML", "cs.NE", "cs.IR", "cs.RO", "cs.MA",
];
/// arXiv allows 2000 per page; a smaller page times out less often.
const PAGE: usize = 500;
/// Windows this recent (and today) are asked again.
const OPEN_DAYS: i64 = 4;

/// `opensearch:totalResults` of an Atom page.
pub fn total_results(feed: &str) -> Option<usize> {
    let a = feed.find("<opensearch:totalResults>")? + "<opensearch:totalResults>".len();
    feed[a..feed[a..].find('<')? + a].trim().parse().ok()
}

fn work(m: &ArxivMeta) -> Work {
    let mut w = Work::with_id("arxiv", &m.id);
    if let Some(d) = &m.doi {
        w.add_id("doi", d);
    }
    w.title = Some(m.title.clone()).filter(|t| !t.is_empty());
    w.abstract_text = Some(m.summary.clone()).filter(|t| !t.is_empty());
    w.published = m.published.clone();
    w.updated = m.updated.clone();
    w.version = Some(i64::from(m.version));
    w.year = m
        .published
        .as_deref()
        .and_then(|p| p.get(..4))
        .and_then(|y| y.parse().ok());
    w.primary_category = m.primary_category.clone();
    w.categories = serde_json::to_string(&m.categories).ok();
    w.venue = m.journal_ref.clone();
    w.detail = Some(m.categories.join(" "));
    w
}

fn query(day: &str) -> String {
    let d = day.replace('-', "");
    let cats: Vec<String> = CATEGORIES.iter().map(|c| format!("cat:{c}")).collect();
    format!(
        "search_query=({})+AND+submittedDate:%5B{d}0000+TO+{d}2359%5D&sortBy=submittedDate&sortOrder=ascending",
        cats.join("+OR+")
    )
}

pub fn run(ctx: &mut Ctx, store: &mut Store, lib: &Library, opts: &Opts) -> Result<()> {
    let since = match &opts.since {
        Some(s) => s.clone(),
        None => add_days(&opts.today, -7).context("bad today")?,
    };
    let (first, last) = (
        days_from_ymd(&since).with_context(|| format!("--since {since}: want YYYY-MM-DD"))?,
        days_from_ymd(&opts.today).context("bad today")?,
    );
    let mut entries = 0;
    'days: for day in first..=last {
        let date = super::ymd(day);
        let mut start = 0;
        loop {
            let url = format!(
                "https://export.arxiv.org/api/query?{}&start={start}&max_results={PAGE}",
                query(&date)
            );
            let name = format!("{date}_s{start}_n{PAGE}.xml");
            // The API lags the submission date by about 2 days (on 2026-11-28 the newest entry was from 11-25), so the
            // last days are open windows: their pages are asked again until they are 4 days old.
            let Some(feed) = ctx.get("arxiv", &name, &url, day > last - OPEN_DAYS)? else {
                break;
            };
            let total = total_results(&feed).with_context(|| format!("arxiv {name}: no totalResults"))?;
            let mut n = 0;
            for entry in split_entries(&feed) {
                let Ok(m) = parse_entry(entry) else { continue };
                n += 1;
                store.add(&work(&m))?;
                let meta = lib.dir(&m.id).join("meta/arxiv.xml");
                if !meta.exists() {
                    write_meta(&meta, format!("{entry}\n"))?;
                }
                entries += 1;
            }
            start += PAGE;
            if n == 0 || start >= total {
                break;
            }
            if opts.limit.is_some_and(|l| entries >= l) {
                break 'days;
            }
        }
        if opts.limit.is_some_and(|l| entries >= l) {
            break;
        }
    }
    Ok(())
}
