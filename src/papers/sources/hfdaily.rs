//! `--source hf-daily`: huggingface.co/api/daily_papers, one request per day, back from `--since` (default 30 days).
//! The default page is 50 papers, so every request asks for `limit=100` (a busy day has about 60).

use anyhow::{Context, Result};
use serde_json::Value;

use super::util::{add_days, days_from_ymd};
use super::{Ctx, Opts, Store, Work};

const PAGE: usize = 100;

/// One daily-paper entry (the fields we keep).
#[derive(Debug, PartialEq)]
pub struct Daily {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    pub upvotes: Option<i64>,
    pub comments: Option<i64>,
    pub github_repo: Option<String>,
    pub github_stars: Option<i64>,
    pub published: Option<String>,
}

/// Entries of one day's response. Entries without an arXiv id are dropped.
pub fn parse(body: &str) -> Result<Vec<Daily>> {
    let v: Value = serde_json::from_str(body).context("daily_papers is not JSON")?;
    let items = v.as_array().context("daily_papers is not an array")?;
    let s = |x: &Value| x.as_str().map(str::to_string);
    let mut out = Vec::new();
    for it in items {
        let p = &it["paper"];
        let Some(id) = p["id"].as_str().and_then(super::super::normalize_id) else {
            continue;
        };
        out.push(Daily {
            id,
            title: s(&p["title"]).or_else(|| s(&it["title"])).unwrap_or_default(),
            summary: s(&p["summary"]).or_else(|| s(&it["summary"])),
            upvotes: p["upvotes"].as_i64(),
            comments: it["numComments"].as_i64(),
            github_repo: s(&p["githubRepo"]),
            github_stars: p["githubStars"].as_i64(),
            published: s(&p["publishedAt"]).map(|d| d.chars().take(10).collect()),
        });
    }
    Ok(out)
}

fn work(d: Daily, date: &str) -> Work {
    let mut w = Work::with_id("arxiv", &d.id);
    w.title = Some(d.title).filter(|t| !t.is_empty());
    w.abstract_text = d.summary;
    w.upvotes = d.upvotes;
    w.published = d.published;
    w.detail = Some(
        serde_json::json!({"date": date, "upvotes": d.upvotes, "comments": d.comments,
            "github": d.github_repo, "stars": d.github_stars})
        .to_string(),
    );
    w
}

pub fn run(ctx: &mut Ctx, store: &mut Store, opts: &Opts) -> Result<()> {
    let since = match &opts.since {
        Some(s) => s.clone(),
        None => add_days(&opts.today, -30).context("bad today")?,
    };
    let (first, last) = (
        days_from_ymd(&since).with_context(|| format!("--since {since}: want YYYY-MM-DD"))?,
        days_from_ymd(&opts.today).context("bad today")?,
    );
    let mut papers = 0;
    for day in first..=last {
        let date = super::ymd(day);
        let url = format!("https://huggingface.co/api/daily_papers?date={date}&limit={PAGE}");
        let body = match ctx.get("hf-daily", &format!("{date}.json"), &url, date == opts.today) {
            Ok(b) => b,
            // HF rate-limits anonymous clients (429 after retries): keep what was found, the next daily run asks again.
            Err(e) if format!("{e:#}").contains("429") => {
                eprintln!("paper discover: hf-daily {date}: rate limited (429), stopping; the next run retries");
                break;
            }
            Err(e) => return Err(e),
        };
        let Some(body) = body else { continue };
        let items = parse(&body).with_context(|| format!("hf-daily {date}"))?;
        if items.len() >= PAGE {
            eprintln!(
                "paper discover: hf-daily {date}: {} papers, the page may be truncated",
                items.len()
            );
        }
        for d in items {
            store.add(&work(d, &date))?;
            papers += 1;
        }
        if opts.limit.is_some_and(|n| papers >= n) {
            break;
        }
    }
    Ok(())
}
