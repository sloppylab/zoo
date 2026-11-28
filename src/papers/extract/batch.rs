//! Prompt material of a pass: chunks become blocks (`[anchor] text`, tables as a caption line plus one line per row),
//! blocks are grouped into requests under a character budget (about 3.5 characters per token), and a table bigger than
//! the budget is split by rows with its header repeated.

use crate::papers::latex::{Chunk, ChunkKind};

/// Characters of paper text per request: about 11k tokens in, which leaves the model room to think and answer.
pub const BUDGET_CHARS: usize = 40_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Block<'a> {
    pub chunk: &'a Chunk,
    pub text: String,
}

fn flat(s: &str) -> String {
    s.replace('\n', " ")
}

/// Blocks of one chunk: one, or several for a table over `budget`.
pub fn blocks_of<'a>(c: &'a Chunk, budget: usize) -> Vec<Block<'a>> {
    let Some(t) = c.table.as_ref().filter(|_| c.kind == ChunkKind::Table) else {
        return vec![Block {
            chunk: c,
            text: format!("[{}] {}", c.anchor, flat(&c.text)),
        }];
    };
    let cap = c.caption.as_deref().map(flat).unwrap_or_default();
    let lines = t.row_texts();
    let head_n = t
        .header
        .iter()
        .filter(|r| !crate::papers::latex::table::row_text(r).is_empty())
        .count();
    let (head, body) = lines.split_at(head_n.min(lines.len()));
    let full = format!("[{}] (table) {}\n{}", c.anchor, cap, lines.join("\n"));
    if full.len() <= budget {
        return vec![Block { chunk: c, text: full }];
    }
    // Split the body rows into parts that fit with the header repeated.
    let head_txt = head.join("\n");
    let room = budget.saturating_sub(head_txt.len() + cap.len() + 64).max(512);
    let mut parts: Vec<Vec<&String>> = vec![Vec::new()];
    let mut used = 0;
    for r in body {
        if used + r.len() + 1 > room && !parts.last().is_some_and(Vec::is_empty) {
            parts.push(Vec::new());
            used = 0;
        }
        used += r.len() + 1;
        if let Some(p) = parts.last_mut() {
            p.push(r);
        }
    }
    let n = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(i, rows)| {
            let rows: Vec<&str> = rows.iter().map(|s| s.as_str()).collect();
            Block {
                chunk: c,
                text: format!(
                    "[{}] (table, part {} of {n}) {}\n{}\n{}",
                    c.anchor,
                    i + 1,
                    cap,
                    head_txt,
                    rows.join("\n")
                ),
            }
        })
        .collect()
}

/// Group blocks, in order, into requests of at most `budget` characters (a block never splits further).
pub fn requests<'a>(blocks: Vec<Block<'a>>, budget: usize) -> Vec<Vec<Block<'a>>> {
    let mut out: Vec<Vec<Block>> = Vec::new();
    let mut used = 0;
    for b in blocks {
        let len = b.text.len() + 1;
        if out.is_empty() || (used + len > budget && !out.last().is_some_and(Vec::is_empty)) {
            out.push(Vec::new());
            used = 0;
        }
        used += len;
        if let Some(r) = out.last_mut() {
            r.push(b);
        }
    }
    out
}

/// The user message of one request: title, part number, blocks under their section headings.
pub fn user_message(title: &str, part: usize, parts: usize, blocks: &[Block]) -> String {
    let mut s = format!("Paper: {title}\n");
    if parts > 1 {
        s.push_str(&format!("(part {part} of {parts}: only these excerpts are shown)\n"));
    }
    let mut section: Option<&str> = None;
    for b in blocks {
        if b.chunk.section.as_deref() != section {
            section = b.chunk.section.as_deref();
            if let Some(sec) = section {
                s.push_str(&format!("\n## {sec}\n"));
            }
        }
        s.push_str(&b.text);
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::latex::Table;
    use crate::papers::latex::table::Cell;

    fn cell(t: &str) -> Cell {
        Cell {
            text: t.into(),
            ..Cell::default()
        }
    }

    fn table_chunk(rows: usize) -> Chunk {
        let t = Table {
            columns: vec!["M".into(), "S".into()],
            header: vec![vec![cell("Model"), cell("Score")]],
            rows: (0..rows)
                .map(|i| vec![cell(&format!("model-{i}")), cell("1.5")])
                .collect(),
        };
        let mut c = Chunk::new("T1", ChunkKind::Table, Some("5 Results".into()), t.render());
        c.caption = Some("Scores.".into());
        c.table = Some(t);
        c
    }

    #[test]
    fn small_table_is_one_block_with_caption_line_and_rows() {
        let c = table_chunk(2);
        let b = blocks_of(&c, 10_000);
        assert_eq!(b.len(), 1);
        assert_eq!(
            b[0].text,
            "[T1] (table) Scores.\nModel | Score\nmodel-0 | 1.5\nmodel-1 | 1.5"
        );
    }

    #[test]
    fn big_table_splits_by_rows_and_repeats_the_header() {
        let c = table_chunk(400);
        let b = blocks_of(&c, 2_000);
        assert!(b.len() > 3, "{}", b.len());
        for (i, blk) in b.iter().enumerate() {
            assert!(blk.text.contains(&format!("part {} of {}", i + 1, b.len())));
            assert!(blk.text.contains("\nModel | Score\n"));
            assert!(blk.text.len() <= 2_000 + 200);
        }
        let rows: usize = b.iter().map(|x| x.text.matches("model-").count()).sum();
        assert_eq!(rows, 400);
    }

    #[test]
    fn requests_respect_the_budget_and_keep_order() {
        let chunks: Vec<Chunk> = (0..10)
            .map(|i| {
                Chunk::new(
                    &format!("s1p{i}"),
                    ChunkKind::Para,
                    Some("1 Intro".into()),
                    "x".repeat(100),
                )
            })
            .collect();
        let blocks: Vec<Block> = chunks.iter().flat_map(|c| blocks_of(c, 1000)).collect();
        let reqs = requests(blocks, 350);
        assert_eq!(reqs.len(), 4);
        assert!(reqs.iter().all(|r| r.len() <= 3));
        let first: Vec<&str> = reqs.iter().map(|r| r[0].chunk.anchor.as_str()).collect();
        assert_eq!(first, ["s1p0", "s1p3", "s1p6", "s1p9"]);
        let u = user_message("P", 2, 4, &reqs[1]);
        assert!(u.starts_with("Paper: P\n(part 2 of 4"));
        assert_eq!(u.matches("## 1 Intro").count(), 1);
    }
}
