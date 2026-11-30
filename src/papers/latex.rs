//! arXiv e-print (LaTeX source) to `parsed/doc.json`: anchored text chunks, bibliography, cites and URLs.
//! Pure: bytes in, `Doc` out; no DB, no network. Format: docs/PAPERS.md "parsed/doc.json".

pub mod bib;
mod inline;
pub mod role;
pub mod table;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests;
mod tex;
mod walk;

pub use table::Table;

use std::io::Read;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use tex::Files;

pub const VERSION: &str = "latex-7";
const MAX_UNPACKED: u64 = 256 << 20;
const MAX_FILE: u64 = 32 << 20;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChunkKind {
    Abstract,
    Para,
    Caption,
    Footnote,
    /// A tabular environment: `text` is the caption plus the plain rendering, `table` the structure.
    Table,
    /// Verbatim, listing, terminal or JSON-looking blocks: kept for reading, skipped by the prose passes.
    Code,
}

impl ChunkKind {
    #[allow(dead_code)] // phase 2: chunk kinds in reports
    pub fn as_str(self) -> &'static str {
        match self {
            ChunkKind::Abstract => "abstract",
            ChunkKind::Para => "para",
            ChunkKind::Caption => "caption",
            ChunkKind::Footnote => "footnote",
            ChunkKind::Table => "table",
            ChunkKind::Code => "code",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Chunk {
    pub anchor: String,
    pub kind: ChunkKind,
    pub section: Option<String>,
    pub text: String,
    /// Only for `kind == table`: the caption (also the first line of `text`) and the parsed cells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Section role (`latex/role.rs`): eval, data, appendix-training, ...; absent in docs parsed before `latex-3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
    /// `pdf` for chunks recovered from the PDF text layer (`papers/pdf.rs`); absent for LaTeX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Trust in the text of a non-LaTeX chunk (0..1); absent means exact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

impl Chunk {
    pub fn new(anchor: &str, kind: ChunkKind, section: Option<String>, text: String) -> Chunk {
        Chunk {
            anchor: anchor.to_string(),
            kind,
            section,
            text,
            caption: None,
            role: None,
            table: None,
            source: None,
            confidence: None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct BibEntry {
    pub key: String,
    pub raw: String,
    pub arxiv_id: Option<String>,
    pub doi: Option<String>,
    pub title: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct CiteRef {
    pub key: String,
    pub anchor: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct UrlRef {
    pub url: String,
    pub anchor: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Doc {
    pub version: String,
    pub input_sha: String,
    pub main_tex: String,
    pub title: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub chunks: Vec<Chunk>,
    pub bib: Vec<BibEntry>,
    pub cites: Vec<CiteRef>,
    pub urls: Vec<UrlRef>,
}

/// Parse an arXiv e-print: gzipped tar, gzipped single `.tex`, or (rarely) plain tar / tex.
pub fn parse_eprint(bytes: &[u8]) -> Result<Doc> {
    let sha: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if bytes.starts_with(b"%PDF") {
        bail!("e-print is a PDF, not LaTeX source");
    }
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut buf = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_UNPACKED + 1)
            .read_to_end(&mut buf)
            .context("gunzip e-print")?;
        if buf.len() as u64 > MAX_UNPACKED {
            bail!("e-print unpacks to more than {} MiB", MAX_UNPACKED >> 20);
        }
        buf
    } else {
        bytes.to_vec()
    };
    if raw.starts_with(b"%PDF") {
        bail!("e-print is a PDF, not LaTeX source");
    }
    let mut files = Files::new();
    if raw.len() >= 262 && &raw[257..262] == b"ustar" {
        let mut ar = tar::Archive::new(raw.as_slice());
        for e in ar.entries().context("read tar")? {
            let e = e.context("tar entry")?;
            if !e.header().entry_type().is_file() {
                continue;
            }
            let name = tex::norm_path(&e.path().context("tar path")?.to_string_lossy());
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".tex")
                || lower.ends_with(".bbl")
                || lower.ends_with(".bib")
                || lower.ends_with(".ltx"))
            {
                continue;
            }
            let mut buf = Vec::new();
            e.take(MAX_FILE)
                .read_to_end(&mut buf)
                .with_context(|| format!("read {name}"))?;
            files.insert(name, decode(&buf));
        }
    } else {
        files.insert("main.tex".to_string(), decode(&raw));
    }
    parse_files(&files, sha)
}

/// UTF-8, falling back to Latin-1 for old sources.
fn decode(buf: &[u8]) -> String {
    match std::str::from_utf8(buf) {
        Ok(s) => s.to_string(),
        Err(_) => buf.iter().map(|&b| char::from(b)).collect(),
    }
}

fn pick_main(files: &Files) -> Result<String> {
    files
        .iter()
        .filter(|(n, _)| n.ends_with(".tex") || n.ends_with(".ltx"))
        .max_by_key(|(name, text)| {
            let stripped = tex::strip_comments(text);
            (
                stripped.contains("\\documentclass"),
                stripped.contains("\\begin{document}"),
                *name == "main.tex",
                !name.contains('/'),
                text.len(),
            )
        })
        .map(|(n, _)| n.clone())
        .context("no .tex file in e-print")
}

fn parse_files(files: &Files, sha: String) -> Result<Doc> {
    let main = pick_main(files)?;
    let full = tex::strip_conditionals(&tex::inline_inputs(files, &main));
    let (full, bib_env) = take_bibliography(&full);
    let (full, macros) = tex::collect_macros(&full, &inline::handles);
    let full = tex::expand_macros(&full, &macros);

    let title = tex::find_cmd(&full, "title", 0)
        .and_then(|(_, a)| tex::group(&full, tex::skip_ws(&full, tex::skip_opts(&full, a))))
        .map(|(s0, e0, _)| inline::clean(&full[s0..e0]).text)
        .filter(|t| !t.is_empty());
    let (abstract_raw, full) = take_abstract(&full);
    let body = body_of(&full);

    // Pass 1 only collects label -> "Table 3"/"Section 4" (refs may point forward); pass 2 resolves them in the text.
    inline::set_labels(Default::default());
    let mut w0 = walk::Walk::new();
    w0.run(body);
    inline::set_labels(w0.labels);
    let mut w = walk::Walk::new();
    let abstract_text = abstract_raw.map(|r| inline::clean(&r)).filter(|i| !i.text.is_empty());
    let abstract_out = abstract_text.as_ref().map(|i| i.text.clone());
    if let Some(a) = abstract_text {
        w.emit("abstract", ChunkKind::Abstract, a);
    }
    w.run(body);
    inline::set_labels(Default::default());

    let mut bib = match bib_env {
        Some(env) => bib::parse_bbl(&env),
        None => {
            let bbl: String = files
                .iter()
                .filter(|(n, _)| n.ends_with(".bbl"))
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if bbl.contains("\\bibitem") {
                bib::parse_bbl(&tex::strip_comments(&bbl))
            } else {
                let bibtex: String = files
                    .iter()
                    .filter(|(n, _)| n.ends_with(".bib"))
                    .map(|(_, t)| t.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                bib::parse_bib(&bibtex)
            }
        }
    };
    let mut seen = std::collections::HashSet::new();
    bib.retain(|e| seen.insert(e.key.clone()));

    Ok(Doc {
        version: VERSION.to_string(),
        input_sha: sha,
        main_tex: main,
        title,
        abstract_text: abstract_out,
        chunks: w.chunks,
        bib,
        cites: w.cites,
        urls: w.urls,
    })
}

/// Cut the first `thebibliography` environment out; returns the rest and the environment body.
fn take_bibliography(full: &str) -> (String, Option<String>) {
    const BEGIN: &str = "\\begin{thebibliography}";
    let Some(p) = full.find(BEGIN) else {
        return (full.to_string(), None);
    };
    let from = p + BEGIN.len();
    let Some((end, after)) = tex::env_end(full, from, "thebibliography") else {
        return (full.to_string(), None);
    };
    let inner = &full[from..end];
    let inner = tex::group(inner, tex::skip_ws(inner, 0)).map_or(inner, |g| &inner[g.2..]);
    (format!("{}{}", &full[..p], &full[after..]), Some(inner.to_string()))
}

/// Cut the abstract (`abstract` environment or `\abstract{..}`) out; returns its raw text and the rest.
fn take_abstract(full: &str) -> (Option<String>, String) {
    const BEGIN: &str = "\\begin{abstract}";
    if let Some(p) = full.find(BEGIN) {
        let from = p + BEGIN.len();
        if let Some((end, after)) = tex::env_end(full, from, "abstract") {
            return (
                Some(full[from..end].to_string()),
                format!("{}{}", &full[..p], &full[after..]),
            );
        }
    }
    if let Some((at, after)) = tex::find_cmd(full, "abstract", 0)
        && let Some((s0, e0, a0)) = tex::group(full, tex::skip_ws(full, after))
    {
        return (
            Some(full[s0..e0].to_string()),
            format!("{}{}", &full[..at], &full[a0..]),
        );
    }
    (None, full.to_string())
}

fn body_of(full: &str) -> &str {
    const BEGIN: &str = "\\begin{document}";
    let start = full.find(BEGIN).map_or(0, |p| p + BEGIN.len());
    let rest = &full[start..];
    rest.find("\\end{document}").map_or(rest, |e| &rest[..e])
}

fn norm_quote(s: &str) -> String {
    let mapped: String = s
        .chars()
        .filter(|&c| !matches!(c, '\u{ad}' | '\u{200b}' | '\u{feff}'))
        .map(|c| match c {
            '“' | '”' | '„' | '«' | '»' => '"',
            '‘' | '’' | '`' | '′' => '\'',
            '–' | '—' | '‐' | '‑' | '−' => '-',
            '\u{a0}' => ' ',
            c => c,
        })
        .collect();
    let mapped = mapped.replace('ﬁ', "fi").replace('ﬂ', "fl").replace('~', " ");
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Does `quote` occur in `chunk_text`, ignoring whitespace, quote and dash styles and LaTeX markup in the quote?
pub fn verify_quote(chunk_text: &str, quote: &str) -> bool {
    let q = norm_quote(&inline::clean(quote).text);
    !q.is_empty() && norm_quote(chunk_text).contains(&q)
}
