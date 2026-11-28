//! Benchmark quality card: is a benchmark still worth reading? New report, no Python original.
//!
//! One score per model x benchmark = the best value over all clean rows (as `py/benchtable.py`); clean = no `dup_of`,
//! `mirror_of` or `qa_flag`, `value_pct` in 0..=100 (so Elo is skipped), overall subset, no `lmarena`. Noise is the median
//! max-min gap between sources for the same model (as `py/divergence.py`: per-source best, `paper_tables` split into
//! own/competitor, identical copies dropped). Metrics are pure functions on slices; `load` + `run` do the I/O.
//!
//! Usefulness score (0..100, only for sorting): geometric mean of coverage (ln n/8 over ln 10), headroom (100 - top-5 mean
//! over 50), signal-to-noise (/5) and recent spread (IQR/10), times a redundancy penalty up to 0.5 when rho goes 0.8 -> 1.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use clap::Args as ClapArgs;
use rusqlite::Connection;

use crate::db;

#[derive(ClapArgs)]
pub struct Args {
    /// Benchmark name (case-insensitive, optionally with version). Without it: one row per benchmark.
    pub name: Option<String>,
    /// JSON instead of text.
    #[arg(long)]
    pub json: bool,
    /// Skip benchmarks scored on fewer models (overview only).
    #[arg(long, default_value_t = 8)]
    pub min_models: usize,
}

const SMALL_PARAMS: f64 = 3.0e9;
const MIN_CORR_N: usize = 8;
const MIN_SMALL: usize = 5;
const TRAIN_ROLES: [&str; 6] = ["pretrain", "midtrain", "anneal", "sft", "preference", "rl"];

// ---------- pure statistics ----------

pub fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Population standard deviation.
pub fn std_dev(v: &[f64]) -> Option<f64> {
    let m = mean(v)?;
    Some((v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt())
}

fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    s
}

/// Quantile with linear interpolation (numpy default).
pub fn quantile(v: &[f64], q: f64) -> Option<f64> {
    let s = sorted(v);
    let last = s.len().checked_sub(1)?;
    let pos = q * last as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    Some(s[lo] + (s[hi] - s[lo]) * (pos - lo as f64))
}

pub fn median(v: &[f64]) -> Option<f64> {
    quantile(v, 0.5)
}

pub fn iqr(v: &[f64]) -> Option<f64> {
    Some(quantile(v, 0.75)? - quantile(v, 0.25)?)
}

/// Mean of the `k` largest values (all of them when fewer).
pub fn top_k_mean(v: &[f64], k: usize) -> Option<f64> {
    let mut s = sorted(v);
    s.reverse();
    s.truncate(k);
    mean(&s)
}

/// Ranks starting at 1, ties get the average rank.
fn ranks(v: &[f64]) -> Vec<f64> {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    idx.sort_by(|&a, &b| v[a].partial_cmp(&v[b]).unwrap_or(Ordering::Equal));
    let mut r = vec![0.0; v.len()];
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && v[idx[j + 1]] == v[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        for &k in &idx[i..=j] {
            r[k] = avg;
        }
        i = j + 1;
    }
    r
}

/// Spearman rank correlation; None for fewer than 3 pairs or a constant series.
pub fn spearman(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() < 3 {
        return None;
    }
    let (rx, ry) = (ranks(x), ranks(y));
    let (mx, my) = (mean(&rx)?, mean(&ry)?);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in rx.iter().zip(&ry) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx).powi(2);
        syy += (b - my).powi(2);
    }
    (sxx > 0.0 && syy > 0.0).then(|| sxy / (sxx * syy).sqrt())
}

/// `as_of` ("YYYY-MM-DD") minus one year, as a string comparable with ISO dates.
pub fn year_before(as_of: &str) -> String {
    let (y, rest) = as_of.split_at(4.min(as_of.len()));
    match y.parse::<i32>() {
        Ok(y) => {
            let rest = if rest == "-02-29" { "-02-28" } else { rest };
            format!("{:04}{rest}", y - 1)
        }
        Err(_) => as_of.to_string(),
    }
}

// ---------- model ----------

#[derive(Clone, Debug)]
pub struct Scored {
    pub model: i64,
    pub name: String,
    pub value: f64,
    pub release: Option<String>,
    pub params_active: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Corr {
    pub name: String,
    pub rho: f64,
    pub n: usize,
    pub partner_models: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Contam {
    Unknown(&'static str),
    /// `overlap` of the `with_data` scored models (of `scored`) trained on a dataset the benchmark is drawn from.
    Known {
        overlap: usize,
        with_data: usize,
        scored: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Small {
    pub n: usize,
    pub median: Option<f64>,
    pub std: Option<f64>,
    /// Some(true) when the spread among small models exceeds twice the noise (floor 1 pt).
    pub signal: Option<bool>,
}

/// A new best score: the model, its release date and value.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub date: String,
    pub value: f64,
    pub model: String,
}

/// Record-setting models in release order (models without a release date are skipped; ties keep the earlier one).
pub fn sota(scores: &[Scored]) -> Vec<Record> {
    let mut dated: Vec<(&str, &Scored)> = scores
        .iter()
        .filter_map(|s| s.release.as_deref().map(|d| (d, s)))
        .collect();
    dated.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.model.cmp(&b.1.model)));
    let mut best = f64::NEG_INFINITY;
    let mut out = Vec::new();
    for (d, s) in dated {
        if s.value > best {
            best = s.value;
            out.push(Record {
                date: d.to_string(),
                value: s.value,
                model: s.name.clone(),
            });
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Useful,
    Saturated,
    Noisy,
    Redundant,
    TooFew,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Useful => "useful",
            Kind::Saturated => "saturated",
            Kind::Noisy => "noisy",
            Kind::Redundant => "redundant",
            Kind::TooFew => "too few models",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Card {
    pub id: i64,
    pub name: String,
    pub category: Option<String>,
    pub n_models: usize,
    pub n_sources: usize,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub top1: f64,
    pub top5_mean: f64,
    /// Best score now minus best score among models released a year ago or earlier.
    pub top_moved: Option<f64>,
    pub n_recent: usize,
    pub recent_iqr: Option<f64>,
    pub recent_std: Option<f64>,
    pub top10_iqr: Option<f64>,
    pub top10_std: Option<f64>,
    pub noise: Option<f64>,
    pub n_noise: usize,
    pub snr: Option<f64>,
    pub corr: Vec<Corr>,
    pub small: Small,
    pub contam: Contam,
    /// State of the art over time: each model that beat every earlier release.
    pub sota: Vec<Record>,
    pub score: f64,
    pub verdict: Kind,
    pub reason: String,
}

/// Everything one benchmark needs, loaded or synthetic.
pub struct Input<'a> {
    pub id: i64,
    pub name: &'a str,
    pub category: Option<&'a str>,
    pub scores: &'a [Scored],
    /// Per model with >= 2 sources: max - min of the per-source best values.
    pub gaps: &'a [f64],
    pub n_sources: usize,
    pub corr: Vec<Corr>,
    pub contam: Contam,
}

pub fn build_card(inp: &Input, as_of: &str, min_models: usize) -> Option<Card> {
    let values: Vec<f64> = inp.scores.iter().map(|s| s.value).collect();
    let top1 = values.iter().cloned().fold(f64::NAN, f64::max);
    let top5_mean = top_k_mean(&values, 5)?;
    let cutoff = year_before(as_of);
    let dates: Vec<&str> = inp.scores.iter().filter_map(|s| s.release.as_deref()).collect();
    let old_top = inp
        .scores
        .iter()
        .filter(|s| s.release.as_deref().is_some_and(|d| d <= cutoff.as_str()))
        .map(|s| s.value)
        .fold(f64::NAN, f64::max);
    let recent: Vec<f64> = inp
        .scores
        .iter()
        .filter(|s| s.release.as_deref().is_some_and(|d| d > cutoff.as_str()))
        .map(|s| s.value)
        .collect();
    let mut top10 = sorted(&values);
    top10.reverse();
    top10.truncate(10);
    let recent_ok = recent.len() >= 5;
    let top10_ok = top10.len() >= 5;
    let noise = (inp.gaps.len() >= 5).then(|| median(inp.gaps)).flatten();
    let recent_iqr = recent_ok.then(|| iqr(&recent)).flatten();
    let snr = match (recent_iqr, noise) {
        (Some(s), Some(n)) if n > 0.0 => Some(s / n),
        _ => None,
    };
    let small_vals: Vec<f64> = inp
        .scores
        .iter()
        .filter(|s| s.params_active.is_some_and(|p| p <= SMALL_PARAMS))
        .map(|s| s.value)
        .collect();
    let small_std = (small_vals.len() >= MIN_SMALL).then(|| std_dev(&small_vals)).flatten();
    let small = Small {
        n: small_vals.len(),
        median: median(&small_vals),
        std: small_std,
        signal: small_std.map(|s| s > 2.0 * noise.unwrap_or(0.0).max(1.0)),
    };
    let mut card = Card {
        id: inp.id,
        name: inp.name.to_string(),
        category: inp.category.map(str::to_string),
        n_models: inp.scores.len(),
        n_sources: inp.n_sources,
        first_date: dates.iter().min().map(|d| d.to_string()),
        last_date: dates.iter().max().map(|d| d.to_string()),
        top1,
        top5_mean,
        top_moved: (!old_top.is_nan()).then_some(top1 - old_top),
        n_recent: recent.len(),
        recent_iqr,
        recent_std: recent_ok.then(|| std_dev(&recent)).flatten(),
        top10_iqr: top10_ok.then(|| iqr(&top10)).flatten(),
        top10_std: top10_ok.then(|| std_dev(&top10)).flatten(),
        noise,
        n_noise: inp.gaps.len(),
        snr,
        corr: inp.corr.clone(),
        small,
        contam: inp.contam.clone(),
        sota: sota(inp.scores),
        score: 0.0,
        verdict: Kind::Useful,
        reason: String::new(),
    };
    card.score = usefulness(&card);
    (card.verdict, card.reason) = verdict(&card, min_models);
    Some(card)
}

pub fn usefulness(c: &Card) -> f64 {
    let clamp = |x: f64| x.clamp(0.0, 1.0);
    let cov = clamp((c.n_models as f64 / 8.0).ln() / 10f64.ln());
    let headroom = clamp((100.0 - c.top5_mean) / 50.0);
    let snr = c.snr.map_or(0.5, |s| clamp(s / 5.0));
    let sep = c.recent_iqr.map_or(0.3, |s| clamp(s / 10.0));
    let rho = c.corr.first().map_or(0.0, |x| x.rho);
    let red = 1.0 - 0.5 * clamp((rho - 0.8) / 0.2);
    100.0 * (cov * headroom * snr * sep).powf(0.25) * red
}

pub fn verdict(c: &Card, min_models: usize) -> (Kind, String) {
    if c.n_models < min_models {
        return (Kind::TooFew, format!("{} models scored, need {min_models}", c.n_models));
    }
    let floor = c.noise.unwrap_or(0.0).max(1.5);
    if c.top5_mean >= 92.0 {
        return (Kind::Saturated, format!("top-5 mean {:.1} of 100", c.top5_mean));
    }
    if c.top5_mean >= 85.0 && c.top10_std.is_some_and(|s| s < floor) {
        return (
            Kind::Saturated,
            format!(
                "top-5 mean {:.1}, top-10 std {:.1} below {floor:.1}",
                c.top5_mean,
                c.top10_std.unwrap_or(0.0)
            ),
        );
    }
    if let Some(s) = c.snr.filter(|s| *s < 1.5) {
        return (
            Kind::Noisy,
            format!(
                "recent IQR {:.1} is {s:.1}x the source disagreement {:.1}",
                c.recent_iqr.unwrap_or(0.0),
                c.noise.unwrap_or(0.0)
            ),
        );
    }
    if let Some(n) = c.noise.filter(|n| *n >= 10.0) {
        return (Kind::Noisy, format!("sources disagree by {n:.1} pts (median)"));
    }
    if let Some(x) = c.corr.iter().find(|x| x.rho >= 0.95 && x.partner_models >= c.n_models) {
        return (
            Kind::Redundant,
            format!("rho {:.2} with {} over {} models", x.rho, x.name, x.n),
        );
    }
    let snr = c.snr.map_or("snr unknown".to_string(), |s| format!("snr {s:.1}"));
    (
        Kind::Useful,
        format!("top-5 {:.1}, recent IQR {}, {snr}", c.top5_mean, opt(c.recent_iqr)),
    )
}

/// Top `k` correlated other benchmarks (by rho, descending) over shared models, n >= `MIN_CORR_N`.
pub fn top_correlations(me: &HashMap<i64, f64>, others: &[(String, usize, &HashMap<i64, f64>)], k: usize) -> Vec<Corr> {
    let mut out = Vec::new();
    for (name, partner_models, o) in others {
        let mut shared: Vec<i64> = me.keys().filter(|m| o.contains_key(m)).copied().collect();
        if shared.len() < MIN_CORR_N {
            continue;
        }
        shared.sort_unstable();
        let x: Vec<f64> = shared.iter().map(|m| me[m]).collect();
        let y: Vec<f64> = shared.iter().map(|m| o[m]).collect();
        if let Some(rho) = spearman(&x, &y) {
            out.push(Corr {
                name: name.clone(),
                rho,
                n: shared.len(),
                partner_models: *partner_models,
            });
        }
    }
    out.sort_by(|a, b| {
        b.rho
            .partial_cmp(&a.rho)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    out.truncate(k);
    out
}

pub fn contamination(
    bench_datasets: Option<&HashSet<i64>>,
    scored: &[i64],
    model_train: &HashMap<i64, HashSet<i64>>,
) -> Contam {
    let Some(ds) = bench_datasets.filter(|d| !d.is_empty()) else {
        return Contam::Unknown("benchmark not linked to a dataset");
    };
    let with: Vec<&HashSet<i64>> = scored.iter().filter_map(|m| model_train.get(m)).collect();
    if with.is_empty() {
        return Contam::Unknown("no scored model lists training data");
    }
    let overlap = with.iter().filter(|t| t.iter().any(|d| ds.contains(d))).count();
    Contam::Known {
        overlap,
        with_data: with.len(),
        scored: scored.len(),
    }
}

// ---------- loading ----------

struct ModelInfo {
    name: String,
    release: Option<String>,
    params_active: Option<f64>,
}

struct BenchInfo {
    name: String,
    category: Option<String>,
}

#[derive(Default)]
struct BenchAgg {
    /// model -> source label -> best value
    by_model: HashMap<i64, HashMap<String, f64>>,
}

struct Data {
    today: String,
    models: HashMap<i64, ModelInfo>,
    benches: BTreeMap<i64, BenchInfo>,
    agg: BTreeMap<i64, BenchAgg>,
    bench_datasets: HashMap<i64, HashSet<i64>>,
    model_train: HashMap<i64, HashSet<i64>>,
}

impl BenchAgg {
    fn scores(&self, models: &HashMap<i64, ModelInfo>) -> Vec<Scored> {
        let mut v: Vec<Scored> = self
            .by_model
            .iter()
            .filter_map(|(m, srcs)| {
                let value = srcs.values().cloned().fold(f64::NAN, f64::max);
                let info = models.get(m)?;
                Some(Scored {
                    model: *m,
                    name: info.name.clone(),
                    value,
                    release: info.release.clone(),
                    params_active: info.params_active,
                })
            })
            .collect();
        v.sort_by_key(|s| s.model);
        v
    }

    fn gaps(&self) -> Vec<f64> {
        let mut g: Vec<f64> = self
            .by_model
            .values()
            .filter(|s| s.len() >= 2)
            .map(|s| {
                let hi = s.values().cloned().fold(f64::NAN, f64::max);
                let lo = s.values().cloned().fold(f64::NAN, f64::min);
                hi - lo
            })
            .filter(|d| *d > 0.05) // identical copies are one origin, not agreement
            .collect();
        g.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        g
    }

    fn n_sources(&self) -> usize {
        self.by_model
            .values()
            .flat_map(|s| s.keys())
            .collect::<HashSet<_>>()
            .len()
    }
}

fn load(conn: &Connection) -> Result<Data> {
    let today: String = conn.query_row("select date('now')", [], |r| r.get(0))?;
    let mut models = HashMap::new();
    let mut st = conn.prepare(
        "select id, coalesce(release_date, api_release_date, weights_release_date), params_active, coalesce(name, slug) from models",
    )?;
    for r in st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<f64>>(2)?,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (id, d, p, name) = r?;
        let release = d.map(|d| d.chars().take(10).collect());
        models.insert(
            id,
            ModelInfo {
                name,
                release,
                params_active: p,
            },
        );
    }
    let mut benches = BTreeMap::new();
    let mut st =
        conn.prepare("select id, name||coalesce(' '||version,''), category from benchmarks where merged_into is null")?;
    for r in st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (id, name, category) = r?;
        benches.insert(id, BenchInfo { name, category });
    }
    let mut agg: BTreeMap<i64, BenchAgg> = BTreeMap::new();
    let mut st = conn.prepare(
        "select e.benchmark_id, e.model_id, s.name, e.source_kind, e.value_pct
         from eval_results e join sources s on s.id=e.source_id join benchmarks b on b.id=e.benchmark_id
         where e.dup_of is null and e.mirror_of is null and e.qa_flag is null and e.value_pct between 0 and 100
           and s.name<>'lmarena' and b.merged_into is null and (e.subset is null or e.subset in ('','overall'))",
    )?;
    for r in st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, f64>(4)?,
        ))
    })? {
        let (b, m, src, kind, v) = r?;
        let label = if src == "paper_tables" {
            format!(
                "{src}:{}",
                if kind.as_deref() == Some("self_reported") {
                    "own"
                } else {
                    "competitor"
                }
            )
        } else {
            src
        };
        let slot = agg
            .entry(b)
            .or_default()
            .by_model
            .entry(m)
            .or_default()
            .entry(label)
            .or_insert(v);
        *slot = slot.max(v);
    }
    let mut bench_datasets: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut st = conn.prepare("select benchmark_id, dataset_id from benchmark_datasets")?;
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (b, d) = r?;
        bench_datasets.entry(b).or_default().insert(d);
    }
    let mut model_train: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut st = conn.prepare("select model_id, dataset_id, role from model_datasets")?;
    for r in st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
    })? {
        let (m, d, role) = r?;
        if TRAIN_ROLES.contains(&role.as_str()) {
            model_train.entry(m).or_default().insert(d);
        }
    }
    Ok(Data {
        today,
        models,
        benches,
        agg,
        bench_datasets,
        model_train,
    })
}

/// Cards for the given benchmark ids (all with at least `min_models` models when None). `as_of` overrides today.
fn cards(d: &Data, only: Option<i64>, min_models: usize, as_of: Option<&str>) -> Vec<Card> {
    let as_of = as_of.unwrap_or(&d.today);
    let maps: BTreeMap<i64, HashMap<i64, f64>> = d
        .agg
        .iter()
        .filter(|(b, a)| a.by_model.len() >= MIN_CORR_N && d.benches.contains_key(b))
        .map(|(b, a)| {
            let m = a.scores(&d.models).into_iter().map(|s| (s.model, s.value)).collect();
            (*b, m)
        })
        .collect();
    let mut out = Vec::new();
    for (id, a) in &d.agg {
        let Some(info) = d.benches.get(id) else { continue };
        if only.is_some_and(|o| o != *id) || (only.is_none() && a.by_model.len() < min_models) {
            continue;
        }
        let scores = a.scores(&d.models);
        let others: Vec<(String, usize, &HashMap<i64, f64>)> = maps
            .iter()
            .filter(|(b, _)| *b != id)
            .filter_map(|(b, m)| Some((d.benches.get(b)?.name.clone(), m.len(), m)))
            .collect();
        let corr = maps
            .get(id)
            .map(|me| top_correlations(me, &others, 3))
            .unwrap_or_default();
        let ids: Vec<i64> = scores.iter().map(|s| s.model).collect();
        let inp = Input {
            id: *id,
            name: &info.name,
            category: info.category.as_deref(),
            scores: &scores,
            gaps: &a.gaps(),
            n_sources: a.n_sources(),
            corr,
            contam: contamination(d.bench_datasets.get(id), &ids, &d.model_train),
        };
        out.extend(build_card(&inp, as_of, min_models));
    }
    out
}

/// Resolves a user-given name to benchmark ids (case-insensitive on `name` or `name version`); most-scored first.
fn resolve(conn: &Connection, d: &Data, name: &str) -> Result<Vec<i64>> {
    let mut st = conn.prepare(
        "select id from benchmarks where merged_into is null and (lower(name)=lower(?1) or lower(name||coalesce(' '||version,''))=lower(?1))",
    )?;
    let mut ids: Vec<i64> = st.query_map([name], |r| r.get(0))?.collect::<Result<_, _>>()?;
    ids.retain(|i| d.agg.contains_key(i));
    ids.sort_by_key(|i| std::cmp::Reverse(d.agg.get(i).map_or(0, |a| a.by_model.len())));
    Ok(ids)
}

// ---------- output ----------

fn opt(v: Option<f64>) -> String {
    v.map_or("-".to_string(), |x| format!("{x:.1}"))
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn jnum(v: Option<f64>) -> String {
    v.filter(|x| x.is_finite())
        .map_or("null".to_string(), |x| format!("{x}"))
}

fn jstr(v: &Option<String>) -> String {
    v.as_deref().map_or("null".to_string(), json_str)
}

pub fn card_json(c: &Card) -> String {
    let corr: Vec<String> = c
        .corr
        .iter()
        .map(|x| {
            format!(
                "{{\"name\":{},\"rho\":{},\"n\":{}}}",
                json_str(&x.name),
                jnum(Some(x.rho)),
                x.n
            )
        })
        .collect();
    let contam = match &c.contam {
        Contam::Unknown(why) => format!("{{\"status\":\"unknown\",\"why\":{}}}", json_str(why)),
        Contam::Known {
            overlap,
            with_data,
            scored,
        } => {
            format!(
                "{{\"status\":\"known\",\"overlap\":{overlap},\"with_training_data\":{with_data},\"scored\":{scored}}}"
            )
        }
    };
    let sota: Vec<String> = c
        .sota
        .iter()
        .map(|r| {
            format!(
                "{{\"date\":{},\"value\":{},\"model\":{}}}",
                json_str(&r.date),
                jnum(Some(r.value)),
                json_str(&r.model)
            )
        })
        .collect();
    format!(
        "{{\"id\":{},\"name\":{},\"category\":{},\"n_models\":{},\"n_sources\":{},\"first_date\":{},\"last_date\":{},\"top1\":{},\"top5_mean\":{},\"top_moved_12m\":{},\"n_recent\":{},\"recent_iqr\":{},\"recent_std\":{},\"top10_iqr\":{},\"top10_std\":{},\"noise\":{},\"n_noise\":{},\"snr\":{},\"correlated\":[{}],\"small_models\":{{\"n\":{},\"median\":{},\"std\":{},\"signal\":{}}},\"contamination\":{},\"sota\":[{}],\"score\":{},\"verdict\":{},\"reason\":{}}}",
        c.id,
        json_str(&c.name),
        jstr(&c.category),
        c.n_models,
        c.n_sources,
        jstr(&c.first_date),
        jstr(&c.last_date),
        jnum(Some(c.top1)),
        jnum(Some(c.top5_mean)),
        jnum(c.top_moved),
        c.n_recent,
        jnum(c.recent_iqr),
        jnum(c.recent_std),
        jnum(c.top10_iqr),
        jnum(c.top10_std),
        jnum(c.noise),
        c.n_noise,
        jnum(c.snr),
        corr.join(","),
        c.small.n,
        jnum(c.small.median),
        jnum(c.small.std),
        c.small.signal.map_or("null".to_string(), |s| s.to_string()),
        contam,
        sota.join(","),
        jnum(Some(c.score)),
        json_str(c.verdict.as_str()),
        json_str(&c.reason),
    )
}

pub fn overview_text(cards: &[Card]) -> String {
    let mut o = format!(
        "{:<38} {:<11} {:>4} {:>3} {:>5} {:>6} {:>5} {:>5} {:>5}  {:<14} {}\n",
        "benchmark", "category", "n", "src", "top5", "d12m", "IQR", "snr", "rho", "verdict", "score"
    );
    for c in cards {
        let name: String = c.name.chars().take(38).collect();
        let _ = writeln!(
            o,
            "{:<38} {:<11} {:>4} {:>3} {:>5.1} {:>6} {:>5} {:>5} {:>5}  {:<14} {:.0}",
            name,
            c.category
                .as_deref()
                .unwrap_or("-")
                .chars()
                .take(11)
                .collect::<String>(),
            c.n_models,
            c.n_sources,
            c.top5_mean,
            c.top_moved.map_or("-".to_string(), |x| format!("{x:+.1}")),
            opt(c.recent_iqr),
            opt(c.snr),
            c.corr.first().map_or("-".to_string(), |x| format!("{:.2}", x.rho)),
            c.verdict.as_str(),
            c.score,
        );
    }
    o
}

pub fn card_text(c: &Card, min_models: usize) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "{}  [{}]", c.name, c.category.as_deref().unwrap_or("no category"));
    let _ = writeln!(
        o,
        "verdict: {}: {}   (usefulness {:.0}/100)",
        c.verdict.as_str(),
        c.reason,
        c.score
    );
    let _ = writeln!(
        o,
        "coverage:    {} models, {} sources, releases {} .. {}{}",
        c.n_models,
        c.n_sources,
        c.first_date.as_deref().unwrap_or("?"),
        c.last_date.as_deref().unwrap_or("?"),
        if c.n_models < min_models {
            "  (below --min-models)"
        } else {
            ""
        }
    );
    let _ = writeln!(
        o,
        "saturation:  best {:.1}, top-5 mean {:.1}, headroom {:.1}; best moved {} in the last 12 months",
        c.top1,
        c.top5_mean,
        100.0 - c.top5_mean,
        c.top_moved
            .map_or("? (no model older than 12 months)".to_string(), |x| format!("{x:+.1}"))
    );
    let _ = writeln!(
        o,
        "separation:  recent ({} models) IQR {} std {};  top-10 IQR {} std {}",
        c.n_recent,
        opt(c.recent_iqr),
        opt(c.recent_std),
        opt(c.top10_iqr),
        opt(c.top10_std)
    );
    let _ = writeln!(
        o,
        "noise:       median source disagreement {} pts over {} models with >=2 sources; signal-to-noise {}",
        opt(c.noise),
        c.n_noise,
        opt(c.snr)
    );
    if c.corr.is_empty() {
        let _ = writeln!(o, "redundancy:  no other benchmark shares >= {MIN_CORR_N} models");
    }
    for (i, x) in c.corr.iter().enumerate() {
        let _ = writeln!(
            o,
            "{}  rho {:.2} with {} (n={}, it has {} models)",
            if i == 0 { "redundancy: " } else { "            " },
            x.rho,
            x.name,
            x.n,
            x.partner_models
        );
    }
    let _ = writeln!(
        o,
        "small (<=3B active): {} models{}",
        c.small.n,
        match (c.small.std, c.small.signal) {
            (Some(s), Some(sig)) => format!(
                ", median {}, std {s:.1}: {}",
                opt(c.small.median),
                if sig {
                    "separates them"
                } else {
                    "no clear separation (within noise)"
                }
            ),
            _ => format!(", too few (need {MIN_SMALL})"),
        }
    );
    let _ = writeln!(
        o,
        "contamination: {}",
        match &c.contam {
            Contam::Unknown(why) => format!("unknown ({why})"),
            Contam::Known {
                overlap,
                with_data,
                scored,
            } => format!(
                "{overlap} of {with_data} scored models with listed training data overlap the source dataset ({scored} scored)"
            ),
        }
    );
    o
}

#[allow(clippy::print_stdout)]
pub fn run(db_path: &Path, a: &Args) -> Result<()> {
    let conn = db::open_ro(db_path)?;
    let d = load(&conn).context("load benchmark data")?;
    if let Some(name) = &a.name {
        let ids = resolve(&conn, &d, name)?;
        let Some(&id) = ids.first() else {
            anyhow::bail!("no scored benchmark named {name:?}");
        };
        if ids.len() > 1 {
            eprintln!(
                "{name:?} matches {} benchmarks; showing the one with most models",
                ids.len()
            );
        }
        let cs = cards(&d, Some(id), a.min_models, None);
        let c = cs.first().with_context(|| format!("no scores for {name:?}"))?;
        println!(
            "{}",
            if a.json {
                card_json(c)
            } else {
                card_text(c, a.min_models)
            }
            .trim_end()
        );
    } else {
        let mut cs = cards(&d, None, a.min_models, None);
        cs.sort_by(|x, y| {
            y.score
                .partial_cmp(&x.score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| x.name.cmp(&y.name))
        });
        if a.json {
            let rows: Vec<String> = cs.iter().map(card_json).collect();
            println!("[{}]", rows.join(","));
        } else {
            print!("{}", overview_text(&cs));
        }
        eprintln!("{} benchmarks with >= {} models", cs.len(), a.min_models);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sc(model: i64, value: f64, release: &str, params: Option<f64>) -> Scored {
        Scored {
            model,
            name: format!("m{model}"),
            value,
            release: Some(release.to_string()),
            params_active: params,
        }
    }

    #[test]
    fn quantile_interpolates_like_numpy() {
        let v = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(quantile(&v, 0.25), Some(1.75));
        assert_eq!(median(&v), Some(2.5));
        assert_eq!(iqr(&v), Some(1.5));
        assert_eq!(quantile(&[], 0.5), None);
    }

    #[test]
    fn spearman_handles_monotone_reversed_ties_and_constants() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert!((spearman(&x, &[10.0, 20.0, 35.0, 80.0, 81.0]).unwrap() - 1.0).abs() < 1e-12);
        assert!((spearman(&x, &[5.0, 4.0, 3.0, 2.0, 1.0]).unwrap() + 1.0).abs() < 1e-12);
        // hand value with ties: ranks x=[1,2,3.5,3.5,5], y=[1,2,3,4,5] -> 0.9746794
        let r = spearman(&[1.0, 2.0, 3.0, 3.0, 5.0], &x).unwrap();
        assert!((r - 0.974_679_434).abs() < 1e-6, "{r}");
        assert_eq!(spearman(&x, &[7.0; 5]), None);
    }

    #[test]
    fn sota_keeps_only_record_setters_in_release_order() {
        let v = [
            sc(1, 50.0, "2024-03-01", None),
            sc(3, 60.0, "2024-05-01", None),
            sc(2, 40.0, "2024-04-01", None),
            sc(4, 60.0, "2024-06-01", None),
            sc(5, 65.0, "2024-07-01", None),
        ];
        let got: Vec<(String, f64)> = sota(&v).into_iter().map(|x| (x.model, x.value)).collect();
        assert_eq!(
            got,
            [
                ("m1".to_string(), 50.0),
                ("m3".to_string(), 60.0),
                ("m5".to_string(), 65.0)
            ]
        );
    }

    #[test]
    fn top_k_mean_takes_the_largest() {
        assert_eq!(top_k_mean(&[1.0, 9.0, 5.0, 7.0], 2), Some(8.0));
        assert_eq!(top_k_mean(&[4.0], 5), Some(4.0));
    }

    #[test]
    fn year_before_clamps_leap_day() {
        assert_eq!(year_before("2026-11-27"), "2025-11-27");
        assert_eq!(year_before("2028-02-29"), "2027-02-28");
    }

    fn input<'a>(scores: &'a [Scored], gaps: &'a [f64], corr: Vec<Corr>) -> Input<'a> {
        Input {
            id: 1,
            name: "B",
            category: None,
            scores,
            gaps,
            n_sources: 2,
            corr,
            contam: Contam::Unknown("test"),
        }
    }

    #[test]
    fn saturated_when_top_five_are_near_ceiling() {
        let s: Vec<Scored> = (0..12)
            .map(|i| sc(i, 90.0 + i as f64 * 0.8, "2026-06-01", None))
            .collect();
        let c = build_card(&input(&s, &[], vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.verdict, Kind::Saturated, "{}", c.reason);
        assert!(c.top5_mean > 92.0);
    }

    #[test]
    fn noisy_when_sources_disagree_more_than_models_differ() {
        let s: Vec<Scored> = (0..12)
            .map(|i| sc(i, 40.0 + i as f64 * 0.5, "2026-06-01", None))
            .collect();
        let gaps = [4.0; 10];
        let c = build_card(&input(&s, &gaps, vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.verdict, Kind::Noisy, "{}", c.reason);
        assert!(c.snr.unwrap() < 1.0);
    }

    #[test]
    fn redundant_when_a_bigger_benchmark_ranks_models_the_same() {
        let s: Vec<Scored> = (0..12)
            .map(|i| sc(i, 20.0 + i as f64 * 5.0, "2026-06-01", None))
            .collect();
        let corr = vec![Corr {
            name: "Other".into(),
            rho: 0.98,
            n: 12,
            partner_models: 40,
        }];
        let c = build_card(&input(&s, &[1.0; 10], corr), "2026-11-27", 8).unwrap();
        assert_eq!(c.verdict, Kind::Redundant, "{}", c.reason);
    }

    #[test]
    fn useful_when_spread_beats_noise_and_reports_movement() {
        let mut s: Vec<Scored> = (0..10)
            .map(|i| sc(i, 20.0 + i as f64 * 4.0, "2026-06-01", None))
            .collect();
        s.push(sc(99, 30.0, "2024-01-01", None));
        let c = build_card(&input(&s, &[1.0; 10], vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.verdict, Kind::Useful, "{}", c.reason);
        assert_eq!(c.n_recent, 10);
        assert_eq!(c.top_moved, Some(56.0 - 30.0));
        assert_eq!(c.first_date.as_deref(), Some("2024-01-01"));
        assert!(c.score > 0.0);
    }

    #[test]
    fn too_few_models_beats_every_other_verdict() {
        let s: Vec<Scored> = (0..3).map(|i| sc(i, 99.0, "2026-06-01", None)).collect();
        let c = build_card(&input(&s, &[], vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.verdict, Kind::TooFew);
    }

    #[test]
    fn small_model_signal_compares_spread_with_noise() {
        let s: Vec<Scored> = (0..8)
            .map(|i| sc(i, 10.0 + i as f64 * 6.0, "2026-06-01", Some(2.0e9)))
            .collect();
        let c = build_card(&input(&s, &[1.0; 10], vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.small.n, 8);
        assert_eq!(c.small.signal, Some(true));
        let flat: Vec<Scored> = (0..8)
            .map(|i| sc(i, 25.0 + (i % 2) as f64 * 0.2, "2026-06-01", Some(2.0e9)))
            .collect();
        let c = build_card(&input(&flat, &[1.0; 10], vec![]), "2026-11-27", 8).unwrap();
        assert_eq!(c.small.signal, Some(false));
    }

    #[test]
    fn correlations_need_eight_shared_models_and_sort_descending() {
        let me: HashMap<i64, f64> = (0..10).map(|i| (i, i as f64)).collect();
        let same: HashMap<i64, f64> = (0..10).map(|i| (i, i as f64 * 2.0)).collect();
        let rev: HashMap<i64, f64> = (0..10).map(|i| (i, -(i as f64))).collect();
        let few: HashMap<i64, f64> = (0..5).map(|i| (i, i as f64)).collect();
        let others = vec![
            ("rev".to_string(), 10, &rev),
            ("few".to_string(), 5, &few),
            ("same".to_string(), 10, &same),
        ];
        let c = top_correlations(&me, &others, 3);
        assert_eq!(c.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["same", "rev"]);
        assert!((c[0].rho - 1.0).abs() < 1e-12);
    }

    #[test]
    fn contamination_counts_overlap_or_says_unknown() {
        let ds: HashSet<i64> = [7].into();
        let train: HashMap<i64, HashSet<i64>> = [(1, [7, 8].into()), (2, [9].into())].into_iter().collect();
        assert_eq!(
            contamination(Some(&ds), &[1, 2, 3], &train),
            Contam::Known {
                overlap: 1,
                with_data: 2,
                scored: 3
            }
        );
        assert!(matches!(contamination(None, &[1], &train), Contam::Unknown(_)));
        assert!(matches!(contamination(Some(&ds), &[3], &train), Contam::Unknown(_)));
    }

    #[test]
    fn json_escapes_and_nulls_non_finite() {
        assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(jnum(Some(f64::NAN)), "null");
        assert_eq!(jnum(Some(1.5)), "1.5");
    }
}
