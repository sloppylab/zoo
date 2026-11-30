//! PDF text fallback for papers whose arXiv e-print is a PDF (no LaTeX source): `paper.pdf` -> the same `doc.json`.
//! `pdftotext -bbox-layout` (poppler) gives blocks, lines and word boxes; line height stands in for font size.
//! Headings come from larger lines or numbered titles, paragraphs from blocks (merged across column and page breaks).
//! Every chunk carries `source: pdf` and `confidence` 0.6 (0.4 for tables). Pure parse in `parse_bbox`.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use super::latex::bib::{find_arxiv, find_doi};
use super::latex::role;
use super::latex::{BibEntry, Chunk, ChunkKind, Doc, UrlRef};

pub const VERSION: &str = "pdf-2";
const CONF_TEXT: f64 = 0.6;
const CONF_TABLE: f64 = 0.4;

/// Run `pdftotext -bbox-layout` on a PDF and parse the result.
pub fn parse_pdf(path: &Path, sha: &str) -> Result<Doc> {
    let out = Command::new("pdftotext")
        .arg("-bbox-layout")
        .arg(path)
        .arg("-")
        .output()
        .context("run pdftotext (poppler)")?;
    if !out.status.success() {
        bail!("pdftotext failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    parse_bbox(&String::from_utf8_lossy(&out.stdout), sha)
}

struct Word {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    text: String,
}

struct Line {
    h: f64,
    words: Vec<Word>,
}

impl Line {
    /// Words joined by spaces; a smaller word raised or lowered next to its base is written `x^2` / `x_i`.
    fn text(&self) -> String {
        let mut out = String::new();
        let mut base: Option<&Word> = None;
        for w in &self.words {
            let script = base.and_then(|b| {
                let (bh, wh) = (b.y1 - b.y0, w.y1 - w.y0);
                let (bc, wc) = ((b.y0 + b.y1) / 2.0, (w.y0 + w.y1) / 2.0);
                let near = w.x0 - b.x1 < bh * 0.5 && w.text.chars().count() <= 6;
                (near && bh > 0.0 && wh < bh * 0.8 && (wc - bc).abs() > bh * 0.15).then_some(if wc < bc {
                    '^'
                } else {
                    '_'
                })
            });
            match script {
                Some(mark) => {
                    out.push(mark);
                    if w.text.chars().count() > 1 {
                        out.push('{');
                        out.push_str(&w.text);
                        out.push('}');
                    } else {
                        out.push_str(&w.text);
                    }
                }
                None => {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&w.text);
                    base = Some(w);
                }
            }
        }
        out
    }
}

/// Append a line to running text: a soft hyphen or a line-break hyphen joins the word halves; a hyphen inside an
/// already hyphenated compound (`agent-tests-` + `agent`) stays.
fn join_line(out: &mut String, t: &str) {
    if out.ends_with('\u{ad}') {
        out.pop();
    } else if out.ends_with('-') && t.starts_with(|c: char| c.is_lowercase()) {
        let word = out.rsplit(' ').next().unwrap_or("");
        if word.trim_end_matches('-').contains('-') {
            // keep: compound word
        } else {
            out.pop();
        }
    } else if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(t);
}

struct Block {
    page: usize,
    lines: Vec<Line>,
}

impl Block {
    fn text(&self) -> String {
        let mut out = String::new();
        for l in &self.lines {
            join_line(&mut out, &l.text());
        }
        out
    }
    fn height(&self) -> f64 {
        self.lines.iter().map(|l| l.h).fold(0.0, f64::max)
    }
    fn min_height(&self) -> f64 {
        self.lines.iter().map(|l| l.h).fold(f64::MAX, f64::min)
    }
}

fn attr(tag: &str, name: &str) -> Option<f64> {
    let p = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let rest = &tag[p..];
    rest[..rest.find('"')?].parse().ok()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn read_blocks(xml: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut page = 0;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[..gt];
        let after = &rest[gt + 1..];
        if tag.starts_with("<page") {
            page += 1;
        } else if tag.starts_with("<block") {
            blocks.push(Block {
                page,
                lines: Vec::new(),
            });
        } else if tag.starts_with("<line") {
            let h = attr(tag, "yMax").unwrap_or(0.0) - attr(tag, "yMin").unwrap_or(0.0);
            if let Some(b) = blocks.last_mut() {
                b.lines.push(Line { h, words: Vec::new() });
            }
        } else if tag.starts_with("<word") {
            let end = after.find("</word>").unwrap_or(after.len());
            let w = Word {
                x0: attr(tag, "xMin").unwrap_or(0.0),
                x1: attr(tag, "xMax").unwrap_or(0.0),
                y0: attr(tag, "yMin").unwrap_or(0.0),
                y1: attr(tag, "yMax").unwrap_or(0.0),
                text: unescape(&after[..end]),
            };
            if let Some(l) = blocks.last_mut().and_then(|b| b.lines.last_mut()) {
                l.words.push(w);
            }
        }
        rest = after;
    }
    for b in &mut blocks {
        b.lines.retain(|l| !is_toc_line(&l.text()));
    }
    blocks.retain(|b| b.lines.iter().any(|l| !l.words.is_empty()));
    blocks
}

/// A table-of-contents entry: dot leaders ending in a page number.
fn is_toc_line(t: &str) -> bool {
    let t = t.trim();
    let dots = t.chars().filter(|&c| c == '.').count();
    dots >= 8 && t.ends_with(|c: char| c.is_ascii_digit()) && (t.contains(". . . .") || t.contains("...."))
}

/// Characters that mark a display equation, not a title.
fn has_math(t: &str) -> bool {
    t.chars().any(|c| {
        matches!(
            c,
            '=' | '∘'
                | '⋄'
                | '∈'
                | '∀'
                | '∃'
                | '∑'
                | '∏'
                | '∫'
                | '→'
                | '⊕'
                | '⊗'
                | '≤'
                | '≥'
                | '≠'
                | '≈'
                | '⊆'
                | '⊂'
                | '∪'
                | '∩'
                | '±'
                | '×'
        ) || ('\u{1D400}'..='\u{1D7FF}').contains(&c)
    })
}

fn norm_digits(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()
}

/// Most common line height, weighted by characters: the body font.
fn body_height(blocks: &[Block]) -> f64 {
    let mut w: HashMap<i64, usize> = HashMap::new();
    for b in blocks {
        for l in &b.lines {
            *w.entry((l.h * 2.0).round() as i64).or_default() += l.text().len();
        }
    }
    w.into_iter()
        .max_by_key(|&(h, n)| (n, h))
        .map_or(10.0, |(h, _)| h as f64 / 2.0)
}

/// `3`, `3.1`, `A.2`, `Appendix B` at the start of a heading: (number, rest).
fn split_number(t: &str) -> Option<(String, &str)> {
    let (first, rest) = t.split_once(' ')?;
    let first = first.trim_end_matches('.');
    let numeric = !first.is_empty()
        && first.len() <= 8
        && first
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let letter = first.len() <= 6
        && first.starts_with(|c: char| c.is_ascii_uppercase())
        && first.chars().skip(1).all(|c| c.is_ascii_digit() || c == '.')
        && first.contains(|c: char| c.is_ascii_digit() || first.len() == 1);
    let roman = first.len() <= 4 && first.chars().all(|c| "IVX".contains(c)) && rest.len() > 2 && t.contains(". ");
    (numeric || letter || roman).then(|| (first.to_string(), rest.trim_start()))
}

const KEYWORDS: [&str; 7] = [
    "abstract",
    "introduction",
    "conclusion",
    "conclusions",
    "references",
    "acknowledgments",
    "acknowledgements",
];

/// Small-caps headings come out as `I NTRODUCTION`: glue a lone capital to the capitals after it.
fn fix_caps(t: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for w in t.split_whitespace() {
        let glue = out.last().is_some_and(|p| {
            p.chars().count() == 1 && p.starts_with(|c: char| c.is_uppercase()) && w.chars().count() > 1
        }) && w.chars().all(|c| c.is_uppercase() || !c.is_alphabetic());
        match out.last_mut() {
            Some(p) if glue => p.push_str(w),
            _ => out.push(w.to_string()),
        }
    }
    out.join(" ")
}

fn is_heading(b: &Block, body: f64) -> bool {
    let t = fix_caps(&b.text());
    let visible = t.chars().filter(|c| !c.is_whitespace()).count().max(1);
    if (t.chars().filter(|c| c.is_alphabetic()).count() as f64) / (visible as f64) < 0.7 {
        return false;
    }
    let n = t.chars().count();
    if n == 0 || n > 120 || b.lines.len() > 2 || has_math(&t) {
        return false;
    }
    let low = t.to_lowercase();
    let low = low.trim_matches(|c: char| !c.is_alphanumeric());
    if KEYWORDS.contains(&low) {
        return true;
    }
    if t.starts_with("Table ") || t.starts_with("Figure ") || t.starts_with("Fig. ") || t.ends_with('.') {
        return false;
    }
    if b.min_height() >= body * 1.12 && n > 2 {
        return true;
    }
    b.lines.len() == 1
        && n <= 80
        && b.height() >= body * 0.97
        && split_number(&t).is_some_and(|(_, rest)| {
            rest.starts_with(|c: char| c.is_uppercase())
                && rest.split_whitespace().count() <= 12
                && !rest.ends_with(',')
        })
}

fn caption_kind(t: &str) -> Option<ChunkKind> {
    let (head, rest) = t.split_once(' ')?;
    let digit = rest.starts_with(|c: char| c.is_ascii_digit());
    match head {
        "Table" | "TABLE" if digit => Some(ChunkKind::Table),
        "Figure" | "FIGURE" | "Fig." if digit => Some(ChunkKind::Caption),
        _ => None,
    }
}

fn numeric_share(b: &Block) -> f64 {
    let words: Vec<&str> = b
        .lines
        .iter()
        .flat_map(|l| l.words.iter().map(|w| w.text.as_str()))
        .collect();
    if words.len() < 4 || b.lines.len() < 2 {
        return 0.0;
    }
    let n = words
        .iter()
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()) && w.chars().all(|c| !c.is_alphabetic() || c == 'e'))
        .count();
    n as f64 / words.len() as f64
}

/// A block rendered as table rows: cells split where the gap between words is wide.
fn rows(b: &Block) -> String {
    let mut out = Vec::new();
    for l in &b.lines {
        let mut s = String::new();
        let mut prev: Option<f64> = None;
        for w in &l.words {
            match prev {
                Some(p) if w.x0 - p > l.h * 0.9 => s.push_str(" | "),
                Some(_) => s.push(' '),
                None => {}
            }
            s.push_str(&w.text);
            prev = Some(w.x1);
        }
        out.push(s);
    }
    out.join("\n")
}

fn urls_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        if let Some(p) = w.find("http") {
            let u = w[p..].trim_end_matches(['.', ',', ')', ';', ']']);
            if (u.starts_with("http://") || u.starts_with("https://")) && !out.iter().any(|x| x == u) {
                out.push(u.to_string());
            }
        }
    }
    out
}

fn mark(mut c: Chunk, conf: f64) -> Chunk {
    c.source = Some("pdf".into());
    c.confidence = Some(conf);
    c
}

/// Parse `pdftotext -bbox-layout` output.
pub fn parse_bbox(xml: &str, sha: &str) -> Result<Doc> {
    let mut blocks = read_blocks(xml);
    if blocks.is_empty() {
        bail!("PDF has no text layer");
    }
    let pages = blocks.iter().map(|b| b.page).max().unwrap_or(1);
    // Running headers, footers and page numbers: the same text (digits masked) on many pages, or a bare number.
    let mut seen: HashMap<String, Vec<usize>> = HashMap::new();
    for b in &blocks {
        let t = b.text();
        if t.chars().count() < 100 {
            let v = seen.entry(norm_digits(&t)).or_default();
            if !v.contains(&b.page) {
                v.push(b.page);
            }
        }
    }
    let min_pages = 3.max(pages / 3);
    blocks.retain(|b| {
        let t = b.text();
        let bare = t.chars().all(|c| c.is_ascii_digit() || c.is_whitespace());
        let running = t.chars().count() < 100 && seen.get(&norm_digits(&t)).is_some_and(|v| v.len() >= min_pages);
        !(bare || running)
    });
    let body = body_height(&blocks);

    // Title: the tallest lines on page 1.
    let mut title = None;
    if let Some(top) = blocks
        .iter()
        .filter(|b| b.page == 1)
        .map(Block::height)
        .reduce(f64::max)
        && top >= body * 1.3
    {
        let t: Vec<String> = blocks
            .iter()
            .filter(|b| b.page == 1 && b.min_height() >= top * 0.95)
            .map(Block::text)
            .collect();
        title = Some(t.join(" "));
        blocks.retain(|b| !(b.page == 1 && b.min_height() >= top * 0.95));
    }

    let mut chunks: Vec<Chunk> = Vec::new();
    let mut bib: Vec<BibEntry> = Vec::new();
    let mut urls: Vec<UrlRef> = Vec::new();
    let mut abstract_text: Option<String> = None;
    let (mut section, mut prefix) = (None::<String>, String::new());
    let mut stack: Vec<Option<&'static str>> = Vec::new();
    let (mut appendix, mut in_refs, mut in_abstract, mut seen_refs) = (false, false, false, false);
    let (mut unnumbered, mut para, mut fig, mut tab) = (0, 0, 0, 0);
    let mut table_idx: Option<usize> = None;
    let mut ref_text = String::new();
    let mut last_page = 0;
    let mut mergeable = false; // the last chunk is a paragraph that may continue
    let mut skip_toc = false; // under a "Contents" heading: everything up to the next heading is the listing

    for b in &blocks {
        let text = b.text();
        if in_refs && !appendix {
            if is_heading(b, body) && !text.to_lowercase().contains("reference") {
                in_refs = false;
            } else {
                ref_text.push_str(&text);
                ref_text.push('\n');
                continue;
            }
        }
        if is_heading(b, body) {
            let text = fix_caps(&text);
            let low = text.to_lowercase();
            let low = low.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
            table_idx = None;
            mergeable = false;
            in_abstract = low == "abstract";
            skip_toc = low.ends_with("contents");
            if skip_toc {
                continue;
            }
            if low == "references" || low == "bibliography" {
                in_refs = true;
                seen_refs = true;
                continue;
            }
            let (num, title_text) = match split_number(&text) {
                Some((n, r)) => (Some(n), r.to_string()),
                None => (None, text.clone()),
            };
            if low.starts_with("appendix")
                || (seen_refs
                    && num
                        .as_deref()
                        .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_uppercase())))
            {
                appendix = true;
            }
            let depth = num.as_deref().map_or(1, |n| n.matches('.').count() + 1);
            stack.truncate(depth - 1);
            while stack.len() < depth - 1 {
                stack.push(None);
            }
            stack.push(role::classify(&title_text));
            prefix = match &num {
                Some(n) => format!("s{n}"),
                None => {
                    unnumbered += 1;
                    format!("h{unnumbered}")
                }
            };
            para = 0;
            section = Some(text.clone());
            continue;
        }
        if skip_toc {
            continue;
        }
        let tidy = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let abs_inline = tidy.to_lowercase().starts_with("abstract") && abstract_text.is_none() && b.page == 1;
        if in_abstract || abs_inline {
            let body_text = if abs_inline {
                tidy[8..].trim_start_matches(|c: char| !c.is_alphanumeric()).to_string()
            } else {
                tidy.clone()
            };
            let joined = match abstract_text.take() {
                Some(prev) => format!("{prev} {body_text}"),
                None => body_text,
            };
            abstract_text = Some(joined);
            continue;
        }
        let role_name = role::from_stack(&stack, appendix);
        if let Some(kind) = caption_kind(&tidy) {
            let anchor = if kind == ChunkKind::Table {
                tab += 1;
                format!("T{tab}")
            } else {
                fig += 1;
                format!("F{fig}")
            };
            let mut c = Chunk::new(&anchor, kind, section.clone(), tidy.clone());
            c.role = Some(role::classify_caption(&tidy).map_or(role_name.clone(), |r| {
                if appendix {
                    format!("appendix-{r}")
                } else {
                    r.to_string()
                }
            }));
            if kind == ChunkKind::Table {
                c.caption = Some(tidy.clone());
            }
            for u in urls_in(&tidy) {
                urls.push(UrlRef {
                    url: u,
                    anchor: anchor.clone(),
                });
            }
            chunks.push(mark(
                c,
                if kind == ChunkKind::Table {
                    CONF_TABLE
                } else {
                    CONF_TEXT
                },
            ));
            table_idx = (kind == ChunkKind::Table).then_some(chunks.len() - 1);
            mergeable = false;
            continue;
        }
        if let (Some(i), true) = (
            table_idx,
            numeric_share(b) >= 0.35 || b.lines.iter().any(|l| l.words.len() >= 4),
        ) && chunks[i].text.len() < 20_000
        {
            let r = rows(b);
            chunks[i].text.push('\n');
            chunks[i].text.push_str(&r);
            continue;
        }
        table_idx = None;
        // Continuation of the previous paragraph across a column or page break.
        if mergeable
            && b.page >= last_page
            && tidy.starts_with(|c: char| c.is_lowercase())
            && let Some(prev) = chunks.last_mut()
            && !prev.text.ends_with(['.', '?', '!', ':'])
        {
            join_line(&mut prev.text, &tidy);
            last_page = b.page;
            continue;
        }
        para += 1;
        let anchor = format!("{prefix}p{para}");
        for u in urls_in(&tidy) {
            urls.push(UrlRef {
                url: u,
                anchor: anchor.clone(),
            });
        }
        let mut c = Chunk::new(&anchor, ChunkKind::Para, section.clone(), tidy);
        c.role = Some(role_name);
        chunks.push(mark(c, CONF_TEXT));
        mergeable = true;
        last_page = b.page;
    }
    if let Some(a) = &abstract_text {
        let mut c = Chunk::new("abstract", ChunkKind::Abstract, None, a.clone());
        c.role = Some("abstract".into());
        chunks.insert(0, mark(c, CONF_TEXT));
    }
    bib.extend(split_refs(&ref_text));
    if chunks.is_empty() {
        bail!("PDF text layer yielded no paragraphs");
    }
    Ok(Doc {
        version: VERSION.into(),
        input_sha: sha.into(),
        main_tex: "paper.pdf".into(),
        title,
        abstract_text,
        chunks,
        bib,
        cites: Vec::new(),
        urls,
    })
}

/// Reference list text to entries: split at `[n]` markers, else at lines ending an entry (a year or period) before a capital.
fn split_refs(text: &str) -> Vec<BibEntry> {
    let mut raws: Vec<String> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let starts = l.starts_with('[') && l[1..].split(']').next().is_some_and(|n| n.parse::<u32>().is_ok());
        match raws.last_mut() {
            Some(last) if !starts => {
                if last.ends_with('-') {
                    last.pop();
                } else {
                    last.push(' ');
                }
                last.push_str(l);
            }
            _ => raws.push(l.to_string()),
        }
    }
    raws.into_iter()
        .enumerate()
        .map(|(i, raw)| BibEntry {
            key: format!("r{}", i + 1),
            arxiv_id: find_arxiv(&raw),
            doi: find_doi(&raw),
            title: None,
            raw,
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn line(y: f64, h: f64, words: &str) -> String {
        let mut x = 50.0;
        let mut out = format!("<line xMin=\"50\" yMin=\"{y}\" xMax=\"500\" yMax=\"{}\">", y + h);
        for w in words.split(' ') {
            out += &format!(
                "<word xMin=\"{x}\" yMin=\"{y}\" xMax=\"{}\" yMax=\"{}\">{w}</word>",
                x + 20.0,
                y + h
            );
            x += 25.0;
        }
        out + "</line>"
    }

    fn page(blocks: &[String]) -> String {
        format!(
            "<page>{}</page>",
            blocks.iter().map(|b| format!("<block>{b}</block>")).collect::<String>()
        )
    }

    #[test]
    fn headings_paragraphs_and_marks() {
        let p1 = page(&[
            line(10.0, 20.0, "Big Title"),
            line(40.0, 10.0, "Abstract"),
            line(52.0, 10.0, "We train a model on data."),
            line(70.0, 10.0, "1 Introduction"),
            line(82.0, 10.0, "Models are good and"),
            line(94.0, 10.0, "we continue here."),
        ]);
        let xml = format!("<doc>{p1}</doc>");
        let d = parse_bbox(&xml, "sha").unwrap();
        assert_eq!(d.version, "pdf-2");
        assert_eq!(d.title.as_deref(), Some("Big Title"));
        assert_eq!(d.abstract_text.as_deref(), Some("We train a model on data."));
        let c = d.chunks.iter().find(|c| c.anchor == "s1p1").unwrap();
        assert_eq!(c.section.as_deref(), Some("1 Introduction"));
        assert_eq!(c.source.as_deref(), Some("pdf"));
        assert_eq!(c.confidence, Some(0.6));
        assert_eq!(c.role.as_deref(), Some("intro"));
    }

    fn word(x: f64, y: f64, h: f64, t: &str) -> String {
        format!(
            "<word xMin=\"{x}\" yMin=\"{y}\" xMax=\"{}\" yMax=\"{}\">{t}</word>",
            x + 10.0 * t.chars().count() as f64,
            y + h
        )
    }

    fn doc_of(blocks: &[String]) -> Doc {
        parse_bbox(&format!("<doc>{}</doc>", page(blocks)), "sha").unwrap()
    }

    #[test]
    fn toc_lines_are_dropped() {
        // audited p6-31: a contents line with dot leaders kept as a paragraph
        let d = doc_of(&[
            line(10.0, 10.0, "1 Introduction"),
            line(22.0, 10.0, "We study agents in depth here."),
            line(
                60.0,
                10.0,
                "A.3 Choosing packages . . . . . . . . . . . . . . . . . . . . 19",
            ),
        ]);
        assert!(!d.chunks.iter().any(|c| c.text.contains(". . . .")), "{:?}", d.chunks);
        assert!(d.chunks.iter().any(|c| c.text.starts_with("We study")));
    }

    #[test]
    fn equation_is_not_a_heading() {
        // audited p6-39: a display equation set in taller type became a section heading
        let d = doc_of(&[
            line(10.0, 10.0, "1 Introduction"),
            line(22.0, 10.0, "Body text goes on and on here."),
            line(40.0, 14.0, "effect Γ (𝑓) ⋄ effect Γ (𝑔) = effect Γ (𝑓 ⋄ 𝑔)"),
            line(60.0, 10.0, "Proof. Take any element of the set."),
        ]);
        assert!(
            !d.chunks
                .iter()
                .any(|c| c.section.as_deref().is_some_and(|s| s.contains('⋄'))),
            "{:?}",
            d.chunks
        );
    }

    #[test]
    fn scripts_stay_readable() {
        // audited p6-30: "window size of 2 15 = 32768" lost the exponent
        let l = format!(
            "<line xMin=\"50\" yMin=\"0\" xMax=\"500\" yMax=\"12\">{}{}{}{}</line>",
            word(50.0, 2.0, 10.0, "size"),
            word(100.0, 2.0, 10.0, "2"),
            word(110.0, 0.0, 6.0, "15"),
            word(140.0, 2.0, 10.0, "frames"),
        );
        let b = Block {
            page: 1,
            lines: read_blocks(&format!("<page><block>{l}</block></page>")).remove(0).lines,
        };
        assert_eq!(b.text(), "size 2^{15} frames");
        let l = format!(
            "<line xMin=\"50\" yMin=\"0\" xMax=\"500\" yMax=\"12\">{}{}</line>",
            word(50.0, 0.0, 10.0, "pr"),
            word(70.0, 6.0, 6.0, "1"),
        );
        let b = &read_blocks(&format!("<page><block>{l}</block></page>"))[0];
        assert_eq!(b.text(), "pr_1");
    }

    #[test]
    fn hyphens_at_line_breaks() {
        // audited p6-33: soft hyphen kept ("engi- neering"), a real hyphen lost ("testsagent")
        let mut s = String::from("Classical software-engi\u{ad}");
        join_line(&mut s, "neering testing and agent-tests-");
        join_line(&mut s, "agent plus infra-");
        join_line(&mut s, "structure");
        assert_eq!(
            s,
            "Classical software-engineering testing and agent-tests-agent plus infrastructure"
        );
    }

    #[test]
    fn refs_split() {
        let r = split_refs("[1] A. B. Title. arXiv:2310.06770\n[2] C. D. Other 10.1000/xyz123\n");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].arxiv_id.as_deref(), Some("2310.06770"));
        assert!(r[1].doi.is_some());
    }
}
