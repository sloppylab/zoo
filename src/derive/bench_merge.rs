//! Candidate benchmark merges for human review (PLAN 1.1). Read-only; new, no Python original.
//!
//! Two benchmarks (`merged_into IS NULL`) are candidates when their names normalise to the same key (lower-case
//! alphanumerics, organisation prefix such as `SWE-bench/` dropped, version kept) or when they rank the same models the
//! same way: >= 3 shared models, Spearman rho >= 0.9 and median absolute difference <= 2 points. The CSV on stdout is
//! reviewed by a human; accepted pairs go to `seeds/bench_merges.csv`, which `py/apply_bench_identity.py` applies.
//! One score per model x benchmark = best clean value (as `report bench`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::Connection;

use crate::db;
use crate::report::bench::{median, spearman};

const MIN_SHARED: usize = 3;
const MIN_RHO: f64 = 0.9;
const MAX_MEDIAN_DIFF: f64 = 2.0;

struct Bench {
    id: i64,
    label: String,
    key: String,
    /// (model id, best value_pct), sorted by model id
    scores: Vec<(i64, f64)>,
}

#[derive(Debug, PartialEq)]
struct Agreement {
    n_shared: usize,
    rho: Option<f64>,
    median_abs_diff: Option<f64>,
}

impl Agreement {
    fn agrees(&self) -> bool {
        self.n_shared >= MIN_SHARED
            && self.rho.is_some_and(|r| r >= MIN_RHO)
            && self.median_abs_diff.is_some_and(|d| d <= MAX_MEDIAN_DIFF)
    }
}

/// Lower-case alphanumerics of the part after an organisation prefix (`SWE-bench/`, `llamaindex/`: no spaces before the
/// slash, none after it; so `w/ tools` is not a prefix), plus the version. `<`, `>` and `+` count (`<128k` is not `>128k`).
pub fn name_key(name: &str, version: Option<&str>) -> String {
    let base = match name.split_once('/') {
        Some((org, rest)) if !org.contains(char::is_whitespace) && !org.contains('(') && !rest.starts_with(' ') => rest,
        _ => name,
    };
    let norm = |s: &str| -> String {
        s.chars()
            .flat_map(|c| match c {
                '<' => "lt".chars().collect::<Vec<_>>(),
                '>' => "gt".chars().collect(),
                '+' => "plus".chars().collect(),
                c if c.is_alphanumeric() => c.to_lowercase().collect(),
                _ => Vec::new(),
            })
            .collect()
    };
    format!("{}{}", norm(base), version.map(norm).unwrap_or_default())
}

fn agreement(a: &[(i64, f64)], b: &[(i64, f64)]) -> Agreement {
    let (mut i, mut j) = (0, 0);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(&b[j].0) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                x.push(a[i].1);
                y.push(b[j].1);
                i += 1;
                j += 1;
            }
        }
    }
    let diffs: Vec<f64> = x.iter().zip(&y).map(|(p, q)| (p - q).abs()).collect();
    Agreement {
        n_shared: x.len(),
        rho: spearman(&x, &y),
        median_abs_diff: median(&diffs),
    }
}

fn load(conn: &Connection) -> Result<Vec<Bench>> {
    let mut best: HashMap<(i64, i64), f64> = HashMap::new();
    let mut st = conn.prepare(
        "select e.benchmark_id, e.model_id, e.value_pct
         from eval_results e join benchmarks b on b.id=e.benchmark_id join sources s on s.id=e.source_id
         where e.dup_of is null and e.mirror_of is null and e.qa_flag is null and e.value_pct between 0 and 100
           and s.name<>'lmarena' and b.merged_into is null and (e.subset is null or e.subset in ('','overall'))",
    )?;
    for r in st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
    })? {
        let (b, m, v) = r?;
        best.entry((b, m)).and_modify(|x| *x = x.max(v)).or_insert(v);
    }
    let mut by_bench: HashMap<i64, Vec<(i64, f64)>> = HashMap::new();
    for ((b, m), v) in best {
        by_bench.entry(b).or_default().push((m, v));
    }
    let mut out = Vec::new();
    let mut st = conn
        .prepare("select id, name, version from benchmarks where merged_into is null and subset is null order by id")?;
    for r in st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (id, name, version) = r?;
        let mut scores = by_bench.remove(&id).unwrap_or_default();
        scores.sort_by_key(|s| s.0);
        let label = match &version {
            Some(v) if !v.is_empty() => format!("{name} {v}"),
            _ => name.clone(),
        };
        let key = name_key(&name, version.as_deref());
        out.push(Bench { id, label, key, scores });
    }
    Ok(out)
}

#[derive(Debug, PartialEq)]
struct Candidate {
    canon: usize,
    dup: usize,
    reason: &'static str,
    agreement: Agreement,
}

/// The larger benchmark (more scored models, then lower id) is the canonical one.
fn orient(b: &[Bench], x: usize, y: usize) -> (usize, usize) {
    let rank = |i: usize| (std::cmp::Reverse(b[i].scores.len()), b[i].id);
    if rank(x) <= rank(y) { (x, y) } else { (y, x) }
}

fn candidates(b: &[Bench]) -> Vec<Candidate> {
    let mut by_key: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, x) in b.iter().enumerate() {
        if !x.key.is_empty() {
            by_key.entry(&x.key).or_default().push(i);
        }
    }
    let mut named: BTreeSet<(usize, usize)> = BTreeSet::new();
    for group in by_key.values().filter(|g| g.len() > 1) {
        let canon = group.iter().copied().fold(group[0], |c, i| orient(b, c, i).0);
        for &i in group.iter().filter(|&&i| i != canon) {
            named.insert((canon, i));
        }
    }
    let mut out = Vec::new();
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    let with_scores: Vec<usize> = (0..b.len()).filter(|&i| b[i].scores.len() >= MIN_SHARED).collect();
    for (p, &x) in with_scores.iter().enumerate() {
        for &y in &with_scores[p + 1..] {
            let ag = agreement(&b[x].scores, &b[y].scores);
            if !ag.agrees() {
                continue;
            }
            let (canon, dup) = orient(b, x, y);
            let reason = if named.contains(&(canon, dup)) || named.contains(&(dup, canon)) {
                "name+score"
            } else {
                "score"
            };
            seen.insert((canon, dup));
            out.push(Candidate {
                canon,
                dup,
                reason,
                agreement: ag,
            });
        }
    }
    for &(canon, dup) in named
        .iter()
        .filter(|p| !seen.contains(p) && !seen.contains(&(p.1, p.0)))
    {
        out.push(Candidate {
            canon,
            dup,
            reason: "name",
            agreement: agreement(&b[canon].scores, &b[dup].scores),
        });
    }
    let rank = |c: &Candidate| match c.reason {
        "name+score" => 0,
        "name" => 1,
        _ => 2,
    };
    out.sort_by(|p, q| {
        rank(p)
            .cmp(&rank(q))
            .then(q.agreement.n_shared.cmp(&p.agreement.n_shared))
            .then(b[p.canon].id.cmp(&b[q.canon].id))
            .then(b[p.dup].id.cmp(&b[q.dup].id))
    });
    out
}

fn to_csv(b: &[Bench], cands: &[Candidate]) -> Result<String> {
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record([
        "canon_id",
        "canon_name",
        "dup_id",
        "dup_name",
        "reason",
        "n_shared",
        "rho",
        "median_abs_diff",
    ])?;
    let f = |v: Option<f64>| v.map(|x| format!("{x:.2}")).unwrap_or_default();
    for c in cands {
        w.write_record([
            b[c.canon].id.to_string(),
            b[c.canon].label.clone(),
            b[c.dup].id.to_string(),
            b[c.dup].label.clone(),
            c.reason.to_string(),
            c.agreement.n_shared.to_string(),
            f(c.agreement.rho),
            f(c.agreement.median_abs_diff),
        ])?;
    }
    let bytes = w.into_inner().context("flush csv")?;
    Ok(String::from_utf8(bytes)?)
}

#[allow(clippy::print_stdout)]
pub fn run(db_path: &Path) -> Result<()> {
    let conn = db::open_ro(db_path)?;
    let benches = load(&conn)?;
    let cands = candidates(&benches);
    eprintln!(
        "bench-merge-candidates: {} benchmarks, {} candidate pairs",
        benches.len(),
        cands.len()
    );
    print!("{}", to_csv(&benches, &cands)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_key_drops_org_prefix_punctuation_and_case() {
        assert_eq!(name_key("SWE-bench/SWE-bench_Verified", None), "swebenchverified");
        assert_eq!(name_key("swe bench verified", None), "swebenchverified");
        assert_eq!(name_key("GPQA-Diamond", None), name_key("GPQA Diamond", None));
        assert_ne!(name_key("MMLU", None), name_key("MMLU-Pro", None));
        assert_eq!(name_key("GPQA", Some("diamond")), "gpqadiamond");
        assert_ne!(
            name_key("HLE (w/ tools)", None),
            name_key("Chartography (w/ tools)", None)
        );
        assert_ne!(name_key("Graphwalks <128k", None), name_key("Graphwalks >128k", None));
    }

    #[test]
    fn agreement_needs_rank_and_level_to_match() {
        let a = [(1, 10.0), (2, 20.0), (3, 30.0), (4, 40.0)];
        let same = [(1, 11.0), (2, 21.0), (3, 29.0), (4, 41.0)];
        let shifted = [(1, 30.0), (2, 40.0), (3, 50.0), (4, 60.0)];
        assert!(agreement(&a, &same).agrees());
        let s = agreement(&a, &shifted);
        assert_eq!(s.n_shared, 4);
        assert!(!s.agrees()); // same ranking, 20 points apart: a harder test, not the same one
    }
}
