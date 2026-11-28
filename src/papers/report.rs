//! `zoo paper report`: coverage of the paper library and the links (stdout).

use anyhow::Result;
use rusqlite::Connection;

use super::Library;

fn count(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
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
        count(conn, "select count(*) from papers where title like 'arXiv:%'")?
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

    println!("links by target kind and role");
    let mut st = conn.prepare(
        "select target_kind, role, count(*), sum(target_id is null) from paper_links group by 1, 2 order by 1, 2",
    )?;
    let rows = st.query_map([], |r| {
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
