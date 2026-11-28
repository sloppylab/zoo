//! Head-to-head of two models on benchmarks: the one rule in `docs/rules/compare.md`.
//!
//! Replaces the benchmark part of `py/compare.py` (the arch/memory/price sections are not ported here).
//! Input is the view `v_eval_pick` (`sql/views/v_eval_pick.sql`, created as a TEMP view so a read-only DB works).
//! `compute` is pure (rows in, `Report` out); `load` + `run` do the I/O.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use clap::Args as ClapArgs;
use rusqlite::Connection;
use serde::Serialize;

use super::bench::{mean, quantile, std_dev};
use crate::db;

const VIEW_SQL: &str = include_str!("../../sql/views/v_eval_pick.sql");
const MIN_SD_MODELS: usize = 5;
const BOOTSTRAP_N: usize = 1000;
const BOOTSTRAP_SEED: u64 = 42;
const MIN_TIE: f64 = 0.5;

#[derive(ClapArgs)]
pub struct Args {
    /// Model slug A.
    pub a: String,
    /// Model slug B.
    pub b: String,
    /// Also count tier C (self-reported) rows.
    #[arg(long)]
    pub include_self_reported: bool,
    /// JSON instead of text.
    #[arg(long)]
    pub json: bool,
}

// ---------- input ----------

/// The condition tuple of compare.md section 1 (everything that makes two rows non-identical protocols).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cond {
    pub effort: String,
    pub checkpoint: Option<String>,
    pub variant: Option<String>,
    pub harness: Option<String>,
    pub n_shot: Option<String>,
    pub cot: Option<String>,
    pub tools: Option<String>,
}

/// One `v_eval_pick` row.
#[derive(Clone, Debug)]
pub struct Row {
    pub model_id: i64,
    pub bench_id: i64,
    pub subset: Option<String>,
    pub cond: Cond,
    pub value: f64,
    pub stderr: Option<f64>,
    pub tier: Option<String>,
    pub source_kind: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BenchInfo {
    pub name: String,
    pub version: Option<String>,
    pub category: Option<String>,
    pub higher_is_better: bool,
}

// ---------- output ----------

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wins {
    pub a: usize,
    pub b: usize,
    pub tie: usize,
}

#[derive(Serialize, Debug)]
pub struct Policy {
    pub include_self_reported: bool,
    pub effort: &'static str,
}

#[derive(Serialize, Debug)]
pub struct Overall {
    pub score: Option<f64>,
    pub ci95: Option<[f64; 2]>,
    pub winner: Option<String>,
    pub wins: Wins,
    /// families that count (same effort on both sides)
    pub n_comparable: usize,
    /// families listed but not counted: the efforts differ (e.g. max vs none), so the pair says nothing about the models
    pub n_excluded: usize,
}

#[derive(Serialize, Debug)]
pub struct CategoryOut {
    pub category: String,
    pub score: Option<f64>,
    pub n: usize,
    pub wins: Wins,
    pub n_excluded: usize,
}

#[derive(Serialize, Debug)]
pub struct SubsetOut {
    pub subset: Option<String>,
    pub a: f64,
    pub b: f64,
}

#[derive(Serialize, Debug)]
pub struct FamilyOut {
    pub bench_id: i64,
    pub name: String,
    /// benchmarks.version: Terminal-Bench 2.1 and 4.0 are different identities with the same name
    pub version: Option<String>,
    pub category: String,
    pub a: f64,
    pub b: f64,
    pub diff: f64,
    pub z: Option<f64>,
    pub matched: &'static str,
    pub effort_a: String,
    pub effort_b: String,
    pub subsets: Vec<SubsetOut>,
    pub source_a: Option<String>,
    pub source_b: Option<String>,
    // additions to the spec'd fields: the UI renders these instead of recomputing the tie rule.
    pub result: &'static str,
    pub sd: Option<f64>,
    /// false when effort_a != effort_b on any subset: shown, but not in wins, ties, category z or the CI
    pub counted: bool,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub a: String,
    pub b: String,
    pub policy: Policy,
    pub overall: Overall,
    pub categories: Vec<CategoryOut>,
    pub families: Vec<FamilyOut>,
}

// ---------- pairing (section 2) ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Matched {
    Exact,
    Effort,
    BestVsBest,
}

impl Matched {
    pub fn as_str(self) -> &'static str {
        match self {
            Matched::Exact => "exact",
            Matched::Effort => "effort",
            Matched::BestVsBest => "best_vs_best",
        }
    }
}

/// max > xhigh > high > default > medium > low > minimal > none.
pub fn effort_rank(e: &str) -> u8 {
    match e {
        "max" => 7,
        "xhigh" => 6,
        "high" => 5,
        "default" => 4,
        "medium" => 3,
        "low" => 2,
        "minimal" => 1,
        _ => 0,
    }
}

/// Better value wins; `hib` says which direction is better.
fn better(x: f64, y: f64, hib: bool) -> bool {
    if hib { x > y } else { x < y }
}

/// Highest effort rank; ties -> better value; then smaller cond (determinism).
fn best_effort<'a>(rows: &[&'a Row], hib: bool) -> Option<&'a Row> {
    let mut best: Option<&Row> = None;
    for r in rows {
        let take = match best {
            None => true,
            Some(b) => {
                let (rr, rb) = (effort_rank(&r.cond.effort), effort_rank(&b.cond.effort));
                rr > rb || (rr == rb && (better(r.value, b.value, hib) || (r.value == b.value && r.cond < b.cond)))
            }
        };
        if take {
            best = Some(r);
        }
    }
    best
}

fn n_shot_conflict(x: &Cond, y: &Cond) -> bool {
    matches!((&x.n_shot, &y.n_shot), (Some(p), Some(q)) if p != q)
}

/// Pairs the rows of two models for one (bench, subset).
pub fn pair_rows<'a>(a: &[&'a Row], b: &[&'a Row], hib: bool) -> Option<(&'a Row, &'a Row, Matched)> {
    // Among admissible pairs: highest effort rank first, then smallest conds, so the choice is deterministic.
    let pick = |ok: &dyn Fn(&Row, &Row) -> bool| -> Option<(&'a Row, &'a Row)> {
        let mut best: Option<(&Row, &Row)> = None;
        for x in a {
            for y in b {
                if !ok(x, y) {
                    continue;
                }
                let better_pair = match best {
                    None => true,
                    Some((bx, by)) => {
                        let (rn, ro) = (effort_rank(&x.cond.effort), effort_rank(&bx.cond.effort));
                        rn > ro || (rn == ro && (&x.cond, &y.cond) < (&bx.cond, &by.cond))
                    }
                };
                if better_pair {
                    best = Some((x, y));
                }
            }
        }
        best
    };
    if let Some((x, y)) = pick(&|x, y| x.cond == y.cond) {
        return Some((x, y, Matched::Exact));
    }
    if let Some((x, y)) = pick(&|x, y| x.cond.effort == y.cond.effort && !n_shot_conflict(&x.cond, &y.cond)) {
        return Some((x, y, Matched::Effort));
    }
    Some((best_effort(a, hib)?, best_effort(b, hib)?, Matched::BestVsBest))
}

// ---------- families (section 3) ----------

type SubsetPair<'a> = (Option<String>, &'a Row, &'a Row);

struct FamilyPair<'a> {
    subsets: Vec<SubsetPair<'a>>,
    matched: Matched,
}

fn by_subset<'a>(rows: &[&'a Row]) -> BTreeMap<Option<String>, Vec<&'a Row>> {
    let mut m: BTreeMap<Option<String>, Vec<&Row>> = BTreeMap::new();
    for r in rows {
        m.entry(r.subset.clone()).or_default().push(r);
    }
    m
}

/// The family of one benchmark identity for two models, or None when they share nothing.
fn pair_family<'a>(a: &[&'a Row], b: &[&'a Row], hib: bool) -> Option<FamilyPair<'a>> {
    let (sa, sb) = (by_subset(a), by_subset(b));
    let keys: Vec<Option<String>> = if sa.contains_key(&None) && sb.contains_key(&None) {
        vec![None]
    } else {
        sa.keys()
            .filter(|k| k.is_some() && sb.contains_key(*k))
            .cloned()
            .collect()
    };
    let mut subsets = Vec::new();
    let mut matched = Matched::Exact;
    for k in keys {
        let (x, y, m) = pair_rows(&sa[&k], &sb[&k], hib)?;
        matched = matched.max(m);
        subsets.push((k, x, y));
    }
    (!subsets.is_empty()).then_some(FamilyPair { subsets, matched })
}

/// One score per model for a benchmark identity (for the sd): per subset the best-effort row, the overall subset when
/// present, else the mean over subsets.
fn model_family_score(rows: &[&Row], hib: bool) -> Option<f64> {
    let subs = by_subset(rows);
    if let Some(r) = subs.get(&None) {
        return best_effort(r, hib).map(|r| r.value);
    }
    let vals: Vec<f64> = subs
        .values()
        .filter_map(|r| best_effort(r, hib))
        .map(|r| r.value)
        .collect();
    mean(&vals)
}

// ---------- aggregates (section 5) ----------

/// splitmix64: small, deterministic, good enough for a bootstrap.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Mean over categories of the mean z in each category. `items` = (category index, z).
pub fn balanced_score(items: &[(usize, f64)]) -> Option<f64> {
    let mut per: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    for (c, z) in items {
        per.entry(*c).or_default().push(*z);
    }
    let means: Vec<f64> = per.values().filter_map(|v| mean(v)).collect();
    mean(&means)
}

/// 95% percentile interval of the overall score, resampling families (1000 draws, seed 42).
pub fn bootstrap_ci(items: &[(usize, f64)]) -> Option<[f64; 2]> {
    if items.is_empty() {
        return None;
    }
    let mut rng = Rng(BOOTSTRAP_SEED);
    let mut scores = Vec::with_capacity(BOOTSTRAP_N);
    let mut sample = Vec::with_capacity(items.len());
    for _ in 0..BOOTSTRAP_N {
        sample.clear();
        for _ in 0..items.len() {
            sample.push(items[(rng.next() % items.len() as u64) as usize]);
        }
        scores.extend(balanced_score(&sample));
    }
    Some([quantile(&scores, 0.025)?, quantile(&scores, 0.975)?])
}

fn tally(w: &mut Wins, result: &str) {
    match result {
        "a" => w.a += 1,
        "b" => w.b += 1,
        _ => w.tie += 1,
    }
}

// ---------- the rule ----------

pub fn compute(
    rows: &[Row],
    benches: &HashMap<i64, BenchInfo>,
    (a_id, a_slug): (i64, &str),
    (b_id, b_slug): (i64, &str),
    include_self: bool,
) -> Report {
    let rows: Vec<&Row> = rows
        .iter()
        .filter(|r| include_self || r.tier.as_deref() != Some("C"))
        .collect();
    let mut per_bench: BTreeMap<i64, Vec<&Row>> = BTreeMap::new();
    for r in &rows {
        per_bench.entry(r.bench_id).or_default().push(r);
    }

    let mut cats: Vec<String> = Vec::new();
    let mut fams: Vec<(usize, FamilyOut)> = Vec::new();
    for (bench_id, brows) in &per_bench {
        let Some(info) = benches.get(bench_id) else { continue };
        let ra: Vec<&Row> = brows.iter().copied().filter(|r| r.model_id == a_id).collect();
        let rb: Vec<&Row> = brows.iter().copied().filter(|r| r.model_id == b_id).collect();
        if ra.is_empty() || rb.is_empty() {
            continue;
        }
        let Some(fp) = pair_family(&ra, &rb, info.higher_is_better) else {
            continue;
        };
        let n = fp.subsets.len() as f64;
        let va = fp.subsets.iter().map(|s| s.1.value).sum::<f64>() / n;
        let vb = fp.subsets.iter().map(|s| s.2.value).sum::<f64>() / n;
        let sea = fp.subsets.iter().map(|s| s.1.stderr.unwrap_or(0.0)).sum::<f64>() / n;
        let seb = fp.subsets.iter().map(|s| s.2.stderr.unwrap_or(0.0)).sum::<f64>() / n;
        let diff = (va - vb) * if info.higher_is_better { 1.0 } else { -1.0 };

        // sd of the family score across every model with a result
        let mut by_model: BTreeMap<i64, Vec<&Row>> = BTreeMap::new();
        for r in brows {
            by_model.entry(r.model_id).or_default().push(r);
        }
        let scores: Vec<f64> = by_model
            .values()
            .filter_map(|m| model_family_score(m, info.higher_is_better))
            .collect();
        let sd = if scores.len() >= MIN_SD_MODELS {
            std_dev(&scores).filter(|s| *s > 0.0)
        } else {
            None
        };

        let counted = fp.subsets.iter().all(|s| s.1.cond.effort == s.2.cond.effort);
        let result = if diff.abs() < MIN_TIE.max(sea + seb) {
            "tie"
        } else if diff > 0.0 {
            "a"
        } else {
            "b"
        };
        let joined = |pick: &dyn Fn(&SubsetPair) -> Option<String>| -> Option<String> {
            let set: BTreeSet<String> = fp.subsets.iter().filter_map(pick).collect();
            (!set.is_empty()).then(|| set.into_iter().collect::<Vec<_>>().join(","))
        };
        let eff = |pick: &dyn Fn(&SubsetPair) -> Option<String>| -> String {
            let set: BTreeSet<String> = fp.subsets.iter().filter_map(pick).collect();
            if set.len() == 1 {
                set.into_iter().next().unwrap_or_default()
            } else {
                "mixed".into()
            }
        };
        let category = info.category.clone().unwrap_or_else(|| "uncategorized".into());
        let ci = match cats.iter().position(|c| *c == category) {
            Some(i) => i,
            None => {
                cats.push(category.clone());
                cats.len() - 1
            }
        };
        fams.push((
            ci,
            FamilyOut {
                bench_id: *bench_id,
                name: info.name.clone(),
                version: info.version.clone(),
                category,
                a: va,
                b: vb,
                diff,
                z: sd.map(|s| diff / s),
                matched: fp.matched.as_str(),
                effort_a: eff(&|s| Some(s.1.cond.effort.clone())),
                effort_b: eff(&|s| Some(s.2.cond.effort.clone())),
                subsets: fp
                    .subsets
                    .iter()
                    .map(|(k, x, y)| SubsetOut {
                        subset: k.clone(),
                        a: x.value,
                        b: y.value,
                    })
                    .collect(),
                source_a: joined(&|s| s.1.source_kind.clone()),
                source_b: joined(&|s| s.2.source_kind.clone()),
                result,
                sd,
                counted,
            },
        ));
    }

    let mut overall_wins = Wins::default();
    let mut cat_out: Vec<CategoryOut> = Vec::new();
    for (ci, name) in cats.iter().enumerate() {
        let mut wins = Wins::default();
        let mut zs = Vec::new();
        let mut n = 0;
        let mut n_excluded = 0;
        for (c, f) in &fams {
            if *c == ci && !f.counted {
                n_excluded += 1;
            } else if *c == ci {
                tally(&mut wins, f.result);
                tally(&mut overall_wins, f.result);
                n += 1;
                zs.extend(f.z);
            }
        }
        cat_out.push(CategoryOut {
            category: name.clone(),
            score: mean(&zs),
            n,
            wins,
            n_excluded,
        });
    }
    cat_out.sort_by(|x, y| x.category.cmp(&y.category));
    let items: Vec<(usize, f64)> = fams
        .iter()
        .filter(|(_, f)| f.counted)
        .filter_map(|(c, f)| f.z.map(|z| (*c, z)))
        .collect();
    let score = balanced_score(&items);
    let ci95 = bootstrap_ci(&items);
    let winner = match (score, ci95) {
        (Some(_), Some([lo, _])) if lo > 0.0 => Some(a_slug.to_string()),
        (Some(_), Some([_, hi])) if hi < 0.0 => Some(b_slug.to_string()),
        _ => None,
    };
    let mut families: Vec<FamilyOut> = fams.into_iter().map(|(_, f)| f).collect();
    families.sort_by(|x, y| {
        let (zx, zy) = (x.z.map_or(-1.0, f64::abs), y.z.map_or(-1.0, f64::abs));
        zy.total_cmp(&zx).then_with(|| x.name.cmp(&y.name))
    });
    Report {
        a: a_slug.into(),
        b: b_slug.into(),
        policy: Policy {
            include_self_reported: include_self,
            effort: "match",
        },
        overall: Overall {
            score,
            ci95,
            winner,
            wins: overall_wins,
            n_comparable: families.iter().filter(|f| f.counted).count(),
            n_excluded: families.iter().filter(|f| !f.counted).count(),
        },
        categories: cat_out,
        families,
    }
}

// ---------- I/O ----------

pub fn load(conn: &Connection) -> Result<(Vec<Row>, HashMap<i64, BenchInfo>)> {
    let view = VIEW_SQL
        .replace(
            "DROP VIEW IF EXISTS v_eval_pick",
            "DROP VIEW IF EXISTS temp.v_eval_pick",
        )
        .replace("CREATE VIEW", "CREATE TEMP VIEW");
    conn.execute_batch(&view)
        .context("create v_eval_pick (needs benchmarks.merged_into: run py/apply_bench_identity.py first)")?;
    let mut st = conn.prepare(
        "SELECT model_id, bench_id, subset, effort, CAST(checkpoint AS TEXT), CAST(variant AS TEXT), CAST(harness AS TEXT),
                CAST(n_shot AS TEXT), CAST(cot AS TEXT), CAST(tools AS TEXT), value_pct, stderr, trust_tier, source_kind
         FROM v_eval_pick",
    )?;
    let rows = st
        .query_map([], |r| {
            Ok(Row {
                model_id: r.get(0)?,
                bench_id: r.get(1)?,
                subset: r.get(2)?,
                cond: Cond {
                    effort: r.get(3)?,
                    checkpoint: r.get(4)?,
                    variant: r.get(5)?,
                    harness: r.get(6)?,
                    n_shot: r.get(7)?,
                    cot: r.get(8)?,
                    tools: r.get(9)?,
                },
                value: r.get(10)?,
                stderr: r.get(11)?,
                tier: r.get(12)?,
                source_kind: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut st = conn.prepare("SELECT id, name, category, COALESCE(higher_is_better, 1), version FROM benchmarks")?;
    let benches = st
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                BenchInfo {
                    name: r.get(1)?,
                    category: r.get(2)?,
                    higher_is_better: r.get::<_, i64>(3)? != 0,
                    version: r.get(4)?,
                },
            ))
        })?
        .collect::<Result<HashMap<_, _>, _>>()?;
    Ok((rows, benches))
}

fn model_id(conn: &Connection, slug: &str) -> Result<i64> {
    conn.query_row("SELECT id FROM models WHERE slug = ?1", [slug], |r| r.get(0))
        .with_context(|| format!("no model with slug {slug:?}"))
}

/// Full pipeline on an open connection (used by `run` and the golden test).
pub fn report(conn: &Connection, a: &str, b: &str, include_self: bool) -> Result<Report> {
    if a == b {
        bail!("compare needs two different models");
    }
    let (ia, ib) = (model_id(conn, a)?, model_id(conn, b)?);
    let (rows, benches) = load(conn)?;
    Ok(compute(&rows, &benches, (ia, a), (ib, b), include_self))
}

pub fn run(db_path: &Path, args: &Args) -> Result<()> {
    let conn = db::open_ro(db_path)?;
    let rep = report(&conn, &args.a, &args.b, args.include_self_reported)?;
    #[allow(clippy::print_stdout)]
    {
        if args.json {
            println!("{}", serde_json::to_string(&rep)?);
        } else {
            print!("{}", text(&rep, 15));
        }
    }
    Ok(())
}

// ---------- text ----------

fn signed(v: f64) -> String {
    format!("{v:+.2}")
}

pub fn text(r: &Report, top: usize) -> String {
    let mut s = String::new();
    let o = &r.overall;
    let _ = writeln!(
        s,
        "{} vs {}   (self-reported {}, effort matching on)",
        r.a,
        r.b,
        if r.policy.include_self_reported {
            "included"
        } else {
            "excluded"
        }
    );
    match (o.score, o.ci95) {
        (Some(sc), Some([lo, hi])) => {
            let verdict = o
                .winner
                .as_ref()
                .map_or("no clear winner".to_string(), |w| format!("{w} ahead"));
            let _ = writeln!(
                s,
                "overall z-score {} (95% CI {} .. {}): {verdict}",
                signed(sc),
                signed(lo),
                signed(hi)
            );
        }
        _ => {
            let _ = writeln!(s, "overall: no comparable family with a z-score");
        }
    }
    let _ = writeln!(
        s,
        "wins {} {} / {} {} / ties {}   comparable families: {} (+{} effort-mismatched, not counted)\n",
        r.a, o.wins.a, r.b, o.wins.b, o.wins.tie, o.n_comparable, o.n_excluded
    );
    let _ = writeln!(
        s,
        "{:<22} {:>8} {:>4} {:>5} {:>5} {:>5}",
        "category", "z", "n", "A", "B", "tie"
    );
    for c in &r.categories {
        let z = c.score.map_or("-".to_string(), signed);
        let _ = writeln!(
            s,
            "{:<22} {:>8} {:>4} {:>5} {:>5} {:>5}",
            c.category, z, c.n, c.wins.a, c.wins.b, c.wins.tie
        );
    }
    let _ = writeln!(s, "\ntop families by |z| (positive = {} ahead)", r.a);
    let _ = writeln!(
        s,
        "{:<36} {:<12} {:>7} {:>7} {:>7} {:>6}  effort A vs B",
        "family", "category", "A", "B", "diff", "z"
    );
    for f in r.families.iter().take(top) {
        let flag = match (f.matched, f.counted) {
            (_, false) => "  [effort differs, not counted]".to_string(),
            ("exact", _) => String::new(),
            (m, _) => format!("  [{m}]"),
        };
        let _ = writeln!(
            s,
            "{:<36} {:<12} {:>7.2} {:>7.2} {:>7} {:>6}  {} vs {}{flag}",
            match &f.version {
                Some(v) => format!("{} {v}", f.name),
                None => f.name.clone(),
            }
            .chars()
            .take(36)
            .collect::<String>(),
            f.category.chars().take(12).collect::<String>(),
            f.a,
            f.b,
            signed(f.diff),
            f.z.map_or("-".to_string(), |z| format!("{z:+.2}")),
            f.effort_a,
            f.effort_b,
        );
    }
    s
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn cond(effort: &str) -> Cond {
        Cond {
            effort: effort.into(),
            checkpoint: None,
            variant: None,
            harness: None,
            n_shot: None,
            cot: None,
            tools: None,
        }
    }

    fn row(model: i64, bench: i64, subset: Option<&str>, effort: &str, v: f64) -> Row {
        Row {
            model_id: model,
            bench_id: bench,
            subset: subset.map(Into::into),
            cond: cond(effort),
            value: v,
            stderr: None,
            tier: Some("B".into()),
            source_kind: Some("leaderboard".into()),
        }
    }

    fn info(name: &str, cat: &str, hib: bool) -> BenchInfo {
        BenchInfo {
            name: name.into(),
            version: None,
            category: Some(cat.into()),
            higher_is_better: hib,
        }
    }

    fn refs(v: &[Row]) -> Vec<&Row> {
        v.iter().collect()
    }

    #[test]
    fn pairs_exact_condition_first_and_prefers_higher_effort() {
        let a = vec![row(1, 1, None, "high", 50.0), row(1, 1, None, "low", 40.0)];
        let b = vec![row(2, 1, None, "high", 45.0), row(2, 1, None, "low", 30.0)];
        let (x, y, m) = pair_rows(&refs(&a), &refs(&b), true).expect("pair");
        assert_eq!((x.value, y.value, m), (50.0, 45.0, Matched::Exact));
    }

    #[test]
    fn pairs_same_effort_when_other_fields_differ_but_not_across_n_shot() {
        let mut a0 = row(1, 1, None, "high", 50.0);
        a0.cond.n_shot = Some("5".into());
        let mut b0 = row(2, 1, None, "high", 45.0);
        b0.cond.n_shot = Some("0".into());
        // n_shot differs on both sides: effort pairing is refused, falls to best_vs_best
        let (_, _, m) = pair_rows(&[&a0], &[&b0], true).expect("pair");
        assert_eq!(m, Matched::BestVsBest);
        // harness differs, n_shot equal: effort match
        let mut a1 = row(1, 1, None, "high", 50.0);
        a1.cond.harness = Some("x".into());
        let b1 = row(2, 1, None, "high", 45.0);
        let (_, _, m) = pair_rows(&[&a1], &[&b1], true).expect("pair");
        assert_eq!(m, Matched::Effort);
        // n_shot null on one side is compatible
        let mut b2 = row(2, 1, None, "high", 45.0);
        b2.cond.n_shot = Some("5".into());
        let (_, _, m) = pair_rows(&[&a1], &[&b2], true).expect("pair");
        assert_eq!(m, Matched::Effort);
    }

    #[test]
    fn best_vs_best_uses_effort_rank_then_value() {
        let a = vec![row(1, 1, None, "max", 60.0), row(1, 1, None, "high", 70.0)];
        let b = vec![row(2, 1, None, "medium", 40.0), row(2, 1, None, "default", 35.0)];
        let (x, y, m) = pair_rows(&refs(&a), &refs(&b), true).expect("pair");
        assert_eq!(
            (x.cond.effort.as_str(), y.cond.effort.as_str(), m),
            ("max", "default", Matched::BestVsBest)
        );
        // same rank twice (two harnesses at default): the better value, in the direction of the metric
        let mut h = row(1, 1, None, "default", 10.0);
        h.cond.harness = Some("h".into());
        let a2 = vec![row(1, 1, None, "default", 20.0), h];
        let b2 = vec![row(2, 1, None, "low", 5.0)];
        assert_eq!(pair_rows(&refs(&a2), &refs(&b2), true).map(|p| p.0.value), Some(20.0));
        assert_eq!(pair_rows(&refs(&a2), &refs(&b2), false).map(|p| p.0.value), Some(10.0));
    }

    #[test]
    fn effort_mismatched_family_is_listed_but_not_counted() {
        let benches = HashMap::from([(1, info("B", "c", true)), (2, info("M", "c", true))]);
        let mut rows = six_models(1, 60.0, 40.0);
        rows.extend(six_models(2, 60.0, 40.0));
        rows[0].cond.effort = "max".into(); // bench 1: a=max, b=default
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(
            (r.families.len(), r.overall.n_comparable, r.overall.n_excluded),
            (2, 1, 1)
        );
        assert_eq!(r.overall.wins, Wins { a: 1, b: 0, tie: 0 });
        assert_eq!(r.categories[0].n_excluded, 1);
        assert!(r.families.iter().any(|f| !f.counted && f.matched == "best_vs_best"));
    }

    #[test]
    fn effort_rank_order_matches_the_spec() {
        let order = ["max", "xhigh", "high", "default", "medium", "low", "minimal", "none"];
        assert!(order.windows(2).all(|w| effort_rank(w[0]) > effort_rank(w[1])));
    }

    fn six_models(bench: i64, a: f64, b: f64) -> Vec<Row> {
        // A=1, B=2 plus four fillers 3..=6 so the sd is defined
        let mut v = vec![row(1, bench, None, "default", a), row(2, bench, None, "default", b)];
        for (i, x) in [10.0, 20.0, 30.0, 40.0].iter().enumerate() {
            v.push(row(3 + i as i64, bench, None, "default", *x));
        }
        v
    }

    #[test]
    fn subsets_roll_up_to_one_family_over_shared_subsets_only() {
        let rows = vec![
            row(1, 7, Some("chart"), "default", 20.0),
            row(1, 7, Some("table"), "default", 80.0),
            row(1, 7, Some("only_a"), "default", 0.0),
            row(2, 7, Some("chart"), "default", 40.0),
            row(2, 7, Some("table"), "default", 60.0),
        ];
        let benches = HashMap::from([(7, info("ParseBench", "multimodal", true))]);
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.families.len(), 1);
        let f = &r.families[0];
        assert_eq!((f.a, f.b, f.subsets.len()), (50.0, 50.0, 2));
        assert_eq!(f.z, None); // 2 models only: no sd
        assert_eq!(r.overall.wins, Wins { a: 0, b: 0, tie: 1 });
        assert_eq!(r.overall.score, None);
    }

    #[test]
    fn overall_subset_beats_subsets_and_disjoint_subsets_are_not_comparable() {
        let rows = vec![
            row(1, 7, None, "default", 70.0),
            row(1, 7, Some("x"), "default", 10.0),
            row(2, 7, None, "default", 60.0),
            row(2, 7, Some("x"), "default", 90.0),
            row(1, 8, Some("p"), "default", 1.0),
            row(2, 8, Some("q"), "default", 1.0),
        ];
        let benches = HashMap::from([(7, info("B7", "c", true)), (8, info("B8", "c", true))]);
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.families.len(), 1);
        assert_eq!((r.families[0].a, r.families[0].b), (70.0, 60.0));
        assert_eq!(r.families[0].subsets.len(), 1);
    }

    #[test]
    fn tie_rule_uses_half_point_floor_and_stderr_and_flips_for_lower_is_better() {
        let benches = HashMap::from([(1, info("hib", "c", true)), (2, info("lib", "c", false))]);
        // |diff| 0.4 < 0.5: tie
        let r = compute(&six_models(1, 50.4, 50.0), &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.families[0].result, "tie");
        // |diff| 1.0 but stderr sum 1.5: tie
        let mut rows = six_models(1, 51.0, 50.0);
        rows[0].stderr = Some(1.0);
        rows[1].stderr = Some(0.5);
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.families[0].result, "tie");
        // lower is better: a=10 < b=20 means a ahead, diff +10
        let r = compute(&six_models(2, 10.0, 20.0), &benches, (1, "a"), (2, "b"), false);
        assert_eq!((r.families[0].result, r.families[0].diff), ("a", 10.0));
    }

    #[test]
    fn z_uses_sd_over_all_models_and_needs_five() {
        let benches = HashMap::from([(1, info("B", "c", true))]);
        let rows = six_models(1, 60.0, 40.0);
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        let vals = [60.0, 40.0, 10.0, 20.0, 30.0, 40.0];
        let sd = std_dev(&vals).expect("sd");
        let z = r.families[0].z.expect("z");
        assert!((z - 20.0 / sd).abs() < 1e-12);
        // four models: no z, still a win
        let r = compute(&rows[..4], &benches, (1, "a"), (2, "b"), false);
        assert_eq!((r.families[0].z, r.families[0].result), (None, "a"));
    }

    #[test]
    fn tier_c_is_excluded_unless_asked() {
        let benches = HashMap::from([(1, info("B", "c", true))]);
        let mut rows = six_models(1, 60.0, 40.0);
        rows[0].tier = Some("C".into());
        assert_eq!(compute(&rows, &benches, (1, "a"), (2, "b"), false).families.len(), 0);
        assert_eq!(compute(&rows, &benches, (1, "a"), (2, "b"), true).families.len(), 1);
    }

    #[test]
    fn categories_weigh_equally_and_bootstrap_is_deterministic() {
        // 1 family in cat 0 (z=+3), 3 families in cat 1 (z=-1 each): balanced = (3 + -1)/2 = 1
        let items = [(0, 3.0), (1, -1.0), (1, -1.0), (1, -1.0)];
        assert_eq!(balanced_score(&items), Some(1.0));
        assert_eq!(bootstrap_ci(&items), bootstrap_ci(&items));
        let ci = bootstrap_ci(&[(0, 2.0), (0, 2.0), (0, 2.0)]).expect("ci");
        assert_eq!(ci, [2.0, 2.0]);
    }

    #[test]
    fn winner_is_named_only_when_the_interval_excludes_zero() {
        let mut rows = Vec::new();
        let mut benches = HashMap::new();
        for b in 0..12 {
            benches.insert(b, info(&format!("B{b}"), "c", true));
            rows.extend(six_models(b, 60.0 + b as f64, 40.0));
        }
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.overall.winner.as_deref(), Some("a"));
        // alternating signs: no clear winner
        let mut rows = Vec::new();
        for b in 0..12 {
            let (x, y) = if b % 2 == 0 { (60.0, 40.0) } else { (40.0, 60.0) };
            rows.extend(six_models(b, x, y));
        }
        let r = compute(&rows, &benches, (1, "a"), (2, "b"), false);
        assert_eq!(r.overall.winner, None);
    }
}
