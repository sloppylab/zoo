//! `zoo paper report`: coverage of the paper library and the links (stdout).

use crate::db::Connection;
use anyhow::Result;

use super::Library;

fn count(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.query_row(sql, (), |r| r.get(0))?)
}

#[allow(clippy::print_stdout)]
pub fn run(conn: &Connection, lib: &Library) -> Result<()> {
    let total = count(conn, "select count(*) from papers")?;
    let with_meta = count(conn, "select count(*) from papers where abstract is not null")?;
    let parsed = count(
        conn,
        "select count(distinct paper_id) from extractions where step='parse'",
    )?;
    let mut with_body = 0;
    for id in lib.ids()? {
        if lib.has_body(&id) {
            with_body += 1;
        }
    }
    println!("papers");
    println!("  total              {total}");
    println!("  with metadata      {with_meta}  (abstract loaded)");
    println!(
        "  placeholder title  {}",
        count(conn, "select count(*) from papers where title ilike 'arXiv:%'")?
    );
    println!(
        "  with body          {with_body}  (source or PDF in {})",
        lib.root().display()
    );
    println!("  parsed             {parsed}");
    println!(
        "  linked tier        {}",
        count(conn, "select count(*) from papers where fetch_tier='linked'")?
    );

    extraction_passes(lib)?;

    println!("links by target kind and role");
    let mut st = conn.prepare(
        "select target_kind, role, count(*), count(*) filter (where target_id is null) from paper_links group by 1, 2 order by 1, 2",
    )?;
    let rows = st.query_map((), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    for r in rows {
        let (kind, role, n, unresolved) = r?;
        println!("  {kind:<10} {role:<12} {n:>6}  ({unresolved} unresolved)");
    }

    println!("entities without a paper");
    let none = [
        (
            "models",
            "select count(*) from models m where not exists (select 1 from paper_links l where l.target_kind='model' and l.target_id=m.id)",
            "select count(*) from models",
        ),
        (
            "datasets",
            "select count(*) from datasets d where not exists (select 1 from paper_links l where l.target_kind='dataset' and l.target_id=d.id)",
            "select count(*) from datasets",
        ),
        (
            "benchmarks",
            "select count(*) from benchmarks b where not exists (select 1 from paper_links l where l.target_kind='benchmark' and l.target_id=b.id)",
            "select count(*) from benchmarks",
        ),
    ];
    for (name, sql, all) in none {
        println!("  {name:<10} {:>6} of {}", count(conn, sql)?, count(conn, all)?);
    }

    println!("unresolved");
    println!(
        "  links with no target id      {}",
        count(conn, "select count(*) from paper_links where target_id is null")?
    );
    println!(
        "  citations to unknown papers  {} of {}",
        count(conn, "select count(*) from citations where cited_id is null")?,
        count(conn, "select count(*) from citations")?
    );
    Ok(())
}

/// Per-pass totals over the newest `extract/<pass>.*.json` of every paper.
#[derive(Default, Debug, PartialEq)]
struct PassTotals {
    papers: usize,
    incomplete: usize,
    items: u64,
    verified: u64,
    rule_items: u64,
    prompt_tokens: u64,
    completion_tokens: u64,
    cost: f64,
}

fn collect_passes(lib: &Library) -> Result<std::collections::BTreeMap<String, PassTotals>> {
    let mut out: std::collections::BTreeMap<String, PassTotals> = std::collections::BTreeMap::new();
    for id in lib.ids()? {
        let Ok(rd) = std::fs::read_dir(lib.dir(&id).join("extract")) else {
            continue;
        };
        // newest file per pass (files of older versions stay on disk)
        let mut newest: std::collections::HashMap<String, (i64, serde_json::Value)> = std::collections::HashMap::new();
        for e in rd.flatten() {
            let Ok(text) = std::fs::read_to_string(e.path()) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let pass = v["pass"].as_str().unwrap_or("ideas").to_string();
            let at = v["run_at_unix"].as_i64().unwrap_or(0);
            if newest.get(&pass).is_none_or(|(t, _)| *t < at) {
                newest.insert(pass, (at, v));
            }
        }
        for (pass, (_, v)) in newest {
            let t = out.entry(pass).or_default();
            t.papers += 1;
            t.incomplete += usize::from(v["complete"] == false);
            t.items += v
                .pointer("/stats/items")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            t.verified += v
                .pointer("/stats/verified")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            t.rule_items += v
                .pointer("/stats/rule_items")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            t.prompt_tokens += v
                .pointer("/usage/prompt_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            t.completion_tokens += v
                .pointer("/usage/completion_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            t.cost += v
                .pointer("/usage/list_cost")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0);
        }
    }
    Ok(out)
}

#[allow(clippy::print_stdout)]
fn extraction_passes(lib: &Library) -> Result<()> {
    let passes = collect_passes(lib)?;
    println!("extraction passes (newest file per paper)");
    if passes.is_empty() {
        println!("  none yet: zoo paper extract --pass specs,data,evals,ideas");
    }
    for (name, t) in &passes {
        println!(
            "  {name:<6} {:>4} papers ({} incomplete)  {:>6} items, {} verified, {} from rules  tokens {} in / {} out  list cost ${:.4}",
            t.papers, t.incomplete, t.items, t.verified, t.rule_items, t.prompt_tokens, t.completion_tokens, t.cost
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_use_the_newest_file_of_each_pass() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let lib = Library::new(tmp.path().to_path_buf());
        let dir = lib.dir("2611.20218").join("extract");
        std::fs::create_dir_all(&dir)?;
        let w = |n: &str, body: &str| std::fs::write(dir.join(n), body);
        w(
            "specs.a.json",
            r#"{"pass":"specs","run_at_unix":1,"complete":true,"stats":{"items":9,"verified":9,"rule_items":2}}"#,
        )?;
        w(
            "specs.b.json",
            r#"{"pass":"specs","run_at_unix":5,"complete":false,"stats":{"items":4,"verified":3,"rule_items":4},"usage":{"prompt_tokens":10,"completion_tokens":20,"list_cost":0.5}}"#,
        )?;
        w(
            "ideas.x.json",
            r#"{"stats":{"items":7,"verified":6},"usage":{"prompt_tokens":1,"completion_tokens":2}}"#,
        )?;
        let t = collect_passes(&lib)?;
        assert_eq!(
            t["specs"],
            PassTotals {
                papers: 1,
                incomplete: 1,
                items: 4,
                verified: 3,
                rule_items: 4,
                prompt_tokens: 10,
                completion_tokens: 20,
                cost: 0.5
            }
        );
        assert_eq!(t["ideas"].items, 7);
        Ok(())
    }
}
