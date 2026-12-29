//! `zoo import analysis <slug> <json>...`: loads the output of elbowgrease `scripts/ckpt.py` (inspect, stats, lineage, compress)
//! and `scripts/probe.py` into the registry.
//!
//! New command, no Python original. Each file is stored whole in `raw_imports` (external id `<slug>#<kind>.json`, source
//! `ckpt` for weight analysis, `probe_<device>` for behavioural probes, so the same probe on cuda and on cpu stays two
//! rows), and a curated set of scalars (`meas_*` in seeds/spec_fields.csv) goes through `field_provenance` with method
//! `calc`: the provenance methods have no "measured", and a new one would be a schema decision for the owner. The source
//! row says it was measured. Every value carries its context in `raw_value`: `device`, `dtype`, `n` and `n_unit` (sample size).
//! Selection and the write to `model_params` use the same code as `zoo derive specs` (`Writer::select`).
//!
//! `lineage` files describe the child B against the parent A (`ckpt.py lineage A B`): `<slug>` is B.
//! Parsing is pure (`parse`), the database part is `import`. Re-importing the same file changes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args as ClapArgs;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::db::{self, Connection, OptionalExt, params};
use crate::derive::spec_fields;
use crate::derive::specs::write::Writer;

/// The provenance method: a value measured by us from the weights or from a forward pass.
const METHOD: &str = "measured";
const CONF: f64 = 0.8;

#[derive(ClapArgs)]
pub struct Args {
    /// Registry slug of the model the files describe (for `lineage`: the child, the second model of `ckpt.py lineage A B`).
    pub slug: String,
    /// JSON files written by ckpt.py (`--out`) or probe.py (`--out`).
    #[arg(required = true)]
    pub files: Vec<PathBuf>,
}

/// One scalar to record, with how it was measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Meas {
    pub key: &'static str,
    pub value: Value,
    /// `device`, `dtype`, `n`, `n_unit` and whatever else qualifies the number.
    pub ctx: Value,
}

#[derive(Debug)]
pub struct Parsed {
    /// `ckpt.stats`, `probe` ...: part of the raw import's external id.
    pub kind: &'static str,
    /// Source row name.
    pub source: String,
    pub meas: Vec<Meas>,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub raw: usize,
    pub values: usize,
    pub kinds: Vec<&'static str>,
}

fn ctx(device: &str, dtype: &str, n: Value, unit: &str) -> Value {
    json!({"device": device, "dtype": dtype, "n": n, "n_unit": unit})
}

fn with(mut c: Value, extra: Value) -> Value {
    if let (Some(a), Some(b)) = (c.as_object_mut(), extra.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
    c
}

fn f(v: &Value, ptr: &str) -> Option<f64> {
    v.pointer(ptr)?.as_f64()
}

fn s<'a>(v: &'a Value, ptr: &str) -> Option<&'a str> {
    v.pointer(ptr)?.as_str()
}

fn meas(key: &'static str, value: impl Into<Value>, ctx: Value) -> Meas {
    Meas {
        key,
        value: value.into(),
        ctx,
    }
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

/// Distinct stored dtypes of the tensors of a ckpt.py file (`bfloat16`, `bfloat16+float32`).
fn dtypes_of(doc: &Value, only_with: Option<&str>) -> String {
    let mut set = BTreeSet::new();
    if let Some(t) = doc.get("tensors").and_then(Value::as_object) {
        for rec in t.values() {
            if only_with.is_none_or(|k| rec.get(k).is_some_and(|x| !x.is_null()))
                && let Some(d) = rec.get("dtype").and_then(Value::as_str)
            {
                set.insert(d.to_string());
            }
        }
    }
    if set.is_empty() {
        "unknown".into()
    } else {
        set.into_iter().collect::<Vec<_>>().join("+")
    }
}

/// Parameter-weighted mean of a per-component number of ckpt.py compress.
fn wavg(by_component: &Map<String, Value>, get: impl Fn(&Value) -> Option<f64>) -> Option<f64> {
    let (mut sum, mut weight) = (0.0, 0.0);
    for c in by_component.values() {
        let (Some(x), Some(w)) = (get(c), c.get("params").and_then(Value::as_f64)) else {
            continue;
        };
        sum += x * w;
        weight += w;
    }
    (weight > 0.0).then(|| sum / weight)
}

/// Which script wrote the file and the scalars in it. Fails on anything else.
pub fn parse(doc: &Value) -> Result<Parsed> {
    if let Some(cmd) = doc.get("cmd").and_then(Value::as_str) {
        let (kind, meas) = match cmd {
            "inspect" => ("ckpt.inspect", Vec::new()),
            "stats" => ("ckpt.stats", stats(doc)),
            "compress" => ("ckpt.compress", compress(doc)),
            "lineage" => ("ckpt.lineage", lineage(doc)),
            "static" => ("ckpt.static", statics(doc)),
            other => bail!("unknown ckpt.py command {other:?} (expected inspect, stats, lineage, compress, static)"),
        };
        return Ok(Parsed {
            kind,
            source: "ckpt".into(),
            meas,
        });
    }
    if doc
        .get("schema")
        .and_then(Value::as_str)
        .is_some_and(|x| x.starts_with("probe/"))
    {
        let dev = s(doc, "/model/device").unwrap_or("unknown");
        let dev: String = dev
            .split(':')
            .next()
            .unwrap_or("unknown")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        return Ok(Parsed {
            kind: "probe",
            source: format!("probe_{dev}"),
            meas: probe(doc),
        });
    }
    bail!("not ckpt.py output (no \"cmd\") and not probe.py output (no \"schema\": \"probe/...\")")
}

fn stats(doc: &Value) -> Vec<Meas> {
    let mut out = Vec::new();
    let tensors = doc.get("tensors").and_then(Value::as_object);
    let (mut alphas, mut sampled, mut n_ratio) = (Vec::new(), 0usize, 0usize);
    let mut worst: Option<(f64, &str)> = None;
    for (name, t) in tensors.into_iter().flatten() {
        if let Some(a) = t.get("alpha").and_then(Value::as_f64) {
            alphas.push(a);
            if t.get("svd_sampled").and_then(Value::as_bool) == Some(true) {
                sampled += 1;
            }
        }
        if let Some(r) = t.get("channel_outlier_ratio").and_then(Value::as_f64) {
            n_ratio += 1;
            if worst.is_none_or(|w| r > w.0) {
                worst = Some((r, name));
            }
        }
    }
    let max_dim = doc.get("max_dim").cloned().unwrap_or(Value::Null);
    let total = doc.get("n_tensors").cloned().unwrap_or(Value::Null);
    let n_alpha = alphas.len();
    if let Some(med) = median(&mut alphas) {
        out.push(meas(
            "meas_alpha_median",
            med,
            with(
                ctx(
                    "cpu",
                    &dtypes_of(doc, Some("alpha")),
                    json!(n_alpha),
                    "weight matrices with a spectrum fit",
                ),
                json!({"compute_dtype": "float64 (float32 above 1M elements)", "max_dim": max_dim,
                       "sampled_matrices": sampled, "tensors_in_file": total}),
            ),
        ));
    }
    if let Some((r, name)) = worst {
        out.push(meas(
            "meas_outlier_ratio_max",
            r,
            with(
                ctx(
                    "cpu",
                    &dtypes_of(doc, Some("channel_outlier_ratio")),
                    json!(n_ratio),
                    "matrices",
                ),
                json!({"tensor": name, "compute_dtype": "float32", "rule": "column max over median column max"}),
            ),
        ));
    }
    if let Some(e) = doc.get("embedding").filter(|e| e.is_object()) {
        let vocab = e.get("vocab").cloned().unwrap_or(Value::Null);
        let n = e.get("sampled_rows").filter(|x| !x.is_null()).unwrap_or(&vocab).clone();
        let dtype = e
            .get("tensor")
            .and_then(Value::as_str)
            .and_then(|t| tensors?.get(t))
            .and_then(|t| t.get("dtype")?.as_str())
            .unwrap_or("unknown");
        let base = ctx("cpu", dtype, n, "embedding rows");
        let extra = json!({"tensor": e.get("tensor"), "vocab": vocab, "dim": e.get("dim"), "compute_dtype": "float32"});
        if let Some(c) = f(e, "/mean_pairwise_cos") {
            out.push(meas(
                "meas_embed_anisotropy",
                c,
                with(
                    base.clone(),
                    with(
                        extra.clone(),
                        json!({"rule": "mean cosine over a random sample of unit rows"}),
                    ),
                ),
            ));
        }
        if let Some(g) = e.get("n_low_norm_z3").and_then(Value::as_i64) {
            let examples: Vec<&Value> = e
                .get("undertrained_candidates")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|c| c.get("token"))
                .take(3)
                .collect();
            let mut more = json!({"rule": "embedding row norm below median - 3 robust sigmas (MAD)"});
            if g > 0 {
                more["examples"] = json!(examples);
            }
            out.push(meas("meas_glitch_tokens", g, with(base, with(extra, more))));
        }
    }
    if let Some(h) = doc.get("heads").filter(|h| h.is_object())
        && let Some(dead) = h.get("dead_heads").and_then(Value::as_array)
    {
        let layers = h.get("per_layer").and_then(Value::as_object).map_or(0, Map::len);
        out.push(meas(
            "meas_dead_heads",
            dead.len(),
            with(
                ctx(
                    "cpu",
                    &dtypes_of(doc, None),
                    h.get("n_head").cloned().unwrap_or(Value::Null),
                    "query heads per layer",
                ),
                json!({"layers_analyzed": layers, "rule": "output-projection norm of the head under 0.1x the layer median"}),
            ),
        ));
    }
    out
}

fn compress(doc: &Value) -> Vec<Meas> {
    let mut out = Vec::new();
    let Some(bc) = doc.get("by_component").and_then(Value::as_object) else {
        return out;
    };
    let base = ctx(
        "cpu",
        &dtypes_of(doc, None),
        doc.get("total_params").cloned().unwrap_or(Value::Null),
        "weights quantised",
    );
    let extra = json!({"n_tensors": doc.get("n_tensors"), "max_dim": doc.get("max_dim"),
        "weighting": "mean over components weighted by parameters; per tensor ||dW||_F / ||W||_F"});
    if let Some(x) = wavg(bc, |c| f(c, "/mean_rel_err/int4")) {
        out.push(meas(
            "meas_int4_rel_err",
            x,
            with(
                base.clone(),
                with(
                    extra.clone(),
                    json!({"scheme": "symmetric absmax, group 128, round-to-nearest"}),
                ),
            ),
        ));
    }
    if let Some(x) = wavg(bc, |c| f(c, "/mean_rel_err/int8")) {
        out.push(meas(
            "meas_int8_rel_err",
            x,
            with(
                base.clone(),
                with(
                    extra.clone(),
                    json!({"scheme": "symmetric absmax per output row, round-to-nearest"}),
                ),
            ),
        ));
    }
    if let Some(x) = wavg(bc, |c| f(c, "/lowrank_saving_frac")) {
        out.push(meas(
            "meas_lowrank_saving",
            x,
            with(
                base,
                with(
                    extra,
                    json!({"target_rel_err": doc.get("target_rel_err"),
                           "note": "rank is a lower bound where the spectrum was sampled (max_dim)"}),
                ),
            ),
        ));
    }
    out
}

fn lineage(doc: &Value) -> Vec<Meas> {
    let mut out = Vec::new();
    let Some(sum) = doc.get("summary").filter(|x| x.is_object()) else {
        return out;
    };
    let base = with(
        ctx(
            "cpu",
            "as stored",
            sum.get("n_common").cloned().unwrap_or(Value::Null),
            "shared tensors",
        ),
        json!({"parent": doc.get("model_a"), "child": doc.get("model_b"), "n_only_parent": sum.get("n_only_a"),
               "n_only_child": sum.get("n_only_b"), "n_shape_mismatch": sum.get("n_shape_mismatch"),
               "median_tensor_cos": sum.get("median_tensor_cos"), "frac_identical": sum.get("frac_identical")}),
    );
    if let Some(p) = doc.get("model_a").and_then(Value::as_str) {
        out.push(meas("meas_lineage_parent", p, base.clone()));
    }
    if let Some(x) = f(sum, "/global_cos") {
        out.push(meas("meas_lineage_cos", x, base.clone()));
    }
    if let Some(x) = f(sum, "/global_rel_dist") {
        out.push(meas("meas_lineage_rel_dist", x, base.clone()));
    }
    if let Some(v) = s(sum, "/verdict") {
        out.push(meas("meas_lineage_verdict", v, base.clone()));
    }
    picked(doc, &LINEAGE_EXTRA, &base, &mut out);
    out
}

/// (JSON pointer, spec key): values copied as they are when present and not null.
type Picks = [(&'static str, &'static str)];

/// The delta classification and the invariant fingerprint of `ckpt.py lineage` (issue #1, items 75-78 and 87).
const LINEAGE_EXTRA: [(&str, &str); 12] = [
    ("/delta_class/delta_kind", "meas_delta_kind"),
    (
        "/delta_class/abliteration/abliteration_score",
        "meas_abliteration_score",
    ),
    ("/delta_class/abliteration/abliterated", "meas_abliterated"),
    ("/delta_class/model_edit/model_edit", "meas_model_edit"),
    ("/delta_class/model_edit/edited_layers", "meas_edited_layers"),
    ("/delta_class/requant/requant_score", "meas_requant_score"),
    ("/delta_class/requant/bits", "meas_requant_bits"),
    ("/delta_class/frozen/frozen_param_share", "meas_frozen_param_share"),
    ("/delta_class/frozen/recipe_guess", "meas_recipe_guess"),
    ("/invariant_fingerprint/vocab_gram_corr", "meas_vocab_gram_corr"),
    (
        "/invariant_fingerprint/invariant_spectrum_corr_mean",
        "meas_invariant_spectrum_corr",
    ),
    ("/invariant_fingerprint/hidden_lineage", "meas_hidden_lineage"),
];

/// The sections of `ckpt.py static` (issue #1, items 79-86). Estimates: none is calibrated on real models yet.
const STATIC: [(&str, &str); 19] = [
    ("/fake_precision/true_precision", "meas_true_precision"),
    ("/fake_precision/fake_precision", "meas_fake_precision"),
    ("/fake_precision/wasted_bytes", "meas_wasted_bytes"),
    ("/init_fossil/fossil_share_mean", "meas_init_fossil_share"),
    ("/init_fossil/sigma_over_init_median", "meas_init_sigma_ratio"),
    ("/script_trained/untrained_share", "meas_untrained_token_share"),
    ("/script_trained/scripts_trained", "meas_scripts_trained"),
    ("/script_trained/per_script", "meas_untrained_by_script"),
    ("/frequency_recovery/spearman_norm_vs_proxy", "meas_freq_norm_corr"),
    ("/frequency_recovery/year_peak", "meas_year_peak"),
    ("/frequency_recovery/year_last_strong", "meas_year_last_strong"),
    ("/position_embeddings/trained_positions", "meas_trained_positions"),
    ("/rope_bands/positional_share", "meas_rope_positional_share"),
    ("/rope_bands/low_band_energy_share", "meas_rope_low_band_share"),
    ("/neuron_to_vocab/monosemantic_share", "meas_neuron_mono_share"),
    ("/neuron_to_vocab/ov_copy_head_share", "meas_ov_copy_head_share"),
    ("/neuron_to_vocab/bigram_direct/self_map_share", "meas_direct_self_map"),
    (
        "/static_routing/static_load_entropy_norm",
        "meas_static_routing_entropy",
    ),
    ("/static_routing/specialised_experts", "meas_static_specialised_experts"),
];

fn picked(doc: &Value, picks: &Picks, ctx: &Value, out: &mut Vec<Meas>) {
    for (ptr, key) in picks {
        if let Some(v) = doc.pointer(ptr).filter(|v| !v.is_null()) {
            out.push(meas(key, v.clone(), ctx.clone()));
        }
    }
}

fn statics(doc: &Value) -> Vec<Meas> {
    let mut out = Vec::new();
    let base = with(
        ctx("cpu", "as stored", Value::Null, "tensors"),
        json!({"calibrated": false, "tokenizer": doc.get("tokenizer")}),
    );
    picked(doc, &STATIC, &base, &mut out);
    out
}

/// One probe's result, unless it was skipped or failed.
fn res<'a>(doc: &'a Value, k: &str) -> Option<&'a Value> {
    doc.get("results")?
        .get(k)
        .filter(|r| r.is_object() && r.get("status").is_none())
}

fn probe(doc: &Value) -> Vec<Meas> {
    let mut out = Vec::new();
    let dev = s(doc, "/model/device").unwrap_or("unknown");
    let dtype = s(doc, "/model/dtype").unwrap_or("unknown");
    let base = |n: Value, unit: &str| ctx(dev, dtype, n, unit);
    let text_cats = doc.get("text_categories").cloned().unwrap_or(Value::Null);
    if let Some(sp) = res(doc, "speed") {
        let d = s(sp, "/device").unwrap_or(dev);
        let t = s(sp, "/dtype").unwrap_or(dtype);
        let extra = json!({"batch": sp.get("batch"), "decode_kv_cache": sp.get("decode_kv_cache"),
            "peak_mem_mb": sp.get("peak_mem_mb"), "mem_kind": sp.get("mem_kind"), "timing": "after one warm-up pass"});
        if let Some(x) = f(sp, "/prefill_tok_s") {
            out.push(meas(
                "meas_prefill_tok_s",
                x,
                with(
                    ctx(
                        d,
                        t,
                        sp.get("prefill_len").cloned().unwrap_or(Value::Null),
                        "prompt tokens per pass",
                    ),
                    extra.clone(),
                ),
            ));
        }
        if let Some(x) = f(sp, "/decode_tok_s") {
            out.push(meas(
                "meas_decode_tok_s",
                x,
                with(
                    ctx(
                        d,
                        t,
                        sp.get("decode_new_tokens").cloned().unwrap_or(Value::Null),
                        "decoded tokens",
                    ),
                    extra,
                ),
            ));
        }
    }
    if let Some(p) = res(doc, "ppl")
        && let Some(all) = p.pointer("/by_category/_all")
    {
        let c = with(
            base(all.get("tokens").cloned().unwrap_or(Value::Null), "scored tokens"),
            json!({"seq": p.get("seq"), "windows_per_category": p.get("windows_per_cat"), "categories": text_cats}),
        );
        if let Some(x) = f(all, "/ppl") {
            out.push(meas("meas_ppl", x, c.clone()));
        }
        if let Some(x) = f(all, "/bits_per_byte") {
            out.push(meas("meas_bits_per_byte", x, c.clone()));
        }
        let cats: Map<String, Value> = p
            .get("by_category")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(k, _)| k.as_str() != "_all")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !cats.is_empty() {
            out.push(meas("meas_ppl_by_category", Value::Object(cats), c));
        }
    }
    if let Some(q) = res(doc, "quantdmg") {
        let b = q.get("baseline").cloned().unwrap_or(Value::Null);
        let schemes = q.get("schemes").and_then(Value::as_object);
        for (name, sch) in schemes.into_iter().flatten() {
            let key = if name.starts_with("int8") {
                "meas_int8_ppl_ratio"
            } else if name.starts_with("int4") {
                "meas_int4_ppl_ratio"
            } else {
                continue;
            };
            if let Some(x) = f(sch, "/ppl_ratio") {
                out.push(meas(
                    key,
                    x,
                    with(
                        ctx(
                            dev,
                            s(&b, "/dtype").unwrap_or(dtype),
                            b.get("tokens").cloned().unwrap_or(Value::Null),
                            "scored tokens",
                        ),
                        json!({"scheme": name, "bits": sch.get("bits"), "group": sch.get("group"), "ppl": sch.get("ppl"),
                               "baseline_ppl": b.get("ppl"), "scope": q.get("scope"), "n_tensors": q.get("n_tensors")}),
                    ),
                ));
            }
        }
    }
    if let Some(c) = res(doc, "calib") {
        let cx = with(
            base(c.get("tokens").cloned().unwrap_or(Value::Null), "scored tokens"),
            json!({"top1_acc": c.get("top1_acc"), "nll": c.get("nll"), "mean_confidence": c.get("mean_confidence")}),
        );
        if let Some(x) = f(c, "/ece") {
            out.push(meas("meas_ece", x, cx.clone()));
        }
        if let Some(x) = f(c, "/mean_entropy_nats") {
            out.push(meas("meas_entropy_nats", x, cx));
        }
    }
    if let Some(a) = res(doc, "attn") {
        let counts = ["sink", "local", "global"]
            .iter()
            .map(|k| a.pointer(&format!("/head_class_counts/{k}")).and_then(Value::as_i64))
            .collect::<Vec<_>>();
        let cx = with(
            base(a.get("samples").cloned().unwrap_or(Value::Null), "text windows"),
            json!({"seq": a.get("seq"), "bos_prepended": a.get("bos_prepended"), "window": a.get("window"),
                   "thresholds": a.get("thresholds"), "heads_total": counts.iter().flatten().sum::<i64>()}),
        );
        if let Some(Some(sink)) = counts.first() {
            out.push(meas("meas_sink_heads", *sink, cx.clone()));
        }
        if let Some(x) = f(a, "/mean_first_token_mass") {
            out.push(meas("meas_sink_mass", x, cx));
        }
    }
    if let Some(c) = res(doc, "context")
        && let Some(by) = c.get("by_length").and_then(Value::as_object)
    {
        let (mut trials, mut right) = (0.0, 0.0);
        for v in by.values() {
            if let (Some(t), Some(a)) = (f(v, "/trials"), f(v, "/accuracy")) {
                trials += t;
                right += t * a;
            }
        }
        if trials > 0.0 {
            let cx = with(
                base(json!(trials as i64), "needle trials"),
                json!({"depths": c.get("depths"), "model_ctx": c.get("model_ctx"), "lengths": by.keys().collect::<Vec<_>>()}),
            );
            out.push(meas("meas_needle_acc", right / trials, cx.clone()));
            out.push(meas("meas_needle_by_length", Value::Object(by.clone()), cx));
        }
    }
    if let Some(e) = res(doc, "experts")
        && let Some(x) = f(e, "/mean_norm_entropy")
    {
        let layers = e.get("layers").and_then(Value::as_object).map_or(0, Map::len);
        out.push(meas(
            "meas_expert_load_entropy",
            x,
            with(
                base(json!(layers), "router layers"),
                json!({"n_experts": e.get("n_experts"), "topk": e.get("topk"), "categories": e.get("categories")}),
            ),
        ));
    }
    out
}

fn source_id(c: &Connection, name: &str) -> Result<i64> {
    let have: Option<i64> = c
        .query_row("select id from sources where name=?1", params![name], |r| r.get(0))
        .optional()?;
    if let Some(id) = have {
        return Ok(id);
    }
    Ok(c.insert(
        "insert into sources(name, priority, default_trust_tier, notes) values (?1, 16, 'B', ?2)",
        params![
            name,
            "Own measurement by elbowgrease scripts/ckpt.py (weights) or scripts/probe.py (behaviour), loaded by zoo import analysis; provenance method calc"
        ],
    )?)
}

/// Stores the whole file once (same bytes, same row) and returns its `raw_imports` id.
fn store_raw(c: &Connection, src: i64, external_id: &str, doc: &Value) -> Result<i64> {
    let body = doc.to_string();
    let sha = Sha256::digest(body.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    c.execute(
        "insert into raw_imports(source_id,external_id,payload,payload_sha256) values (?1,?2,?3,?4) on conflict do nothing",
        params![src, external_id, body, sha],
    )?;
    Ok(c.query_row(
        "select id from raw_imports where source_id=?1 and external_id=?2 and payload_sha256=?3",
        params![src, external_id, sha],
        |r| r.get(0),
    )?)
}

/// One provenance row per (model, field, method, source); a re-run updates it.
fn upsert(c: &Connection, model_id: i64, source: i64, raw_import: i64, m: &Meas, evidence: &Value) -> Result<()> {
    let existing: Option<i64> = c
        .query_row(
            "select id from field_provenance where entity='model_params' and entity_id=?1 and field=?2 and method=?3
               and source_id is not distinct from ?4 order by id limit 1",
            params![model_id, m.key, METHOD, source],
            |r| r.get(0),
        )
        .optional()?;
    let (value, raw) = (m.value.to_string(), evidence.to_string());
    match existing {
        Some(row) => {
            c.execute(
                "update field_provenance set value=?2, raw_value=?3, raw_import_id=?4, confidence=?5, fetched_at=current_date::text where id=?1",
                params![row, value, raw, raw_import, CONF],
            )?;
        }
        None => {
            c.execute(
                "insert into field_provenance(entity,entity_id,field,value,raw_value,source_id,raw_import_id,method,confidence,is_selected,fetched_at)
                 values ('model_params',?1,?2,?3,?4,?5,?6,?7,?8,0,current_date::text)",
                params![model_id, m.key, value, raw, source, raw_import, METHOD, CONF],
            )?;
        }
    }
    Ok(())
}

/// Loads parsed documents for one model into the open transaction.
pub fn import(tx: &Connection, slug: &str, docs: &[Value]) -> Result<Summary> {
    spec_fields::sync(tx)?;
    let model_id: i64 = tx
        .query_row("select id from models where slug=?1", params![slug], |r| r.get(0))
        .optional()?
        .with_context(|| format!("no model with slug {slug:?} in the registry"))?;
    let cat: BTreeMap<String, spec_fields::Field> =
        spec_fields::fields()?.into_iter().map(|x| (x.key.clone(), x)).collect();
    let mut sum = Summary::default();
    for doc in docs {
        let p = parse(doc)?;
        let src = source_id(tx, &p.source)?;
        let raw = store_raw(tx, src, &format!("{slug}#{}.json", p.kind), doc)?;
        sum.raw += 1;
        sum.kinds.push(p.kind);
        for m in &p.meas {
            if !cat.contains_key(m.key) {
                bail!("{} is not in seeds/spec_fields.csv", m.key);
            }
            let evidence = with(m.ctx.clone(), json!({"kind": p.kind, "model": slug}));
            upsert(tx, model_id, src, raw, m, &evidence)?;
            sum.values += 1;
        }
    }
    Writer::new(tx, &cat, None)?.select(model_id)?;
    Ok(sum)
}

fn read(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {} as JSON", path.display()))
}

pub fn run(args: &Args) -> Result<()> {
    let docs = args.files.iter().map(|p| read(p)).collect::<Result<Vec<_>>>()?;
    let conn = db::open()?;
    let tx = conn.transaction()?;
    let sum = import(&tx, &args.slug, &docs)?;
    tx.commit()?;
    eprintln!(
        "analysis: {}: {} values from {} files ({}); run `zoo derive specs` to refresh the rest",
        args.slug,
        sum.values,
        sum.raw,
        sum.kinds.join(", ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_and_delta_sections_are_picked_and_nulls_skipped() -> Result<()> {
        let p = parse(
            &json!({"cmd": "static", "fake_precision": {"true_precision": "bf16", "fake_precision": true,
            "wasted_bytes": 1024}, "init_fossil": {"fossil_share_mean": 0.25, "sigma_over_init_median": null},
            "position_embeddings": null}),
        )?;
        assert_eq!(p.kind, "ckpt.static");
        let keys: Vec<&str> = p.meas.iter().map(|m| m.key).collect();
        assert_eq!(
            keys,
            [
                "meas_true_precision",
                "meas_fake_precision",
                "meas_wasted_bytes",
                "meas_init_fossil_share"
            ]
        );
        assert_eq!(p.meas[0].ctx["calibrated"], json!(false));
        let p = parse(
            &json!({"cmd": "lineage", "model_a": "a", "model_b": "b", "summary": {"n_common": 3},
            "delta_class": {"delta_kind": "abliteration", "abliteration": {"abliterated": true}}}),
        )?;
        let get = |k: &str| p.meas.iter().find(|m| m.key == k).map(|m| m.value.clone());
        assert_eq!(get("meas_delta_kind"), Some(json!("abliteration")));
        assert_eq!(get("meas_abliterated"), Some(json!(true)));
        assert_eq!(get("meas_requant_bits"), None);
        Ok(())
    }

    const STATS: &str = include_str!("../../tests/fixtures/analysis/stats.json");
    const COMPRESS: &str = include_str!("../../tests/fixtures/analysis/compress.json");
    const LINEAGE: &str = include_str!("../../tests/fixtures/analysis/lineage.json");
    const PROBE: &str = include_str!("../../tests/fixtures/analysis/probe.json");
    const INSPECT: &str = include_str!("../../tests/fixtures/analysis/inspect.json");

    fn get<'a>(p: &'a Parsed, key: &str) -> Result<&'a Meas> {
        p.meas
            .iter()
            .find(|m| m.key == key)
            .with_context(|| format!("no {key} in {:?}", p.meas.iter().map(|m| m.key).collect::<Vec<_>>()))
    }

    fn num(p: &Parsed, key: &str) -> Result<f64> {
        get(p, key)?.value.as_f64().context("not a number")
    }

    #[test]
    fn median_of_even_and_odd_counts() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&mut []), None);
    }

    #[test]
    fn stats_alpha_is_the_median_over_matrices_and_records_its_sample() -> Result<()> {
        let p = parse(&serde_json::from_str(STATS)?)?;
        assert_eq!((p.kind, p.source.as_str()), ("ckpt.stats", "ckpt"));
        // alphas 3.09649, 4.86603, 6.49518, 11.2035: mean of the middle two
        assert!((num(&p, "meas_alpha_median")? - 5.680605).abs() < 1e-9);
        let c = &get(&p, "meas_alpha_median")?.ctx;
        assert_eq!(c["n"], 4);
        assert_eq!(c["device"], "cpu");
        assert_eq!(c["dtype"], "bfloat16");
        assert!((num(&p, "meas_outlier_ratio_max")? - 4.92308).abs() < 1e-9);
        assert_eq!(
            get(&p, "meas_outlier_ratio_max")?.ctx["tensor"],
            "model.layers.0.mlp.gate_proj.weight"
        );
        assert!((num(&p, "meas_embed_anisotropy")? - 0.450462).abs() < 1e-9);
        assert_eq!(get(&p, "meas_glitch_tokens")?.value, 0);
        assert_eq!(get(&p, "meas_glitch_tokens")?.ctx["n"], 49152);
        assert_eq!(get(&p, "meas_dead_heads")?.value, 0);
        Ok(())
    }

    #[test]
    fn compress_weights_the_error_by_parameters() -> Result<()> {
        let p = parse(&serde_json::from_str(COMPRESS)?)?;
        assert!((num(&p, "meas_int4_rel_err")? - 0.13697925).abs() < 1e-6);
        assert!((num(&p, "meas_int8_rel_err")? - 0.009294282).abs() < 1e-6);
        assert!((num(&p, "meas_lowrank_saving")? - 0.037137994).abs() < 1e-6);
        assert_eq!(get(&p, "meas_int4_rel_err")?.ctx["n"], 134515008);
        Ok(())
    }

    #[test]
    fn lineage_names_the_parent_and_its_cosine() -> Result<()> {
        let p = parse(&serde_json::from_str(LINEAGE)?)?;
        assert_eq!(get(&p, "meas_lineage_parent")?.value, "base-1b");
        assert!((num(&p, "meas_lineage_cos")? - 0.99731234).abs() < 1e-9);
        assert_eq!(get(&p, "meas_lineage_cos")?.ctx["n"], 290);
        assert!(
            get(&p, "meas_lineage_verdict")?
                .value
                .as_str()
                .is_some_and(|v| v.starts_with("same lineage"))
        );
        Ok(())
    }

    #[test]
    fn probe_values_carry_device_dtype_and_sample_size() -> Result<()> {
        let p = parse(&serde_json::from_str(PROBE)?)?;
        assert_eq!((p.kind, p.source.as_str()), ("probe", "probe_mps"));
        assert_eq!(num(&p, "meas_prefill_tok_s")?, 8604.3);
        assert_eq!(num(&p, "meas_decode_tok_s")?, 32.82);
        let c = &get(&p, "meas_decode_tok_s")?.ctx;
        assert_eq!(
            (c["device"].as_str(), c["dtype"].as_str(), c["n"].as_i64()),
            (Some("mps"), Some("bfloat16"), Some(32))
        );
        assert_eq!(num(&p, "meas_ppl")?, 19.493);
        assert_eq!(get(&p, "meas_ppl")?.ctx["n"], 4080);
        assert_eq!(get(&p, "meas_ppl_by_category")?.value["code"]["ppl"], 10.107);
        assert!(get(&p, "meas_ppl_by_category")?.value.get("_all").is_none());
        assert_eq!(num(&p, "meas_int4_ppl_ratio")?, 1.8991);
        assert_eq!(num(&p, "meas_int8_ppl_ratio")?, 1.0081);
        assert_eq!(num(&p, "meas_ece")?, 0.0274);
        assert_eq!(get(&p, "meas_sink_heads")?.value, 91);
        assert_eq!(get(&p, "meas_sink_heads")?.ctx["heads_total"], 270);
        // 12 trials, accuracies 0.333 1 1 1 over 3 trials each
        assert!((num(&p, "meas_needle_acc")? - (0.333 * 3.0 + 9.0) / 12.0).abs() < 1e-9);
        assert!(
            p.meas.iter().all(|m| m.key != "meas_expert_load_entropy"),
            "dense model: experts probe skipped"
        );
        Ok(())
    }

    #[test]
    fn inspect_is_stored_without_scalars_and_other_json_is_refused() -> Result<()> {
        let p = parse(&serde_json::from_str(INSPECT)?)?;
        assert_eq!(p.kind, "ckpt.inspect");
        assert!(p.meas.is_empty());
        assert!(parse(&json!({"hello": 1})).is_err());
        assert!(parse(&json!({"cmd": "frobnicate"})).is_err());
        Ok(())
    }
}
