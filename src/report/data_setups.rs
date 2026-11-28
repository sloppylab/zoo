//! `zoo report data --setups --json` (every published ablation setup with its full table) and `--gaps --json` (which
//! dataset pairs were never compared, and which comparison the lab should run first). New in Rust, no Python original.
//!
//! A *setup* = same paper, table, harness, model size and token budget (the fairness rule of `report data`). A *family*
//! lumps ablation labels of one lineage (`DCLM-Baseline (QC 10%)` is DCLM) so the gap matrix talks about datasets, not
//! about 24 DataDecide variants. Family weights encode relevance to the lab goal (beat Dolma 3 / SmolLM3 data).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use super::data::{is_aggregate, norm_bench};

/// One published ablation score with everything a setup page shows.
#[derive(Debug, Clone)]
pub struct SRow {
    pub dataset_id: Option<i64>,
    pub label: String,
    pub variant: String,
    pub paper: String,
    pub url: String,
    pub setup: String,
    pub harness: String,
    pub arch: String,
    pub params: Option<f64>,
    pub tokens: Option<f64>,
    pub bench: String,
    pub metric: String,
    pub n_shot: Option<i64>,
    pub value: f64,
}

pub type SetupKey = (String, String, String, Option<u64>, Option<u64>);

pub fn setup_key(r: &SRow) -> SetupKey {
    (
        r.paper.clone(),
        r.setup.clone(),
        r.harness.clone(),
        r.params.map(f64::to_bits),
        r.tokens.map(f64::to_bits),
    )
}

/// `1.4e9` -> `1p4b`, `412e6` -> `412m`.
fn size_slug(x: Option<f64>) -> String {
    let Some(x) = x else { return "x".into() };
    let (v, u) = if x >= 1e12 {
        (x / 1e12, "t")
    } else if x >= 1e9 {
        (x / 1e9, "b")
    } else {
        (x / 1e6, "m")
    };
    let s = if (v - v.round()).abs() < 0.05 {
        format!("{}", v.round())
    } else {
        format!("{v:.1}").replace('.', "p")
    };
    format!("{s}{u}")
}

fn slug(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let t: String = out.trim_end_matches('-').chars().take(max).collect();
    t.trim_end_matches('-').to_string()
}

/// Stable URL key of a setup: paper short name, table, model size, token budget.
pub fn setup_slug(k: &SetupKey) -> String {
    let short =
        k.0.split([':', '\u{2014}', '\u{2013}'])
            .next()
            .unwrap_or("")
            .split(" -- ")
            .next()
            .unwrap_or("");
    let parts = [
        slug(short, 24),
        slug(&k.1, 36),
        size_slug(k.3.map(f64::from_bits)),
        size_slug(k.4.map(f64::from_bits)),
    ];
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("-")
}

fn short_paper(p: &str) -> String {
    p.split([':', '\u{2014}', '\u{2013}'])
        .next()
        .unwrap_or(p)
        .split(" -- ")
        .next()
        .unwrap_or(p)
        .trim()
        .to_string()
}

fn scaled(r: &SRow) -> f64 {
    if r.metric.contains("fraction") {
        r.value * 100.0
    } else {
        r.value
    }
}

/// One benchmark column of a setup.
#[derive(Debug, Clone)]
pub struct Bench {
    pub disp: String,
    pub metric: String,
    pub n_shot: Option<i64>,
    pub aggregate: bool,
    pub lower_better: bool,
    pub n: usize,
    pub best: Vec<String>,
}

/// One dataset row of a setup (an ablation label).
#[derive(Debug, Clone)]
pub struct Ds {
    pub label: String,
    pub id: Option<i64>,
    pub variants: BTreeSet<String>,
    pub lumped: bool,
    pub values: Vec<Option<f64>>,
    pub ranks: Vec<Option<usize>>,
    pub mean_rank01: Option<f64>,
    pub wins: usize,
}

#[derive(Debug, Clone)]
pub struct Setup {
    pub key: String,
    pub paper: String,
    pub url: String,
    pub setup: String,
    pub harness: String,
    pub arch: String,
    pub params: Option<f64>,
    pub tokens: Option<f64>,
    pub n_rows: usize,
    pub benches: Vec<Bench>,
    pub datasets: Vec<Ds>,
    pub headline: Option<usize>,
}

#[derive(Default)]
struct DsAcc {
    id: Option<i64>,
    variants: BTreeSet<String>,
    cells: BTreeMap<usize, (f64, u32)>,
    multi: bool,
}

/// Competition ranks (ties share the best rank), 1 = best.
fn ranks_of(vals: &[(usize, f64)], lower_better: bool) -> BTreeMap<usize, usize> {
    let mut out = BTreeMap::new();
    for (i, v) in vals {
        let better = vals
            .iter()
            .filter(|(_, w)| if lower_better { *w < *v - 1e-9 } else { *w > *v + 1e-9 })
            .count();
        out.insert(*i, better + 1);
    }
    out
}

/// Group rows into setups with full per-benchmark tables. Setups with fewer than two datasets are dropped.
pub fn build_setups(rows: &[SRow]) -> Vec<Setup> {
    let mut by: BTreeMap<SetupKey, Vec<&SRow>> = BTreeMap::new();
    for r in rows {
        by.entry(setup_key(r)).or_default().push(r);
    }
    let mut out: Vec<Setup> = vec![];
    let mut used: BTreeMap<String, u32> = BTreeMap::new();
    for (k, rs) in by {
        let mut bidx: BTreeMap<(String, String, Option<i64>), usize> = BTreeMap::new();
        let mut benches: Vec<Bench> = vec![];
        let mut accs: BTreeMap<String, DsAcc> = BTreeMap::new();
        for r in &rs {
            let bk = (norm_bench(&r.bench), r.metric.clone(), r.n_shot);
            let bi = *bidx.entry(bk.clone()).or_insert_with(|| {
                benches.push(Bench {
                    disp: r.bench.clone(),
                    metric: r.metric.clone(),
                    n_shot: r.n_shot,
                    aggregate: is_aggregate(&r.bench),
                    lower_better: r.metric.contains("lower is better"),
                    n: 0,
                    best: vec![],
                });
                benches.len() - 1
            });
            let a = accs.entry(r.label.clone()).or_default();
            a.id = a.id.or(r.dataset_id);
            if !r.variant.is_empty() {
                a.variants.insert(r.variant.clone());
            }
            let c = a.cells.entry(bi).or_insert((0.0, 0));
            c.0 += scaled(r);
            c.1 += 1;
            if c.1 > 1 {
                a.multi = true;
            }
        }
        if accs.len() < 2 {
            continue;
        }
        let nb = benches.len();
        let mut datasets: Vec<Ds> = accs
            .into_iter()
            .map(|(label, a)| {
                let mut values = vec![None; nb];
                for (i, (s, n)) in &a.cells {
                    values[*i] = Some(s / f64::from(*n));
                }
                Ds {
                    label,
                    id: a.id,
                    variants: a.variants,
                    lumped: a.multi,
                    values,
                    ranks: vec![None; nb],
                    mean_rank01: None,
                    wins: 0,
                }
            })
            .collect();
        for (bi, b) in benches.iter_mut().enumerate() {
            let vals: Vec<(usize, f64)> = datasets
                .iter()
                .enumerate()
                .filter_map(|(i, d)| d.values[bi].map(|v| (i, v)))
                .collect();
            b.n = vals.len();
            for (i, rk) in ranks_of(&vals, b.lower_better) {
                datasets[i].ranks[bi] = Some(rk);
                if rk == 1 && vals.len() > 1 {
                    b.best.push(datasets[i].label.clone());
                }
            }
        }
        for d in &mut datasets {
            let mut rel = vec![];
            for (bi, b) in benches.iter().enumerate() {
                if b.aggregate || b.n < 2 {
                    continue;
                }
                if let Some(rk) = d.ranks[bi] {
                    rel.push((rk - 1) as f64 / (b.n - 1) as f64);
                    if rk == 1 {
                        d.wins += 1;
                    }
                }
            }
            if !rel.is_empty() {
                d.mean_rank01 = Some(rel.iter().sum::<f64>() / rel.len() as f64);
            }
        }
        // headline = the aggregate benchmark scored for most datasets, if any
        let headline = benches
            .iter()
            .enumerate()
            .filter(|(_, b)| b.aggregate && !b.lower_better && b.n >= 2)
            .max_by_key(|(i, b)| (b.n, std::cmp::Reverse(*i)))
            .map(|(i, _)| i);
        datasets.sort_by(|a, b| {
            let hv = |d: &Ds| headline.and_then(|h| d.values[h]);
            match (hv(a), hv(b)) {
                (Some(x), Some(y)) => y.total_cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.mean_rank01.unwrap_or(2.0).total_cmp(&b.mean_rank01.unwrap_or(2.0)),
            }
            .then_with(|| a.label.cmp(&b.label))
        });
        let mut key = setup_slug(&k);
        let n = used.entry(key.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            key = format!("{key}-{n}");
        }
        out.push(Setup {
            key,
            paper: k.0.clone(),
            url: rs
                .iter()
                .map(|r| r.url.clone())
                .find(|u| !u.is_empty())
                .unwrap_or_default(),
            setup: k.1.clone(),
            harness: k.2.clone(),
            arch: rs
                .iter()
                .map(|r| r.arch.clone())
                .find(|u| !u.is_empty())
                .unwrap_or_default(),
            params: k.3.map(f64::from_bits),
            tokens: k.4.map(f64::from_bits),
            n_rows: rs.len(),
            benches,
            datasets,
            headline,
        });
    }
    out
}

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

pub fn setups_json(setups: &[Setup]) -> Value {
    let items: Vec<Value> = setups
        .iter()
        .map(|s| {
            json!({
                "key": s.key, "paper": s.paper, "paper_short": short_paper(&s.paper), "url": s.url, "setup": s.setup,
                "harness": s.harness, "arch": s.arch, "params": s.params, "tokens": s.tokens,
                "datadecide": s.paper.contains("DataDecide"),
                "n_datasets": s.datasets.len(), "n_benchmarks": s.benches.len(), "n_rows": s.n_rows,
                "headline": s.headline,
                "benches": s.benches.iter().map(|b| json!({
                    "bench": b.disp, "metric": b.metric, "n_shot": b.n_shot, "aggregate": b.aggregate,
                    "lower_better": b.lower_better, "n": b.n, "best": b.best,
                })).collect::<Vec<_>>(),
                "datasets": s.datasets.iter().map(|d| json!({
                    "label": d.label, "id": d.id, "variants": d.variants, "lumped": d.lumped,
                    "mean_rank01": d.mean_rank01.map(r4), "wins": d.wins,
                    "values": d.values.iter().map(|v| v.map(r4)).collect::<Vec<_>>(),
                    "ranks": d.ranks,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "setups": items })
}

// ---------------------------------------------------------------- gaps

/// A dataset lineage. First matching entry wins, so order is meaningful.
struct Fam {
    key: &'static str,
    name: &'static str,
    weight: u32,
    domain: &'static str,
    pats: &'static [&'static str],
    why: &'static str,
}

const FAMS: &[Fam] = &[
    Fam {
        key: "dolma3",
        name: "Dolma 3",
        weight: 10,
        domain: "web",
        pats: &["dolma 3", "dolma3", "dolma-3", "dolmino", "longmino"],
        why: "lab target: the data to beat",
    },
    Fam {
        key: "smollm-corpus",
        name: "SmolLM-Corpus",
        weight: 10,
        domain: "web",
        pats: &["smollm-corpus", "smollm corpus", "cosmopedia", "python-edu"],
        why: "lab target: SmolLM3 data",
    },
    Fam {
        key: "sft",
        name: "SFT / chat data",
        weight: 1,
        domain: "sft",
        pats: &[
            "sft",
            "tulu",
            "smoltalk",
            "ultrachat",
            "openhermes",
            "magpie",
            "mammoth",
            "rlhflow",
        ],
        why: "post-training, not pretraining",
    },
    Fam {
        key: "math",
        name: "Math web data",
        weight: 2,
        domain: "math",
        pats: &["megamath", "finemath", "openwebmath", "infimm"],
        why: "math domain",
    },
    Fam {
        key: "code",
        name: "Code data",
        weight: 2,
        domain: "code",
        pats: &["stack-edu", "starcoder", "the stack"],
        why: "code domain",
    },
    Fam {
        key: "dclm",
        name: "DCLM",
        weight: 9,
        domain: "web",
        pats: &["dclm"],
        why: "best open web filter baseline",
    },
    Fam {
        key: "nemotron-cc",
        name: "Nemotron-CC",
        weight: 9,
        domain: "web",
        pats: &["nemotron-cc"],
        why: "strongest open long-horizon web data",
    },
    Fam {
        key: "fineweb2",
        name: "FineWeb2",
        weight: 8,
        domain: "web",
        pats: &["fineweb2", "fineweb-2"],
        why: "multilingual web pipeline",
    },
    Fam {
        key: "fineweb-edu",
        name: "FineWeb-Edu",
        weight: 9,
        domain: "web",
        pats: &["fineweb-edu", "fineweb edu"],
        why: "core of SmolLM3 and OLMo web data",
    },
    Fam {
        key: "fineweb",
        name: "FineWeb",
        weight: 7,
        domain: "web",
        pats: &["fineweb"],
        why: "reference open web corpus",
    },
    Fam {
        key: "dolma",
        name: "Dolma 1.x",
        weight: 6,
        domain: "web",
        pats: &["dolma"],
        why: "predecessor of Dolma 3",
    },
    Fam {
        key: "refinedweb",
        name: "RefinedWeb / Falcon",
        weight: 4,
        domain: "web",
        pats: &["refinedweb", "falcon"],
        why: "classic web baseline",
    },
    Fam {
        key: "common-pile",
        name: "Common Pile",
        weight: 4,
        domain: "web",
        pats: &["common pile", "comma"],
        why: "openly licensed text",
    },
];

/// Family of an ablation label: `(key, name, weight, domain, why)`. Unknown labels become their own family.
fn family(label: &str) -> (String, String, u32, &'static str, &'static str) {
    let l = label.to_lowercase();
    let hit = |f: &Fam| f.pats.iter().any(|p| l.contains(p));
    let mixture = l.contains(" + ") || l.contains(" / ") || l.ends_with(" mix") || l.contains(" mixture");
    for (i, f) in FAMS.iter().enumerate() {
        // mixtures of several datasets are their own family, except the lab's own targets and post-training data
        if i == 3 && mixture && !FAMS[..3].iter().any(hit) {
            let name = strip_paren(label);
            return (format!("l:{name}"), name, 2, "web", "a mixture of datasets");
        }
        if hit(f) {
            return (f.key.into(), f.name.into(), f.weight, f.domain, f.why);
        }
    }
    let name = strip_paren(label);
    (format!("l:{name}"), name, 2, "web", "")
}

fn strip_paren(s: &str) -> String {
    s.split(" (").next().unwrap_or(s).trim().to_string()
}

#[derive(Debug, Clone)]
pub struct RegDs {
    pub id: i64,
    pub name: String,
    pub kind: String,
}

struct FamInfo {
    key: String,
    name: String,
    weight: u32,
    domain: &'static str,
    why: &'static str,
    labels: BTreeSet<String>,
    ids: BTreeSet<i64>,
}

fn paper_set(setups: &[&Setup]) -> BTreeSet<String> {
    setups.iter().map(|s| s.paper.clone()).collect()
}

/// Which benchmark columns (norm, metric, n_shot) of a setup does family `f` have a score in?
fn fam_benches(s: &Setup, fam_of: &BTreeMap<String, String>, f: &str) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for d in &s.datasets {
        if fam_of.get(&d.label).is_some_and(|k| k == f) {
            for (i, v) in d.values.iter().enumerate() {
                if v.is_some() && !s.benches[i].lower_better {
                    out.insert(i);
                }
            }
        }
    }
    out
}

pub fn gaps_json(setups: &[Setup], reg: &[RegDs]) -> Value {
    // families from labels
    let mut fams: BTreeMap<String, FamInfo> = BTreeMap::new();
    let mut fam_of: BTreeMap<String, String> = BTreeMap::new();
    for s in setups {
        for d in &s.datasets {
            let (key, name, weight, domain, why) = family(&d.label);
            fam_of.insert(d.label.clone(), key.clone());
            let f = fams.entry(key.clone()).or_insert_with(|| FamInfo {
                key,
                name,
                weight,
                domain,
                why,
                labels: BTreeSet::new(),
                ids: BTreeSet::new(),
            });
            f.labels.insert(d.label.clone());
            if let Some(id) = d.id {
                f.ids.insert(id);
            }
        }
    }
    // table families always exist (the lab targets have no ablation row at all)
    for f in FAMS {
        fams.entry(f.key.into()).or_insert_with(|| FamInfo {
            key: f.key.into(),
            name: f.name.into(),
            weight: f.weight,
            domain: f.domain,
            why: f.why,
            labels: BTreeSet::new(),
            ids: BTreeSet::new(),
        });
    }
    // registry datasets of a known web family, by name (links for families without ablation rows)
    let mut reg_by_fam: BTreeMap<String, Vec<&RegDs>> = BTreeMap::new();
    for r in reg {
        let (key, ..) = family(&r.name);
        if FAMS.iter().any(|f| f.key == key && f.domain == "web") && r.kind.starts_with("pretrain") {
            reg_by_fam.entry(key).or_default().push(r);
        }
    }
    let web: Vec<&FamInfo> = fams.values().filter(|f| f.domain == "web").collect();
    let n_of = |k: &str| {
        setups
            .iter()
            .filter(|s| s.datasets.iter().any(|d| fam_of.get(&d.label).is_some_and(|x| x == k)))
            .count()
    };

    // shared setups per family pair
    type Pair = (usize, BTreeSet<String>);
    let mut shared: BTreeMap<(String, String), Pair> = BTreeMap::new();
    let mut by_fam_setups: BTreeMap<String, Vec<&Setup>> = BTreeMap::new();
    for s in setups {
        let present: BTreeSet<&String> = s.datasets.iter().filter_map(|d| fam_of.get(&d.label)).collect();
        for a in &present {
            by_fam_setups.entry((*a).clone()).or_default().push(s);
        }
        for a in &present {
            for b in &present {
                if a >= b {
                    continue;
                }
                let (fa, fb) = (fam_benches(s, &fam_of, a), fam_benches(s, &fam_of, b));
                if fa.intersection(&fb).next().is_some() {
                    let e = shared.entry(((*a).clone(), (*b).clone())).or_default();
                    e.0 += 1;
                    e.1.insert(s.paper.clone());
                }
            }
        }
    }
    let cell = |a: &str, b: &str| -> (usize, usize) {
        let k = if a < b {
            (a.to_string(), b.to_string())
        } else {
            (b.to_string(), a.to_string())
        };
        shared.get(&k).map_or((0, 0), |p| (p.0, p.1.len()))
    };

    // importance
    let important: Vec<&&FamInfo> = web.iter().filter(|f| f.weight >= 6).collect();
    let mut cols: Vec<&&FamInfo> = web.iter().filter(|f| f.weight >= 3).collect();
    cols.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then(n_of(&b.key).cmp(&n_of(&a.key)))
            .then(a.key.cmp(&b.key))
    });
    let mut rows_sorted = important.clone();
    rows_sorted.sort_by(|a, b| b.weight.cmp(&a.weight).then(a.key.cmp(&b.key)));

    // candidate setup for running a missing side: most important families already present, then fewest tokens
    let imp_keys: BTreeSet<&str> = important.iter().map(|f| f.key.as_str()).collect();
    let suggest = |a: &str, b: &str| -> Value {
        let mut best: Option<(&Setup, usize, Vec<String>)> = None;
        for s in setups {
            let present: BTreeSet<&String> = s.datasets.iter().filter_map(|d| fam_of.get(&d.label)).collect();
            let (ha, hb) = (present.iter().any(|k| *k == a), present.iter().any(|k| *k == b));
            if ha && hb {
                continue;
            }
            let anchor = ha || hb;
            let others: Vec<String> = present
                .iter()
                .filter(|k| imp_keys.contains(k.as_str()))
                .map(|k| (*k).clone())
                .collect();
            let costly = usize::from(s.tokens.is_some_and(|t| t > 1e11)) * 150;
            let score = (others.len() + usize::from(anchor) * 100).saturating_sub(costly);
            let better = best.as_ref().is_none_or(|(bs, bsc, _)| {
                score > *bsc || (score == *bsc && s.tokens.unwrap_or(f64::MAX) < bs.tokens.unwrap_or(f64::MAX))
            });
            if better {
                best = Some((s, score, others));
            }
        }
        match best {
            Some((s, _, others)) => {
                let needs: Vec<&str> = [a, b]
                    .into_iter()
                    .filter(|k| !by_fam_setups.get(*k).is_some_and(|v| v.iter().any(|x| x.key == s.key)))
                    .collect();
                json!({
                "key": s.key, "paper": short_paper(&s.paper), "setup": s.setup, "params": s.params, "tokens": s.tokens,
                "harness": s.harness, "important_present": others,
                "needs": needs,
                })
            }
            None => Value::Null,
        }
    };

    let fam_json = |f: &FamInfo| -> Value {
        let ids: Vec<i64> = if f.ids.is_empty() {
            let mut v: Vec<&RegDs> = reg_by_fam.get(&f.key).cloned().unwrap_or_default();
            v.sort_by_key(|r| (!r.name.to_lowercase().contains("mix"), r.name.len(), r.id));
            v.iter().map(|r| r.id).collect()
        } else {
            f.ids.iter().copied().collect()
        };
        let ps = by_fam_setups.get(&f.key).map(|v| paper_set(v)).unwrap_or_default();
        json!({
            "key": f.key, "name": f.name, "weight": f.weight, "important": f.weight >= 6, "domain": f.domain, "why": f.why,
            "labels": f.labels, "ids": ids, "setups": n_of(&f.key), "papers": ps.len(), "zero": n_of(&f.key) == 0,
        })
    };

    let matrix: Vec<Value> = rows_sorted
        .iter()
        .map(|a| {
            json!(
                cols.iter()
                    .map(|b| if a.key == b.key {
                        Value::Null
                    } else {
                        let (s, p) = cell(&a.key, &b.key);
                        json!({"setups": s, "papers": p})
                    })
                    .collect::<Vec<_>>()
            )
        })
        .collect();

    // ranked pairs: at least one side important, same (web) domain, never or barely compared
    let mut missing = vec![];
    let mut thin = vec![];
    for (i, a) in web.iter().enumerate() {
        for b in &web[i + 1..] {
            if (a.weight < 6 && b.weight < 6) || a.why == "a mixture of datasets" || b.why == "a mixture of datasets" {
                continue;
            }
            let (s, p) = cell(&a.key, &b.key);
            let w = a.weight * b.weight;
            let zero_side = n_of(&a.key) == 0 || n_of(&b.key) == 0;
            let item = |score: f64| {
                json!({
                    "a": a.key, "b": b.key, "a_name": a.name, "b_name": b.name, "score": score,
                    "shared_setups": s, "shared_papers": p, "no_ablation_side": zero_side,
                    "setups_a": n_of(&a.key), "setups_b": n_of(&b.key), "run_in": suggest(&a.key, &b.key),
                })
            };
            if s == 0 {
                missing.push(item(f64::from(w)));
            } else if p < 2 {
                thin.push(item(f64::from(w) * 0.3));
            }
        }
    }
    let by_score = |x: &Value, y: &Value| {
        let sc = |v: &Value| v["score"].as_f64().unwrap_or(0.0);
        let ns = |v: &Value| v["setups_a"].as_u64().unwrap_or(0) + v["setups_b"].as_u64().unwrap_or(0);
        sc(y)
            .total_cmp(&sc(x))
            .then(ns(y).cmp(&ns(x)))
            .then_with(|| x["a"].as_str().cmp(&y["a"].as_str()))
            .then_with(|| x["b"].as_str().cmp(&y["b"].as_str()))
    };
    missing.sort_by(by_score);
    thin.sort_by(by_score);
    thin.truncate(15);

    // registry datasets without any ablation row
    let linked: BTreeSet<i64> = fams.values().flat_map(|f| f.ids.iter().copied()).collect();
    let pre: Vec<&RegDs> = reg
        .iter()
        .filter(|r| r.kind.starts_with("pretrain") || r.kind.starts_with("midtrain"))
        .collect();
    let none: Vec<&&RegDs> = pre.iter().filter(|r| !linked.contains(&r.id)).collect();
    let none_important: Vec<Value> = none
        .iter()
        .filter(|r| {
            let (k, ..) = family(&r.name);
            let ln = r.name.to_lowercase();
            if !r.kind.starts_with("pretrain") || r.name.len() > 60 || ln.contains("math") || ln.contains("code") {
                return false;
            }
            FAMS.iter().any(|f| f.key == k && f.weight >= 6)
        })
        .map(|r| json!({"id": r.id, "name": r.name, "kind": r.kind}))
        .collect();

    json!({
        "families": web.iter().map(|f| fam_json(f)).collect::<Vec<_>>(),
        "matrix": { "rows": rows_sorted.iter().map(|f| &f.key).collect::<Vec<_>>(), "cols": cols.iter().map(|f| &f.key).collect::<Vec<_>>(), "cells": matrix },
        "missing": missing,
        "thin": thin,
        "zero_ablation": {
            "important": important.iter().filter(|f| n_of(&f.key) == 0).map(|f| &f.key).collect::<Vec<_>>(),
            "registry_pretrain_total": pre.len(), "registry_pretrain_without_ablation": none.len(),
            "registry_important_without_ablation": none_important,
        },
        "n_setups": setups.len(),
        "weights_note": "pair score = weight(a) x weight(b); weights 10 lab targets, 9 DCLM / FineWeb-Edu / Nemotron-CC, 8 FineWeb2, 7 FineWeb, 6 Dolma 1.x, 2 anything else",
    })
}

// ---------------------------------------------------------------- loading and entry point

fn load(conn: &Connection) -> Result<Vec<SRow>> {
    let mut st = conn.prepare(
        "select dataset_id, dataset_label, coalesce(variant,''), coalesce(paper,''), coalesce(url,''), coalesce(setup_ref,''),
                coalesce(harness,''), coalesce(arch,''), model_params, train_tokens, benchmark, coalesce(metric,''), n_shot, value
         from dataset_quality_evals where value is not null and benchmark is not null and dataset_label is not null
           and coalesce(paper,'') not like 'Tulu%' and coalesce(harness,'') not like '%post-training%'",
    )?;
    let rows = st.query_map([], |r| {
        Ok(SRow {
            dataset_id: r.get(0)?,
            label: r.get(1)?,
            variant: r.get(2)?,
            paper: r.get(3)?,
            url: r.get(4)?,
            setup: r.get(5)?,
            harness: r.get(6)?,
            arch: r.get(7)?,
            params: r.get(8)?,
            tokens: r.get(9)?,
            bench: r.get(10)?,
            metric: r.get(11)?,
            n_shot: r.get(12)?,
            value: r.get(13)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>()
        .context("read dataset_quality_evals")
}

fn registry(conn: &Connection) -> Result<Vec<RegDs>> {
    let mut st = conn.prepare("select id, name, coalesce(kind,'') from datasets")?;
    let rows = st.query_map([], |r| {
        Ok(RegDs {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>().context("read datasets")
}

#[allow(clippy::print_stdout)]
pub fn run(db: &Path, gaps: bool) -> Result<()> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open {} read-only", db.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    let setups = build_setups(&load(&conn)?);
    let j = if gaps {
        gaps_json(&setups, &registry(&conn)?)
    } else {
        setups_json(&setups)
    };
    println!("{}", serde_json::to_string(&j)?);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn row(label: &str, paper: &str, setup: &str, tokens: f64, bench: &str, v: f64) -> SRow {
        SRow {
            dataset_id: None,
            label: label.into(),
            variant: String::new(),
            paper: paper.into(),
            url: "u".into(),
            setup: setup.into(),
            harness: "h".into(),
            arch: "arch".into(),
            params: Some(1.4e9),
            tokens: Some(tokens),
            bench: bench.into(),
            metric: "acc".into(),
            n_shot: None,
            value: v,
        }
    }

    #[test]
    fn slug_is_stable_and_readable() {
        let r = row(
            "A",
            "DataComp-LM: In search of the next",
            "Table 33 (DCLM 400M-1x)",
            8.2e9,
            "X",
            1.0,
        );
        assert_eq!(
            setup_slug(&setup_key(&r)),
            "datacomp-lm-table-33-dclm-400m-1x-1p4b-8p2b"
        );
    }

    #[test]
    fn ranks_share_ties_and_lower_is_better_flips() {
        let v = [(0, 5.0), (1, 5.0), (2, 1.0)];
        let r = ranks_of(&v, false);
        assert_eq!((r[&0], r[&1], r[&2]), (1, 1, 3));
        let r = ranks_of(&v, true);
        assert_eq!((r[&0], r[&1], r[&2]), (2, 2, 1));
    }

    #[test]
    fn setup_table_has_best_per_bench_headline_and_averages_repeats() {
        let mut rows = vec![];
        for (l, x, y, core) in [("A", 5.0, 1.0, 10.0), ("B", 4.0, 2.0, 20.0), ("C", 3.0, 3.0, 15.0)] {
            rows.push(row(l, "P", "T1", 1e9, "X", x));
            rows.push(row(l, "P", "T1", 1e9, "Y", y));
            rows.push(row(l, "P", "T1", 1e9, "CORE", core));
        }
        rows.push(row("A", "P", "T1", 1e9, "X", 7.0)); // repeat: averaged, flagged
        rows.push(row("Solo", "Q", "T9", 1e9, "X", 1.0)); // one dataset only: dropped
        let s = build_setups(&rows);
        assert_eq!(s.len(), 1);
        let s = &s[0];
        assert_eq!(s.benches.len(), 3);
        assert_eq!(s.datasets[0].label, "B"); // headline CORE: B 20 > C 15 > A 10
        let a = s.datasets.iter().find(|d| d.label == "A").expect("A");
        assert_eq!(a.values[0], Some(6.0));
        assert!(a.lumped);
        assert_eq!(s.benches[0].best, vec!["A".to_string()]);
        assert_eq!(s.headline, Some(2));
        assert_eq!(a.wins, 1);
    }

    #[test]
    fn families_lump_variants_and_keep_mixtures_apart() {
        assert_eq!(family("DCLM-Baseline (QC 10%)").0, "dclm");
        assert_eq!(family("Dolma 3 Mix (6T)").0, "dolma3");
        assert_eq!(family("Dolma1.7 (no code)").0, "dolma");
        assert_eq!(family("FineWeb-Edu + DCLM mix").0, "l:FineWeb-Edu + DCLM mix");
        assert_eq!(
            family("DCLM-Baseline 25% / Dolma 75%").0,
            "l:DCLM-Baseline 25% / Dolma 75%"
        );
        assert_eq!(family("FineWeb-2-HQ French (MLP)").0, "fineweb2");
        assert_eq!(family("MagPie-Ultra+ + MathInstruct").0, "sft");
        assert_eq!(family("RedPajama").0, "l:RedPajama");
    }

    fn two_setups() -> Vec<Setup> {
        let mut rows = vec![];
        for (l, v) in [("DCLM-Baseline", 3.0), ("FineWeb-Edu", 2.0), ("C4", 1.0)] {
            rows.push(row(l, "P", "T1", 1e9, "X", v));
        }
        for (l, v) in [("DCLM-Baseline", 3.0), ("Falcon", 2.0)] {
            rows.push(row(l, "Q", "T2", 5e8, "X", v));
        }
        build_setups(&rows)
    }

    #[test]
    fn gaps_count_shared_setups_and_rank_zero_pairs_by_weight() {
        let g = gaps_json(&two_setups(), &[]);
        let cols: Vec<&str> = g["matrix"]["cols"]
            .as_array()
            .expect("cols")
            .iter()
            .map(|v| v.as_str().expect("s"))
            .collect();
        let rows: Vec<&str> = g["matrix"]["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|v| v.as_str().expect("s"))
            .collect();
        let (ri, ci) = (
            rows.iter().position(|k| *k == "dclm").expect("dclm"),
            cols.iter().position(|k| *k == "fineweb-edu").expect("fwe"),
        );
        assert_eq!(g["matrix"]["cells"][ri][ci]["setups"], 1);
        let ci2 = cols.iter().position(|k| *k == "nemotron-cc").expect("nem");
        assert_eq!(g["matrix"]["cells"][ri][ci2]["setups"], 0);
        // Dolma 3 x SmolLM-Corpus (10 x 10) leads the missing list; neither has an ablation
        let top = &g["missing"][0];
        assert_eq!(
            (top["a"].as_str(), top["b"].as_str()),
            (Some("dolma3"), Some("smollm-corpus"))
        );
        assert_eq!(top["no_ablation_side"], true);
        // FineWeb-Edu x Falcon never share a setup
        assert!(
            g["missing"]
                .as_array()
                .expect("m")
                .iter()
                .any(|m| m["a"] == "fineweb-edu" && m["b"] == "refinedweb")
        );
        // DCLM x FineWeb-Edu has one shared setup / paper: thin, not missing
        assert!(
            g["thin"]
                .as_array()
                .expect("t")
                .iter()
                .any(|m| m["a"] == "dclm" && m["b"] == "fineweb-edu")
        );
        assert!(
            !g["missing"]
                .as_array()
                .expect("m")
                .iter()
                .any(|m| m["a"] == "dclm" && m["b"] == "fineweb-edu")
        );
        let z: Vec<&str> = g["zero_ablation"]["important"]
            .as_array()
            .expect("z")
            .iter()
            .map(|v| v.as_str().expect("s"))
            .collect();
        assert!(z.contains(&"dolma3") && z.contains(&"smollm-corpus") && !z.contains(&"dclm"));
    }

    #[test]
    fn run_in_suggests_the_setup_that_already_holds_one_side() {
        let g = gaps_json(&two_setups(), &[]);
        let m = g["missing"]
            .as_array()
            .expect("m")
            .iter()
            .find(|m| m["a"] == "fineweb-edu" && m["b"] == "refinedweb")
            .expect("pair");
        // setup Q has Falcon (and DCLM), setup P has FineWeb-Edu (and DCLM): either anchors one side; both are valid
        assert!(m["run_in"]["key"].is_string());
        assert!(m["run_in"]["needs"].as_array().expect("needs").len() == 1);
    }

    #[test]
    fn registry_datasets_link_families_without_rows() {
        let reg = vec![
            RegDs {
                id: 196,
                name: "Dolma 3 Mix (6T, 7B mix)".into(),
                kind: "pretrain".into(),
            },
            RegDs {
                id: 194,
                name: "Dolma 3 Pool".into(),
                kind: "pretrain".into(),
            },
            RegDs {
                id: 7,
                name: "Tulu stuff".into(),
                kind: "sft".into(),
            },
        ];
        let g = gaps_json(&two_setups(), &reg);
        let f = g["families"]
            .as_array()
            .expect("f")
            .iter()
            .find(|f| f["key"] == "dolma3")
            .expect("dolma3");
        assert_eq!(f["ids"][0], 196); // a "mix" first, then shortest name
        assert_eq!(
            g["zero_ablation"]["registry_important_without_ablation"]
                .as_array()
                .expect("a")
                .len(),
            2
        );
    }
}
