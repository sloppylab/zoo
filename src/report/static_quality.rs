//! Which statically derived model features go with better published benchmark results at equal size. New report, no
//! Python original (issue sloppylab/zoo#1, item 88).
//!
//! Models: open-weights with a known total parameter count. Features: numeric and boolean catalogue specs
//! (`seeds/spec_fields.csv`) selected per model (`model_params`, plus three `models` columns and a derived FFN ratio),
//! present for at least `--min-n` models, minus an explicit skip list and minus anything whose |Spearman| with
//! log10(params) exceeds 0.9. Targets: per benchmark the residual of `score ~ a + b*log10(params)` (higher is better;
//! lower-is-better benchmarks are negated), and a pooled target (mean of the per-benchmark z-scored residuals, at least
//! 3 benchmarks). Every (feature, target) pair with enough models gets Spearman rho, a permutation p-value and a
//! Benjamini-Hochberg q-value over all tests of the run. Release year is shown as a confounder (partial Spearman).
//! The statistics are pure functions on slices; `load` + `run` do the I/O.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use crate::db::{self, Connection};
use crate::derive::spec_fields::{self, Field};
use anyhow::{Context, Result, bail};
use clap::Args as ClapArgs;
use serde_json::{Value, json};

#[derive(ClapArgs)]
pub struct Args {
    /// Smallest number of models for a feature, a benchmark and a (feature, target) pair.
    #[arg(long, default_value_t = 12)]
    pub min_n: usize,
    /// Only these benchmarks (case-insensitive name, optionally with version); the pooled target uses them too.
    #[arg(long, num_args = 1..)]
    pub bench: Vec<String>,
    /// Print every test, not only q <= 0.2.
    #[arg(long)]
    pub all: bool,
    /// JSON instead of text.
    #[arg(long)]
    pub json: bool,
}

const CAVEAT: &str = "Correlation across published results, confounded by training data, budget and release date: a lead for what to read next, not a causal claim.";
const SIZE_PROXY_RHO: f64 = 0.9;
const MAX_Q: f64 = 0.2;
const SHUFFLES: usize = 2000;
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const MIN_POOLED_BENCHES: usize = 3;
const MIN_YEAR_N: usize = 5;
const FFN_RATIO: &str = "ffn_ratio";

/// `models` columns that are catalogue features (the other `models:` columns are sizes or flags of the release).
const MODEL_COLUMN_FEATURES: [&str; 3] = ["is_moe", "is_multimodal", "context_length"];

/// Catalogue keys never used as features, exact match. One comment per group.
const SKIP_KEYS: &[&str] = &[
    // size again by construction: parameter and compute totals
    "flops_per_token",
    "tensor_count",
    "shard_count",
    "train_flop",
    // bytes of files, tokenizer and template (a function of size and packaging)
    "weights_total_bytes",
    "tokenizer_files_bytes",
    "template_bytes",
    "state_bytes_per_sequence",
    "kv_bytes_per_token_reported",
    "ws_bytes_sampled",
    "meas_wasted_bytes",
    // identifiers and duplicates of another feature
    "bos_token_id",
    "pad_token_id",
    "embedding_rows",
    "model_max_length",
    "max_position_embeddings",
    // release packaging and file format
    "bits_per_param",
    "quant_bits",
    "quant_group_size",
    "st_offsets_ok",
    "pickle_truncated",
    "license_file_matches_declared",
    "has_gguf",
    "has_chat_template",
    "chat_template_chars",
    "chat_tool_calling",
    "template_suspicious",
    "add_bos_token",
    "identity_mismatch",
    "gated",
    "gguf_file_type",
    "gguf_embedded_template",
    "gguf_imatrix_chunks",
    // lineage, edits and fine-tune provenance (what was done to the weights, not what the architecture is)
    "meas_abliteration_score",
    "meas_abliterated",
    "meas_model_edit",
    "meas_requant_score",
    "meas_requant_bits",
    "meas_hidden_lineage",
    "meas_fake_precision",
    "meas_frozen_param_share",
    "meas_lineage_cos",
    "meas_lineage_rel_dist",
    "eval_loss_reported",
    // behaviour measured on text, i.e. outcome-like rather than static
    "meas_ppl",
    "meas_bits_per_byte",
    "meas_int8_ppl_ratio",
    "meas_int4_ppl_ratio",
    "meas_ece",
    "meas_entropy_nats",
    "meas_needle_acc",
    "meas_prefill_tok_s",
    "meas_decode_tok_s",
    "meas_expert_load_entropy",
    // dates (the release year is handled as a confounder)
    "meas_year_peak",
    "meas_year_last_strong",
];

/// Catalogue key prefixes never used as features. One comment per group.
const SKIP_PREFIXES: &[&str] = &[
    "params_",          // parameter totals: active, embedding, per layer, per expert, vision, ...
    "attention_flops_", // FLOPs at a fixed context
    "kv_cache_",        // KV bytes per token or per context
    "min_vram_",        // memory needed, a function of size
    "speed_",           // decode speed bounds and estimates, a function of size and hardware
    "fits_",            // fits on a device, a function of size
    "vision_",          // vision tower dimensions (not the language model)
    "audio_",
    "projector_",
    "train_",    // training logs of fine-tunes, not static
    "training_", // reported compute, not static
    "adapter_",  // LoRA adapters
    "api_",      // hosted offer, not the weights
    "gen_",      // sampling defaults shipped with the release
    "cfg_",      // config hygiene flags
    "tok_",      // tokenizer lossiness and diff against a parent
    "ws_",       // weight-file hygiene
    "draft_",    // speculative drafting heads
    "lookup_",
];

fn skipped_by_list(key: &str) -> bool {
    SKIP_KEYS.contains(&key) || SKIP_PREFIXES.iter().any(|p| key.starts_with(p))
}

// ---------- pure statistics ----------

/// Ranks starting at 1, ties get the average rank.
pub fn ranks(v: &[f64]) -> Vec<f64> {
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

/// Pearson correlation; None for fewer than 3 pairs or a (nearly) constant series.
fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() < 3 {
        return None;
    }
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx).powi(2);
        syy += (b - my).powi(2);
    }
    (sxx > 1e-12 && syy > 1e-12).then(|| (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0))
}

/// Spearman rank correlation with average ranks for ties; None for fewer than 3 pairs or a constant series.
pub fn spearman(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() {
        return None;
    }
    pearson(&ranks(x), &ranks(y))
}

/// Least squares `y = a + b*x`: (a, b); None for fewer than 2 points or constant x.
pub fn ols_fit(x: &[f64], y: &[f64]) -> Option<(f64, f64)> {
    if x.len() != y.len() || x.len() < 2 {
        return None;
    }
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let sxx: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
    if sxx <= 1e-12 {
        return None;
    }
    let sxy: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let b = sxy / sxx;
    Some((my - b * mx, b))
}

/// Residuals `y - (a + b*x)` of the least squares line.
pub fn ols_residuals(x: &[f64], y: &[f64]) -> Option<Vec<f64>> {
    let (a, b) = ols_fit(x, y)?;
    Some(x.iter().zip(y).map(|(xi, yi)| yi - a - b * xi).collect())
}

/// Spearman rho of x and y controlling for z: rank-transform all three, take the residuals of both ranks on the z ranks,
/// correlate them. None when either is (nearly) explained by z alone.
pub fn partial_spearman(x: &[f64], y: &[f64], z: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() != z.len() {
        return None;
    }
    let rz = ranks(z);
    let ex = ols_residuals(&rz, &ranks(x))?;
    let ey = ols_residuals(&rz, &ranks(y))?;
    pearson(&ex, &ey)
}

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Two-sided permutation p-value of the Spearman rho of x and y: `(hits + 1) / (shuffles + 1)`, where a hit is a shuffle of
/// y with |rho| at least the observed one. Fixed-seed xorshift, so the same input always gives the same p.
pub fn permutation_p(x: &[f64], y: &[f64], shuffles: usize, seed: u64) -> Option<f64> {
    let rho = spearman(x, y)?;
    let centre = |v: Vec<f64>| {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        v.into_iter().map(|a| a - m).collect::<Vec<f64>>()
    };
    let cx = centre(ranks(x));
    let mut cy = centre(ranks(y));
    let norm = (cx.iter().map(|a| a * a).sum::<f64>() * cy.iter().map(|a| a * a).sum::<f64>()).sqrt();
    let mut state = seed.max(1);
    let mut hits = 0_usize;
    for _ in 0..shuffles {
        for i in (1..cy.len()).rev() {
            let j = (xorshift(&mut state) % (i as u64 + 1)) as usize;
            cy.swap(i, j);
        }
        let dot: f64 = cx.iter().zip(&cy).map(|(a, b)| a * b).sum();
        if (dot / norm).abs() >= rho.abs() - 1e-12 {
            hits += 1;
        }
    }
    Some((hits + 1) as f64 / (shuffles + 1) as f64)
}

/// Benjamini-Hochberg q-values, in the order of the input.
pub fn bh_qvalues(p: &[f64]) -> Vec<f64> {
    let m = p.len();
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap_or(Ordering::Equal));
    let mut q = vec![1.0; m];
    let mut running = 1.0_f64;
    for (rank0, &i) in order.iter().enumerate().rev() {
        running = running.min(p[i] * m as f64 / (rank0 + 1) as f64);
        q[i] = running;
    }
    q
}

/// "YYYY-MM-DD" (or a longer timestamp) as a fractional year: 2024-07-01 is 2024.5.
pub fn year_fraction(date: &str) -> Option<f64> {
    let y: f64 = date.get(0..4)?.parse().ok()?;
    let m: f64 = date.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    (1900.0..2200.0)
        .contains(&y)
        .then_some(y + (m.clamp(1.0, 12.0) - 1.0) / 12.0)
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

// ---------- analysis ----------

pub struct Model {
    pub id: i64,
    pub params: f64,
    /// Fractional release year when a release date is stored.
    pub year: Option<f64>,
}

pub struct Feature {
    pub key: String,
    pub label: String,
    pub boolean: bool,
    pub values: HashMap<i64, f64>,
}

pub struct Bench {
    pub name: String,
    pub higher_is_better: bool,
    /// Best clean value per model id (0..=100).
    pub scores: HashMap<i64, f64>,
}

/// One tested (feature, target) pair.
pub struct Lead {
    pub feature: String,
    pub label: String,
    pub boolean: bool,
    pub target: String,
    pub pooled: bool,
    pub n: usize,
    pub rho: f64,
    pub p: f64,
    pub q: f64,
    /// Partial Spearman rho controlling for release year (None without enough models that have a date).
    pub rho_year: Option<f64>,
    /// Mean residual of the true group minus the false group (boolean features).
    pub diff: Option<f64>,
    pub n_true: usize,
    pub n_false: usize,
}

pub struct YearLead {
    pub n: usize,
    pub rho: f64,
    pub p: Option<f64>,
}

pub struct Analysis {
    pub models: usize,
    pub kept: Vec<String>,
    pub size_proxies: Vec<String>,
    pub benches: Vec<String>,
    pub tests: usize,
    pub year: Option<YearLead>,
    /// Sorted: pooled target first, then per benchmark, each by |rho| descending.
    pub leads: Vec<Lead>,
}

struct Target {
    name: String,
    pooled: bool,
    /// One entry per model, in the order of the models slice.
    resid: Vec<Option<f64>>,
}

fn bench_residuals(logp: &[f64], b: &Bench, models: &[Model], min_n: usize) -> Option<Vec<Option<f64>>> {
    let sign = if b.higher_is_better { 1.0 } else { -1.0 };
    let mut at = Vec::new();
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for (i, m) in models.iter().enumerate() {
        if let Some(v) = b.scores.get(&m.id) {
            at.push(i);
            x.push(logp[i]);
            y.push(sign * v);
        }
    }
    if at.len() < min_n {
        return None;
    }
    let res = ols_residuals(&x, &y)?;
    let mut out = vec![None; models.len()];
    for (i, r) in at.into_iter().zip(res) {
        out[i] = Some(r);
    }
    Some(out)
}

/// Mean over a model's benchmarks of the z-scored residual (population std); models with fewer than 3 benchmarks get None.
fn pooled_residuals(per_bench: &[Vec<Option<f64>>], n_models: usize) -> Vec<Option<f64>> {
    let mut sum = vec![0.0; n_models];
    let mut cnt = vec![0_usize; n_models];
    for res in per_bench {
        let vals: Vec<f64> = res.iter().flatten().copied().collect();
        if vals.is_empty() {
            continue;
        }
        let m = mean(&vals);
        let sd = (vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / vals.len() as f64).sqrt();
        if sd <= 1e-12 {
            continue;
        }
        for (i, r) in res.iter().enumerate() {
            if let Some(r) = r {
                sum[i] += (r - m) / sd;
                cnt[i] += 1;
            }
        }
    }
    sum.iter()
        .zip(&cnt)
        .map(|(s, &c)| (c >= MIN_POOLED_BENCHES).then(|| s / c as f64))
        .collect()
}

struct Test {
    fi: usize,
    ti: usize,
    n: usize,
    rho: f64,
    p: f64,
    rho_year: Option<f64>,
    diff: Option<f64>,
    n_true: usize,
    n_false: usize,
}

/// The whole statistical run on loaded data; pure.
pub fn analyse(models: &[Model], features: &[Feature], benches: &[Bench], min_n: usize) -> Analysis {
    let logp: Vec<f64> = models.iter().map(|m| m.params.log10()).collect();

    // 1. features: drop size proxies automatically
    let mut kept: Vec<&Feature> = Vec::new();
    let mut size_proxies = Vec::new();
    for f in features {
        let (x, y): (Vec<f64>, Vec<f64>) = models
            .iter()
            .zip(&logp)
            .filter_map(|(m, lp)| f.values.get(&m.id).map(|v| (*v, *lp)))
            .unzip();
        if x.len() < min_n {
            continue;
        }
        match spearman(&x, &y) {
            Some(r) if r.abs() > SIZE_PROXY_RHO => size_proxies.push(f.key.clone()),
            Some(_) => kept.push(f),
            None => {}
        }
    }

    // 2. targets
    let mut used = Vec::new();
    let mut per_bench = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    for b in benches {
        if let Some(resid) = bench_residuals(&logp, b, models, min_n) {
            used.push(b.name.clone());
            targets.push(Target {
                name: b.name.clone(),
                pooled: false,
                resid: resid.clone(),
            });
            per_bench.push(resid);
        }
    }
    let pooled = pooled_residuals(&per_bench, models.len());
    if pooled.iter().flatten().count() >= min_n {
        targets.push(Target {
            name: "pooled".to_string(),
            pooled: true,
            resid: pooled.clone(),
        });
    }

    // 3. tests
    let years: Vec<Option<f64>> = models.iter().map(|m| m.year).collect();
    let mut tests: Vec<Test> = Vec::new();
    for (fi, f) in kept.iter().enumerate() {
        for (ti, t) in targets.iter().enumerate() {
            let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
            let (mut yes, mut no) = (Vec::new(), Vec::new());
            let (mut px, mut py, mut pz) = (Vec::new(), Vec::new(), Vec::new());
            for (i, m) in models.iter().enumerate() {
                let (Some(&v), Some(r)) = (f.values.get(&m.id), t.resid[i]) else {
                    continue;
                };
                x.push(v);
                y.push(r);
                z.push(years[i]);
                if v > 0.5 {
                    yes.push(r);
                } else {
                    no.push(r);
                }
                if let Some(yr) = years[i] {
                    px.push(v);
                    py.push(r);
                    pz.push(yr);
                }
            }
            if x.len() < min_n {
                continue;
            }
            let (Some(rho), Some(p)) = (spearman(&x, &y), permutation_p(&x, &y, SHUFFLES, SEED)) else {
                continue;
            };
            let rho_year = if px.len() >= MIN_YEAR_N {
                partial_spearman(&px, &py, &pz)
            } else {
                None
            };
            let diff = (f.boolean && !yes.is_empty() && !no.is_empty()).then(|| mean(&yes) - mean(&no));
            tests.push(Test {
                fi,
                ti,
                n: x.len(),
                rho,
                p,
                rho_year,
                diff,
                n_true: yes.len(),
                n_false: no.len(),
            });
        }
    }
    let qs = bh_qvalues(&tests.iter().map(|t| t.p).collect::<Vec<_>>());
    let n_tests = tests.len();
    let mut leads: Vec<Lead> = tests
        .into_iter()
        .zip(qs)
        .map(|(t, q)| {
            let (f, tg) = (kept[t.fi], &targets[t.ti]);
            Lead {
                feature: f.key.clone(),
                label: f.label.clone(),
                boolean: f.boolean,
                target: tg.name.clone(),
                pooled: tg.pooled,
                n: t.n,
                rho: t.rho,
                p: t.p,
                q,
                rho_year: t.rho_year,
                diff: t.diff,
                n_true: t.n_true,
                n_false: t.n_false,
            }
        })
        .collect();
    leads.sort_by(|a, b| {
        b.pooled
            .cmp(&a.pooled)
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| b.rho.abs().partial_cmp(&a.rho.abs()).unwrap_or(Ordering::Equal))
            .then_with(|| a.feature.cmp(&b.feature))
    });

    // 4. release year against the pooled residual
    let year = pooled_year(models, &pooled);

    Analysis {
        models: models.len(),
        kept: kept.iter().map(|f| f.key.clone()).collect(),
        size_proxies,
        benches: used,
        tests: n_tests,
        year,
        leads,
    }
}

fn pooled_year(models: &[Model], pooled: &[Option<f64>]) -> Option<YearLead> {
    let (x, y): (Vec<f64>, Vec<f64>) = models
        .iter()
        .zip(pooled)
        .filter_map(|(m, r)| Some((m.year?, (*r)?)))
        .unzip();
    let rho = spearman(&x, &y)?;
    Some(YearLead {
        n: x.len(),
        rho,
        p: permutation_p(&x, &y, SHUFFLES, SEED),
    })
}

// ---------- loading ----------

struct Loaded {
    models: Vec<Model>,
    features: Vec<Feature>,
    /// Catalogue keys with enough values that the explicit skip list dropped.
    skipped: Vec<String>,
    benches: Vec<Bench>,
}

fn load(conn: &Connection, a: &Args) -> Result<Loaded> {
    let catalogue: BTreeMap<String, Field> = spec_fields::fields()?.into_iter().map(|f| (f.key.clone(), f)).collect();
    let numeric = |key: &str| {
        catalogue
            .get(key)
            .is_some_and(|f| matches!(f.vtype.as_str(), "int" | "real" | "bool"))
    };

    let mut models = Vec::new();
    let mut vals: HashMap<String, HashMap<i64, f64>> = HashMap::new();
    let mut st = conn.prepare(
        "select id, params_total, coalesce(release_date, weights_release_date, api_release_date), is_moe, is_multimodal, context_length
         from models where access_type='open_weights' and params_total > 0 order by id",
    )?;
    for r in st.query_map((), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, f64>(1)?,
            r.get::<_, Option<String>>(2)?,
            [
                r.get::<_, Option<f64>>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<f64>>(5)?,
            ],
        ))
    })? {
        let (id, params, date, cols) = r?;
        models.push(Model {
            id,
            params,
            year: date.as_deref().and_then(year_fraction),
        });
        for (key, v) in MODEL_COLUMN_FEATURES.iter().zip(cols) {
            if let Some(v) = v.filter(|v| v.is_finite()) {
                vals.entry((*key).to_string()).or_default().insert(id, v);
            }
        }
    }
    let ids: HashSet<i64> = models.iter().map(|m| m.id).collect();

    let mut st = conn.prepare(
        "select model_id, key, coalesce(value_real, value_int::float8) from model_params
         where stage = '' and (value_real is not null or value_int is not null)",
    )?;
    for r in st.query_map((), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?))
    })? {
        let (id, key, v) = r?;
        if ids.contains(&id) && v.is_finite() && numeric(&key) {
            vals.entry(key).or_default().insert(id, v);
        }
    }
    // derived: FFN width over hidden width
    if let (Some(inter), Some(hidden)) = (vals.get("intermediate_size"), vals.get("hidden_size")) {
        let ratio: HashMap<i64, f64> = inter
            .iter()
            .filter_map(|(id, i)| hidden.get(id).filter(|h| **h > 0.0).map(|h| (*id, i / h)))
            .collect();
        vals.insert(FFN_RATIO.to_string(), ratio);
    }

    let mut features = Vec::new();
    let mut skipped = Vec::new();
    for (key, values) in vals {
        if values.len() < a.min_n {
            continue;
        }
        if skipped_by_list(&key) {
            skipped.push(key);
            continue;
        }
        let (label, boolean) = match catalogue.get(&key) {
            Some(f) => (f.label.clone(), f.vtype == "bool"),
            None => ("FFN ratio (intermediate / hidden size)".to_string(), false),
        };
        features.push(Feature {
            key,
            label,
            boolean,
            values,
        });
    }
    features.sort_by(|x, y| x.key.cmp(&y.key));
    skipped.sort();

    let benches = load_benches(conn, a, &ids)?;
    Ok(Loaded {
        models,
        features,
        skipped,
        benches,
    })
}

/// One best clean value per model and benchmark (as `report bench`: no dup/mirror/flagged rows, 0..=100, overall subset,
/// no lmarena, merged benchmarks folded into their target).
fn load_benches(conn: &Connection, a: &Args, ids: &HashSet<i64>) -> Result<Vec<Bench>> {
    let mut by_id: BTreeMap<i64, Bench> = BTreeMap::new();
    let mut st = conn.prepare(
        "select e.benchmark_id, b.name||coalesce(' '||b.version,''), b.higher_is_better, e.model_id, max(e.value_pct)
         from eval_results e join sources s on s.id=e.source_id join benchmarks b on b.id=e.benchmark_id
         where e.dup_of is null and e.mirror_of is null and e.qa_flag is null and e.value_pct between 0 and 100
           and s.name<>'lmarena' and b.merged_into is null and (e.subset is null or e.subset in ('','overall'))
         group by 1, 2, 3, 4",
    )?;
    for r in st.query_map((), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
        ))
    })? {
        let (bid, name, hib, model, v) = r?;
        if !ids.contains(&model) {
            continue;
        }
        by_id
            .entry(bid)
            .or_insert_with(|| Bench {
                name,
                higher_is_better: hib != Some(0),
                scores: HashMap::new(),
            })
            .scores
            .insert(model, v);
    }
    let mut benches: Vec<Bench> = by_id.into_values().collect();
    if !a.bench.is_empty() {
        let want: Vec<String> = a.bench.iter().map(|s| s.to_lowercase()).collect();
        benches.retain(|b| want.contains(&b.name.to_lowercase()));
        if benches.is_empty() {
            bail!("no benchmark named {:?} has scores for open-weights models", a.bench);
        }
    }
    benches.sort_by(|x, y| x.name.cmp(&y.name));
    Ok(benches)
}

// ---------- output ----------

fn direction(rho: f64, boolean: bool) -> &'static str {
    match (boolean, rho >= 0.0) {
        (false, true) => "higher goes with better",
        (false, false) => "lower goes with better",
        (true, true) => "true goes with better",
        (true, false) => "false goes with better",
    }
}

fn opt(v: Option<f64>, digits: usize) -> String {
    v.map_or_else(|| "-".to_string(), |v| format!("{v:+.digits$}"))
}

fn lead_json(l: &Lead) -> Value {
    json!({
        "feature": l.feature,
        "label": l.label,
        "target": l.target,
        "pooled": l.pooled,
        "n": l.n,
        "rho": l.rho,
        "p": l.p,
        "q": l.q,
        "rho_controlling_year": l.rho_year,
        "direction": direction(l.rho, l.boolean),
        "boolean": l.boolean,
        "mean_diff_true_minus_false": l.diff,
        "n_true": l.n_true,
        "n_false": l.n_false,
    })
}

fn header_line(an: &Analysis, skipped: usize) -> String {
    format!(
        "{} models, {} features kept, {} dropped as size proxies ({}; {} more skipped by the explicit list), {} benchmarks used, {} tests",
        an.models,
        an.kept.len(),
        an.size_proxies.len(),
        if an.size_proxies.is_empty() {
            "none".to_string()
        } else {
            an.size_proxies.join(", ")
        },
        skipped,
        an.benches.len(),
        an.tests
    )
}

fn year_line(y: Option<&YearLead>) -> String {
    match y {
        Some(y) => format!(
            "release year vs pooled residual: rho {:+.2} (n {}, p {})",
            y.rho,
            y.n,
            y.p.map_or_else(|| "-".to_string(), |p| format!("{p:.3}"))
        ),
        None => "release year vs pooled residual: not computed (no release dates or no pooled target)".to_string(),
    }
}

fn text(an: &Analysis, skipped: usize, all: bool) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "{}", header_line(an, skipped));
    let _ = writeln!(s, "{CAVEAT}");
    let _ = writeln!(s, "{}", year_line(an.year.as_ref()));
    let shown: Vec<&Lead> = an.leads.iter().filter(|l| all || l.q <= MAX_Q).collect();
    let _ = writeln!(
        s,
        "showing {} of {} tests ({}); rho_yr = partial rho controlling for release year",
        shown.len(),
        an.tests,
        if all { "all" } else { "q <= 0.2" }
    );
    if shown.is_empty() {
        return s;
    }
    let _ = writeln!(
        s,
        "{:<30} {:<26} {:>4} {:>6} {:>6} {:>6} {:>6}  {:<24} true-false",
        "feature", "target", "n", "rho", "rho_yr", "p", "q", "direction"
    );
    for l in shown {
        let diff = match l.diff {
            Some(d) => format!("{d:+.2} ({} vs {})", l.n_true, l.n_false),
            None => String::new(),
        };
        let _ = writeln!(
            s,
            "{:<30} {:<26} {:>4} {:>+6.2} {:>6} {:>6.3} {:>6.3}  {:<24} {}",
            l.feature,
            l.target,
            l.n,
            l.rho,
            opt(l.rho_year, 2),
            l.p,
            l.q,
            direction(l.rho, l.boolean),
            diff
        );
    }
    s
}

fn json_out(an: &Analysis, skipped: &[String], all: bool) -> String {
    let rows: Vec<Value> = an.leads.iter().filter(|l| all || l.q <= MAX_Q).map(lead_json).collect();
    json!({
        "models": an.models,
        "features_kept": an.kept.len(),
        "kept": an.kept,
        "size_proxies": an.size_proxies,
        "skipped_by_list": skipped,
        "benchmarks": an.benches,
        "tests": an.tests,
        "caveat": CAVEAT,
        "year": an.year.as_ref().map(|y| json!({"n": y.n, "rho": y.rho, "p": y.p})),
        "rows": rows,
    })
    .to_string()
}

#[allow(clippy::print_stdout)]
pub fn run(a: &Args) -> Result<()> {
    let conn = db::open_ro()?;
    let d = load(&conn, a).context("load models, specs and benchmark results")?;
    eprintln!(
        "static-quality: {} models, {} candidate features, {} benchmarks loaded",
        d.models.len(),
        d.features.len(),
        d.benches.len()
    );
    let an = analyse(&d.models, &d.features, &d.benches, a.min_n);
    if a.json {
        println!("{}", json_out(&an, &d.skipped, a.all));
    } else {
        print!("{}", text(&an, d.skipped.len(), a.all));
    }
    eprintln!("static-quality: {} tests over {} targets", an.tests, an.benches.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn ranks_average_ties() {
        assert_eq!(ranks(&[10.0, 20.0, 20.0, 30.0]), vec![1.0, 2.5, 2.5, 4.0]);
        assert_eq!(ranks(&[3.0, 1.0, 2.0]), vec![3.0, 1.0, 2.0]);
    }

    #[test]
    fn spearman_of_monotone_series_is_one_and_reverse_is_minus_one() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert!(close(spearman(&x, &[1.0, 4.0, 9.0, 16.0, 100.0]).unwrap_or(0.0), 1.0));
        assert!(close(spearman(&x, &[9.0, 7.0, 5.0, 3.0, 1.0]).unwrap_or(0.0), -1.0));
        assert_eq!(spearman(&x, &[2.0; 5]), None);
        assert_eq!(spearman(&x[..2], &x[..2]), None);
    }

    #[test]
    fn spearman_with_ties_matches_hand_computation() {
        // ranks y = 1.5 1.5 3 4, ranks x = 1 2 3 4: sxy 4.5, sxx 5, syy 4.5 -> 4.5 / sqrt(22.5)
        let r = spearman(&[1.0, 2.0, 3.0, 4.0], &[1.0, 1.0, 2.0, 3.0]).unwrap_or(0.0);
        assert!(close(r, 4.5 / 22.5_f64.sqrt()), "{r}");
    }

    #[test]
    fn ols_recovers_a_known_line_and_residuals_sum_to_zero() {
        // x 1..4, y 2 4 5 9: slope 11/5 = 2.2, intercept 5 - 2.2*2.5 = -0.5
        let (a, b) = ols_fit(&[1.0, 2.0, 3.0, 4.0], &[2.0, 4.0, 5.0, 9.0]).unwrap_or((0.0, 0.0));
        assert!(close(a, -0.5) && close(b, 2.2), "{a} {b}");
        let r = ols_residuals(&[1.0, 2.0, 3.0, 4.0], &[2.0, 4.0, 5.0, 9.0]).unwrap_or_default();
        for (got, want) in r.iter().zip([0.3, 0.1, -1.1, 0.7]) {
            assert!(close(*got, want), "{r:?}");
        }
        assert!(r.iter().sum::<f64>().abs() < 1e-9);
        assert_eq!(ols_fit(&[2.0, 2.0, 2.0], &[1.0, 2.0, 3.0]), None);
    }

    #[test]
    fn bh_q_values_match_hand_computation() {
        // m = 4: p*m/rank = 0.04, 0.04, 0.04, 0.5; running minimum from the top keeps them
        let q = bh_qvalues(&[0.01, 0.02, 0.03, 0.5]);
        for (got, want) in q.iter().zip([0.04, 0.04, 0.04, 0.5]) {
            assert!(close(*got, want), "{q:?}");
        }
        // input order is kept, and values cap at 1
        let q = bh_qvalues(&[0.9, 0.001]);
        assert!(close(q[0], 0.9) && close(q[1], 0.002), "{q:?}");
    }

    #[test]
    fn partial_spearman_matches_the_closed_form() {
        // rxy 0.485714, rxz 0.885714, ryz 0.828571 -> (rxy - rxz*ryz) / sqrt((1-rxz^2)(1-ryz^2)) = -0.95479
        let x = [1.0, 3.0, 2.0, 5.0, 4.0, 6.0];
        let y = [2.0, 1.0, 4.0, 3.0, 6.0, 5.0];
        let z = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let p = partial_spearman(&x, &y, &z).unwrap_or(0.0);
        assert!((p + 0.95479).abs() < 1e-4, "{p}");
        // identical series stay perfectly correlated; a series that is z itself leaves nothing to correlate
        assert!(close(partial_spearman(&y, &y, &z).unwrap_or(0.0), 1.0));
        assert_eq!(partial_spearman(&z, &y, &z), None);
    }

    #[test]
    fn permutation_p_is_reproducible_and_small_for_a_perfect_series() {
        let x: Vec<f64> = (0..8).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| v * v).collect();
        let p = permutation_p(&x, &y, 500, SEED).unwrap_or(1.0);
        assert!(p < 0.01, "{p}");
        assert_eq!(Some(p), permutation_p(&x, &y, 500, SEED));
        // unrelated series: far from significant
        let z = [3.0, 7.0, 1.0, 6.0, 0.0, 5.0, 2.0, 4.0];
        assert!(permutation_p(&x, &z, 500, SEED).unwrap_or(0.0) > 0.2);
    }

    #[test]
    fn year_fraction_parses_dates_and_rejects_junk() {
        assert_eq!(year_fraction("2024-07-01"), Some(2024.5));
        assert_eq!(year_fraction("2025-01-15 10:00:00"), Some(2025.0));
        assert_eq!(year_fraction("n/a"), None);
        assert_eq!(year_fraction("99"), None);
    }

    #[test]
    fn skip_list_covers_sizes_and_keeps_architecture_choices() {
        for k in [
            "params_total",
            "params_embedding",
            "min_vram_int4_bytes",
            "speed_est_tps_mac_int4",
            "kv_cache_bytes_per_token",
        ] {
            assert!(skipped_by_list(k), "{k}");
        }
        for k in [
            "depth_width_ratio",
            "head_dim",
            "gqa_group_size",
            "norm_eps",
            "rope_theta",
            "embedding_share_pct",
            "tokc_code_share",
            "meas_alpha_median",
            "vocab_size",
        ] {
            assert!(!skipped_by_list(k), "{k}");
        }
    }

    #[test]
    fn pooled_residual_needs_three_benchmarks() {
        let a = vec![Some(1.0), Some(-1.0), None];
        let b = vec![Some(2.0), Some(-2.0), Some(0.0)];
        let c = vec![Some(1.0), Some(-1.0), Some(5.0)];
        let p = pooled_residuals(&[a, b, c], 3);
        // model 0 is above average in two of three benchmarks, model 1 below; model 2 has only two benchmarks
        assert!(p[0].is_some_and(|v| v > 0.5) && p[1].is_some_and(|v| v < -0.5), "{p:?}");
        assert_eq!(p[2], None);
    }
}
