//! Database side of `zoo derive specs`: provenance upserts, legacy backfill, selection, write-back, components, layers.

use std::collections::BTreeMap;

use crate::db::{Connection, OptionalExt, Value as Sql, params};
use anyhow::Result;
use serde_json::{Value, json};

use super::select::{self, Row};
use super::{RawCache, config, tensors};
use crate::derive::spec_fields::Field;

/// `models` columns the derivation owns: the selected evidence value replaces the stored one.
const DERIVED_MODELS: [&str; 7] = [
    "model_type",
    "architecture_class",
    "paradigm",
    "is_moe",
    "is_multimodal",
    "params_total",
    "params_active",
];
/// Columns that may be written back when the winner is evidence (derived ones always; the rest only into NULL).
const WRITABLE_MODELS: [&str; 12] = [
    "model_type",
    "architecture_class",
    "paradigm",
    "is_moe",
    "is_multimodal",
    "params_total",
    "params_active",
    "revision",
    "description",
    "knowledge_cutoff",
    "gated",
    "context_length",
];

#[derive(Clone, Default)]
pub struct Stats {
    pub written: usize,
    pub legacy: usize,
    pub synced: usize,
    pub skipped: usize,
}

pub struct Writer<'a> {
    c: &'a Connection,
    cat: &'a BTreeMap<String, Field>,
    src: BTreeMap<String, i64>,
    or_id: Option<i64>,
    by_field: BTreeMap<(String, String), &'a Field>,
    pub stats: Stats,
}

fn entity_of(f: &Field) -> Option<(&'static str, String)> {
    if f.store == "param" {
        Some(("model_params", f.key.clone()))
    } else {
        f.store.strip_prefix("models:").map(|c| ("models", c.to_string()))
    }
}

fn to_sql(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(Sql::Integer)
            .unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

impl<'a> Writer<'a> {
    pub fn new(c: &'a Connection, cat: &'a BTreeMap<String, Field>, or_id: Option<i64>) -> Result<Self> {
        let mut src = BTreeMap::new();
        let mut st = c.prepare("select name, id from sources")?;
        for r in st.query_map((), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (n, i) = r?;
            src.insert(n, i);
        }
        // columns added later by importers (hf_last_modified, openness_class ...) may not exist in a fresh schema
        let have: Vec<String> = c
            .prepare("select column_name::text from information_schema.columns where table_schema = current_schema() and table_name = 'models'")?
            .query_map((), |r| r.get(0))?
            .collect::<crate::db::Result<_>>()?;
        let by_field = cat
            .values()
            .filter_map(|f| entity_of(f).map(|(e, fld)| ((e.to_string(), fld), f)))
            .filter(|((e, fld), _)| e != "models" || have.contains(fld))
            .collect();
        Ok(Self {
            c,
            cat,
            src,
            or_id,
            by_field,
            stats: Stats::default(),
        })
    }

    /// Old import rows say `api` for what is a config.json read; one row per (field, method, source, value).
    pub fn normalise(&mut self) -> Result<()> {
        if let Some(h) = self.src.get("hf_config") {
            self.c.execute(
                "update field_provenance set method='config' where entity='model_params' and method='api' and source_id=?1
                   and raw_import_id in (select id from raw_imports where external_id ilike '%#config.json')",
                [h],
            )?;
        }
        self.c.execute(
            "delete from field_provenance where id not in (select min(id) from field_provenance group by entity, entity_id, field, method, source_id, value::text)",
            (),
        )?;
        Ok(())
    }

    fn source_id(&self, name: &str) -> Option<i64> {
        self.src.get(name).copied()
    }

    #[allow(clippy::too_many_arguments)] // one provenance row's columns
    fn upsert(
        &mut self,
        entity: &str,
        id: i64,
        field: &str,
        method: &str,
        source: Option<i64>,
        value: &Value,
        raw: Option<&Value>,
        raw_import: Option<i64>,
        conf: f64,
    ) -> Result<()> {
        let existing: Option<i64> = self
            .c
            .query_row(
                "select id from field_provenance where entity=?1 and entity_id=?2 and field=?3 and method=?4 and source_id is not distinct from ?5 order by id limit 1",
                params![entity, id, field, method, source],
                |r| r.get(0),
            )
            .optional()?;
        let (v, r) = (value.to_string(), raw.map(Value::to_string));
        match existing {
            Some(row) => {
                self.c.execute(
                    "update field_provenance set value=?2, raw_value=?3, raw_import_id=?4, confidence=?5, fetched_at=current_date::text where id=?1",
                    params![row, v, r, raw_import, conf],
                )?;
            }
            None => {
                self.c.execute(
                    "insert into field_provenance(entity,entity_id,field,value,raw_value,source_id,raw_import_id,method,confidence,is_selected,fetched_at)
                     values (?1,?2,?3,?4,?5,?6,?7,?8,?9,0,current_date::text)",
                    params![entity, id, field, v, r, source, raw_import, method, conf],
                )?;
            }
        }
        self.stats.written += 1;
        Ok(())
    }

    pub fn store(&mut self, model_id: i64, outs: &[super::Out], cache: &RawCache) -> Result<()> {
        for o in outs {
            let Some((entity, field)) = self.cat.get(&o.key).and_then(entity_of) else {
                self.stats.skipped += 1;
                continue;
            };
            let raw_import = if o.from == super::Raw::Or {
                self.or_id
            } else {
                cache.ids.get(&(model_id, o.from)).copied()
            };
            let src = self.source_id(o.source);
            self.upsert(
                entity,
                model_id,
                &field,
                o.method,
                src,
                &o.value,
                o.raw.as_ref(),
                raw_import,
                o.conf,
            )?;
        }
        Ok(())
    }

    /// A value recorded before provenance existed gets a row that says so (or what the importer was: manual seed, physics).
    pub fn backfill_legacy(&mut self, model_id: i64) -> Result<()> {
        let rows: Vec<(String, Value, Option<i64>, bool)> = {
            let mut st = self.c.prepare_cached(
                "select p.key, p.value_int, p.value_real, p.value_text, p.value_json::text, p.source_id, p.is_computed, d.value_type
                 from model_params p join param_definitions d on d.key=p.key where p.model_id=?1 and p.stage=''
                   and not exists (select 1 from field_provenance f where f.entity='model_params' and f.entity_id=p.model_id and f.field=p.key)",
            )?;
            st.query_map([model_id], |r| {
                // The first non-null of the four typed columns, like SQLite's loosely typed one.
                let raw = (1..=4)
                    .map(|i| r.get::<_, Sql>(i))
                    .find(|v| !matches!(v, Ok(Sql::Null)))
                    .unwrap_or(Ok(Sql::Null))?;
                let vt: String = r.get(7)?;
                let v = match raw {
                    Sql::Integer(i) if vt == "bool" => json!(i != 0),
                    Sql::Integer(i) => json!(i),
                    Sql::Real(f) => json!(f),
                    Sql::Text(t) if vt == "json" => serde_json::from_str(&t).unwrap_or(json!(t)),
                    Sql::Text(t) => json!(t),
                    _ => Value::Null,
                };
                Ok((
                    r.get::<_, String>(0)?,
                    v,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)? != 0,
                ))
            })?
            .collect::<crate::db::Result<_>>()?
        };
        let names: BTreeMap<i64, String> = self.src.iter().map(|(n, i)| (*i, n.clone())).collect();
        for (key, v, src, computed) in rows.into_iter().filter(|r| !r.1.is_null()) {
            let sname = src.and_then(|s| names.get(&s)).map(String::as_str).unwrap_or("");
            let method = if computed || sname == "calc" {
                "calc"
            } else {
                match sname {
                    "manual" => "manual",
                    "hf_config" => "config",
                    "file_header" => "file_header",
                    _ => "legacy",
                }
            };
            self.upsert("model_params", model_id, &key, method, src, &v, None, None, 0.5)?;
            self.stats.legacy += 1;
        }
        // models columns of the catalogue
        let cols: Vec<(String, String)> = self
            .by_field
            .iter()
            .filter(|((e, _), _)| e == "models")
            .map(|((_, c), f)| (c.clone(), f.vtype.clone()))
            .collect();
        let guess = self.guess_source(model_id)?;
        let active_calc: bool = self.c.query_row(
            "select exists(select 1 from model_params where model_id=?1 and key='params_active_decode' and is_computed=1)",
            [model_id],
            |r| r.get(0),
        )?;
        for (col, vtype) in cols {
            let col = col.as_str();
            if matches!(col, "name" | "slug" | "status" | "access_type") {
                continue;
            }
            let has: bool = self.c.query_row(
                "select exists(select 1 from field_provenance where entity='models' and entity_id=?1 and field=?2)",
                params![model_id, col],
                |r| r.get(0),
            )?;
            // physics.py recomputes params_active whenever tensor classes change: its provenance row must follow, not freeze the first value seen
            if has && !(col == "params_active" && active_calc) {
                continue;
            }
            let v: Sql = self
                .c
                .query_row(&format!("select {col} from models where id=?1"), [model_id], |r| {
                    r.get(0)
                })?;
            let val = match v {
                Sql::Null => continue,
                Sql::Integer(i) if vtype == "bool" => json!(i != 0),
                Sql::Integer(i) => json!(i),
                Sql::Real(x) => json!(x),
                Sql::Text(t) => json!(t),
                Sql::Blob(_) => continue,
            };
            let (method, source) = if col == "params_active" && active_calc {
                ("calc", self.source_id("calc"))
            } else {
                ("legacy", guess)
            };
            self.upsert("models", model_id, col, method, source, &val, None, None, 0.5)?;
            self.stats.legacy += 1;
        }
        Ok(())
    }

    fn guess_source(&self, model_id: i64) -> Result<Option<i64>> {
        let hf = self.source_id("hf_config");
        let has_hf: bool = self.c.query_row(
            "select exists(select 1 from external_ids where model_id=?1 and source_id=?2)",
            params![model_id, hf],
            |r| r.get(0),
        )?;
        Ok(if has_hf { hf } else { self.source_id("openrouter") })
    }

    /// Chooses the winner of every field of the model, flags it and writes evidence winners back.
    pub fn select(&mut self, model_id: i64) -> Result<()> {
        type RowSet = BTreeMap<(String, String), Vec<Row>>;
        let mut groups: RowSet = BTreeMap::new();
        {
            let mut st = self.c.prepare_cached(
                "select f.entity, f.field, f.id, f.method, s.name, f.value, coalesce(f.confidence,0), f.is_override, coalesce(f.fetched_at,'')
                 from field_provenance f left join sources s on s.id=f.source_id
                 where f.entity in ('models','model_params') and f.entity_id=?1",
            )?;
            let rows = st.query_map([model_id], |r| {
                let v: Sql = r.get(5)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    Row {
                        id: r.get(2)?,
                        method: r.get(3)?,
                        source: r.get(4)?,
                        value: match v {
                            Sql::Integer(i) => json!(i),
                            Sql::Real(x) => json!(x),
                            Sql::Text(t) => serde_json::from_str(&t).unwrap_or(json!(t)),
                            _ => Value::Null,
                        },
                        confidence: r.get(6)?,
                        is_override: r.get::<_, i64>(7)? != 0,
                        fetched_at: r.get(8)?,
                    },
                ))
            })?;
            for r in rows {
                let (e, f, row) = r?;
                groups.entry((e, f)).or_default().push(row);
            }
        }
        for ((entity, field), rows) in groups {
            let Some(f) = self.by_field.get(&(entity.clone(), field.clone())).copied() else {
                continue;
            };
            let rows: Vec<Row> = rows.into_iter().filter(|r| !r.value.is_null()).collect();
            let mut order: Vec<&str> = f.source_order();
            if entity == "models" && !DERIVED_MODELS.contains(&field.as_str()) {
                order.insert(0, "legacy");
            }
            let Some(w) = select::pick(&rows, &order) else { continue };
            self.c.execute(
                "update field_provenance set is_selected=(id=?4)::int where entity=?1 and entity_id=?2 and field=?3",
                params![entity, model_id, field, rows[w].id],
            )?;
            let m = rows[w].method.as_str();
            if matches!(m, "legacy" | "card" | "paper") || (m == "manual" && !rows[w].is_override) {
                continue;
            }
            if entity == "models" {
                if !WRITABLE_MODELS.contains(&field.as_str()) {
                    continue;
                }
                let cur: Sql =
                    self.c
                        .query_row(&format!("select {field} from models where id=?1"), [model_id], |r| {
                            r.get(0)
                        })?;
                let derived = DERIVED_MODELS.contains(&field.as_str());
                if cur != Sql::Null && !derived {
                    continue;
                }
                let new = to_sql(&rows[w].value);
                if cur != new
                    && !(matches!((&cur, &new), (Sql::Integer(a), Sql::Real(b)) if (*a as f64 - b).abs() < 0.5))
                {
                    self.c.execute(
                        &format!("update models set {field}=?2, updated_at=CURRENT_TIMESTAMP where id=?1"),
                        params![model_id, new],
                    )?;
                    self.stats.synced += 1;
                }
            } else {
                self.sync_param(model_id, f, &rows[w])?;
            }
        }
        Ok(())
    }

    fn sync_param(&mut self, model_id: i64, f: &Field, w: &Row) -> Result<()> {
        let v = &w.value;
        let (col, val) = match (f.vtype.as_str(), v) {
            (_, Value::Array(_) | Value::Object(_)) | ("json", _) => ("value_json", Sql::Text(v.to_string())),
            ("int" | "bool", _) => ("value_int", to_sql(v)),
            ("real", _) => (
                "value_real",
                match to_sql(v) {
                    Sql::Integer(i) => Sql::Real(i as f64),
                    o => o,
                },
            ),
            _ => ("value_text", to_sql(v)),
        };
        let cur: Option<Sql> = self
            .c
            .query_row(
                &format!("select {col} from model_params where model_id=?1 and key=?2 and stage=''"),
                params![model_id, f.key],
                |r| r.get(0),
            )
            .optional()?;
        if cur.as_ref() == Some(&val) {
            return Ok(());
        }
        if col == "value_json" {
            let parsed = match &cur {
                Some(Sql::Integer(i)) => Some(json!(i)),
                Some(Sql::Real(x)) => Some(json!(x)),
                Some(Sql::Text(t)) => serde_json::from_str::<Value>(t).ok(),
                _ => None,
            };
            if parsed.as_ref() == Some(v) {
                return Ok(());
            }
        }
        if let (Some(Sql::Real(a)), Sql::Real(b)) = (&cur, &val)
            && (a - b).abs() <= 1e-9 * a.abs().max(1.0)
        {
            return Ok(());
        }
        if std::env::var_os("ZOO_DEBUG_SYNC").is_some() {
            eprintln!("sync {} {} cur={cur:?} new={val:?} via {}", model_id, f.key, w.method);
        }
        let src = self.source_id(w.source.as_deref().unwrap_or("calc"));
        let computed = i64::from(matches!(w.method.as_str(), "calc" | "file_header"));
        self.c.execute(
            "delete from model_params where model_id=?1 and key=?2 and stage=''",
            params![model_id, f.key],
        )?;
        self.c.execute(
            &format!(
                "insert into model_params(model_id,key,stage,{col},source_id,is_computed) values (?1,?2,'',?3,?4,?5)"
            ),
            params![model_id, f.key, val, src, computed],
        )?;
        self.stats.synced += 1;
        Ok(())
    }

    /// `model_components` from tensor names (or the vision/audio config block), and `model_layers` for hybrids the importer saw as all-attention.
    pub fn layers_and_components(
        &mut self,
        model_id: i64,
        flat: Option<&config::Flat>,
        ts: Option<&tensors::Summary>,
    ) -> Result<()> {
        self.c.execute(
            "delete from model_components where model_id=?1 and description ilike 'derived:%'",
            [model_id],
        )?;
        let mut roles: Vec<(&str, String, Value)> = Vec::new();
        if let Some(s) = ts.filter(|s| s.n > 0) {
            for (role, p) in [
                ("vision_encoder", s.vision),
                ("audio_encoder", s.audio),
                ("projector", s.projector),
            ] {
                if p > 0 {
                    roles.push((
                        role,
                        format!("derived: {p} parameters in tensors named like {role}"),
                        json!({"params": p}),
                    ));
                }
            }
        } else if let Some(f) = flat {
            for (role, blk) in [("vision_encoder", "vision_config"), ("audio_encoder", "audio_config")] {
                let sub: serde_json::Map<String, Value> = f
                    .iter()
                    .filter_map(|(k, v)| {
                        k.strip_prefix(&format!("{blk}."))
                            .filter(|k| !k.contains('.'))
                            .map(|k| (k.to_string(), v.clone()))
                    })
                    .collect();
                if !sub.is_empty() {
                    roles.push((role, format!("derived: from config.{blk}"), Value::Object(sub)));
                }
            }
        }
        for (role, desc, cfg) in roles {
            self.c.execute(
                "insert into model_components(model_id, role, component_model_id, description, config) values (?1,?2,NULL,?3,?4)",
                params![model_id, role, desc, cfg.to_string()],
            )?;
        }
        let Some(f) = flat else { return Ok(()) };
        let separate = ["hybrid_override_pattern", "layers_block_type"]
            .iter()
            .any(|k| f.contains_key(*k));
        if !(separate || f.contains_key("linear_attn_config")) {
            return Ok(());
        }
        let Some(kinds) = config::layer_kinds(f) else {
            return Ok(());
        };
        let num = |k: &str| f.get(k).and_then(Value::as_i64);
        let (experts, top_k, first_dense) = (
            ["n_routed_experts", "num_local_experts", "num_experts"]
                .iter()
                .find_map(|k| num(k)),
            num("num_experts_per_tok"),
            num("first_k_dense_replace").unwrap_or(0),
        );
        self.c.execute(
            "delete from model_layers where model_id=?1 and stack='decoder'",
            [model_id],
        )?;
        for (i, k) in kinds.iter().enumerate() {
            use config::Kind::*;
            let (block, scope, ffn): (Option<&str>, Option<&str>, Option<&str>) = match k {
                Full => (Some("attention"), Some("global"), None),
                Sliding => (Some("attention"), Some("sliding"), None),
                Linear => (Some("linear_attn"), None, None),
                Ssm => (Some("ssm"), None, None),
                Conv => (Some("conv"), None, None),
                MoeOnly => (None, None, Some("moe")),
                MlpOnly => (None, None, Some("dense")),
            };
            let ffn = if separate {
                ffn
            } else if experts.is_some() && i as i64 >= first_dense {
                Some("moe")
            } else {
                Some("dense")
            };
            let (ne, tk) = if ffn == Some("moe") {
                (experts, top_k)
            } else {
                (None, None)
            };
            self.c.execute(
                "insert into model_layers(model_id,layer_index,stack,block_type,attention_scope,\"window\",uses_rope,ffn_type,num_experts,top_k,d_ff)
                 values (?1,?2,'decoder',?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    model_id,
                    i as i64,
                    block,
                    scope,
                    if *k == Sliding { num("sliding_window") } else { None },
                    i64::from(matches!(k, Full | Sliding)),
                    ffn,
                    ne,
                    tk,
                    if ffn == Some("moe") { num("moe_intermediate_size") } else { num("intermediate_size") }
                ],
            )?;
        }
        Ok(())
    }
}
