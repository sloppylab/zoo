//! Fetch priority of a paper, computed from the registry DB: how much the registry needs it. `zoo paper fetch` processes
//! papers in descending score, so a partial run (limit, Ctrl-C, rate limits) has fetched the most useful ones.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;

use super::{normalize_id, scan_ids};

/// A paper with its score and where the points came from.
#[derive(Debug, Clone)]
pub struct Scored {
    pub id: String,
    pub title: String,
    pub tier: Option<String>,
    pub score: f64,
    pub parts: Vec<(&'static str, f64)>,
}

impl Scored {
    /// "model 100 + recency 15" for the dry run.
    pub fn breakdown(&self) -> String {
        if self.parts.is_empty() {
            return "-".into();
        }
        self.parts
            .iter()
            .map(|(k, v)| format!("{k} {}", fmt_pts(*v)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn fmt_pts(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

struct Row {
    paper_id: i64,
    id: String,
    title: String,
    published: Option<String>,
    tier: Option<String>,
    upvotes: Option<i64>,
}

/// Year with the month as a fraction, from `published` ("2025-03-02T...") or the id's yymm.
pub fn year_of(published: Option<&str>, id: &str) -> Option<f64> {
    let from_date = published.and_then(|p| {
        let y: f64 = p.get(..4)?.parse().ok()?;
        let m: f64 = p.get(5..7)?.parse().ok()?;
        (1.0..=12.0).contains(&m).then(|| y + (m - 1.0) / 12.0)
    });
    from_date.or_else(|| {
        let (yy, mm) = id
            .get(..2)?
            .parse::<f64>()
            .ok()
            .zip(id.get(2..4)?.parse::<f64>().ok())?;
        (id.as_bytes().get(4) == Some(&b'.') && (1.0..=12.0).contains(&mm)).then(|| 2000.0 + yy + (mm - 1.0) / 12.0)
    })
}

/// Newer ids first: new-style `YYMM.NNNNN` sort above old-style `cat/YYMMNNN`.
fn id_key(id: &str) -> (bool, &str) {
    (!id.contains('/'), id)
}

/// Scores every paper that has an arXiv id, best first (ties: newer arXiv id first). `root` is the repository root
/// whose `seeds/arch_concepts.csv` and `data/research/` mark papers the owner already cares about.
pub fn score_all(conn: &Connection, root: Option<&Path>) -> Result<Vec<Scored>> {
    let mut st = conn.prepare(
        "select p.id, pi.value, p.title, p.published, p.fetch_tier, p.hf_upvotes from papers p \
         join paper_ids pi on pi.paper_id = p.id and pi.scheme = 'arxiv'",
    )?;
    let rows: Vec<Row> = st
        .query_map([], |r| {
            Ok(Row {
                paper_id: r.get(0)?,
                id: r.get(1)?,
                title: r.get(2)?,
                published: r.get(3)?,
                tier: r.get(4)?,
                upvotes: r.get(5)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;

    // (role, openness_class) of every model link, from paper_links and the older model_papers.
    let mut model_links: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    // models.openness_class is added by the openness grader, not by the schema files.
    let class = if super::has_column(conn, "models", "openness_class")? {
        "coalesce(m.openness_class, '')"
    } else {
        "''"
    };
    let mut st = conn.prepare(&format!(
        "select l.paper_id, l.role, {class} from paper_links l join models m on m.id = l.target_id \
         where l.target_kind = 'model' \
         union all select mp.paper_id, coalesce(mp.role, 'introduces'), {class} from model_papers mp \
         join models m on m.id = mp.model_id"
    ))?;
    for r in st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })? {
        let (p, role, class) = r?;
        model_links.entry(p).or_default().push((role, class));
    }

    // Results of the benchmarks a paper introduces (summed), and whether it introduces any.
    let mut st = conn.prepare(
        "select l.paper_id, (select count(*) from eval_results e where e.benchmark_id = l.target_id) \
         from paper_links l where l.target_kind = 'benchmark' and l.role = 'introduces' and l.target_id is not null",
    )?;
    let mut bench: HashMap<i64, i64> = HashMap::new();
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (p, n) = r?;
        *bench.entry(p).or_default() += n;
    }

    let mut with_dataset: HashSet<i64> = HashSet::new();
    let mut st = conn.prepare(
        "select paper_id from paper_links where target_kind = 'dataset' union select paper_id from dataset_papers",
    )?;
    for r in st.query_map([], |r| r.get::<_, i64>(0))? {
        with_dataset.insert(r?);
    }

    let mut found: HashSet<i64> = HashSet::new();
    let mut st = conn.prepare("select paper_id from paper_sources where source = 'hf-daily'")?;
    for r in st.query_map([], |r| r.get::<_, i64>(0))? {
        found.insert(r?);
    }
    let seeded = seeded_ids(root);

    let mut out: Vec<Scored> = rows
        .into_iter()
        .map(|r| {
            let mut parts: Vec<(&'static str, f64)> = Vec::new();
            if let Some(links) = model_links.get(&r.paper_id) {
                let strong = links
                    .iter()
                    .any(|(role, _)| role == "introduces" || role == "tech_report");
                parts.push(if strong { ("model", 100.0) } else { ("model-link", 60.0) });
                if links.iter().any(|(_, c)| c == "fully_open" || c == "open_science") {
                    parts.push(("open-model", 40.0));
                }
            }
            if let Some(&n) = bench.get(&r.paper_id) {
                if n > 0 {
                    parts.push(("benchmark", 50.0 + (((n + 1) as f64).log2() * 3.0).min(30.0)));
                } else {
                    parts.push(("benchmark-no-results", 20.0));
                }
            }
            if with_dataset.contains(&r.paper_id) {
                parts.push(("dataset", 40.0));
            }
            if found.contains(&r.paper_id) || seeded.contains(&r.id) {
                parts.push(("seeded", 20.0));
            }
            if r.upvotes.unwrap_or(0) >= 20 {
                parts.push(("upvotes", 10.0));
            }
            if let Some(y) = year_of(r.published.as_deref(), &r.id)
                && y > 2023.0
            {
                parts.push(("recency", 5.0 * (y - 2023.0)));
            }
            if r.tier.as_deref() == Some("count_only") {
                parts.push(("count_only", -200.0));
            }
            let score = parts.iter().map(|(_, v)| v).sum();
            Scored {
                id: r.id,
                title: r.title,
                tier: r.tier,
                score,
                parts,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| id_key(&b.id).cmp(&id_key(&a.id)))
    });
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

/// arXiv ids named in `seeds/arch_concepts.csv` and `data/research/**`.
fn seeded_ids(root: Option<&Path>) -> HashSet<String> {
    let Some(root) = root else { return HashSet::new() };
    let mut files = vec![root.join("seeds/arch_concepts.csv")];
    let mut dirs = vec![root.join("data/research")];
    while let Some(d) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else {
                files.push(p);
            }
        }
    }
    files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|t| scan_ids(&t))
        .filter_map(|i| normalize_id(&i))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn conn() -> Result<(tempfile::TempDir, Connection)> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("r.db");
        db::init(&path)?;
        Ok((dir, db::open(&path)?))
    }

    fn paper(c: &Connection, id: i64, arxiv: &str, published: &str, tier: &str) -> Result<()> {
        c.execute(
            "insert into papers(id, title, arxiv_id, published, fetch_tier) values (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, format!("paper {id}"), arxiv, published, tier],
        )?;
        c.execute(
            "insert into paper_ids(paper_id, scheme, value) values (?1, 'arxiv', ?2)",
            rusqlite::params![id, arxiv],
        )?;
        Ok(())
    }

    #[test]
    fn year_from_published_or_id() {
        assert_eq!(year_of(Some("2025-07-01T00:00:00Z"), "x"), Some(2025.0 + 6.0 / 12.0));
        assert_eq!(year_of(None, "2401.00001"), Some(2024.0));
        assert_eq!(year_of(None, "hep-th/9901001"), None);
    }

    #[test]
    fn orders_by_registry_need_then_newer_id() -> Result<()> {
        let (_d, c) = conn()?;
        paper(&c, 1, "2401.00001", "2024-01-05", "linked")?; // introduces an open model
        paper(&c, 2, "2402.00002", "2024-02-05", "linked")?; // benchmark with results
        paper(&c, 3, "2403.00003", "2024-03-05", "linked")?; // nothing: ties with 4 on score, 4 is newer
        paper(&c, 4, "2403.00004", "2024-03-05", "linked")?;
        paper(&c, 5, "2501.00005", "2025-01-05", "count_only")?; // newest, but count_only goes last
        paper(&c, 6, "2404.00006", "2024-04-05", "linked")?; // dataset
        paper(&c, 7, "2405.00007", "2024-05-05", "linked")?; // other model link
        c.execute("alter table models add column openness_class text", [])?;
        c.execute("insert into models(id, slug, name, openness_class) values (1, 'm', 'm', 'fully_open'), (2, 'n', 'n', 'proprietary')", [])?;
        c.execute(
            "insert into model_papers(model_id, paper_id, role) values (1, 1, 'introduces'), (2, 7, 'references')",
            [],
        )?;
        c.execute("insert into benchmarks(id, name) values (1, 'b')", [])?;
        c.execute(
            "insert into paper_links(paper_id, target_kind, target_id, role, method) values (2, 'benchmark', 1, 'introduces', 'benchmark_info')",
            [],
        )?;
        for i in 0..15 {
            c.execute(
                "insert into eval_results(model_id, benchmark_id, metric, value) values (1, 1, ?1, 1.0)",
                [format!("m{i}")],
            )?;
        }
        c.execute("insert into datasets(id, name) values (1, 'd')", [])?;
        c.execute("insert into dataset_papers(dataset_id, paper_id) values (1, 6)", [])?;

        let s = score_all(&c, None)?;
        let order: Vec<&str> = s.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            order,
            [
                "2401.00001",
                "2402.00002",
                "2405.00007",
                "2404.00006",
                "2403.00004",
                "2403.00003",
                "2501.00005"
            ]
        );
        let top = &s[0];
        assert_eq!(top.parts[..2], [("model", 100.0), ("open-model", 40.0)]);
        // 15 results -> 50 + log2(16) * 3 = 62
        assert_eq!(s[1].parts[0], ("benchmark", 62.0));
        assert!(s[6].score < 0.0);
        Ok(())
    }
}
