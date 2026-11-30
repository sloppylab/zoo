//! Document structure walk: sections, paragraphs, lists, floats and footnotes become anchored chunks.

use std::collections::HashMap;

use super::inline::{Inline, clean};
use super::role;
use super::table::{self, TabEnv};
use super::tex::{cmd_at, env_end, find_cmd, group, opt, skip_opts, skip_ws};
use super::{Chunk, ChunkKind, CiteRef, Table, UrlRef};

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
    nuntab: u32,
    /// Role named by the current section, subsection and subsubsection heading (`None`: no rule matched).
    roles: [Option<&'static str>; 3],
    /// label key -> "Table 3" / "Section 4.1" / "Eq. 5", filled while walking (used for a second pass).
    pub labels: HashMap<String, String>,
    /// "Section 4.1" of the current numbered heading.
    secref: Option<String>,
    neq: u32,
    nalg: u32,
    /// "Table 3" of a `\captionof` just emitted: a `\label` right after it names that float.
    pending_cap: Option<String>,
    /// A display equation stood alone in its paragraph: its `[equation]` marker leads the next paragraph.
    carry_eq: bool,
}

/// Environments whose body is program text, a transcript or a prompt, not prose.
fn code_env(base: &str) -> bool {
    let l = base.to_lowercase();
    [
        "verbatim",
        "lstlisting",
        "minted",
        "alltt",
        "listing",
        "terminal",
        "console",
        "code",
        "jsonblock",
    ]
    .iter()
    .any(|k| l.contains(k))
        && !l.contains("algorithm")
}

/// Text that is a JSON object or a run of `"key": value` pairs.
pub fn looks_like_json(t: &str) -> bool {
    let t = t.trim();
    let pairs = t.matches("\": ").count() + t.matches("\":\"").count();
    (t.starts_with('{') && t.contains("\":"))
        || (t.starts_with("[{") && pairs >= 1)
        || pairs >= 3
        || (pairs >= 1
            && t.starts_with('"')
            && t[1..]
                .split('"')
                .next()
                .is_some_and(|k| k.len() < 40 && !k.contains(' '))
            && t.contains("\": "))
}

/// Every `\label{key}` in `s` with its byte position.
fn labels_in(s: &str) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    let mut i = 0;
    while let Some((at, after)) = find_cmd(s, "label", i) {
        match group(s, skip_ws(s, after)) {
            Some((s0, e0, a0)) => {
                v.push((at, s[s0..e0].trim().to_string()));
                i = a0;
            }
            None => i = after.max(at + 1),
        }
    }
    v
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
            | "tabulary"
            | "longtable"
            | "xltabular"
            | "supertabular"
            | "NiceTabular"
            | "tabu"
            | "longtabu"
            | "tblr"
            | "longtblr"
            | "talltblr"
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
            self.push_chunk(Chunk::new(anchor, kind, section.clone(), inl.text));
        }
        self.record(anchor, &inl.cites, &inl.urls);
        for note in inl.notes {
            let n = self.note_counts.entry(anchor.to_string()).or_insert(0);
            *n += 1;
            let a = format!("{anchor}f{n}");
            if !note.text.is_empty() {
                self.push_chunk(Chunk::new(&a, ChunkKind::Footnote, section.clone(), note.text));
            }
            self.record(&a, &note.cites, &note.urls);
        }
    }

    /// Push a chunk with its role: abstract, else a caption's own keyword (captions and tables only), else the role
    /// of the enclosing headings.
    fn push_chunk(&mut self, mut c: Chunk) {
        let own = match c.kind {
            ChunkKind::Caption => role::classify_caption(&c.text),
            ChunkKind::Table => c.caption.as_deref().and_then(role::classify_caption),
            _ => None,
        };
        c.role = Some(if c.kind == ChunkKind::Abstract {
            "abstract".to_string()
        } else if let (Some(r), false) = (own, self.appendix) {
            r.to_string()
        } else if let Some(r) = own {
            format!("appendix-{r}")
        } else {
            role::from_stack(&self.roles, self.appendix)
        });
        self.chunks.push(c);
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
        self.pending_cap = None;
        let mut raw = raw;
        if std::mem::take(&mut self.carry_eq) {
            raw.insert_str(0, "[equation] ");
        }
        let inl = clean(&raw);
        if inl.text == "[equation]" {
            self.carry_eq = true;
            return;
        }
        let anchor = if inl.text.is_empty() {
            format!("{}p0", self.prefix)
        } else {
            self.para += 1;
            format!("{}p{}", self.prefix, self.para)
        };
        let kind = if looks_like_json(&inl.text) {
            ChunkKind::Code
        } else {
            ChunkKind::Para
        };
        self.emit(&anchor, kind, inl);
    }

    /// A verbatim-like environment: one `code` chunk with the body (raw for true verbatim, cleaned for custom ones).
    fn code(&mut self, base: &str, body: &str) {
        self.flush();
        let verbatim = matches!(
            base,
            "verbatim" | "Verbatim" | "lstlisting" | "minted" | "alltt" | "BVerbatim" | "LVerbatim"
        );
        let mut body = body;
        if matches!(base, "lstlisting" | "minted" | "Verbatim") {
            let k = skip_ws(body, 0);
            let k = opt(body, k).map_or(k, |o| o.2);
            body = match (base, group(body, skip_ws(body, k))) {
                ("minted", Some((_, _, a))) => &body[a..],
                _ => &body[k..],
            };
        }
        let text = if verbatim {
            body.trim_matches('\n').to_string()
        } else {
            clean(body).text
        };
        let text: String = text.chars().take(4000).collect();
        if text.trim().is_empty() {
            return;
        }
        self.para += 1;
        let anchor = format!("{}p{}", self.prefix, self.para);
        self.emit(
            &anchor,
            ChunkKind::Code,
            Inline {
                text,
                ..Inline::default()
            },
        );
    }

    fn heading(&mut self, level: u8, starred: bool, title_raw: &str) {
        self.flush();
        self.carry_eq = false;
        let title = clean(title_raw).text;
        self.para = 0;
        let depth = usize::from(level.clamp(1, 3));
        self.roles[depth - 1] = role::classify(&title);
        for r in &mut self.roles[depth..] {
            *r = None;
        }
        if starred {
            self.secref = None;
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
        let word = if self.appendix { "Appendix" } else { "Section" };
        let secref = format!("{word} {num}");
        for (_, k) in labels_in(title_raw) {
            self.labels.insert(k, secref.clone());
        }
        self.secref = Some(secref);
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

    /// Emit one table chunk: caption first, then the plain rendering; cites, URLs and notes of the cells are recorded.
    fn emit_table(&mut self, anchor: &str, caption: Option<Inline>, mut t: Table, extras: Inline) {
        let cap_text = caption.as_ref().map(|c| c.text.clone()).filter(|c| !c.is_empty());
        let rendering = t.render();
        let text = match &cap_text {
            Some(c) if !rendering.is_empty() => format!("{c}\n{rendering}"),
            Some(c) => c.clone(),
            None => rendering,
        };
        if text.is_empty() {
            return;
        }
        t.columns.shrink_to_fit();
        let mut c = Chunk::new(anchor, ChunkKind::Table, self.label.clone(), text);
        c.caption = cap_text;
        c.table = Some(t);
        self.push_chunk(c);
        let mut cites = extras.cites;
        let mut urls = extras.urls;
        if let Some(cap) = caption {
            cites.extend(cap.cites);
            urls.extend(cap.urls);
            self.record_notes(anchor, cap.notes);
        }
        self.record(anchor, &cites, &urls);
        self.record_notes(anchor, extras.notes);
    }

    fn record_notes(&mut self, anchor: &str, notes: Vec<Inline>) {
        for note in notes {
            let n = self.note_counts.entry(anchor.to_string()).or_insert(0);
            *n += 1;
            let a = format!("{anchor}f{n}");
            if !note.text.is_empty() {
                self.push_chunk(Chunk::new(&a, ChunkKind::Footnote, self.label.clone(), note.text));
            }
            self.record(&a, &note.cites, &note.urls);
        }
    }

    /// A float: its captions become chunks. In a table float each tabular goes with the nearest caption and the
    /// caption chunk becomes a table chunk (`T3`, extra tabulars `T3.2`); tabulars without a caption are `U<n>`.
    fn float(&mut self, inner: &str, kind: char) {
        let mut caps: Vec<(usize, String)> = Vec::new();
        let mut i = 0;
        while let Some((at, after)) = find_cmd(inner, "caption", i) {
            let k = skip_ws(
                inner,
                skip_opts(inner, after + usize::from(inner.as_bytes().get(after) == Some(&b'*'))),
            );
            match group(inner, k) {
                Some((s0, e0, a0)) => {
                    caps.push((at, inner[s0..e0].to_string()));
                    i = a0;
                }
                None => i = after.max(at + 1),
            }
        }
        let tabs: Vec<TabEnv> = if kind == 'T' {
            table::find_tabulars(inner)
        } else {
            Vec::new()
        };
        // Anchor of each caption, in caption order.
        let anchors: Vec<String> = caps
            .iter()
            .map(|_| {
                if kind == 'F' {
                    self.nfig += 1;
                    format!("F{}", self.nfig)
                } else {
                    self.ntab += 1;
                    format!("T{}", self.ntab)
                }
            })
            .collect();
        for (p, key) in labels_in(inner) {
            let ci = caps.iter().rposition(|(cp, _)| *cp < p).unwrap_or(0);
            if let Some(a) = anchors.get(ci) {
                let word = if kind == 'F' { "Figure" } else { "Table" };
                self.labels.insert(key, format!("{word} {}", &a[1..]));
            }
        }
        // caption index -> tabulars (by position) paired with it
        let mut groups: Vec<Vec<&TabEnv>> = vec![Vec::new(); caps.len()];
        let mut loose: Vec<&TabEnv> = Vec::new();
        for t in &tabs {
            let near = caps
                .iter()
                .enumerate()
                .min_by_key(|(_, (cp, _))| {
                    if *cp >= t.end {
                        *cp - t.end
                    } else {
                        t.start.saturating_sub(*cp)
                    }
                })
                .map(|(ci, _)| ci);
            match near {
                Some(ci) => groups[ci].push(t),
                None => loose.push(t),
            }
        }
        for (ci, (_, raw)) in caps.iter().enumerate() {
            let cap = clean(raw);
            let mut it = groups[ci].iter();
            match it.next() {
                Some(first) => {
                    let (t, extras) = table::parse(&inner[first.body.0..first.body.1], &first.name);
                    self.emit_table(&anchors[ci], Some(cap), t, extras);
                    for (k, more) in it.enumerate() {
                        let (t, extras) = table::parse(&inner[more.body.0..more.body.1], &more.name);
                        self.emit_table(&format!("{}.{}", anchors[ci], k + 2), None, t, extras);
                    }
                }
                None => self.emit(&anchors[ci], ChunkKind::Caption, cap),
            }
        }
        for t in loose {
            self.uncaptioned(inner, t);
        }
    }

    /// `\captionof{table}{..}` next to a tabular outside a float: the tabular is the caption's table. Looks ahead
    /// (caption above the tabular), else back at an uncaptioned table just emitted (caption below). Returns where
    /// the walk resumes.
    fn captioned_tabular(&mut self, s: &str, raw_cap: &str, after: usize) -> Option<usize> {
        let tail = &s[after..];
        let ahead = table::find_tabulars(tail).into_iter().next().filter(|t| {
            let gap = &tail[..t.start];
            gap.len() < 600 && !gap.contains("\\caption") && !gap.contains("\n\n")
        });
        if let Some(t) = ahead {
            self.flush();
            self.ntab += 1;
            let anchor = format!("T{}", self.ntab);
            for (_, k) in labels_in(&tail[..t.start]) {
                self.labels.insert(k, format!("Table {}", self.ntab));
            }
            self.pending_cap = Some(format!("Table {}", self.ntab));
            let (tab, extras) = table::parse(&tail[t.body.0..t.body.1], &t.name);
            self.emit_table(&anchor, Some(clean(raw_cap)), tab, extras);
            return Some(after + t.end);
        }
        if !self.raw.trim().is_empty() {
            return None;
        }
        let last = self.chunks.last()?;
        if last.kind != ChunkKind::Table || !last.anchor.starts_with('U') || last.caption.is_some() {
            return None;
        }
        let old = self.chunks.pop()?;
        let tab = old.table?;
        self.nuntab -= 1;
        self.ntab += 1;
        let anchor = format!("T{}", self.ntab);
        for c in &mut self.cites {
            if c.anchor == old.anchor {
                c.anchor = anchor.clone();
            }
        }
        for u in &mut self.urls {
            if u.anchor == old.anchor {
                u.anchor = anchor.clone();
            }
        }
        self.emit_table(&anchor, Some(clean(raw_cap)), tab, Inline::default());
        self.pending_cap = Some(format!("Table {}", self.ntab));
        Some(after)
    }

    fn uncaptioned(&mut self, s: &str, t: &TabEnv) {
        let (tab, extras) = table::parse(&s[t.body.0..t.body.1], &t.name);
        self.nuntab += 1;
        let anchor = format!("U{}", self.nuntab);
        self.emit_table(&anchor, None, tab, extras);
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
                self.roles = [None; 3];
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
                        if kind == 'T'
                            && let Some(end) = self.captioned_tabular(s, &s[c0..c1], a1)
                        {
                            return end;
                        }
                        self.caption(kind, &s[c0..c1]);
                        let (w, n) = if kind == 'F' {
                            ("Figure", self.nfig)
                        } else {
                            ("Table", self.ntab)
                        };
                        self.pending_cap = Some(format!("{w} {n}"));
                        return a1;
                    }
                }
            }
            "caption" => {
                if let Some((_, _, a0)) = group(s, skip_ws(s, skip_opts(s, j1))) {
                    return a0;
                }
            }
            "label" => {
                if let Some((s0, e0, a0)) = group(s, skip_ws(s, j1)) {
                    if let Some(r) = self.pending_cap.take() {
                        self.labels.insert(s[s0..e0].trim().to_string(), r);
                    } else if self.raw.trim().is_empty()
                        && let Some(r) = self.secref.clone()
                    {
                        self.labels.insert(s[s0..e0].trim().to_string(), r);
                    }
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

    /// Number the lines of a numbered display-math environment and record its labels as "Eq. n".
    fn equation(&mut self, env: &str, body: &str) {
        if env.ends_with('*')
            || !matches!(
                env,
                "equation" | "align" | "gather" | "multline" | "eqnarray" | "flalign" | "alignat"
            )
        {
            return;
        }
        let rows: Vec<&str> = if matches!(env, "equation" | "multline") {
            vec![body]
        } else {
            body.split("\\\\").collect()
        };
        let last = rows.len() - 1;
        for (ri, row) in rows.iter().enumerate() {
            if row.trim().is_empty() && ri == last && ri > 0 {
                continue;
            }
            if row.contains("\\nonumber") || row.contains("\\notag") {
                continue;
            }
            self.neq += 1;
            for (_, k) in labels_in(row) {
                self.labels.insert(k, format!("Eq. {}", self.neq));
            }
        }
    }

    fn begin(&mut self, s: &str, at: usize, j: usize) -> usize {
        let Some((n0, n1, a0)) = group(s, j) else {
            self.raw.push_str(&s[at..j]);
            return j;
        };
        let en = &s[n0..n1];
        let base = en.trim_end_matches('*');
        let kind = float_kind(base);
        let end = if kind.is_some() || skipped_env(base) || code_env(base) || table::is_tabular(en) {
            env_end(s, a0, en)
        } else {
            None
        };
        if let Some((ie, ae)) = end {
            if kind.is_none() && code_env(base) {
                self.code(base, &s[a0..ie]);
                return ae;
            }
            match kind {
                Some(k) => self.float(&s[a0..ie], k),
                None if table::is_tabular(en) => {
                    self.flush();
                    let whole = &s[at..ae];
                    if en.starts_with("long") || en == "xltabular" {
                        self.float(whole, 'T');
                    } else if let Some(t) = table::find_tabulars(whole).first() {
                        self.uncaptioned(whole, t);
                    }
                }
                None if base == "algorithm" => {
                    self.nalg += 1;
                    for (_, k) in labels_in(&s[a0..ie]) {
                        self.labels.insert(k, format!("Algorithm {}", self.nalg));
                    }
                    self.raw.push(' ');
                }
                None => {
                    self.equation(en, &s[a0..ie]);
                    self.raw.push_str(
                        if base.contains("align") || base.contains("equation") || base == "gather" {
                            " [equation] "
                        } else {
                            " "
                        },
                    );
                }
            }
            return ae;
        }
        self.flush();
        if base == "appendices" {
            self.appendix = true;
            self.roles = [None; 3];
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
