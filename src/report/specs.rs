//! Spec sheet of one model and the coverage of the catalogue over all models (JSON for the UI, text for `reports/`).
//! New command, no Python original. Reads only; every value comes with its provenance, alternatives and conflict, and a
//! missing value says why: not applicable, not fetched yet (with what to fetch), not stated by what was read, unknown.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::db::{Connection, Value as Sql};
use anyhow::{Result, bail};
use clap::Args as ClapArgs;
use serde_json::{Map, Value, json};

use crate::db;
use crate::derive::spec_fields::{self, Field};
use crate::derive::specs::select::{self, Row};

#[derive(ClapArgs)]
pub struct Args {
    /// One model's spec sheet (slug).
    #[arg(long)]
    model: Option<String>,
    /// Coverage of every field over all models instead.
    #[arg(long)]
    coverage: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Default)]
struct Has {
    config: bool,
    tok_cfg: bool,
    tree: bool,
    info: bool,
    or: bool,
    readme: bool,
    tok_summary: bool,
    tensors: bool,
    papers: i64,
    files: HashSet<String>,
}

struct M {
    id: i64,
    slug: String,
    api_only: bool,
    is_moe: Option<bool>,
    is_mm: Option<bool>,
    has: Has,
}

struct Data {
    fields: Vec<Field>,
    models: Vec<M>,
    prov: HashMap<(i64, String, String), Vec<Row>>,
    canon: HashMap<(i64, String), Value>,
    conn_sql: HashMap<(i64, String), Value>,
}

fn sql_json(v: Sql) -> Option<Value> {
    match v {
        Sql::Integer(i) => Some(json!(i)),
        Sql::Real(x) => Some(json!(x)),
        Sql::Text(t) => Some(json!(t)),
        _ => None,
    }
}

fn entity_field(f: &Field) -> Option<(&'static str, String)> {
    if f.store == "param" {
        Some(("model_params", f.key.clone()))
    } else {
        f.store.strip_prefix("models:").map(|c| ("models", c.to_string()))
    }
}

fn load(conn: &Connection, only: Option<&str>) -> Result<Data> {
    let fields = spec_fields::fields()?;
    let hf: i64 = conn
        .query_row("select id from sources where name='hf_config'", (), |r| r.get(0))
        .unwrap_or(-1);
    // model -> repo and openrouter id
    let mut ext: HashMap<i64, (Option<String>, bool)> = HashMap::new();
    for r in conn
        .prepare(
            "select e.model_id, e.external_id, e.source_id=?1 from external_ids e where e.external_id not ilike '%#%'",
        )?
        .query_map([hf], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?))
        })?
    {
        let (m, id, is_hf) = r?;
        let e = ext.entry(m).or_default();
        if is_hf {
            e.0 = Some(id);
        } else {
            e.1 = true;
        }
    }
    let mut kinds: HashMap<String, HashSet<String>> = HashMap::new();
    for r in conn
        .prepare("select external_id from raw_imports where external_id ilike '%#%'")?
        .query_map((), |r| r.get::<_, String>(0))?
    {
        if let Some((repo, k)) = r?.split_once('#') {
            kinds.entry(repo.to_string()).or_default().insert(k.to_string());
        }
    }
    let with_tensors: HashSet<i64> = conn
        .prepare(
            "select distinct model_id from artifacts a where exists (select 1 from tensors t where t.artifact_id=a.id)",
        )?
        .query_map((), |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?;
    let papers: HashMap<i64, i64> = conn
        .prepare("select model_id, count(*) from model_papers group by 1")?
        .query_map((), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<crate::db::Result<_>>()?;
    let mut models = Vec::new();
    let sel = "select id, slug, coalesce(access_type,''), is_moe, is_multimodal from models";
    let mut st = conn.prepare(&format!(
        "{sel} {} order by id",
        if only.is_some() { "where slug=?1" } else { "" }
    ))?;
    type ModelRow = (i64, String, String, Option<i64>, Option<i64>);
    let map = |r: &crate::db::Row| -> crate::db::Result<ModelRow> {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    };
    let rows: Vec<_> = match only {
        Some(s) => st.query_map([s], map)?.collect::<crate::db::Result<_>>()?,
        None => st.query_map((), map)?.collect::<crate::db::Result<_>>()?,
    };
    for (id, slug, access, moe, mm) in rows {
        let (repo, or) = ext.get(&id).cloned().unwrap_or_default();
        let k = repo.as_ref().and_then(|r| kinds.get(r));
        let has_k = |n: &str| k.is_some_and(|k| k.contains(n));
        let mut files = HashSet::new();
        if let Some(r) = &repo {
            let tree: Option<String> = conn
                .query_row(
                    "select payload from raw_imports where external_id=?1 order by id desc limit 1",
                    [format!("{r}#tree")],
                    |r| r.get(0),
                )
                .ok();
            for f in tree
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .iter()
                .filter_map(Value::as_array)
                .flatten()
            {
                if let Some(p) = f.get("path").and_then(Value::as_str) {
                    files.insert(p.to_string());
                }
            }
        }
        models.push(M {
            id,
            slug,
            api_only: access == "api_only" || access == "closed",
            is_moe: moe.map(|x| x != 0),
            is_mm: mm.map(|x| x != 0),
            has: Has {
                config: has_k("config.json"),
                tok_cfg: has_k("tokenizer_config.json"),
                tree: has_k("tree"),
                info: has_k("model_info"),
                or,
                readme: has_k("README.md"),
                tok_summary: has_k("tokenizer.json.summary"),
                tensors: with_tensors.contains(&id),
                papers: papers.get(&id).copied().unwrap_or(0),
                files,
            },
        });
    }
    let ids: HashSet<i64> = models.iter().map(|m| m.id).collect();
    let mut prov: HashMap<(i64, String, String), Vec<Row>> = HashMap::new();
    let mut st = conn.prepare(
        "select f.entity_id, f.entity, f.field, f.id, f.method, s.name, f.value, coalesce(f.confidence,0), f.is_override, coalesce(f.fetched_at,''), f.is_selected
         from field_provenance f left join sources s on s.id=f.source_id where f.entity in ('models','model_params')",
    )?;
    let mut rows = st.query(())?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if !ids.contains(&id) {
            continue;
        }
        let v: Sql = r.get(6)?;
        let value = match v {
            Sql::Integer(i) => json!(i),
            Sql::Real(x) => json!(x),
            Sql::Text(t) => serde_json::from_str(&t).unwrap_or(json!(t)),
            _ => Value::Null,
        };
        prov.entry((id, r.get(1)?, r.get(2)?)).or_default().push(Row {
            id: r.get(3)?,
            method: r.get(4)?,
            source: r.get(5)?,
            value,
            confidence: r.get(7)?,
            is_override: r.get::<_, i64>(8)? != 0,
            fetched_at: r.get(9)?,
        });
    }
    // canonical stores (fallback when no provenance row exists)
    let mut canon = HashMap::new();
    let mut st = conn.prepare(
        "select model_id, key, value_int, value_real, value_text, value_json from model_params where stage=''",
    )?;
    let mut rows = st.query(())?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        if !ids.contains(&id) {
            continue;
        }
        let v = [2, 3, 4]
            .iter()
            .find_map(|i| sql_json(r.get::<_, Sql>(*i).ok()?))
            .or_else(|| {
                r.get::<_, Option<String>>(5)
                    .ok()
                    .flatten()
                    .and_then(|t| serde_json::from_str(&t).ok())
            });
        if let Some(v) = v {
            canon.insert((id, r.get::<_, String>(1)?), v);
        }
    }
    let have: Vec<String> = conn
        .prepare("select column_name::text from information_schema.columns where table_schema = current_schema() and table_name = 'models'")?
        .query_map((), |r| r.get(0))?
        .collect::<crate::db::Result<_>>()?;
    let cols: BTreeSet<String> = fields
        .iter()
        .filter_map(|f| f.store.strip_prefix("models:").map(str::to_string))
        .filter(|c| have.contains(c))
        .collect();
    for c in cols {
        let mut st = conn.prepare(&format!("select id, {c} from models"))?;
        let mut rows = st.query(())?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            if let Some(v) = sql_json(r.get::<_, Sql>(1)?).filter(|_| ids.contains(&id)) {
                canon.insert((id, format!("models:{c}")), v);
            }
        }
    }
    let mut conn_sql = HashMap::new();
    for f in fields.iter().filter(|f| f.store.starts_with("sql:")) {
        let q = &f.store[4..];
        let mut st = conn.prepare(q)?;
        for m in &models {
            if let Ok(v) = st.query_row([m.id], |r| r.get::<_, Sql>(0))
                && let Some(v) = sql_json(v)
            {
                conn_sql.insert((m.id, f.key.clone()), v);
            }
        }
    }
    Ok(Data {
        fields,
        models,
        prov,
        canon,
        conn_sql,
    })
}

fn applies(f: &Field, m: &M) -> Option<&'static str> {
    match f.applies.as_str() {
        "open" if m.api_only => Some("hosted model: weights and files are not published"),
        "api" if !m.api_only => Some("open-weights model: not served through an API listing"),
        "moe" if m.is_moe == Some(false) => Some("dense model: no experts"),
        "multimodal" if m.is_mm == Some(false) => Some("text-only model"),
        _ => None,
    }
}

/// Why a value is missing: (status, human text, classes still to fetch).
fn why(f: &Field, m: &M) -> (&'static str, String, Vec<&'static str>) {
    if let Some(t) = applies(f, m) {
        return ("na", t.to_string(), vec![]);
    }
    let h = &m.has;
    let mut pending: Vec<(&'static str, &str)> = Vec::new();
    let mut read_any = false;
    for need in f.needs_list() {
        match need {
            "config" if m.api_only => {}
            "config" if !h.config => pending.push(("config", "config.json not fetched")),
            "config" => read_any = true,
            "tensors" if m.api_only => {}
            "tensors" if !h.tensors && (h.files.iter().any(|p| p.ends_with(".safetensors")) || !h.tree) => {
                pending.push(("tensors", "tensor headers not fetched (HTTP range reads, wifi)"))
            }
            "tensors" if h.tensors => read_any = true,
            "tree" if !h.tree && !m.api_only => pending.push(("tree", "file tree not fetched")),
            "tree" => read_any = true,
            "small_files" if m.api_only => {}
            "small_files" if !h.tok_cfg && (h.files.contains("tokenizer_config.json") || !h.tree) => {
                pending.push(("small_files", "tokenizer/generation files not fetched (kilobytes)"))
            }
            "small_files" => read_any = true,
            "tokenizer_json" if !h.tok_summary && h.files.contains("tokenizer.json") => {
                pending.push(("tokenizer_json", "tokenizer.json not read (megabytes, wifi, --big)"))
            }
            "tokenizer_json" => read_any = true,
            "api" if !h.info && !h.or => pending.push(("api", "hub or provider API payload not fetched")),
            "api" => read_any = true,
            "card" if h.readme => pending.push(("card", "model card stored, claims not extracted yet")),
            "card" => pending.push(("card", "no model card stored")),
            "paper" if h.papers > 0 => pending.push(("paper", "paper linked, facts not extracted yet")),
            "paper" => pending.push(("paper", "no paper linked")),
            _ => {}
        }
    }
    let hard: Vec<&'static str> = pending.iter().map(|p| p.0).collect();
    if let Some(first) = pending.iter().find(|p| !matches!(p.0, "card" | "paper")) {
        return ("pending", first.1.to_string(), hard);
    }
    if !pending.is_empty() {
        let t = pending.iter().map(|p| p.1).collect::<Vec<_>>().join("; ");
        return ("pending", t, hard);
    }
    if read_any {
        let missing_file = f.needs_list().contains(&"small_files")
            && h.tree
            && !h.tok_cfg
            && !h.files.contains("tokenizer_config.json");
        return (
            "absent",
            if missing_file {
                "the repository has no such file"
            } else {
                "the files read do not state it"
            }
            .into(),
            vec![],
        );
    }
    (
        "unknown",
        if m.api_only {
            "not published by the vendor".into()
        } else {
            "no source states it".into()
        },
        vec![],
    )
}

struct Cell {
    value: Option<Value>,
    winner: Option<usize>,
    rows: Vec<Row>,
    status: &'static str,
    why: String,
    pending: Vec<&'static str>,
}

fn cell(d: &Data, f: &Field, m: &M) -> Cell {
    let ef = entity_field(f);
    let rows: Vec<Row> = ef
        .as_ref()
        .and_then(|(e, fld)| d.prov.get(&(m.id, e.to_string(), fld.clone())))
        .cloned()
        .unwrap_or_default();
    let rows: Vec<Row> = rows.into_iter().filter(|r| !r.value.is_null()).collect();
    let mut order: Vec<&str> = f.source_order();
    if matches!(ef, Some(("models", _)))
        && ![
            "model_type",
            "architecture_class",
            "paradigm",
            "is_moe",
            "is_multimodal",
            "params_total",
            "params_active",
        ]
        .contains(&f.key.as_str())
    {
        order.insert(0, "legacy");
    }
    let winner = select::pick(&rows, &order);
    let canon = match f.store.as_str() {
        "param" => d.canon.get(&(m.id, f.key.clone())),
        s if s.starts_with("models:") => d.canon.get(&(m.id, s.to_string())),
        _ => d.conn_sql.get(&(m.id, f.key.clone())),
    };
    let value = winner.map(|w| rows[w].value.clone()).or_else(|| canon.cloned());
    let (status, why_t, pending) = if value.is_some() {
        ("value", String::new(), vec![])
    } else {
        why(f, m)
    };
    Cell {
        value,
        winner,
        rows,
        status,
        why: why_t,
        pending,
    }
}

fn cell_json(f: &Field, c: &Cell) -> Value {
    let mut o = Map::new();
    o.insert("key".into(), json!(f.key));
    o.insert("label".into(), json!(f.label));
    o.insert("unit".into(), json!(f.unit));
    o.insert("type".into(), json!(f.vtype));
    o.insert("description".into(), json!(f.description));
    o.insert("derivable".into(), json!(f.derivable));
    o.insert("sources".into(), json!(f.source_order()));
    o.insert("status".into(), json!(c.status));
    if let Some(v) = &c.value {
        o.insert("value".into(), v.clone());
    }
    if let Some(w) = c.winner {
        let r = &c.rows[w];
        o.insert("method".into(), json!(r.method));
        o.insert("source".into(), json!(r.source));
        o.insert("confidence".into(), json!(r.confidence));
        o.insert("fetched_at".into(), json!(r.fetched_at));
        o.insert("prov_id".into(), json!(r.id));
        if let Some(cf) = select::conflict(&c.rows, w) {
            o.insert(
                "conflict".into(),
                json!(
                    cf.groups
                        .iter()
                        .map(|(v, ms)| json!({"value": v, "methods": ms}))
                        .collect::<Vec<_>>()
                ),
            );
        }
    } else if c.value.is_some() {
        o.insert(
            "method".into(),
            json!(if f.store.starts_with("sql:") {
                "table"
            } else {
                "recorded"
            }),
        );
    }
    if c.rows.len() > 1 || c.winner.is_none() && !c.rows.is_empty() {
        let alts: Vec<Value> = c
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| json!({"method": r.method, "source": r.source, "value": r.value, "confidence": r.confidence, "selected": Some(i) == c.winner, "fetched_at": r.fetched_at}))
            .collect();
        o.insert("alternatives".into(), Value::Array(alts));
    }
    if c.status != "value" {
        o.insert("why".into(), json!(c.why));
        o.insert("pending".into(), json!(c.pending));
    }
    Value::Object(o)
}

pub fn run(a: &Args) -> Result<()> {
    let conn = db::open_ro()?;
    if a.coverage {
        return coverage(&conn, a.json);
    }
    let Some(slug) = &a.model else {
        bail!("give --model <slug> or --coverage")
    };
    let d = load(&conn, Some(slug))?;
    let Some(m) = d.models.first() else {
        bail!("no model {slug}")
    };
    let groups = spec_fields::groups()?;
    let mut out = Vec::new();
    let mut shown = 0;
    for g in &groups {
        let fs: Vec<Value> = d
            .fields
            .iter()
            .filter(|f| f.group == g.group)
            .filter_map(|f| {
                let c = cell(&d, f, m);
                (c.status != "na").then(|| {
                    shown += usize::from(c.status == "value");
                    cell_json(f, &c)
                })
            })
            .collect();
        out.push(json!({"group": g.group, "title": g.title, "description": g.description, "fields": fs}));
    }
    let total = d.fields.iter().filter(|f| applies(f, m).is_none()).count();
    #[allow(clippy::print_stdout)]
    {
        println!(
            "{}",
            json!({"slug": m.slug, "id": m.id, "api_only": m.api_only, "applicable": total, "filled": shown, "groups": out})
        );
    }
    Ok(())
}

#[derive(Default)]
struct FieldCov {
    applicable: usize,
    value: usize,
    by_method: BTreeMap<String, usize>,
    pending: BTreeMap<&'static str, usize>,
    absent: usize,
    unknown: usize,
    conflicts: usize,
}

fn coverage(conn: &Connection, json_out: bool) -> Result<()> {
    let d = load(conn, None)?;
    let groups = spec_fields::groups()?;
    let mut cov: BTreeMap<String, FieldCov> = BTreeMap::new();
    let mut conflicts: Vec<(String, String, String)> = Vec::new();
    for f in &d.fields {
        let e = cov.entry(f.key.clone()).or_default();
        for m in &d.models {
            if applies(f, m).is_some() {
                continue;
            }
            e.applicable += 1;
            let c = cell(&d, f, m);
            match c.status {
                "value" => {
                    e.value += 1;
                    let meth = c.winner.map_or("recorded".to_string(), |w| c.rows[w].method.clone());
                    *e.by_method.entry(meth).or_default() += 1;
                    if let Some(cf) = c.winner.and_then(|w| select::conflict(&c.rows, w)) {
                        e.conflicts += 1;
                        let t = cf
                            .groups
                            .iter()
                            .map(|(v, ms)| format!("{} [{}]", short(v), ms.join("+")))
                            .collect::<Vec<_>>()
                            .join("  vs  ");
                        conflicts.push((m.slug.clone(), f.key.clone(), t));
                    }
                }
                "pending" => {
                    for p in &c.pending {
                        *e.pending.entry(p).or_default() += 1;
                    }
                }
                "absent" => e.absent += 1,
                _ => e.unknown += 1,
            }
        }
    }
    #[allow(clippy::print_stdout)]
    if json_out {
        let gs: Vec<Value> = groups
            .iter()
            .map(|g| {
                let fs: Vec<Value> = d.fields.iter().filter(|f| f.group == g.group).map(|f| {
                    let c = &cov[&f.key];
                    json!({"key": f.key, "label": f.label, "applicable": c.applicable, "value": c.value, "by_method": c.by_method, "pending": c.pending,
                           "absent": c.absent, "unknown": c.unknown, "conflicts": c.conflicts, "needs": f.needs_list()})
                }).collect();
                let (a, v): (usize, usize) = d.fields.iter().filter(|f| f.group == g.group).fold((0, 0), |s, f| (s.0 + cov[&f.key].applicable, s.1 + cov[&f.key].value));
                json!({"group": g.group, "title": g.title, "applicable": a, "value": v, "fields": fs})
            })
            .collect();
        let cs: Vec<Value> = conflicts
            .iter()
            .map(|(m, k, t)| json!({"model": m, "field": k, "values": t}))
            .collect();
        println!(
            "{}",
            json!({"models": d.models.len(), "fields": d.fields.len(), "groups": gs, "conflicts": cs})
        );
    } else {
        println!(
            "Spec coverage: {} fields over {} models (applicable = the field makes sense for the model)\n",
            d.fields.len(),
            d.models.len()
        );
        let pend_classes = [
            "config",
            "tensors",
            "tree",
            "small_files",
            "tokenizer_json",
            "api",
            "card",
            "paper",
        ];
        for g in &groups {
            let fs: Vec<&Field> = d.fields.iter().filter(|f| f.group == g.group).collect();
            let (a, v) = fs
                .iter()
                .fold((0, 0), |s, f| (s.0 + cov[&f.key].applicable, s.1 + cov[&f.key].value));
            println!(
                "== {} ({} fields): {:.0}% of applicable cells filled ({v}/{a})",
                g.title,
                fs.len(),
                if a > 0 { v as f64 * 100.0 / a as f64 } else { 0.0 }
            );
            println!(
                "{:34} {:>5} {:>5} {:>4}  {:42} pending (models still lacking a source)",
                "field", "appl", "have", "conf", "from (selected method)"
            );
            for f in fs {
                let c = &cov[&f.key];
                let meth = c
                    .by_method
                    .iter()
                    .map(|(k, n)| format!("{k} {n}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let pend = pend_classes
                    .iter()
                    .filter_map(|k| c.pending.get(k).map(|n| format!("{k} {n}")))
                    .collect::<Vec<_>>()
                    .join(", ");
                println!(
                    "{:34} {:>5} {:>5} {:>4}  {:42} {}",
                    f.key, c.applicable, c.value, c.conflicts, meth, pend
                );
            }
            println!();
        }
        println!(
            "== Conflicts ({}): the selected value is listed first; others are alternatives kept in field_provenance",
            conflicts.len()
        );
        for (m, k, t) in &conflicts {
            println!("{m:44} {k:28} {t}");
        }
    }
    Ok(())
}

fn short(v: &Value) -> String {
    let t = v.to_string();
    if t.chars().count() > 40 {
        format!("{}...", t.chars().take(40).collect::<String>())
    } else {
        t
    }
}
