//! Bibliography parsing: natbib `.bbl` (`\bibitem`) and BibTeX `.bib`, with arXiv id and DOI extraction.

use std::collections::HashMap;

use super::BibEntry;
use super::inline::clean;
use super::tex::{cmd_at, group, opt, skip_ws};

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape(s: &str) -> String {
    s.replace("\\_", "_")
        .replace("\\%", "%")
        .replace("\\#", "#")
        .replace("\\&", "&")
}

/// New-style arXiv id (`2310.06770`, version dropped) starting at a word boundary at or after `from`.
fn new_id_in(s: &str, from: usize, until: usize) -> Option<String> {
    let b = s.as_bytes();
    let end = until.min(b.len());
    let mut i = from;
    while i + 9 <= end {
        let prev_ok = i == 0 || !(b[i - 1].is_ascii_digit() || b[i - 1] == b'.');
        if prev_ok && b[i..i + 4].iter().all(u8::is_ascii_digit) && b[i + 4] == b'.' {
            let mm: u32 = s[i + 2..i + 4].parse().unwrap_or(0);
            let mut k = i + 5;
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            let n = k - (i + 5);
            if (4..=5).contains(&n) && (1..=12).contains(&mm) {
                return Some(s[i..k].to_string());
            }
        }
        i += 1;
    }
    None
}

/// arXiv id from free text: `arXiv:ID`, `arxiv.org/abs/ID`, `abs/ID`, `10.48550/arXiv.ID`, old-style `cat/NNNNNNN`.
pub fn find_arxiv(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = low[from..].find("arxiv") {
        let at = from + p + 5;
        if let Some(id) = new_id_in(text, at, at + 60) {
            return Some(id);
        }
        if let Some(id) = low.get(at..(at + 60).min(low.len())).and_then(old_id) {
            return Some(id);
        }
        from = at;
    }
    let mut from = 0;
    while let Some(p) = low[from..].find("abs/") {
        let at = from + p + 4;
        if let Some(id) = new_id_in(text, at, at + 12).filter(|id| text[at..].starts_with(id.as_str())) {
            return Some(id);
        }
        from = at;
    }
    None
}

fn old_id(s: &str) -> Option<String> {
    let slash = s.find('/')?;
    let cat = s[..slash].trim_start_matches([':', ' ', '/', '.']);
    let digits = s.get(slash + 1..slash + 8)?;
    let cat_ok =
        !cat.is_empty() && cat.len() < 20 && cat.bytes().all(|c| c.is_ascii_lowercase() || c == b'-' || c == b'.');
    (cat_ok && digits.bytes().all(|c| c.is_ascii_digit())).then(|| format!("{cat}/{digits}"))
}

pub fn find_doi(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(p) = text[from..].find("10.") {
        let at = from + p;
        from = at + 3;
        if at > 0 && b[at - 1].is_ascii_alphanumeric() {
            continue;
        }
        let digits = b[at + 3..].iter().take_while(|c| c.is_ascii_digit()).count();
        let slash = at + 3 + digits;
        if !(4..=9).contains(&digits) || b.get(slash) != Some(&b'/') {
            continue;
        }
        let end = text[slash..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '{' | '}' | '\\'))
            .map_or(text.len(), |e| slash + e);
        let doi = text[at..end].trim_end_matches(['.', ',', ';', ')', ']']);
        if doi.len() > slash + 1 - at && !doi.to_ascii_lowercase().starts_with("10.48550/arxiv") {
            return Some(doi.to_string());
        }
    }
    None
}

fn entry(key: &str, raw: String, title: Option<String>, hint: &str) -> BibEntry {
    let hay = unescape(&format!("{hint} {raw}"));
    BibEntry {
        key: key.to_string(),
        arxiv_id: find_arxiv(&hay),
        doi: find_doi(&hay),
        raw,
        title,
    }
}

/// Entries of a `.bbl` / `thebibliography` body.
pub fn parse_bbl(text: &str) -> Vec<BibEntry> {
    let mut starts = Vec::new();
    let mut i = 0;
    while let Some(p) = text[i..].find("\\bibitem") {
        let at = i + p;
        if let Some(("bibitem", after)) = cmd_at(text, at) {
            let mut j = skip_ws(text, after);
            if let Some((_, _, a)) = opt(text, j) {
                j = skip_ws(text, a);
            }
            if let Some((s0, e0, a0)) = group(text, j) {
                starts.push((at, text[s0..e0].trim().to_string(), a0));
            }
        }
        i = at + 8;
    }
    let mut out = Vec::new();
    for (n, (at, key, body_from)) in starts.iter().enumerate() {
        let next = starts.get(n + 1).map_or(text.len(), |s| s.0);
        let body = &text[*body_from..next];
        let body = body.find("\\end{thebibliography}").map_or(body, |e| &body[..e]);
        let blocks: Vec<String> = body.split("\\newblock").map(|b| clean(b).text).collect();
        let title = blocks
            .get(1)
            .map(|t| t.trim_end_matches('.').trim().to_string())
            .filter(|t| !t.is_empty());
        let raw = collapse(&blocks.join(" "));
        let latex = collapse(&text[*at..next]);
        out.push(entry(key, raw, title, &latex));
    }
    out
}

/// Entries of a BibTeX `.bib` file.
pub fn parse_bib(text: &str) -> Vec<BibEntry> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = text[i..].find('@') {
        let at = i + p;
        let kind_end = at + 1 + text[at + 1..].bytes().take_while(u8::is_ascii_alphabetic).count();
        let kind = text[at + 1..kind_end].to_ascii_lowercase();
        let j = skip_ws(text, kind_end);
        let Some((s0, e0, a0)) = group(text, j) else {
            i = kind_end.max(at + 1);
            continue;
        };
        i = a0;
        if matches!(kind.as_str(), "comment" | "string" | "preamble" | "") {
            continue;
        }
        let body = &text[s0..e0];
        let Some(comma) = body.find(',') else {
            continue;
        };
        let key = body[..comma].trim();
        let fields = fields(&body[comma + 1..]);
        let get = |k: &str| fields.get(k).map(String::as_str);
        let title = get("title").map(|t| clean(t).text).filter(|t| !t.is_empty());
        let raw = collapse(&text[at..a0]);
        let mut e = entry(key, raw, title, "");
        let eprint = get("eprint").map(|s| s.trim().to_string());
        let prefix = get("archiveprefix").or(get("eprinttype")).map(str::to_ascii_lowercase);
        if let Some(id) = eprint {
            let is_arxiv = prefix.as_deref() == Some("arxiv") || get("primaryclass").is_some();
            if is_arxiv && !id.is_empty() {
                e.arxiv_id = Some(
                    id.split('v')
                        .next()
                        .filter(|x| x.contains('.'))
                        .unwrap_or(&id)
                        .to_string(),
                );
            }
        }
        if let Some(d) = get("doi") {
            let d = d
                .trim()
                .trim_start_matches("https://doi.org/")
                .trim_start_matches("http://dx.doi.org/");
            if !d.is_empty() && !d.to_ascii_lowercase().starts_with("10.48550/arxiv") {
                e.doi = Some(unescape(d));
            }
        }
        out.push(e);
    }
    out
}

fn fields(body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        let ns = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'-') {
            i += 1;
        }
        if ns == i {
            i += 1;
            continue;
        }
        let name = body[ns..i].to_ascii_lowercase();
        i = skip_ws(body, i);
        if b.get(i) != Some(&b'=') {
            continue;
        }
        i = skip_ws(body, i + 1);
        let (val, next) = if let Some((s0, e0, a0)) = group(body, i) {
            (body[s0..e0].to_string(), a0)
        } else if b.get(i) == Some(&b'"') {
            let mut j = i + 1;
            let mut depth = 0;
            while j < b.len() && !(b[j] == b'"' && depth == 0) {
                match b[j] {
                    b'\\' => j += 1,
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            (body[i + 1..j.min(b.len())].to_string(), j + 1)
        } else {
            let e = body[i..].find(',').map_or(body.len(), |p| i + p);
            (body[i..e].trim().to_string(), e)
        };
        map.insert(name, val);
        i = next.max(i + 1);
    }
    map
}
