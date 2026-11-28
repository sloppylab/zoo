//! `zoo report data --compare <id,id,..>`: head-to-head of 2..6 pretraining datasets from published ablations.
//! New in Rust, no Python original.
//!
//! Fairness rule (same as `report data`): two datasets are compared only on rows of one *setup* = same paper, setup table,
//! harness, model size and token budget, and only on one benchmark with the same metric and shot count. Raw scores of different
//! setups are never mixed; a setup is won by the dataset that wins more of its single benchmarks (aggregates like CORE or
//! macro averages are counted separately, never as extra wins).
//!
//! An entity is a registry dataset id (`118`) or an unlinked ablation label (`l:RefinedWeb`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

use super::data::{is_aggregate, median, norm_bench};

/// One published ablation score with the columns a comparison needs.
#[derive(Debug, Clone)]
pub struct CRow {
    pub dataset_id: Option<i64>,
    pub label: String,
    pub paper: String,
    pub url: String,
    pub setup: String,
    pub harness: String,
    pub params: Option<f64>,
    pub tokens: Option<f64>,
    pub bench: String,
    pub metric: String,
    pub n_shot: Option<i64>,
    pub value: f64,
}

/// A dataset taking part in the comparison.
#[derive(Debug, Clone)]
pub struct Entity {
    pub key: String,
    pub name: String,
    pub id: Option<i64>,
    pub label: Option<String>,
}

impl Entity {
    fn matches(&self, r: &CRow) -> bool {
        match (self.id, &self.label) {
            (Some(id), _) => r.dataset_id == Some(id),
            (None, Some(l)) => r.dataset_id.is_none() && &r.label == l,
            _ => false,
        }
    }
}

/// Fractions printed as 0..1 move to percent, like `report data`.
fn scaled(r: &CRow) -> f64 {
    if r.metric.contains("fraction") {
        r.value * 100.0
    } else {
        r.value
    }
}

type SetupKey = (String, String, String, Option<u64>, Option<u64>);
type BenchKey = (String, String, Option<i64>);

#[derive(Default)]
struct Cell {
    sum: f64,
    n: u32,
    labels: BTreeSet<String>,
}

#[derive(Default)]
struct SetupAcc {
    url: String,
    benches: BTreeMap<BenchKey, (String, BTreeMap<usize, Cell>)>,
}

fn setup_key(r: &CRow) -> SetupKey {
    (
        r.paper.clone(),
        r.setup.clone(),
        r.harness.clone(),
        r.params.map(f64::to_bits),
        r.tokens.map(f64::to_bits),
    )
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Compare `ents` over `rows`. Pure: no DB access.
pub fn compare(rows: &[CRow], ents: &[Entity]) -> Value {
    let mut setups: BTreeMap<SetupKey, SetupAcc> = BTreeMap::new();
    let mut skipped_lower = 0;
    let mut row_count = vec![0u32; ents.len()];
    let mut papers: Vec<BTreeSet<String>> = vec![BTreeSet::new(); ents.len()];
    let mut labels: Vec<BTreeMap<String, u32>> = vec![BTreeMap::new(); ents.len()];
    for r in rows {
        let Some(i) = ents.iter().position(|e| e.matches(r)) else {
            continue;
        };
        row_count[i] += 1;
        papers[i].insert(r.paper.clone());
        *labels[i].entry(r.label.clone()).or_default() += 1;
        if r.metric.contains("lower is better") {
            skipped_lower += 1;
            continue;
        }
        let acc = setups.entry(setup_key(r)).or_default();
        if acc.url.is_empty() {
            acc.url.clone_from(&r.url);
        }
        let b = acc
            .benches
            .entry((norm_bench(&r.bench), r.metric.clone(), r.n_shot))
            .or_insert_with(|| (r.bench.clone(), BTreeMap::new()));
        let c = b.1.entry(i).or_default();
        c.sum += scaled(r);
        c.n += 1;
        c.labels.insert(r.label.clone());
    }

    // flat setup list (only setups where >= 2 selected datasets share a benchmark)
    let mut jsetups = vec![];
    let mut flat: Vec<(Vec<BenchRow>, String)> = vec![];
    for (k, acc) in &setups {
        let mut benches = vec![];
        for (bk, (disp, cells)) in &acc.benches {
            if cells.len() < 2 {
                continue;
            }
            benches.push(BenchRow {
                norm: bk.0.clone(),
                disp: disp.clone(),
                metric: bk.1.clone(),
                n_shot: bk.2,
                aggregate: is_aggregate(disp),
                vals: cells.iter().map(|(i, c)| (*i, c.sum / f64::from(c.n))).collect(),
                lumped: cells
                    .iter()
                    .filter(|(_, c)| c.labels.len() > 1)
                    .map(|(i, _)| *i)
                    .collect(),
            });
        }
        if benches.is_empty() {
            continue;
        }
        let idx = jsetups.len();
        jsetups.push(json!({
            "idx": idx, "key": super::data_setups::setup_slug(k), "paper": k.0, "url": acc.url, "setup": k.1, "harness": k.2,
            "params": k.3.map(f64::from_bits), "tokens": k.4.map(f64::from_bits),
            "datadecide": k.0.contains("DataDecide"),
            "datasets": benches.iter().flat_map(|b| b.vals.keys().copied()).collect::<BTreeSet<_>>().into_iter().map(|i| &ents[i].key).collect::<Vec<_>>(),
            "benches": benches.iter().map(|b| json!({
                "bench": b.disp, "metric": b.metric, "n_shot": b.n_shot, "aggregate": b.aggregate,
                "values": b.vals.iter().map(|(i, v)| (ents[*i].key.clone(), json!(round2(*v)))).collect::<serde_json::Map<_, _>>(),
                "lumped": b.lumped.iter().map(|i| &ents[*i].key).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }));
        flat.push((benches, k.0.clone()));
    }

    let n = ents.len();
    let mut jpairs = vec![];
    let mut matrix = vec![vec![Value::Null; n]; n];
    #[allow(clippy::needless_range_loop)]
    for a in 0..n {
        for b in a + 1..n {
            let (pair, cell_ab, cell_ba) = pair_result(a, b, ents, &flat, &papers);
            matrix[a][b] = cell_ab;
            matrix[b][a] = cell_ba;
            jpairs.push(pair);
        }
    }

    json!({
        "entities": ents.iter().enumerate().map(|(i, e)| json!({
            "key": e.key, "name": e.name, "id": e.id, "rows": row_count[i],
            "papers": papers[i], "labels": labels[i],
        })).collect::<Vec<_>>(),
        "setups": jsetups,
        "pairs": jpairs,
        "matrix": matrix,
        "bench_winners": bench_winners(&flat, ents),
        "scale": scale(rows, ents),
        "skipped_lower_is_better": skipped_lower,
    })
}

struct BenchRow {
    norm: String,
    disp: String,
    metric: String,
    n_shot: Option<i64>,
    aggregate: bool,
    vals: BTreeMap<usize, f64>,
    lumped: Vec<usize>,
}

fn pair_result(
    a: usize,
    b: usize,
    ents: &[Entity],
    flat: &[(Vec<BenchRow>, String)],
    papers: &[BTreeSet<String>],
) -> (Value, Value, Value) {
    let (mut sa, mut sb, mut st) = (0u32, 0u32, 0u32);
    let (mut ba, mut bb, mut bt) = (0u32, 0u32, 0u32);
    let (mut shared, mut dd) = (0u32, 0u32);
    let mut per = vec![];
    let mut shared_papers = BTreeSet::new();
    for (idx, (benches, paper)) in flat.iter().enumerate() {
        let both: Vec<&BenchRow> = benches
            .iter()
            .filter(|x| x.vals.contains_key(&a) && x.vals.contains_key(&b))
            .collect();
        if both.is_empty() {
            continue;
        }
        shared += 1;
        shared_papers.insert(paper.clone());
        if paper.contains("DataDecide") {
            dd += 1;
        }
        let single: Vec<&&BenchRow> = both.iter().filter(|x| !x.aggregate).collect();
        let use_rows: Vec<&BenchRow> = if single.is_empty() {
            both.clone()
        } else {
            single.iter().map(|x| **x).collect()
        };
        let (mut wa, mut wb, mut tie, mut dsum) = (0u32, 0u32, 0u32, 0.0);
        for x in &use_rows {
            let d = x.vals[&a] - x.vals[&b];
            dsum += d;
            match d.partial_cmp(&0.0) {
                Some(std::cmp::Ordering::Greater) => wa += 1,
                Some(std::cmp::Ordering::Less) => wb += 1,
                _ => tie += 1,
            }
        }
        for x in both.iter().filter(|x| x.aggregate && !single.is_empty()) {
            match (x.vals[&a] - x.vals[&b]).partial_cmp(&0.0) {
                Some(std::cmp::Ordering::Greater) => ba += 1,
                Some(std::cmp::Ordering::Less) => bb += 1,
                _ => bt += 1,
            }
        }
        let verdict = match wa.cmp(&wb) {
            std::cmp::Ordering::Greater => {
                sa += 1;
                "a"
            }
            std::cmp::Ordering::Less => {
                sb += 1;
                "b"
            }
            std::cmp::Ordering::Equal => {
                st += 1;
                "tie"
            }
        };
        per.push(
            json!({"setup": idx, "a_wins": wa, "b_wins": wb, "ties": tie, "verdict": verdict,
            "mean_delta": round2(dsum / use_rows.len() as f64), "aggregate_only": single.is_empty()}),
        );
    }
    let pair = json!({
        "a": ents[a].key, "b": ents[b].key,
        "shared_setups": shared, "a_setup_wins": sa, "b_setup_wins": sb, "setup_ties": st,
        "aggregate_a_wins": ba, "aggregate_b_wins": bb, "aggregate_ties": bt,
        "shared_papers": shared_papers,
        "datadecide_setups": dd,
        "papers_a": papers[a], "papers_b": papers[b],
        "per_setup": per,
    });
    let cell = |w: u32, l: u32, t: u32| json!({"wins": w, "losses": l, "ties": t, "n": shared});
    (pair, cell(sa, sb, st), cell(sb, sa, st))
}

/// Per benchmark: for every setup-benchmark with >= 2 selected datasets, each one's delta to the mean of the selected ones.
type Deltas = BTreeMap<usize, (Vec<f64>, u32)>;

fn bench_winners(flat: &[(Vec<BenchRow>, String)], ents: &[Entity]) -> Value {
    let mut by: BTreeMap<String, (String, bool, u32, Deltas)> = BTreeMap::new();
    for (benches, _) in flat {
        for x in benches {
            let mean = x.vals.values().sum::<f64>() / x.vals.len() as f64;
            let best = x.vals.values().copied().fold(f64::MIN, f64::max);
            let e = by
                .entry(x.norm.clone())
                .or_insert_with(|| (x.disp.clone(), x.aggregate, 0, BTreeMap::new()));
            e.2 += 1;
            for (i, v) in &x.vals {
                let c = e.3.entry(*i).or_default();
                c.0.push(v - mean);
                if (*v - best).abs() < 1e-12 {
                    c.1 += 1;
                }
            }
        }
    }
    let mut out = vec![];
    for (disp, agg, groups, per) in by.values() {
        let mut v: Vec<(usize, f64, u32, usize)> = per
            .iter()
            .map(|(i, (d, w))| (*i, median(&mut d.clone()).unwrap_or(0.0), *w, d.len()))
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        out.push(json!({
            "bench": disp, "aggregate": agg, "groups": groups,
            "winner": v.first().map(|x| &ents[x.0].key),
            "datasets": v.iter().map(|x| json!({"key": ents[x.0].key, "median_delta": round2(x.1), "wins": x.2, "groups": x.3})).collect::<Vec<_>>(),
        }));
    }
    out.sort_by(|a, b| {
        a["aggregate"]
            .as_bool()
            .cmp(&b["aggregate"].as_bool())
            .then(b["groups"].as_u64().cmp(&a["groups"].as_u64()))
    });
    json!(out)
}

/// Score against train tokens: same paper, harness, model size, benchmark, metric and shots; the token budget varies.
fn scale(rows: &[CRow], ents: &[Entity]) -> Value {
    type K = (String, String, Option<u64>, String, String, Option<i64>);
    type Pts = BTreeMap<usize, BTreeMap<u64, (f64, u32, String)>>;
    let mut by: BTreeMap<K, (String, String, Pts)> = BTreeMap::new();
    for r in rows {
        let (Some(i), Some(t)) = (ents.iter().position(|e| e.matches(r)), r.tokens) else {
            continue;
        };
        if r.metric.contains("lower is better") {
            continue;
        }
        let k = (
            r.paper.clone(),
            r.harness.clone(),
            r.params.map(f64::to_bits),
            norm_bench(&r.bench),
            r.metric.clone(),
            r.n_shot,
        );
        let e = by
            .entry(k)
            .or_insert_with(|| (r.bench.clone(), r.url.clone(), BTreeMap::new()));
        let c =
            e.2.entry(i)
                .or_default()
                .entry(t.to_bits())
                .or_insert((0.0, 0, r.setup.clone()));
        c.0 += scaled(r);
        c.1 += 1;
    }
    let mut out = vec![];
    for (k, (disp, url, pts)) in by {
        if !pts.values().any(|p| p.len() >= 2) {
            continue;
        }
        out.push(json!({
            "paper": k.0, "harness": k.1, "params": k.2.map(f64::from_bits), "bench": disp, "metric": k.4, "n_shot": k.5,
            "aggregate": is_aggregate(&disp), "url": url,
            "series": pts.iter().map(|(i, p)| (ents[*i].key.clone(), json!(p.iter().map(|(t, (s, n, setup))| json!({
                "tokens": f64::from_bits(*t), "value": round2(s / f64::from(*n)), "setup": setup})).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        }));
    }
    out.sort_by(|a, b| {
        let n = |v: &Value| {
            v["series"].as_object().map_or(0, |m| {
                m.values().map(|s| s.as_array().map_or(0, Vec::len)).sum::<usize>()
            })
        };
        a["aggregate"]
            .as_bool()
            .cmp(&b["aggregate"].as_bool())
            .reverse()
            .then(n(b).cmp(&n(a)))
    });
    json!(out)
}

// ---------------------------------------------------------------- loading

fn load(conn: &Connection) -> Result<Vec<CRow>> {
    let mut st = conn.prepare(
        "select dataset_id, dataset_label, coalesce(paper,''), coalesce(url,''), coalesce(setup_ref,''), coalesce(harness,''),
                model_params, train_tokens, benchmark, coalesce(metric,''), n_shot, value
         from dataset_quality_evals where value is not null and benchmark is not null and dataset_label is not null
           and coalesce(paper,'') not like 'Tulu%' and coalesce(harness,'') not like '%post-training%'",
    )?;
    let rows = st.query_map([], |r| {
        Ok(CRow {
            dataset_id: r.get(0)?,
            label: r.get(1)?,
            paper: r.get(2)?,
            url: r.get(3)?,
            setup: r.get(4)?,
            harness: r.get(5)?,
            params: r.get(6)?,
            tokens: r.get(7)?,
            bench: r.get(8)?,
            metric: r.get(9)?,
            n_shot: r.get(10)?,
            value: r.get(11)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>()
        .context("read dataset_quality_evals")
}

/// Parse `118,133,l:RefinedWeb` into entities, naming registry datasets from the `datasets` table.
pub fn parse_entities(conn: &Connection, spec: &str) -> Result<Vec<Entity>> {
    let mut out: Vec<Entity> = vec![];
    for tok in spec.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if out.iter().any(|e| e.key == tok) {
            continue;
        }
        if let Some(l) = tok.strip_prefix("l:") {
            out.push(Entity {
                key: tok.into(),
                name: l.into(),
                id: None,
                label: Some(l.into()),
            });
        } else {
            let id: i64 = tok
                .parse()
                .with_context(|| format!("dataset id '{tok}' is not a number"))?;
            let name: String = conn
                .query_row("select name from datasets where id=?1", [id], |r| r.get(0))
                .with_context(|| format!("no dataset with id {id}"))?;
            out.push(Entity {
                key: tok.into(),
                name,
                id: Some(id),
                label: None,
            });
        }
    }
    if out.len() < 2 || out.len() > 6 {
        bail!("--compare needs 2 to 6 distinct datasets, got {}", out.len());
    }
    Ok(out)
}

#[allow(clippy::print_stdout)]
pub fn run(db: &Path, spec: &str) -> Result<()> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("open {} read-only", db.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    let ents = parse_entities(&conn, spec)?;
    let rows = load(&conn)?;
    println!("{}", serde_json::to_string(&compare(&rows, &ents))?);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn row(id: i64, label: &str, paper: &str, tokens: f64, bench: &str, v: f64) -> CRow {
        CRow {
            dataset_id: Some(id),
            label: label.into(),
            paper: paper.into(),
            url: "u".into(),
            setup: "T1".into(),
            harness: "h".into(),
            params: Some(1e9),
            tokens: Some(tokens),
            bench: bench.into(),
            metric: "acc".into(),
            n_shot: None,
            value: v,
        }
    }
    fn ent(id: i64) -> Entity {
        Entity {
            key: id.to_string(),
            name: format!("d{id}"),
            id: Some(id),
            label: None,
        }
    }

    #[test]
    fn setups_are_won_by_more_single_benchmarks_and_aggregates_do_not_count() {
        let mut rows = vec![];
        for (b, a, c) in [("X", 5.0, 4.0), ("Y", 5.0, 4.0), ("Z", 1.0, 2.0), ("CORE", 1.0, 9.0)] {
            rows.push(row(1, "A", "P", 1e9, b, a));
            rows.push(row(2, "B", "P", 1e9, b, c));
        }
        // second setup (other paper): B wins
        rows.push(row(1, "A", "Q", 1e9, "X", 1.0));
        rows.push(row(2, "B", "Q", 1e9, "X", 2.0));
        let j = compare(&rows, &[ent(1), ent(2)]);
        let p = &j["pairs"][0];
        assert_eq!(p["shared_setups"], 2);
        assert_eq!(
            (p["a_setup_wins"].as_u64(), p["b_setup_wins"].as_u64()),
            (Some(1), Some(1))
        );
        assert_eq!(p["aggregate_b_wins"], 1);
        assert_eq!(j["matrix"][1][0]["wins"], 1);
    }

    #[test]
    fn different_token_budgets_are_different_setups_and_never_mixed() {
        let rows = vec![
            row(1, "A", "P", 1e9, "X", 5.0),
            row(2, "B", "P", 2e9, "X", 1.0),
            row(1, "A", "P", 2e9, "X", 3.0),
        ];
        let j = compare(&rows, &[ent(1), ent(2)]);
        assert_eq!(j["pairs"][0]["shared_setups"], 1);
        assert_eq!(j["setups"][0]["tokens"], 2e9);
        assert_eq!(j["pairs"][0]["per_setup"][0]["verdict"], "a");
    }

    #[test]
    fn no_shared_setup_reports_the_papers_each_side_has() {
        let rows = vec![row(1, "A", "P", 1e9, "X", 5.0), row(2, "B", "Q", 1e9, "X", 1.0)];
        let j = compare(&rows, &[ent(1), ent(2)]);
        let p = &j["pairs"][0];
        assert_eq!(p["shared_setups"], 0);
        assert_eq!(p["papers_a"][0], "P");
        assert_eq!(p["papers_b"][0], "Q");
        assert!(j["bench_winners"].as_array().expect("arr").is_empty());
    }

    #[test]
    fn lumped_labels_are_averaged_and_flagged_and_unlinked_labels_match_by_name() {
        let rows = vec![
            row(1, "A v1", "P", 1e9, "X", 4.0),
            row(1, "A v2", "P", 1e9, "X", 6.0),
            CRow {
                dataset_id: None,
                ..row(0, "Loose", "P", 1e9, "X", 1.0)
            },
        ];
        let loose = Entity {
            key: "l:Loose".into(),
            name: "Loose".into(),
            id: None,
            label: Some("Loose".into()),
        };
        let j = compare(&rows, &[ent(1), loose]);
        let b = &j["setups"][0]["benches"][0];
        assert_eq!(b["values"]["1"], 5.0);
        assert_eq!(b["lumped"][0], "1");
        assert_eq!(j["pairs"][0]["a_setup_wins"], 1);
    }

    #[test]
    fn scale_needs_two_budgets_for_one_dataset_and_ignores_lower_is_better() {
        let mut rows = vec![
            row(1, "A", "P", 1e9, "X", 1.0),
            row(1, "A", "P", 2e9, "X", 2.0),
            row(2, "B", "P", 1e9, "X", 1.5),
        ];
        let j = compare(&rows, &[ent(1), ent(2)]);
        assert_eq!(j["scale"].as_array().expect("arr").len(), 1);
        assert_eq!(j["scale"][0]["series"]["1"].as_array().expect("arr").len(), 2);
        rows[1].metric = "ppl (lower is better)".into();
        let j = compare(&rows, &[ent(1), ent(2)]);
        assert!(j["scale"].as_array().expect("arr").is_empty());
        assert_eq!(j["skipped_lower_is_better"], 1);
    }
}
