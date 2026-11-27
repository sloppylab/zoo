//! `zoo report data`: which pretraining dataset wins, from PUBLISHED data ablations (`dataset_quality_evals`).
//! New in Rust, no Python original.
//!
//! Post-training (SFT) setups (Tulu 3 paper, SmolLM2 post-training harness) are excluded: they rank SFT mixtures, not pretraining data.
//!
//! Rule: scores are only ever ranked inside one group = same paper, same setup table, same proxy size, same token budget,
//! same benchmark, same metric and shot count. Rankings are then aggregated across groups (win rates, average rank,
//! Bradley-Terry). Raw scores from different groups are never compared; only deltas to the group mean are.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};

/// One published ablation score.
#[derive(Debug, Clone)]
pub struct Row {
    pub dataset_id: Option<i64>,
    pub label: String,
    pub paper: String,
    pub setup: String,
    pub params: Option<f64>,
    pub tokens: Option<f64>,
    pub bench: String,
    pub metric: String,
    pub n_shot: Option<i64>,
    pub value: f64,
}

/// Comparability key. Floats are stored as bits so the key is `Ord`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupKey {
    pub paper: String,
    pub setup: String,
    pub params: Option<u64>,
    pub tokens: Option<u64>,
    pub bench: String,
    pub metric: String,
    pub n_shot: Option<i64>,
}

/// A dataset (by printed label) with its score in one group, on a 0-100 scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    pub value: f64,
}

/// Lower-case alphanumerics, with the known spelling aliases of one benchmark folded together.
pub fn norm_bench(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    match s.as_str() {
        "siqa" => "socialiqa".into(),
        _ => s,
    }
}

/// Aggregates mix the single benchmarks, so they stay out of the head-to-head totals (double counting).
pub fn is_aggregate(bench: &str) -> bool {
    let b = bench.to_lowercase();
    ["aggregate", "average", "avg", "macro", "core", "extended"]
        .iter()
        .any(|k| b.contains(k))
}

/// The group a row belongs to; `None` when the row cannot be ranked (lower-is-better metric).
pub fn group_key(r: &Row) -> Option<GroupKey> {
    if r.metric.contains("lower is better") {
        return None;
    }
    Some(GroupKey {
        paper: r.paper.clone(),
        setup: r.setup.clone(),
        params: r.params.map(f64::to_bits),
        tokens: r.tokens.map(f64::to_bits),
        bench: norm_bench(&r.bench),
        metric: r.metric.clone(),
        n_shot: r.n_shot,
    })
}

/// Fractions printed as 0..1 are moved to percent so deltas of one benchmark share a scale.
fn scaled(r: &Row) -> f64 {
    if r.metric.contains("fraction") {
        r.value * 100.0
    } else {
        r.value
    }
}

/// Groups rows by `group_key`; a label repeated inside a group is averaged. Groups with < 2 datasets are dropped.
pub fn build_groups(rows: &[Row]) -> BTreeMap<GroupKey, Vec<Entry>> {
    let mut acc: BTreeMap<GroupKey, BTreeMap<String, (f64, u32)>> = BTreeMap::new();
    for r in rows {
        let Some(k) = group_key(r) else { continue };
        let e = acc.entry(k).or_default().entry(r.label.clone()).or_insert((0.0, 0));
        e.0 += scaled(r);
        e.1 += 1;
    }
    acc.into_iter()
        .filter(|(_, m)| m.len() >= 2)
        .map(|(k, m)| {
            let v = m
                .into_iter()
                .map(|(label, (s, n))| Entry {
                    label,
                    value: s / f64::from(n),
                })
                .collect();
            (k, v)
        })
        .collect()
}

/// Ranks with ties averaged (1-based, best first): `(label, value, rank)` sorted best first.
pub fn rank_group(entries: &[Entry]) -> Vec<(String, f64, f64)> {
    let mut v: Vec<&Entry> = entries.iter().collect();
    v.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.label.cmp(&b.label)));
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1].value == v[i].value {
            j += 1;
        }
        let rank = (i + j) as f64 / 2.0 + 1.0;
        for e in &v[i..=j] {
            out.push((e.label.clone(), e.value, rank));
        }
        i = j + 1;
    }
    out
}

/// Pairwise results: `(a, b) -> (wins of a over b, comparisons)`; a tie is half a win each. Both orders are stored.
pub type Pairs = BTreeMap<(String, String), (f64, u32)>;

pub fn pair_stats<'a>(groups: impl IntoIterator<Item = &'a Vec<Entry>>) -> Pairs {
    let mut p = Pairs::new();
    for g in groups {
        for (i, a) in g.iter().enumerate() {
            for b in &g[i + 1..] {
                let w = match a.value.total_cmp(&b.value) {
                    std::cmp::Ordering::Greater => 1.0,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Less => 0.0,
                };
                let x = p.entry((a.label.clone(), b.label.clone())).or_insert((0.0, 0));
                x.0 += w;
                x.1 += 1;
                let y = p.entry((b.label.clone(), a.label.clone())).or_insert((0.0, 0));
                y.0 += 1.0 - w;
                y.1 += 1;
            }
        }
    }
    p
}

/// Per dataset: mean normalised rank (1 = always best, 0 = always worst) over its groups, and the group count.
pub fn mean_rank_score<'a>(groups: impl IntoIterator<Item = &'a Vec<Entry>>) -> BTreeMap<String, (f64, u32)> {
    let mut acc: BTreeMap<String, (f64, u32)> = BTreeMap::new();
    for g in groups {
        let n = g.len() as f64;
        for (label, _, rank) in rank_group(g) {
            let e = acc.entry(label).or_insert((0.0, 0));
            e.0 += 1.0 - (rank - 1.0) / (n - 1.0);
            e.1 += 1;
        }
    }
    acc.into_iter().map(|(k, (s, n))| (k, (s / f64::from(n), n))).collect()
}

/// Bradley-Terry log-strengths by minorise-maximise, with one virtual opponent of strength 1 that each dataset
/// draws against once (keeps disconnected or unbeaten datasets finite). Mean log-strength is 0.
pub fn bradley_terry(pairs: &Pairs) -> BTreeMap<String, f64> {
    let names: BTreeSet<&String> = pairs.keys().map(|(a, _)| a).collect();
    let mut p: BTreeMap<&String, f64> = names.iter().map(|n| (*n, 1.0)).collect();
    for _ in 0..500 {
        let mut next = BTreeMap::new();
        for &a in &names {
            let mut wins = 0.5;
            let mut den = 1.0 / (p[a] + 1.0);
            for ((x, y), (w, n)) in pairs.range((a.clone(), String::new())..) {
                if x != a {
                    break;
                }
                wins += w;
                den += f64::from(*n) / (p[a] + p[y]);
            }
            next.insert(a, wins / den);
        }
        let g = (next.values().map(|v| v.ln()).sum::<f64>() / next.len().max(1) as f64).exp();
        p = next.into_iter().map(|(k, v)| (k, v / g)).collect();
    }
    p.into_iter().map(|(k, v)| (k.clone(), v.ln())).collect()
}

pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    })
}

/// Per benchmark and dataset: the deltas to the group mean, one per group the dataset is in.
pub fn bench_deltas(groups: &BTreeMap<GroupKey, Vec<Entry>>) -> BTreeMap<String, BTreeMap<String, Vec<f64>>> {
    let mut out: BTreeMap<String, BTreeMap<String, Vec<f64>>> = BTreeMap::new();
    for (k, g) in groups {
        let mean = g.iter().map(|e| e.value).sum::<f64>() / g.len() as f64;
        for e in g {
            out.entry(k.bench.clone())
                .or_default()
                .entry(e.label.clone())
                .or_default()
                .push(e.value - mean);
        }
    }
    out
}

/// Least squares `y = a + b*x`; `None` with < 2 points or no spread in x.
pub fn linfit(xs: &[f64], ys: &[f64]) -> Option<(f64, f64)> {
    let n = xs.len() as f64;
    if xs.len() < 2 {
        return None;
    }
    let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let b = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / sxx;
    Some((my - b * mx, b))
}

// ---------------------------------------------------------------- loading

fn load_rows(conn: &Connection) -> Result<Vec<Row>> {
    let mut st = conn.prepare(
        "select dataset_id, dataset_label, coalesce(paper,''), coalesce(setup_ref,''), model_params, train_tokens,
                benchmark, coalesce(metric,''), n_shot, value
         from dataset_quality_evals where value is not null and benchmark is not null and dataset_label is not null
           and coalesce(paper,'') not like 'Tulu%' and coalesce(harness,'') not like '%post-training%'",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Row {
            dataset_id: r.get(0)?,
            label: r.get(1)?,
            paper: r.get(2)?,
            setup: r.get(3)?,
            params: r.get(4)?,
            tokens: r.get(5)?,
            bench: r.get(6)?,
            metric: r.get(7)?,
            n_shot: r.get(8)?,
            value: r.get(9)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>()
        .context("read dataset_quality_evals")
}

fn bench_categories(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut st = conn.prepare("select name, category from benchmarks where category is not null order by id desc")?;
    let mut m = HashMap::new();
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (n, c) = r?;
        m.insert(norm_bench(&n), c);
    }
    Ok(m)
}

fn display_names(rows: &[Row]) -> HashMap<String, String> {
    rows.iter().fold(HashMap::new(), |mut m, r| {
        m.entry(norm_bench(&r.bench)).or_insert_with(|| r.bench.clone());
        m
    })
}

fn paper_count(rows: &[Row], bench: &str) -> usize {
    rows.iter()
        .filter(|r| norm_bench(&r.bench) == bench)
        .map(|r| &r.paper)
        .collect::<BTreeSet<_>>()
        .len()
}

// ---------------------------------------------------------------- overall report

fn fmt_w(w: f64) -> String {
    if w.fract() == 0.0 {
        format!("{w:.0}")
    } else {
        format!("{w:.1}")
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}~", s.chars().take(n - 1).collect::<String>())
    }
}

fn overall(rows: &[Row], cats: &HashMap<String, String>) -> (String, Value) {
    let groups = build_groups(rows);
    // Totals use single benchmarks only; aggregates are still shown per benchmark.
    let single: Vec<&Vec<Entry>> = groups
        .iter()
        .filter(|(k, _)| !is_aggregate(&k.bench))
        .map(|(_, g)| g)
        .collect();
    let pairs = pair_stats(single.iter().copied());
    let ranks = mean_rank_score(single.iter().copied());
    let bt = bradley_terry(&pairs);
    let mut comps: BTreeMap<&String, u32> = BTreeMap::new();
    for ((a, _), (_, n)) in &pairs {
        *comps.entry(a).or_default() += n;
    }
    let mut order: Vec<&String> = bt.keys().collect();
    order.sort_by(|a, b| bt[*b].total_cmp(&bt[*a]).then_with(|| a.cmp(b)));

    let mut t = String::new();
    t += &format!(
        "== 1. Head-to-head ({} groups of >=2 datasets; {} single-benchmark groups used; ranks only inside a group)\n",
        groups.len(),
        single.len()
    );
    t += &format!(
        "{:<4}{:<46}{:>8}{:>8}{:>9}{:>8}\n",
        "#", "dataset", "BT", "rank01", "groups", "pairs"
    );
    let mut jrank = vec![];
    for (i, l) in order.iter().enumerate() {
        let (r, g) = ranks[*l];
        let n = comps[*l];
        let flag = if n < 3 { " !<3" } else { "" };
        t += &format!(
            "{:<4}{:<46}{:>8.2}{:>8.2}{:>9}{:>8}{flag}\n",
            i + 1,
            short(l, 45),
            bt[*l],
            r,
            g,
            n
        );
        jrank.push(json!({"dataset": l, "bt": bt[*l], "mean_rank01": r, "groups": g, "comparisons": n}));
    }
    t += "BT = Bradley-Terry log-strength (mean 0, one virtual draw as prior); rank01 = mean of 1-(rank-1)/(n-1), 1 = always best.\n\n";

    let mut top: Vec<&String> = comps.keys().copied().collect();
    top.sort_by(|a, b| comps[*b].cmp(&comps[*a]).then_with(|| a.cmp(b)));
    top.truncate(8);
    t += "Win matrix, row beats column (wins/comparisons; tie = half), 8 most compared:\n";
    t += &format!("{:<4}", "");
    for i in 0..top.len() {
        t += &format!("{:>8}", format!("[{}]", i + 1));
    }
    t += "\n";
    for (i, a) in top.iter().enumerate() {
        t += &format!("{:<4}", format!("[{}]", i + 1));
        for b in &top {
            let c = pairs
                .get(&((*a).clone(), (*b).clone()))
                .map_or("-".to_string(), |(w, n)| format!("{}/{n}", fmt_w(*w)));
            t += &format!("{c:>8}");
        }
        t += &format!("  {}\n", short(a, 40));
    }
    let jmat: Vec<Value> = pairs
        .iter()
        .filter(|((a, b), _)| a < b)
        .map(|((a, b), (w, n))| json!({"a": a, "b": b, "a_wins": w, "n": n}))
        .collect();

    let deltas = bench_deltas(&groups);
    let names = display_names(rows);
    let disp = |b: &String| names.get(b).cloned().unwrap_or_else(|| b.clone());
    t += "\n== 2. Per benchmark: best dataset by median delta to the group mean (score points, within-group only)\n";
    t += &format!(
        "{:<20}{:<11}{:>4}{:>4}  {:<36}{:>8}{:>4}  {:<30}{:>8}\n",
        "benchmark", "category", "grp", "src", "best", "delta", "n", "second", "delta"
    );
    let mut jb = vec![];
    let mut single_source = vec![];
    for (b, per) in &deltas {
        let ngroups = groups.keys().filter(|k| &k.bench == b).count();
        let srcs = paper_count(rows, b);
        let mut med: Vec<(&String, f64, usize)> = per
            .iter()
            .map(|(l, v)| (l, median(&mut v.clone()).unwrap_or(0.0), v.len()))
            .collect();
        if med.iter().any(|m| m.2 >= 2) {
            med.retain(|m| m.2 >= 2);
        }
        med.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let cat = cats.get(b).map_or("?", String::as_str);
        let Some(best) = med.first() else { continue };
        let sec = med.get(1);
        t += &format!(
            "{:<20}{:<11}{:>4}{:>4}  {:<36}{:>+8.2}{:>4}  {:<30}{:>8}{}{}\n",
            short(&disp(b), 19),
            short(cat, 10),
            ngroups,
            srcs,
            short(best.0, 35),
            best.1,
            best.2,
            short(sec.map_or("", |s| s.0), 29),
            sec.map_or(String::new(), |s| format!("{:+.2}", s.1)),
            if srcs == 1 { "  !1 source" } else { "" },
            if is_aggregate(b) { "  (aggregate)" } else { "" },
        );
        if srcs == 1 {
            single_source.push(disp(b));
        }
        jb.push(json!({"benchmark": b, "category": cat, "groups": ngroups, "sources": srcs,
            "best": best.0, "best_median_delta": best.1, "second": sec.map(|s| s.0), "second_median_delta": sec.map(|s| s.1)}));
    }

    let thin: Vec<&&String> = order.iter().filter(|l| comps[**l] < 3).collect();
    t += "\n== 4. Gaps\n";
    t += &format!(
        "datasets with < 3 comparisons: {} of {} ({})\n",
        thin.len(),
        order.len(),
        thin.iter()
            .take(12)
            .map(|l| short(l, 28))
            .collect::<Vec<_>>()
            .join("; ")
    );
    t += &format!(
        "benchmarks backed by a single paper: {} of {} ({})\n",
        single_source.len(),
        deltas.len(),
        single_source.iter().take(14).cloned().collect::<Vec<_>>().join(", ")
    );
    let one_paper: Vec<&&String> = order
        .iter()
        .filter(|l| {
            rows.iter()
                .filter(|r| &&r.label == *l)
                .map(|r| &r.paper)
                .collect::<BTreeSet<_>>()
                .len()
                < 2
        })
        .collect();
    t += &format!(
        "datasets seen in a single paper: {} of {}\n",
        one_paper.len(),
        order.len()
    );
    let jgaps =
        json!({"datasets_lt3": thin, "datasets_single_paper": one_paper, "single_source_benchmarks": single_source});
    (
        t,
        json!({"ranking": jrank, "win_matrix": jmat, "benchmarks": jb, "gaps": jgaps}),
    )
}

// ---------------------------------------------------------------- per dataset

type RegRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
);

fn dataset_report(conn: &Connection, rows: &[Row], needle: &str, bench: Option<&str>) -> Result<(String, Value)> {
    let names = display_names(rows);
    let nl = needle.to_lowercase();
    let like = format!("%{nl}%");
    let mut ids: Vec<i64> = vec![];
    {
        let mut st = conn.prepare(
            "select id from datasets where lower(name) like ?1 or lower(coalesce(hf_id,'')) like ?1 order by id",
        )?;
        for r in st.query_map(params![like], |r| r.get(0))? {
            ids.push(r?);
        }
    }
    let matches = |r: &Row| r.label.to_lowercase().contains(&nl) || r.dataset_id.is_some_and(|d| ids.contains(&d));
    let labels: BTreeSet<String> = rows.iter().filter(|r| matches(r)).map(|r| r.label.clone()).collect();
    let all = build_groups(rows);
    let single: Vec<&Vec<Entry>> = all
        .iter()
        .filter(|(k, _)| !is_aggregate(&k.bench))
        .map(|(_, g)| g)
        .collect();
    let pairs = pair_stats(single.iter().copied());
    let bt = bradley_terry(&pairs);

    let mut t = format!(
        "== dataset '{needle}': {} ablation labels, {} registry datasets\n",
        labels.len(),
        ids.len()
    );
    let mut jent = vec![];
    for l in &labels {
        // bench -> (delta to group mean, rank, group size, value)
        let mut per: BTreeMap<String, Vec<(f64, f64, usize, f64)>> = BTreeMap::new();
        let mut papers = BTreeSet::new();
        for (k, g) in &all {
            if bench.is_some_and(|b| k.bench != b) {
                continue;
            }
            let Some(e) = g.iter().find(|e| &e.label == l) else {
                continue;
            };
            papers.insert(k.paper.clone());
            let mean = g.iter().map(|e| e.value).sum::<f64>() / g.len() as f64;
            let rank = rank_group(g).into_iter().find(|x| &x.0 == l).map_or(0.0, |x| x.2);
            per.entry(k.bench.clone())
                .or_default()
                .push((e.value - mean, rank, g.len(), e.value));
        }
        let ncmp: u32 = pairs.iter().filter(|((a, _), _)| a == l).map(|(_, (_, n))| n).sum();
        t += &format!(
            "\n-- {l}   BT {}  comparisons {ncmp}  papers {}{}\n",
            bt.get(l).map_or("-".into(), |b| format!("{b:+.2}")),
            papers.len(),
            if ncmp < 3 { "  !<3 comparisons" } else { "" }
        );
        t += &format!(
            "   {:<20}{:>5}{:>9}{:>12}{:>10}\n",
            "benchmark", "grp", "med dlt", "best rank", "worst"
        );
        let mut jb = vec![];
        for (b, v) in &per {
            let mut d: Vec<f64> = v.iter().map(|x| x.0).collect();
            let best = v.iter().map(|x| x.1).fold(f64::MAX, f64::min);
            let worst = v.iter().map(|x| x.1).fold(0.0, f64::max);
            let md = median(&mut d).unwrap_or(0.0);
            t += &format!(
                "   {:<20}{:>5}{:>+9.2}{:>12}{:>10}\n",
                short(names.get(b).unwrap_or(b), 19),
                v.len(),
                md,
                best,
                worst
            );
            jb.push(
                json!({"benchmark": b, "groups": v.len(), "median_delta": md, "best_rank": best, "worst_rank": worst,
                "values": v.iter().map(|x| x.3).collect::<Vec<_>>()}),
            );
        }
        let mut opp: Vec<(&String, f64, u32)> = pairs
            .iter()
            .filter(|((a, _), _)| a == l)
            .map(|((_, b), (w, n))| (b, *w, *n))
            .collect();
        opp.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(b.0)));
        let line: Vec<String> = opp
            .iter()
            .take(6)
            .map(|(b, w, n)| format!("{} {}/{n}", short(b, 24), fmt_w(*w)))
            .collect();
        if !line.is_empty() {
            t += &format!("   vs (wins/n): {}\n", line.join("; "));
        }
        jent.push(json!({"label": l, "bt": bt.get(l), "comparisons": ncmp, "benchmarks": jb}));
    }

    let mut jreg = vec![];
    for id in &ids {
        let (name, hf, lic, raw, kind, gated): RegRow = conn.query_row(
            "select d.name, d.hf_id, l.spdx_id, d.license_raw, d.kind, d.gated from datasets d left join licenses l on l.id=d.license_id where d.id=?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?;
        t += &format!(
            "\n[registry #{id}] {} ({}) kind={} license={} (raw {}) gated={}\n",
            short(&name, 60),
            hf.as_deref().unwrap_or("-"),
            kind.as_deref().unwrap_or("-"),
            lic.as_deref().unwrap_or("-"),
            raw.as_deref().unwrap_or("-"),
            gated.unwrap_or(0)
        );
        let mut comp = vec![];
        let mut st = conn.prepare(
            "select name, tokens, share_pct, note from dataset_components where parent_id=?1 order by coalesce(tokens,0) desc",
        )?;
        for r in st.query_map(params![id], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<f64>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })? {
            comp.push(r?);
        }
        for (n, tok, sh, note) in comp.iter().take(12) {
            t += &format!(
                "    component {:<40} {:>8} B tok {:>6} %  {}\n",
                short(n.as_deref().unwrap_or("?"), 40),
                tok.map_or("-".into(), |x| format!("{:.0}", x as f64 / 1e9)),
                sh.map_or("-".into(), |x| format!("{x:.1}")),
                note.as_deref().unwrap_or("")
            );
        }
        let feats: i64 = conn.query_row(
            "select count(*) from dataset_features where dataset_id=?1",
            params![id],
            |r| r.get(0),
        )?;
        let (models, jm) = model_view(conn, *id)?;
        t += &format!("    features: {feats} columns\n{models}");
        jreg.push(json!({"id": id, "name": name, "hf_id": hf, "license": lic, "license_raw": raw, "kind": kind,
            "components": comp.iter().map(|c| json!({"name": c.0, "tokens": c.1, "share_pct": c.2})).collect::<Vec<_>>(), "models": jm}));
    }
    Ok((t, json!({"needle": needle, "ablations": jent, "registry": jreg})))
}

/// Models trained on `dataset_id` (role pretrain), each benchmark scored as a residual to a log(params_active) fit
/// over every base model with that benchmark, only where the fit has >= 8 models.
fn model_view(conn: &Connection, dataset_id: i64) -> Result<(String, Value)> {
    let mut st = conn.prepare(
        "select m.id, m.slug from model_datasets md join models m on m.id=md.model_id
         where md.dataset_id=?1 and md.role='pretrain' order by m.slug",
    )?;
    let ms: Vec<(i64, String)> = st
        .query_map(params![dataset_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if ms.is_empty() {
        return Ok((String::new(), json!([])));
    }
    let mut t = format!(
        "    models (pretrain): {}\n",
        ms.iter().map(|m| m.1.as_str()).take(8).collect::<Vec<_>>().join(", ")
    );
    // Median published score per (model, benchmark): sources collapsed, flagged and duplicate rows dropped.
    let mut ev = conn.prepare(
        "select e.model_id, b.name, e.value_pct, coalesce(m.params_active, m.params_total) from eval_results e
         join benchmarks b on b.id=e.benchmark_id join models m on m.id=e.model_id
         where e.value_pct is not null and e.qa_flag is null and e.dup_of is null and e.subset is null
           and coalesce(m.params_active, m.params_total) > 0 and coalesce(m.variant,'base')='base'
           and m.slug not like '%instruct%' and m.slug not like '%think%' and m.slug not like '%chat%' and m.slug not like '%-it' and m.slug not like '%reason%' and m.slug not like '%sft%' and m.slug not like '%dpo%'",
    )?;
    type Pt = (f64, Vec<f64>);
    let mut by: BTreeMap<String, BTreeMap<i64, Pt>> = BTreeMap::new();
    for r in ev.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, f64>(2)?,
            r.get::<_, f64>(3)?,
        ))
    })? {
        let (m, b, v, p) = r?;
        by.entry(b).or_default().entry(m).or_insert((p.ln(), vec![])).1.push(v);
    }
    let mut jm = vec![];
    t += &format!(
        "    {:<24}{:>6}{:>8}{:>9}{:>11}\n",
        "benchmark", "fit n", "slope", "models", "mean resid"
    );
    for (b, per) in &mut by {
        if per.len() < 8 {
            continue;
        }
        let pts: Vec<(i64, f64, f64)> = per
            .iter_mut()
            .map(|(m, (x, v))| (*m, *x, median(v).unwrap_or(0.0)))
            .collect();
        let xs: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let ys: Vec<f64> = pts.iter().map(|p| p.2).collect();
        let Some((a, s)) = linfit(&xs, &ys) else {
            continue;
        };
        let res: Vec<f64> = pts
            .iter()
            .filter(|p| ms.iter().any(|m| m.0 == p.0))
            .map(|p| p.2 - (a + s * p.1))
            .collect();
        if res.is_empty() {
            continue;
        }
        let mean = res.iter().sum::<f64>() / res.len() as f64;
        t += &format!(
            "    {:<24}{:>6}{:>8.2}{:>9}{:>+11.2}\n",
            short(b, 23),
            pts.len(),
            s,
            res.len(),
            mean
        );
        jm.push(json!({"benchmark": b, "fit_models": pts.len(), "slope_per_ln_param": s, "models": res.len(), "mean_residual": mean}));
    }
    if jm.is_empty() {
        t += "    (no benchmark with >= 8 base models and a trained model for a size fit)\n";
    }
    Ok((t, json!(jm)))
}

// ---------------------------------------------------------------- entry point

#[allow(clippy::print_stdout)]
pub fn run(db: &Path, bench: Option<&str>, dataset: Option<&str>, as_json: bool) -> Result<()> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open {} read-only", db.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    let nb = bench.map(norm_bench);
    let rows: Vec<Row> = load_rows(&conn)?
        .into_iter()
        .filter(|r| nb.as_ref().is_none_or(|b| &norm_bench(&r.bench) == b))
        .collect();
    let cats = bench_categories(&conn)?;
    let (text, json) = match dataset {
        Some(d) => dataset_report(&conn, &rows, d, nb.as_deref())?,
        None => overall(&rows, &cats),
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&json)?);
    } else {
        print!("{text}");
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn row(label: &str, tokens: f64, bench: &str, value: f64) -> Row {
        Row {
            dataset_id: None,
            label: label.into(),
            paper: "P".into(),
            setup: "T1".into(),
            params: Some(1e9),
            tokens: Some(tokens),
            bench: bench.into(),
            metric: "acc".into(),
            n_shot: None,
            value,
        }
    }

    #[test]
    fn different_token_budgets_never_share_a_group() {
        let rows = vec![
            row("A", 1e9, "MMLU", 30.0),
            row("B", 1e9, "MMLU", 28.0),
            row("A", 2e9, "MMLU", 40.0),
            row("C", 2e9, "mmlu", 45.0),
        ];
        let g = build_groups(&rows);
        assert_eq!(g.len(), 2);
        assert!(g.values().all(|e| e.len() == 2));
        let mut r = row("A", 1e9, "MMLU", 1.0);
        r.metric = "acc %".into();
        assert_ne!(group_key(&r), group_key(&rows[0]));
        r.metric = "average rank (lower is better)".into();
        assert_eq!(group_key(&r), None);
    }

    #[test]
    fn single_dataset_groups_are_dropped_and_repeats_averaged() {
        let rows = vec![
            row("A", 1e9, "X", 10.0),
            row("A", 1e9, "X", 20.0),
            row("B", 1e9, "Y", 5.0),
        ];
        assert!(build_groups(&rows).is_empty());
        let rows = vec![
            row("A", 1e9, "X", 10.0),
            row("A", 1e9, "X", 20.0),
            row("B", 1e9, "X", 5.0),
        ];
        let g = build_groups(&rows);
        let e = g.values().next().expect("one group");
        assert_eq!(e.iter().find(|e| e.label == "A").map(|e| e.value), Some(15.0));
    }

    #[test]
    fn fractions_are_scaled_to_percent() {
        let mut r = row("A", 1e9, "X", 0.5);
        r.metric = "acc (fraction, as printed)".into();
        assert_eq!(scaled(&r), 50.0);
    }

    fn e(l: &str, v: f64) -> Entry {
        Entry {
            label: l.into(),
            value: v,
        }
    }

    #[test]
    fn ties_share_the_average_rank() {
        let r = rank_group(&[e("a", 1.0), e("b", 3.0), e("c", 3.0), e("d", 2.0)]);
        let ranks: Vec<(&str, f64)> = r.iter().map(|x| (x.0.as_str(), x.2)).collect();
        assert_eq!(ranks, vec![("b", 1.5), ("c", 1.5), ("d", 3.0), ("a", 4.0)]);
    }

    #[test]
    fn win_matrix_counts_ties_as_half_and_is_symmetric() {
        let g1 = vec![e("a", 3.0), e("b", 2.0), e("c", 2.0)];
        let g2 = vec![e("a", 1.0), e("b", 2.0)];
        let p = pair_stats([&g1, &g2]);
        assert_eq!(p[&("a".into(), "b".into())], (1.0, 2));
        assert_eq!(p[&("b".into(), "a".into())], (1.0, 2));
        assert_eq!(p[&("b".into(), "c".into())], (0.5, 1));
        let r = mean_rank_score([&g1, &g2]);
        assert_eq!(r["a"], (0.5, 2));
    }

    #[test]
    fn bradley_terry_orders_by_dominance_and_is_centred() {
        let gs: Vec<Vec<Entry>> = (0..5).map(|_| vec![e("a", 3.0), e("b", 2.0), e("c", 1.0)]).collect();
        let bt = bradley_terry(&pair_stats(gs.iter()));
        assert!(bt["a"] > bt["b"] && bt["b"] > bt["c"]);
        assert!(bt.values().sum::<f64>().abs() < 1e-9);
    }

    #[test]
    fn bench_names_fold_spelling_variants_and_aggregates_are_flagged() {
        assert_eq!(norm_bench("Social IQa"), norm_bench("SIQA"));
        assert_eq!(norm_bench("WinoGrande"), norm_bench("Winogrande"));
        assert!(is_aggregate("OLMES-10 macro avg") && is_aggregate("CORE") && !is_aggregate("MMLU"));
    }

    #[test]
    fn median_and_linfit() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&mut [1.0, 2.0, 3.0, 4.0]), Some(2.5));
        let (a, b) = linfit(&[0.0, 1.0, 2.0], &[1.0, 3.0, 5.0]).expect("fit");
        assert!((a - 1.0).abs() < 1e-9 && (b - 2.0).abs() < 1e-9);
        assert_eq!(linfit(&[1.0, 1.0], &[1.0, 2.0]), None);
    }
}
