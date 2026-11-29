//! `zoo add --api`: registers closed / API-only models from OpenRouter's catalogue into `models`, `api_offerings` and
//! `api_prices`, so the benchmark importers can match their results by slug.
//! Replaces py/add_anthropic.py (which did four Claude models by hand).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::db::{Connection, OptionalExt, params};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::seeds::{self, Vendor};
use crate::{db, http};

const LIST_URL: &str = "https://openrouter.ai/api/v1/models";
const WORKERS: usize = 4;

// ───────────── parsing (pure) ─────────────

type Pricing = Map<String, Value>;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Arch {
    #[serde(default)]
    pub input_modalities: Vec<String>,
    #[serde(default)]
    pub output_modalities: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TopProvider {
    pub max_completion_tokens: Option<i64>,
}

/// One entry of `GET /api/v1/models`.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub created: Option<i64>,
    pub context_length: Option<i64>,
    #[serde(default)]
    pub architecture: Arch,
    #[serde(default)]
    pub pricing: Pricing,
    pub hugging_face_id: Option<String>,
    pub description: Option<String>,
    pub knowledge_cutoff: Option<String>,
    pub top_provider: Option<TopProvider>,
}

/// One provider endpoint of `GET /api/v1/models/{id}/endpoints`.
#[derive(Debug, Clone, Deserialize)]
pub struct Endpoint {
    pub provider_name: Option<String>,
    #[serde(default)]
    pub pricing: Pricing,
    pub context_length: Option<i64>,
    pub max_completion_tokens: Option<i64>,
    pub quantization: Option<String>,
}

/// Parses the model list. A malformed entry is skipped and counted, never fatal.
pub fn parse_list(body: &str) -> Result<(Vec<Entry>, usize)> {
    let v: Value = serde_json::from_str(body).context("parse OpenRouter model list")?;
    let rows = v["data"]
        .as_array()
        .context("OpenRouter model list has no `data` array")?;
    let entries: Vec<Entry> = rows
        .iter()
        .filter_map(|r| serde_json::from_value(r.clone()).ok())
        .collect();
    let skipped = rows.len() - entries.len();
    Ok((entries, skipped))
}

pub fn parse_endpoints(body: &str) -> Result<Vec<Endpoint>> {
    let v: Value = serde_json::from_str(body).context("parse OpenRouter endpoints")?;
    let eps = v["data"]["endpoints"].clone();
    serde_json::from_value(eps).context("OpenRouter endpoints have an unexpected shape")
}

// ───────────── selection (pure) ─────────────

/// An entry that passed every rule, with its `:batch` twin if the list has one.
pub struct Selected<'a> {
    pub entry: &'a Entry,
    pub vendor: &'a Vendor,
    pub batch: Option<&'a Entry>,
}

/// `Some(base)` when `id` ends in a date snapshot: `-YYYY-MM-DD`, `-YYYYMMDD`, `-MMDD` or `-YYMM`.
fn undated(id: &str) -> Option<&str> {
    let dashed = |s: &str| {
        let b = s.as_bytes();
        b.len() == 11
            && b[0] == b'-'
            && b[5] == b'-'
            && b[8] == b'-'
            && [1, 2, 3, 4, 6, 7, 9, 10].iter().all(|&i| b[i].is_ascii_digit())
    };
    if let Some(i) = id.len().checked_sub(11)
        && let Some(tail) = id.get(i..)
        && dashed(tail)
    {
        return Some(&id[..i]);
    }
    let (base, last) = id.rsplit_once('-')?;
    (matches!(last.len(), 4 | 8) && last.bytes().all(|b| b.is_ascii_digit())).then_some(base)
}

/// The selection rules, in the order of the task brief:
/// closed weights, listed vendor, no `:` variant, no `~` alias or `openrouter` vendor, text output, no snapshot of a listed base.
pub fn select<'a>(entries: &'a [Entry], vendors: &'a [Vendor]) -> Vec<Selected<'a>> {
    let ids: HashSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
    let by_id: HashMap<&str, &Entry> = entries.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut out = Vec::new();
    for e in entries {
        let Some((vendor, _)) = e.id.split_once('/') else {
            continue;
        };
        if vendor.starts_with('~') || vendor == "openrouter" || e.id.contains(':') {
            continue;
        }
        let Some(v) = vendors.iter().find(|v| v.vendor == vendor) else {
            continue;
        };
        if e.hugging_face_id.as_deref().is_some_and(|h| !h.trim().is_empty()) {
            continue;
        }
        if !e.architecture.output_modalities.iter().any(|m| m == "text") {
            continue;
        }
        if undated(&e.id).is_some_and(|base| ids.contains(base)) {
            continue;
        }
        let batch = by_id.get(format!("{}:batch", e.id).as_str()).copied();
        out.push(Selected {
            entry: e,
            vendor: v,
            batch,
        });
    }
    out
}

// ───────────── rows (pure) ─────────────

#[derive(Debug, PartialEq)]
pub struct Price {
    pub kind: &'static str,
    pub context_min: i64,
    pub usd_per_mtok: f64,
}

#[derive(Debug)]
pub struct Offering {
    pub provider: String,
    pub api_model_id: String,
    pub is_first_party: bool,
    pub context_length: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub quantization: Option<String>,
    pub mode: &'static str,
    pub prices: Vec<Price>,
}

#[derive(Debug)]
pub struct ApiModel {
    pub slug: String,
    pub name: String,
    pub vendor: String,
    pub org_name: String,
    pub website: String,
    pub openrouter_id: String,
    pub release_date: Option<String>,
    pub context_length: Option<i64>,
    pub is_multimodal: bool,
    pub description: String,
    pub knowledge_cutoff: Option<String>,
    pub offerings: Vec<Offering>,
}

/// USD per token in OpenRouter pricing (a string or a number) -> USD per million tokens. Negative = "varies": skipped.
fn per_mtok(v: &Value) -> Option<f64> {
    let x = match v {
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    (x >= 0.0).then_some(x * 1e6)
}

const PRICE_KEYS: [(&str, &str); 4] = [
    ("input", "prompt"),
    ("output", "completion"),
    ("cached_input", "input_cache_read"),
    ("cache_write", "input_cache_write"),
];

/// Base prices (context_min 0), then one tier per `overrides[].min_prompt_tokens`.
fn prices(p: &Pricing) -> Vec<Price> {
    let mut out = Vec::new();
    let mut tier = |map: &Pricing, context_min: i64| {
        for (kind, key) in PRICE_KEYS {
            if let Some(usd_per_mtok) = map.get(key).and_then(per_mtok) {
                out.push(Price {
                    kind,
                    context_min,
                    usd_per_mtok,
                });
            }
        }
    };
    tier(p, 0);
    for o in p.get("overrides").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(map), Some(min)) = (o.as_object(), o["min_prompt_tokens"].as_i64()) {
            tier(map, min);
        }
    }
    out
}

/// Days since 1970-01-01 -> `YYYY-MM-DD` (Howard Hinnant's civil_from_days).
fn ymd(unix: i64) -> String {
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Builds the rows for one selected model. `endpoints` is `None` when the fetch failed (or was skipped):
/// the list's top-level pricing then stands in for the single offering, as py/add_anthropic.py did.
pub fn build_model(sel: &Selected, endpoints: Option<Vec<Endpoint>>) -> ApiModel {
    let e = sel.entry;
    let slug = e.id.split_once('/').map_or(e.id.as_str(), |(_, s)| s).to_string();
    // Assumption: OpenRouter names look like "Anthropic: Claude Opus 5.5"; the registry name drops the vendor prefix.
    let name = e
        .name
        .split_once(": ")
        .map_or(e.name.as_str(), |(_, n)| n)
        .trim()
        .to_string();
    let first_party = |provider: &str| {
        // Assumption: a provider is first party when its name starts with the vendor id or the org name
        // ("OpenAI", "Anthropic", "xAI", "Amazon Bedrock"); "Mistral" vs "mistralai" is missed.
        let p = norm(provider);
        !p.is_empty() && (p.starts_with(&norm(&sel.vendor.vendor)) || p.starts_with(&norm(&sel.vendor.org_name)))
    };
    let top_out = e.top_provider.as_ref().and_then(|t| t.max_completion_tokens);
    let endpoints = endpoints.filter(|v| !v.is_empty()).unwrap_or_else(|| {
        vec![Endpoint {
            provider_name: Some("OpenRouter (top provider)".into()),
            pricing: e.pricing.clone(),
            context_length: e.context_length,
            max_completion_tokens: top_out,
            quantization: None,
        }]
    });
    let mut offerings: Vec<Offering> = endpoints
        .into_iter()
        .map(|ep| {
            let provider = ep.provider_name.unwrap_or_default();
            Offering {
                is_first_party: first_party(&provider),
                provider,
                api_model_id: e.id.clone(),
                context_length: ep.context_length,
                max_output_tokens: ep.max_completion_tokens,
                quantization: ep.quantization,
                mode: "standard",
                prices: prices(&ep.pricing),
            }
        })
        .collect();
    if let Some(b) = sel.batch {
        offerings.push(Offering {
            provider: "OpenRouter batch".into(),
            api_model_id: b.id.clone(),
            is_first_party: false,
            context_length: b.context_length,
            max_output_tokens: None,
            quantization: None,
            mode: "batch",
            prices: prices(&b.pricing),
        });
    }
    ApiModel {
        slug,
        name,
        vendor: sel.vendor.vendor.clone(),
        org_name: sel.vendor.org_name.clone(),
        website: sel.vendor.website.clone(),
        openrouter_id: e.id.clone(),
        release_date: e.created.map(ymd),
        context_length: e.context_length,
        is_multimodal: e.architecture.input_modalities.iter().any(|m| m == "image"),
        description: e.description.as_deref().unwrap_or("").chars().take(500).collect(),
        knowledge_cutoff: e.knowledge_cutoff.clone().filter(|k| !k.is_empty()),
        offerings,
    }
}

// ───────────── network ─────────────

/// Fetches `/models/{id}/endpoints` for every id with `WORKERS` threads. Never fails as a whole: each id maps to its own result.
fn fetch_endpoints(client: &http::Client, ids: &[String]) -> HashMap<String, Result<Vec<Endpoint>>> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(HashMap::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| {
                while let Some(id) = ids.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let r = client
                        .get_text(&format!("https://openrouter.ai/api/v1/models/{id}/endpoints"))
                        .and_then(|b| parse_endpoints(&b))
                        .with_context(|| format!("endpoints of {id}"));
                    if let Ok(mut m) = done.lock() {
                        m.insert(id.clone(), r);
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_default()
}

// ───────────── write ─────────────

#[derive(Debug, Default)]
pub struct Stats {
    pub added: usize,
    pub updated: usize,
    pub skipped_open: Vec<String>,
    pub per_vendor: BTreeMap<String, usize>,
}

/// One transaction: upsert models, link organizations, external ids, replace offerings and prices.
pub fn write(conn: &mut Connection, models: &[ApiModel]) -> Result<Stats> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO sources(name, base_url, priority, default_trust_tier) VALUES ('openrouter', ?, 27, 'B') ON CONFLICT DO NOTHING",
        [LIST_URL],
    )?;
    let source_id: i64 = tx.query_row("SELECT id FROM sources WHERE name='openrouter'", (), |r| r.get(0))?;
    let mut st = Stats::default();
    for m in models {
        let existing: Option<(i64, Option<String>)> = tx
            .query_row("SELECT id, access_type FROM models WHERE slug=?", [&m.slug], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let extra =
            json!({"vendor": m.org_name, "openrouter_id": m.openrouter_id, "weights": "none (closed)"}).to_string();
        let model_id = match existing {
            Some((_, at)) if !matches!(at.as_deref(), Some("api_only" | "closed")) => {
                eprintln!(
                    "warn: {} exists as {} (not api_only); left untouched",
                    m.slug,
                    at.as_deref().unwrap_or("NULL")
                );
                st.skipped_open.push(m.slug.clone());
                continue;
            }
            Some((id, _)) => {
                tx.prepare_cached(
                    "UPDATE models SET name=?, context_length=coalesce(?, context_length), description=?, extra=?,
                       release_date=coalesce(release_date, ?), api_release_date=coalesce(api_release_date, ?),
                       knowledge_cutoff=coalesce(knowledge_cutoff, ?), updated_at=CURRENT_TIMESTAMP WHERE id=?",
                )?
                .execute(params![
                    m.name,
                    m.context_length,
                    m.description,
                    extra,
                    m.release_date,
                    m.release_date,
                    m.knowledge_cutoff,
                    id
                ])?;
                st.updated += 1;
                id
            }
            None => {
                tx.prepare_cached(
                    "INSERT INTO models(slug,name,status,access_type,gated,context_length,release_date,api_release_date,
                       is_multimodal,description,knowledge_cutoff,extra)
                     VALUES (?,?,'active','api_only',0,?,?,?,?,?,?,?)",
                )?
                .insert(params![m.slug, m.name, m.context_length, m.release_date, m.release_date, m.is_multimodal, m.description, m.knowledge_cutoff, extra])?
            }
        };
        *st.per_vendor.entry(m.vendor.clone()).or_default() += 1;

        tx.execute(
            "INSERT INTO organizations(name, org_type, website) VALUES (?, 'company', ?) ON CONFLICT DO NOTHING",
            [&m.org_name, &m.website],
        )?;
        let org_id: i64 = tx.query_row("SELECT id FROM organizations WHERE name=?", [&m.org_name], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO model_orgs(model_id, org_id, role) VALUES (?, ?, 'developer') ON CONFLICT DO NOTHING",
            params![model_id, org_id],
        )?;
        tx.execute(
            "INSERT INTO external_ids(model_id, source_id, external_id, url) VALUES (?,?,?,?) ON CONFLICT DO NOTHING",
            params![
                model_id,
                source_id,
                m.openrouter_id,
                format!("https://openrouter.ai/{}", m.openrouter_id)
            ],
        )?;

        // FKs are added after the build (pg_swap.sh), so the cascade has not fired yet: delete the prices ourselves
        tx.execute(
            "DELETE FROM api_prices WHERE offering_id IN (SELECT id FROM api_offerings WHERE model_id=?)",
            [model_id],
        )?;
        tx.execute("DELETE FROM api_offerings WHERE model_id=?", [model_id])?;
        for o in &m.offerings {
            let ins_oid = tx
                .prepare_cached(
                "INSERT INTO api_offerings(model_id,provider,api_model_id,is_first_party,context_length,max_output_tokens,quantization,features,as_of,source_url)
                 VALUES (?,?,?,?,?,?,?,?,current_date::text,?)",
            )?
            .insert(params![
                model_id,
                o.provider,
                o.api_model_id,
                o.is_first_party,
                o.context_length,
                o.max_output_tokens,
                o.quantization,
                json!({"mode": o.mode}).to_string(),
                format!("https://openrouter.ai/{}", m.openrouter_id)
            ])?;
            let oid = ins_oid;
            for p in &o.prices {
                tx.prepare_cached("INSERT INTO api_prices VALUES (?,?,?,?,?,?) ON CONFLICT (offering_id, token_kind, time_window, context_min) DO UPDATE SET context_max=excluded.context_max, usd_per_mtok=excluded.usd_per_mtok")?
                    .execute(params![oid, p.kind, "any", p.context_min, None::<i64>, p.usd_per_mtok])?;
            }
        }
    }
    tx.commit()?;
    Ok(st)
}

// ───────────── command ─────────────

/// `zoo add --api`. `list` reads the model list from a file and skips the endpoint calls (offline runs, tests).
pub fn run(list: Option<&Path>) -> Result<()> {
    let client = http::Client::new();
    let body = match list {
        Some(p) => std::fs::read_to_string(p).with_context(|| format!("read {}", p.display()))?,
        None => client.get_text(LIST_URL)?,
    };
    let (entries, bad) = parse_list(&body)?;
    if bad > 0 {
        eprintln!("skipped {bad}: malformed entries in the model list");
    }
    let vendors = seeds::api_vendors()?;
    let selected = select(&entries, &vendors);

    // All network work happens before the write transaction opens.
    let mut endpoints = if list.is_some() {
        HashMap::new()
    } else {
        let ids: Vec<String> = selected.iter().map(|s| s.entry.id.clone()).collect();
        fetch_endpoints(&client, &ids)
    };
    let (mut fetched, mut fallback) = (0, 0);
    let models: Vec<ApiModel> = selected
        .iter()
        .map(|s| {
            let eps = match endpoints.remove(&s.entry.id) {
                Some(Ok(v)) => Some(v),
                Some(Err(e)) => {
                    eprintln!("warn: {e:#}; using list pricing");
                    None
                }
                None => None,
            };
            if eps.as_ref().is_some_and(|v| !v.is_empty()) {
                fetched += 1
            } else {
                fallback += 1
            }
            build_model(s, eps)
        })
        .collect();

    let mut conn = db::open()?;
    let st = write(&mut conn, &models)?;
    let vendors: Vec<String> = st.per_vendor.iter().map(|(v, n)| format!("{v}={n}")).collect();
    eprintln!(
        "skipped-open-weights {}: {}",
        st.skipped_open.len(),
        st.skipped_open.join(", ")
    );
    eprintln!("per vendor: {}", vendors.join(" "));
    eprintln!("endpoints: {fetched} fetched, {fallback} on list pricing");
    eprintln!(
        "openrouter_models: kept {}, {} added, {} updated, {} skipped (open weights)",
        selected.len(),
        st.added,
        st.updated,
        st.skipped_open.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/openrouter/models.json");

    fn kept() -> Result<Vec<String>> {
        let (entries, bad) = parse_list(FIXTURE)?;
        assert_eq!(bad, 0);
        let vendors = seeds::api_vendors()?;
        Ok(select(&entries, &vendors).iter().map(|s| s.entry.id.clone()).collect())
    }

    #[test]
    fn keeps_closed_text_models_of_listed_vendors() -> Result<()> {
        let k = kept()?;
        for id in [
            "openai/gpt-5.5",
            "anthropic/claude-opus-5.5",
            "google/gemini-3.1-flash-lite",
            "openai/gpt-4o",
            "mistralai/codestral-2508", // dated, but its base `codestral` is not in the list
            "amazon/nova-lite-v1",
            "x-ai/grok-4.20",
        ] {
            assert!(k.contains(&id.to_string()), "{id} should be kept: {k:?}");
        }
        Ok(())
    }

    #[test]
    fn drops_each_rule_violation() -> Result<()> {
        let k = kept()?;
        for (id, why) in [
            ("openai/gpt-oss-20b", "open weights"),
            ("inclusionai/lingsante-3.1-air-vl", "vendor not in seeds"),
            ("baidu/ernie-5.5-flash-preview:free", "`:` variant"),
            ("openai/gpt-5.5:batch", "`:` variant"),
            ("openai/o4-mini:batch", "batch without a base"),
            ("~anthropic/claude-opus-latest", "alias"),
            ("openrouter/auto", "openrouter vendor"),
            ("google/imagen-synthetic", "no text output"),
            ("openai/gpt-4o-2024-11-20", "snapshot of listed base"),
        ] {
            assert!(!k.contains(&id.to_string()), "{id} should be dropped ({why})");
        }
        Ok(())
    }

    #[test]
    fn attaches_batch_twin_to_its_base() -> Result<()> {
        let (entries, _) = parse_list(FIXTURE)?;
        let vendors = seeds::api_vendors()?;
        let sel = select(&entries, &vendors);
        let gpt = sel
            .iter()
            .find(|s| s.entry.id == "openai/gpt-5.5")
            .ok_or_else(|| anyhow::anyhow!("gpt-5.5"))?;
        assert_eq!(gpt.batch.map(|b| b.id.as_str()), Some("openai/gpt-5.5:batch"));
        let nova = sel
            .iter()
            .find(|s| s.entry.id == "amazon/nova-lite-v1")
            .ok_or_else(|| anyhow::anyhow!("nova"))?;
        assert!(nova.batch.is_none());
        Ok(())
    }

    #[test]
    fn recognises_date_snapshots() {
        for (id, base) in [
            ("openai/gpt-4o-2024-11-20", Some("openai/gpt-4o")),
            ("x/y-20250219", Some("x/y")),
            ("openai/gpt-3.5-turbo-0613", Some("openai/gpt-3.5-turbo")),
            ("mistralai/mistral-small-2603", Some("mistralai/mistral-small")),
            ("openai/gpt-5.5", None),
            ("openai/gpt-4.1", None),
            ("google/gemini-3.1-flash-lite-preview", None),
            ("x/model-12345", None),
        ] {
            assert_eq!(undated(id), base, "{id}");
        }
    }

    #[test]
    fn converts_unix_time_to_a_date() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(1_777_051_893), "2026-04-24");
        assert_eq!(ymd(1_709_164_800), "2024-02-29");
    }

    #[test]
    fn builds_rows_from_endpoints_with_context_tiers() -> Result<()> {
        let (entries, _) = parse_list(FIXTURE)?;
        let vendors = seeds::api_vendors()?;
        let sel = select(&entries, &vendors);
        let s = sel
            .iter()
            .find(|s| s.entry.id == "openai/gpt-5.5")
            .ok_or_else(|| anyhow::anyhow!("gpt-5.5"))?;
        let eps = parse_endpoints(
            r#"{"data":{"endpoints":[{"provider_name":"OpenAI","context_length":1050000,"max_completion_tokens":128000,
                "quantization":"unknown","pricing":{"prompt":"0.0000025","completion":"0.000015",
                "overrides":[{"min_prompt_tokens":272000,"prompt":"0.000005","completion":"0.0000225"}]}}]}}"#,
        )?;
        let m = build_model(s, Some(eps));
        assert_eq!((m.slug.as_str(), m.name.as_str()), ("gpt-5.5", "GPT-5.5"));
        assert_eq!(m.release_date.as_deref(), Some("2026-04-24"));
        assert_eq!(m.offerings.len(), 2); // OpenAI + batch
        let o = &m.offerings[0];
        assert!(o.is_first_party);
        assert_eq!(o.prices.len(), 4);
        assert_eq!(
            o.prices[2],
            Price {
                kind: "input",
                context_min: 272_000,
                usd_per_mtok: 5.0
            }
        );
        assert_eq!(m.offerings[1].mode, "batch");
        Ok(())
    }

    #[test]
    fn falls_back_to_list_pricing_when_endpoints_failed() -> Result<()> {
        let (entries, _) = parse_list(FIXTURE)?;
        let vendors = seeds::api_vendors()?;
        let sel = select(&entries, &vendors);
        let s = sel
            .iter()
            .find(|s| s.entry.id == "amazon/nova-lite-v1")
            .ok_or_else(|| anyhow::anyhow!("nova"))?;
        let m = build_model(s, None);
        assert_eq!(m.offerings.len(), 1);
        assert_eq!(m.offerings[0].provider, "OpenRouter (top provider)");
        assert!(!m.offerings[0].is_first_party);
        assert_eq!(m.offerings[0].prices.len(), 2);
        Ok(())
    }
}
