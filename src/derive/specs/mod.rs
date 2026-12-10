//! `zoo derive specs`: fills the spec catalogue for every model from what is already stored (offline), records every value
//! in `field_provenance`, applies the selection rule (`select.rs`) and writes the winners back to `models` / `model_params`.
//!
//! New command, no Python original. Run after `py/physics.py` (it reads its `params_active*`) and after
//! `zoo derive tensor-classes`. Safe to repeat: provenance rows are upserted by (field, method, source).
//! Inputs per model: the raw payloads `<repo>#config.json`, `#tokenizer_config.json`, `#generation_config.json`,
//! `#preprocessor_config.json`, `#tree`, `#model_info`, `#model_info_full`, `#model.safetensors.index.json`, the OpenRouter
//! entry of hosted models, and the `tensors` table.

pub mod api;
pub mod config;
pub mod extras;
pub mod files;
pub mod gguf;
pub mod pickle;
pub mod provenance;
pub mod sample;
pub mod select;
pub mod speed;
pub mod tensors;
pub mod tokcorpus;
pub mod tokstats;
pub(crate) mod write;

use std::collections::BTreeMap;

use crate::db::{Connection, OptionalExt, params};
use anyhow::Result;
use serde_json::Value;

use super::spec_fields;
use crate::db;

/// Which stored payload a value was read from (becomes `raw_import_id`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Raw {
    Config,
    TokCfg,
    GenCfg,
    PreCfg,
    Tree,
    Info,
    InfoFull,
    Index,
    TokSummary,
    Or,
    Tensors,
    Gguf,
    Trainer,
    Results,
    Adapter,
    License,
    Sample,
}

impl Raw {
    fn suffix(self) -> Option<&'static str> {
        Some(match self {
            Raw::Config => "#config.json",
            Raw::TokCfg => "#tokenizer_config.json",
            Raw::GenCfg => "#generation_config.json",
            Raw::PreCfg => "#preprocessor_config.json",
            Raw::Tree => "#tree",
            Raw::Info => "#model_info",
            Raw::InfoFull => "#model_info_full",
            Raw::Index => "#model.safetensors.index.json",
            Raw::TokSummary => "#tokenizer.json.summary",
            Raw::Gguf => "#gguf.summary",
            Raw::Trainer => "#trainer_state.json",
            Raw::Results => "#all_results.json",
            Raw::Adapter => "#adapter_config.json",
            Raw::License => "#LICENSE",
            Raw::Sample => "#weights.sample",
            Raw::Or | Raw::Tensors => return None,
        })
    }
}

/// One derived value, before it is written.
#[derive(Debug, Clone)]
pub struct Out {
    pub key: String,
    pub value: Value,
    pub raw: Option<Value>,
    pub method: &'static str,
    pub source: &'static str,
    pub from: Raw,
    pub conf: f64,
}

impl Out {
    pub fn new(
        key: &str,
        value: Value,
        raw: Option<Value>,
        method: &'static str,
        source: &'static str,
        from: Raw,
        conf: f64,
    ) -> Self {
        Self {
            key: key.into(),
            value,
            raw,
            method,
            source,
            from,
            conf,
        }
    }
}

/// A catalogue key that maps config keys.
#[derive(Debug, Clone)]
pub struct Def {
    pub key: String,
    pub vtype: String,
    pub hf_keys: Vec<String>,
}

struct ModelRow {
    id: i64,
    slug: String,
    access: String,
    ext: Option<String>,
}

fn latest_payload(conn: &Connection, external_id: &str) -> Result<Option<(i64, Value)>> {
    let r: Option<(i64, String)> = conn
        .query_row(
            "select id, payload from raw_imports where external_id=?1 order by id desc limit 1",
            [external_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(r.and_then(|(id, p)| serde_json::from_str(&p).ok().map(|v| (id, v))))
}

fn load_tensors(conn: &Connection, model_id: i64) -> Result<tensors::Summary> {
    let art: Option<i64> = conn.query_row(
        "select max(a.id) from artifacts a where a.model_id=?1 and exists (select 1 from tensors t where t.artifact_id=a.id)",
        [model_id],
        |r| r.get(0),
    )?;
    let mut s = tensors::Summary::default();
    let Some(art) = art else { return Ok(s) };
    let mut st = conn.prepare_cached(
        "select name, dtype, shape, coalesce(params_logical,n_params,0), coalesce(bytes,0), layer_index, expert_index, coalesce(component,'other')
         from tensors where artifact_id=?1",
    )?;
    let mut rows = st.query([art])?;
    while let Some(r) = rows.next()? {
        let (name, dtype, shape): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let shape: Vec<i64> = serde_json::from_str(&shape).unwrap_or_default();
        let comp: String = r.get(7)?;
        s.add(&tensors::Row {
            name: &name,
            dtype: &dtype,
            shape: &shape,
            logical: r.get(3)?,
            bytes: r.get(4)?,
            layer: r.get(5)?,
            expert: r.get(6)?,
            component: &comp,
        });
    }
    Ok(s)
}

/// Everything derivable for one model.
fn derive_model(
    conn: &Connection,
    m: &ModelRow,
    defs: &[Def],
    or_entries: &BTreeMap<String, Value>,
    cache: &mut RawCache,
    known_tok: &[files::Known],
    known_fp: &[sample::KnownFp],
) -> Result<(Vec<Out>, Option<config::Flat>)> {
    let mut outs = Vec::new();
    let mut flat = None;
    if let Some(repo) = &m.ext {
        if m.access != "api_only" {
            let get = |c: &Connection, cache: &mut RawCache, raw: Raw| -> Result<Option<Value>> {
                let Some(suf) = raw.suffix() else { return Ok(None) };
                let (id, v) = match latest_payload(c, &format!("{repo}{suf}"))? {
                    Some(x) => x,
                    None => return Ok(None),
                };
                cache.ids.insert((m.id, raw), id);
                Ok(Some(v))
            };
            let cfg = get(conn, cache, Raw::Config)?;
            let tok = get(conn, cache, Raw::TokCfg)?;
            let gen_ = get(conn, cache, Raw::GenCfg)?;
            let pre = get(conn, cache, Raw::PreCfg)?;
            let tree = get(conn, cache, Raw::Tree)?;
            let info = get(conn, cache, Raw::Info)?;
            let full = get(conn, cache, Raw::InfoFull)?;
            let index = get(conn, cache, Raw::Index)?;
            let summ = get(conn, cache, Raw::TokSummary)?;
            let gguf = get(conn, cache, Raw::Gguf)?;
            let tpl = latest_payload(conn, &format!("{repo}#chat_template.jinja"))?;
            if let Some((id, _)) = &tpl {
                cache.ids.insert((m.id, Raw::TokCfg), *id);
            }
            let tpl_text = tpl.as_ref().and_then(|(_, v)| v.as_str());
            if let Some(c) = &cfg {
                let f = config::flatten(c);
                outs.extend(config::generic(defs, &f, Raw::Config, "config", "hf_config"));
                outs.extend(config::derived(&f, pre.as_ref()));
                outs.extend(extras::from_config(&f));
                if let Some(mt) = c.get("model_type").and_then(Value::as_str) {
                    outs.push(Out::new(
                        "model_type",
                        mt.into(),
                        None,
                        "config",
                        "hf_config",
                        Raw::Config,
                        0.95,
                    ));
                }
                flat = Some(f);
            }
            if let Some(t) = &tok {
                outs.extend(config::generic(
                    defs,
                    &config::flatten(t),
                    Raw::TokCfg,
                    "config",
                    "hf_config",
                ));
            }
            if let Some(g) = &gen_ {
                outs.extend(config::generic(
                    defs,
                    &config::flatten(g),
                    Raw::GenCfg,
                    "config",
                    "hf_config",
                ));
            }
            if let Some(p) = &pre {
                outs.extend(config::generic(
                    defs,
                    &config::flatten(p),
                    Raw::PreCfg,
                    "config",
                    "hf_config",
                ));
            }
            outs.extend(files::derive(&files::Files {
                tok_cfg: tok.as_ref(),
                chat_template_text: tpl_text,
                tree: tree.as_ref(),
                info: info.as_ref(),
                full: full.as_ref(),
                index: index.as_ref(),
                tok_summary: summ.as_ref(),
                repo,
                config: cfg.as_ref(),
                known_tokenizers: known_tok,
                gguf_summary: gguf.as_ref(),
            }));
            let trainer = get(conn, cache, Raw::Trainer)?;
            let results = get(conn, cache, Raw::Results)?;
            let adapter = get(conn, cache, Raw::Adapter)?;
            let lic = get(conn, cache, Raw::License)?;
            outs.extend(provenance::derive(&provenance::Prov {
                repo,
                config: cfg.as_ref(),
                tok_cfg: tok.as_ref(),
                chat_template_text: tpl_text,
                tree: tree.as_ref(),
                info: info.as_ref(),
                full: full.as_ref(),
                gguf_summary: gguf.as_ref(),
                trainer_state: trainer.as_ref(),
                all_results: results.as_ref(),
                adapter_config: adapter.as_ref(),
                license_text: lic.as_ref().and_then(Value::as_str),
                declared_license: None,
            }));
            if let Some(s) = get(conn, cache, Raw::Sample)? {
                outs.extend(sample::derive(&s, known_fp, repo));
                if let Some(p) = s.get("pickle") {
                    outs.extend(pickle::derive(p));
                }
            }
            if let Some(s) = &summ {
                outs.extend(tokcorpus::derive(s));
                outs.extend(tokcorpus::derive_normalizer(s));
            }
            // The parent is the first `base_model` of the card: the tokenizer diff needs its stored tokenizer_config.
            let parent = full
                .as_ref()
                .and_then(|f| f.pointer("/cardData/base_model"))
                .and_then(|b| b.as_str().or_else(|| b.get(0).and_then(Value::as_str)))
                .filter(|p| *p != repo.as_str())
                .map(str::to_string);
            if let (Some(p), Some(child)) = (parent, &tok)
                && let Some((_, pt)) = latest_payload(conn, &format!("{p}#tokenizer_config.json"))?
            {
                outs.extend(tokcorpus::derive_diff(child, &pt, &p));
            }
        }
        if let Some(e) = or_entries.get(repo) {
            outs.extend(api::derive(e));
        }
    }
    let ts = load_tensors(conn, m.id)?;
    if ts.n > 0 {
        let top_k = flat.as_ref().and_then(|f| {
            ["num_experts_per_tok", "num_experts_per_token", "moe_top_k"]
                .iter()
                .find_map(|k| f.get(*k).and_then(Value::as_f64))
        });
        let have: Option<f64> = conn.query_row("select params_active from models where id=?1", [m.id], |r| r.get(0))?;
        let layers = flat
            .as_ref()
            .and_then(|f| f.get("num_hidden_layers").and_then(Value::as_i64));
        outs.extend(tensors::derive(&ts, top_k, have.unwrap_or(0.0) > 0.0, layers));
        outs.extend(extras::derive(flat.as_ref(), &ts, top_k, layers));
        if let Some(act) = extras::matmul_params(&ts, top_k) {
            let kv = outs
                .iter()
                .find(|o| o.key == "kv_cache_bytes_per_token")
                .and_then(|o| o.value.as_f64());
            let ctx = flat
                .as_ref()
                .and_then(|f| f.get("max_position_embeddings").and_then(Value::as_f64));
            outs.extend(speed::derive(act, ts.logical as f64, &speed::BITS, kv, ctx));
        }
    }
    cache.summaries.insert(m.id, ts);
    Ok((outs, flat))
}

#[derive(Default)]
pub struct RawCache {
    pub ids: BTreeMap<(i64, Raw), i64>,
    pub summaries: BTreeMap<i64, tensors::Summary>,
}

/// MinHash signatures of every stored tokenizer.json summary that has one (for tokenizer lineage).
fn known_tokenizers(conn: &Connection) -> Result<Vec<files::Known>> {
    let mut st = conn.prepare(
        "select distinct on (external_id) external_id, payload from raw_imports
         where external_id like '%#tokenizer.json.summary' order by external_id, id desc",
    )?;
    let rows = st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        let (id, p) = r?;
        let sig: Option<Vec<u32>> = serde_json::from_str::<Value>(&p)
            .ok()
            .and_then(|v| serde_json::from_value(v.get("minhash")?.clone()).ok());
        if let Some(sig) = sig.filter(|s| s.len() == tokstats::MINHASH_K) {
            out.push(files::Known {
                repo: id.trim_end_matches("#tokenizer.json.summary").to_string(),
                sig,
            });
        }
    }
    Ok(out)
}

/// Norm-gain fingerprints of every stored `#weights.sample` summary (for lineage by correlation).
fn known_fingerprints(conn: &Connection) -> Result<Vec<sample::KnownFp>> {
    let mut st = conn.prepare(
        "select distinct on (external_id) external_id, payload from raw_imports
         where external_id like '%#weights.sample' order by external_id, id desc",
    )?;
    let rows = st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        let (id, p) = r?;
        let fp = serde_json::from_str::<Value>(&p)
            .ok()
            .and_then(|v| v.get("fingerprint").cloned());
        if let Some(fp) = fp.filter(|f| f.get("degenerate").and_then(Value::as_bool) == Some(false)) {
            out.push(sample::KnownFp {
                repo: id.trim_end_matches("#weights.sample").to_string(),
                fp,
            });
        }
    }
    Ok(out)
}

fn defs(conn: &Connection) -> Result<Vec<Def>> {
    let mut st = conn.prepare("select key, value_type, hf_keys from param_definitions where hf_keys is not null")?;
    let rows = st.query_map((), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (key, vtype, hf) = r?;
        out.push(Def {
            key,
            vtype,
            hf_keys: serde_json::from_str(&hf).unwrap_or_default(),
        });
    }
    Ok(out)
}

/// OpenRouter entries of the latest stored listing, by id.
fn openrouter(conn: &Connection) -> Result<(Option<i64>, BTreeMap<String, Value>)> {
    let mut map = BTreeMap::new();
    let Some((id, v)) = latest_payload(conn, "api/v1/models")? else {
        return Ok((None, map));
    };
    for e in v
        .as_array()
        .into_iter()
        .flatten()
        .chain(v.get("data").and_then(Value::as_array).into_iter().flatten())
    {
        if let Some(i) = e.get("id").and_then(Value::as_str) {
            map.insert(i.to_string(), e.clone());
        }
    }
    Ok((Some(id), map))
}

pub fn run() -> Result<()> {
    let conn = db::open()?;
    let tx = conn.transaction()?;
    let (ins, upd) = spec_fields::sync(&tx)?;
    eprintln!("specs: catalogue {ins} new + {upd} updated fields");
    let cat: BTreeMap<String, spec_fields::Field> =
        spec_fields::fields()?.into_iter().map(|f| (f.key.clone(), f)).collect();
    let defs = defs(&tx)?;
    let (or_id, or_entries) = openrouter(&tx)?;
    let known_tok = known_tokenizers(&tx)?;
    let known_fp = known_fingerprints(&tx)?;
    let mut w = write::Writer::new(&tx, &cat, or_id)?;
    w.normalise()?;

    let models: Vec<ModelRow> = {
        let mut st = tx.prepare(
            "select m.id, m.slug, coalesce(m.access_type,''),
               (select e.external_id from external_ids e where e.model_id=m.id and e.source_id in (select id from sources where name in ('hf_config','openrouter'))
                  order by (e.source_id=(select id from sources where name='hf_config')) desc limit 1)
             from models m order by m.id",
        )?;
        st.query_map((), |r| {
            Ok(ModelRow {
                id: r.get(0)?,
                slug: r.get(1)?,
                access: r.get(2)?,
                ext: r.get(3)?,
            })
        })?
        .collect::<crate::db::Result<_>>()?
    };
    let mut cache = RawCache::default();
    let (mut n_out, mut n_models) = (0usize, 0usize);
    for m in &models {
        let (outs, flat) = derive_model(&tx, m, &defs, &or_entries, &mut cache, &known_tok, &known_fp)?;
        n_out += outs.len();
        if !outs.is_empty() {
            n_models += 1;
        }
        w.backfill_legacy(m.id)?; // before the derived rows: it records what was stored before this run
        w.store(m.id, &outs, &cache)?;
        w.layers_and_components(m.id, flat.as_ref(), cache.summaries.get(&m.id))?;
        cache.summaries.remove(&m.id);
        w.select(m.id)?;
        let _ = &m.slug;
    }
    let stats = w.stats.clone();
    tx.commit()?;
    eprintln!(
        "specs: {n_out} values derived for {n_models} of {} models; {} provenance rows written, {} legacy values given a row, {} synced to models/model_params, {} unknown keys skipped",
        models.len(),
        stats.written,
        stats.legacy,
        stats.synced,
        stats.skipped
    );
    let _ = params![];
    Ok(())
}
