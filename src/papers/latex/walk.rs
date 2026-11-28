//! Document structure walk: sections, paragraphs, lists, floats and footnotes become anchored chunks.

use std::collections::HashMap;

use super::inline::{Inline, clean};
use super::tex::{cmd_at, env_end, find_cmd, group, opt, skip_opts, skip_ws};
use super::{Chunk, ChunkKind, CiteRef, UrlRef};

#[derive(Default)]
pub struct Walk {
    pub chunks: Vec<Chunk>,
    pub cites: Vec<CiteRef>,
    pub urls: Vec<UrlRef>,
    sec: u32,
    sub: u32,
    subsub: u32,
    unnumbered: u32,
    appendix: bool,
    para: u32,
    prefix: String,
    label: Option<String>,
    nfig: u32,
    ntab: u32,
    raw: String,
    note_counts: HashMap<String, u32>,
}

fn letters(n: u32) -> String {
    match n {
        1..=26 => char::from(b'A' + (n - 1) as u8).to_string(),
        _ => format!("A{n}"),
    }
}

fn float_kind(base: &str) -> Option<char> {
    match base {
        "figure" | "wrapfigure" | "sidewaysfigure" | "subfigure" => Some('F'),
        "table" | "wraptable" | "sidewaystable" | "subtable" => Some('T'),
        _ => None,
    }
}

fn skipped_env(base: &str) -> bool {
    matches!(
        base,
        "tabular"
            | "tabularx"
            | "longtable"
            | "array"
            | "tikzpicture"
            | "verbatim"
            | "lstlisting"
            | "minted"
            | "algorithm"
            | "algorithmic"
            | "thebibliography"
            | "comment"
            | "filecontents"
            | "equation"
            | "align"
            | "gather"
            | "multline"
            | "eqnarray"
            | "displaymath"
            | "math"
            | "flalign"
            | "split"
            | "alignat"
    )
}

impl Walk {
    pub fn new() -> Self {
        Walk {
            prefix: "s0".into(),
            ..Walk::default()
        }
    }

    fn secnum(&self) -> String {
        if self.appendix {
            letters(self.sec)
        } else {
            self.sec.to_string()
        }
    }

    /// Emit a chunk for `inl` (if it has text), its cites and URLs, and one footnote chunk per note.
    pub fn emit(&mut self, anchor: &str, kind: ChunkKind, inl: Inline) {
        let section = if kind == ChunkKind::Abstract {
            None
        } else {
            self.label.clone()
        };
        if !inl.text.is_empty() {
            self.chunks.push(Chunk {
                anchor: anchor.to_string(),
                kind,
                section: section.clone(),
                text: inl.text,
            });
        }
        self.record(anchor, &inl.cites, &inl.urls);
        for note in inl.notes {
            let n = self.note_counts.entry(anchor.to_string()).or_insert(0);
            *n += 1;
            let a = format!("{anchor}f{n}");
            if !note.text.is_empty() {
                self.chunks.push(Chunk {
                    anchor: a.clone(),
                    kind: ChunkKind::Footnote,
                    section: section.clone(),
                    text: note.text,
                });
            }
            self.record(&a, &note.cites, &note.urls);
        }
    }

    fn record(&mut self, anchor: &str, cites: &[String], urls: &[String]) {
        for k in cites {
            let c = CiteRef {
                key: k.clone(),
                anchor: anchor.to_string(),
            };
            if !self.cites.contains(&c) {
                self.cites.push(c);
            }
        }
        for u in urls {
            let r = UrlRef {
                url: u.clone(),
                anchor: anchor.to_string(),
            };
            if !self.urls.contains(&r) {
                self.urls.push(r);
            }
        }
    }

    fn flush(&mut self) {
        let raw = std::mem::take(&mut self.raw);
        if raw.trim().is_empty() {
            return;
        }
        let inl = clean(&raw);
        let anchor = if inl.text.is_empty() {
            format!("{}p0", self.prefix)
        } else {
            self.para += 1;
            format!("{}p{}", self.prefix, self.para)
        };
        self.emit(&anchor, ChunkKind::Para, inl);
    }

    fn heading(&mut self, level: u8, starred: bool, title_raw: &str) {
        self.flush();
        let title = clean(title_raw).text;
        self.para = 0;
        if starred {
            self.unnumbered += 1;
            self.prefix = format!("u{}", self.unnumbered);
            self.label = Some(title);
            return;
        }
        let num = match level {
            1 => {
                self.sec += 1;
                self.sub = 0;
                self.subsub = 0;
                self.secnum()
            }
            2 => {
                self.sub += 1;
                self.subsub = 0;
                format!("{}.{}", self.secnum(), self.sub)
            }
            _ => {
                self.subsub += 1;
                format!("{}.{}.{}", self.secnum(), self.sub, self.subsub)
            }
        };
        self.prefix = format!("s{num}");
        self.label = Some(format!("{num} {title}"));
    }

    fn caption(&mut self, kind: char, raw: &str) {
        let n = if kind == 'F' {
            self.nfig += 1;
            self.nfig
        } else {
            self.ntab += 1;
            self.ntab
        };
        let anchor = format!("{kind}{n}");
        self.emit(&anchor, ChunkKind::Caption, clean(raw));
    }

    fn captions_in(&mut self, inner: &str, kind: char) {
        let mut i = 0;
        while let Some((at, after)) = find_cmd(inner, "caption", i) {
            let k = skip_ws(
                inner,
                skip_opts(inner, after + usize::from(inner.as_bytes().get(after) == Some(&b'*'))),
            );
            match group(inner, k) {
                Some((s0, e0, a0)) => {
                    self.caption(kind, &inner[s0..e0]);
                    i = a0;
                }
                None => i = after.max(at + 1),
            }
        }
    }

    pub fn run(&mut self, s: &str) {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'\n' => {
                    let mut j = i + 1;
                    let mut newlines = 1;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        newlines += usize::from(b[j] == b'\n');
                        j += 1;
                    }
                    if newlines >= 2 {
                        self.flush();
                    } else {
                        self.raw.push('\n');
                    }
                    i = j;
                }
                b'$' => i = self.math(s, i),
                b'\\' => i = self.command(s, i),
                _ => {
                    let mut j = i + 1;
                    while j < b.len() && !matches!(b[j], b'\n' | b'$' | b'\\') {
                        j += 1;
                    }
                    self.raw.push_str(&s[i..j]);
                    i = j;
                }
            }
        }
        self.flush();
    }

    fn math(&mut self, s: &str, i: usize) -> usize {
        if s[i..].starts_with("$$") {
            return s[i + 2..].find("$$").map_or(s.len(), |p| i + 2 + p + 2);
        }
        let b = s.as_bytes();
        let mut j = i + 1;
        while j < b.len() && j < i + 2000 {
            match b[j] {
                b'\\' => j += 1,
                b'$' => {
                    self.raw.push_str(&s[i..=j]);
                    return j + 1;
                }
                _ => {}
            }
            j += 1;
        }
        self.raw.push('$');
        i + 1
    }

    fn command(&mut self, s: &str, i: usize) -> usize {
        let Some((name, j)) = cmd_at(s, i) else {
            return i + 1;
        };
        let star = usize::from(s.as_bytes().get(j) == Some(&b'*'));
        let j1 = j + star;
        match name {
            "section" | "subsection" | "subsubsection" => {
                let level = match name {
                    "section" => 1,
                    "subsection" => 2,
                    _ => 3,
                };
                let k = skip_ws(s, skip_opts(s, j1));
                if let Some((s0, e0, a0)) = group(s, k) {
                    self.heading(level, star == 1, &s[s0..e0]);
                    return a0;
                }
            }
            "paragraph" | "subparagraph" => {
                if let Some((s0, e0, a0)) = group(s, skip_ws(s, skip_opts(s, j1))) {
                    self.flush();
                    self.raw.push_str(&s[s0..e0]);
                    let t = s[s0..e0].trim_end();
                    self.raw
                        .push_str(if t.ends_with(['.', '!', '?', ':']) { " " } else { ". " });
                    return a0;
                }
            }
            "appendix" => {
                self.flush();
                self.appendix = true;
                self.sec = 0;
                self.sub = 0;
                self.subsub = 0;
                self.para = 0;
                self.prefix = "a0".into();
                self.label = None;
                return j;
            }
            "par" => {
                self.flush();
                return j;
            }
            "item" => {
                self.flush();
                if let Some((s0, e0, a0)) = opt(s, skip_ws(s, j)) {
                    self.raw.push_str(&s[s0..e0]);
                    self.raw.push(' ');
                    return a0;
                }
                return j;
            }
            "footnotetext" => {
                if let Some((s0, e0, a0)) = group(s, skip_ws(s, skip_opts(s, j))) {
                    self.raw.push_str("\\footnote{");
                    self.raw.push_str(&s[s0..e0]);
                    self.raw.push('}');
                    return a0;
                }
            }
            "captionof" => {
                if let Some((s0, e0, a0)) = group(s, skip_ws(s, j1)) {
                    let kind = if s[s0..e0].contains("figure") { 'F' } else { 'T' };
                    if let Some((c0, c1, a1)) = group(s, skip_ws(s, skip_opts(s, a0))) {
                        self.caption(kind, &s[c0..c1]);
                        return a1;
                    }
                }
            }
            "caption" => {
                if let Some((_, _, a0)) = group(s, skip_ws(s, skip_opts(s, j1))) {
                    return a0;
                }
            }
            "begin" => return self.begin(s, i, j),
            "end" => {
                self.flush();
                return group(s, j).map_or(j, |g| g.2);
            }
            "[" => return s[j..].find("\\]").map_or(j, |p| j + p + 2),
            _ => {}
        }
        self.raw.push_str(&s[i..j]);
        j
    }

    fn begin(&mut self, s: &str, at: usize, j: usize) -> usize {
        let Some((n0, n1, a0)) = group(s, j) else {
            self.raw.push_str(&s[at..j]);
            return j;
        };
        let en = &s[n0..n1];
        let base = en.trim_end_matches('*');
        let kind = float_kind(base);
        let end = if kind.is_some() || skipped_env(base) {
            env_end(s, a0, en)
        } else {
            None
        };
        if let Some((ie, ae)) = end {
            match kind {
                Some(k) => self.captions_in(&s[a0..ie], k),
                None => self.raw.push(' '),
            }
            return ae;
        }
        self.flush();
        if base == "appendices" {
            self.appendix = true;
            self.sec = 0;
            self.prefix = "a0".into();
            self.label = None;
            return a0;
        }
        let k = skip_ws(s, a0);
        if base == "minipage" {
            let k = opt(s, k).map_or(k, |o| o.2);
            return group(s, skip_ws(s, k)).map_or(a0, |g| g.2);
        }
        opt(s, a0).map_or(a0, |o| o.2)
    }
}
