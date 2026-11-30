//! Inline LaTeX to plain text: strips formatting, expands accents and ligatures, resolves refs to "Table 3" via a label map, drops labels,
//! and collects `\cite` keys, URLs and footnotes found on the way. Math (`$..$`) is kept verbatim.

use std::cell::RefCell;
use std::collections::HashMap;

use super::tex::{cmd_at, group, opt, skip_opts, skip_ws};

thread_local! {
    /// label key -> "Table 3" / "Figure 2" / "Section 4.1" / "Eq. 5", set by the parser around its second walk.
    static LABELS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Install the label map used to resolve `\ref`-like commands on this thread (empty map: refs stay unresolved).
pub fn set_labels(map: HashMap<String, String>) {
    LABELS.with(|l| *l.borrow_mut() = map);
}

const KIND_WORDS: &[&str] = &[
    "table",
    "tables",
    "tab.",
    "tab",
    "figure",
    "figures",
    "fig.",
    "figs.",
    "fig",
    "section",
    "sections",
    "sec.",
    "secs.",
    "sec",
    "appendix",
    "appendices",
    "eq.",
    "eqs.",
    "eq",
    "eqn.",
    "equation",
    "equations",
    "§",
    "algorithm",
    "algorithms",
    "alg.",
];

/// Is the text so far ending in a word that already names the kind ("Table", "Fig.", "§", "Eq. (")?
fn ends_with_kind(out: &str) -> bool {
    let t = out.trim_end().trim_end_matches('(').trim_end();
    let last = t
        .rsplit([' ', '\n', '\u{a0}'])
        .next()
        .unwrap_or("")
        .trim_start_matches(['(', '['])
        .to_lowercase();
    KIND_WORDS.contains(&last.as_str())
}

/// Text for `\ref{keys}`: the full "Table 3" unless the text already says "Table" (then just "3"); unknown labels
/// give a neutral "the table" (nothing when the kind word is already there).
fn resolve_refs(keys: &str, out: &str) -> String {
    let named = ends_with_kind(out);
    let mut parts: Vec<String> = Vec::new();
    let mut first_kind = String::new();
    LABELS.with(|l| {
        let l = l.borrow();
        for key in keys.split(',').map(str::trim).filter(|k| !k.is_empty()) {
            match l.get(key) {
                Some(full) => {
                    let (kind, num) = full.rsplit_once(' ').unwrap_or(("", full));
                    if parts.is_empty() {
                        first_kind = kind.to_string();
                        parts.push(if named { num.to_string() } else { full.clone() });
                    } else if kind == first_kind {
                        parts.push(num.to_string());
                    } else {
                        parts.push(full.clone());
                    }
                }
                None if named => {}
                None => {
                    let k = key.to_lowercase();
                    let word = if k.starts_with("fig") {
                        "the figure"
                    } else if k.starts_with("tab") {
                        "the table"
                    } else if k.starts_with("sec") || k.starts_with("sub") || k.starts_with("app") {
                        "the section"
                    } else if k.starts_with("eq") {
                        "the equation"
                    } else {
                        ""
                    };
                    if !word.is_empty() && !parts.iter().any(|p| p == word) {
                        parts.push(word.to_string());
                    }
                }
            }
        }
    });
    let n = parts.len();
    let joined = match n {
        0 => return String::new(),
        1 => return parts.remove(0),
        _ => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
    };
    // "Section 2 and 1" -> "Sections 2 and 1" when every part is a bare number after the first full one
    match joined.split_once(' ') {
        Some((kind, rest))
            if !named
                && !first_kind.is_empty()
                && kind == first_kind
                && rest
                    .replace(" and ", " ")
                    .split([' ', ','])
                    .all(|t| !t.chars().any(char::is_lowercase)) =>
        {
            let plural = if kind == "Eq." {
                "Eqs.".to_string()
            } else {
                format!("{kind}s")
            };
            format!("{plural} {rest}")
        }
        _ => joined,
    }
}

/// Cleaned text of one block plus what was found inside it.
#[derive(Default, Debug)]
pub struct Inline {
    pub text: String,
    pub cites: Vec<String>,
    pub urls: Vec<String>,
    pub notes: Vec<Inline>,
}

const CITES: &[&str] = &[
    "cite",
    "citep",
    "citet",
    "citealp",
    "citealt",
    "citeauthor",
    "citeyear",
    "citeyearpar",
    "citenum",
    "Cite",
    "Citep",
    "Citet",
    "Citealp",
    "Citealt",
    "Citeauthor",
    "parencite",
    "Parencite",
    "textcite",
    "Textcite",
    "autocite",
    "Autocite",
    "smartcite",
    "footcite",
    "nocite",
    "shortcite",
];

/// (leading brace groups to drop, whether one following group is kept as text).
fn arg_spec(name: &str) -> Option<(usize, bool)> {
    Some(match name {
        "label" | "ref" | "eqref" | "cref" | "Cref" | "autoref" | "pageref" | "vref" | "nameref" | "cpageref"
        | "vspace" | "hspace" | "phantom" | "hphantom" | "vphantom" | "includegraphics" | "cellcolor" | "rowcolor"
        | "columncolor" | "color" | "pagecolor" | "thispagestyle" | "pagestyle" | "bibliography"
        | "bibliographystyle" | "thanks" | "todo" | "index" | "marginpar" | "graphicspath" | "usepackage" | "title"
        | "author" | "date" | "affiliation" | "email" | "address" | "keywords" | "needspace" => (1, false),
        "setlength" | "addtolength" | "setcounter" | "addtocounter" | "rule" | "newtheorem" | "crefalias" => (2, false),
        "definecolor" | "crefname" | "Crefname" => (3, false),
        "textcolor" | "colorbox" | "raisebox" | "scalebox" | "parbox" => (1, true),
        "resizebox" | "multicolumn" => (2, true),
        _ => return None,
    })
}

fn literal(name: &str) -> Option<&'static str> {
    Some(match name {
        "textendash" => "–",
        "textemdash" => "—",
        "ldots" | "dots" | "textellipsis" => "…",
        "ss" => "ß",
        "o" => "ø",
        "O" => "Ø",
        "ae" => "æ",
        "AE" => "Æ",
        "oe" => "œ",
        "l" => "ł",
        "aa" => "å",
        "i" => "i",
        "j" => "j",
        "LaTeX" => "LaTeX",
        "TeX" => "TeX",
        "textbackslash" => "\\",
        "textasciitilde" => "~",
        "textunderscore" => "_",
        "textbullet" => "•",
        "newline" | "linebreak" | "par" | "quad" | "qquad" | "enspace" | "hfill" | "and" | "item" => " ",
        _ => return None,
    })
}

/// True when `\name` gets special treatment here, so a user `\newcommand` of it must not shadow it.
pub fn handles(name: &str) -> bool {
    CITES.contains(&name)
        || arg_spec(name).is_some()
        || literal(name).is_some()
        || matches!(
            name,
            "url"
                | "href"
                | "nolinkurl"
                | "footnote"
                | "footnotetext"
                | "footnotemark"
                | "hyperref"
                | "begin"
                | "end"
                | "verb"
                | "section"
                | "subsection"
                | "subsubsection"
                | "paragraph"
                | "caption"
                | "emph"
                | "textbf"
                | "textit"
                | "texttt"
                | "underline"
                | "textsc"
                | "mbox"
                | "doi"
        )
}

pub fn clean(raw: &str) -> Inline {
    let mut acc = Inline::default();
    let mut buf = String::new();
    run(raw, &mut buf, &mut acc);
    acc.text = tidy(&buf);
    for u in bare_urls(&acc.text) {
        push_unique(&mut acc.urls, u);
    }
    acc
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

fn run(s: &str, out: &mut String, acc: &mut Inline) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i = command(s, i, out, acc),
            b'$' => i = math(s, i, out),
            b'~' => {
                out.push(' ');
                i += 1;
            }
            b'{' | b'}' => i += 1,
            b'&' => {
                out.push(' ');
                i += 1;
            }
            b'-' if s[i..].starts_with("---") => {
                out.push('—');
                i += 3;
            }
            b'-' if s[i..].starts_with("--") => {
                out.push('–');
                i += 2;
            }
            b'`' if s[i..].starts_with("``") => {
                out.push('“');
                i += 2;
            }
            b'`' => {
                out.push('‘');
                i += 1;
            }
            b'\'' if s[i..].starts_with("''") => {
                out.push('”');
                i += 2;
            }
            _ => {
                let mut j = i + 1;
                while j < b.len() && !matches!(b[j], b'\\' | b'$' | b'~' | b'{' | b'}' | b'&' | b'-' | b'`' | b'\'') {
                    j += 1;
                }
                out.push_str(&s[i..j]);
                i = j;
            }
        }
    }
}

/// `$..$` is copied; `$$..$$` is dropped. Returns the index after it.
fn math(s: &str, i: usize, out: &mut String) -> usize {
    if s[i..].starts_with("$$") {
        return s[i + 2..].find("$$").map_or(s.len(), |p| i + 2 + p + 2);
    }
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() && j < i + 2000 {
        match b[j] {
            b'\\' => j += 1,
            b'$' => {
                out.push_str(&s[i..=j]);
                return j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    out.push('$');
    i + 1
}

fn command(s: &str, i: usize, out: &mut String, acc: &mut Inline) -> usize {
    let Some((name, j)) = cmd_at(s, i) else {
        return i + 1;
    };
    if !name.as_bytes()[0].is_ascii_alphabetic() {
        return symbol(s, name, j, out);
    }
    let star = usize::from(s.as_bytes().get(j) == Some(&b'*'));
    let j1 = j + star;
    if CITES.contains(&name) {
        let k = skip_ws(s, skip_opts(s, j1));
        if let Some((s0, e0, a0)) = group(s, k) {
            for key in s[s0..e0].split(',') {
                let key = key.trim();
                if !key.is_empty() {
                    acc.cites.push(key.to_string());
                }
            }
            return a0;
        }
        return j1;
    }
    match name {
        "ref" | "autoref" | "cref" | "Cref" | "eqref" | "vref" | "Vref" => {
            let k = skip_ws(s, skip_opts(s, j1));
            if let Some((s0, e0, a0)) = group(s, k) {
                let r = resolve_refs(&s[s0..e0], out);
                out.push_str(&r);
                return a0;
            }
            j1
        }
        "footnote" | "footnotetext" => {
            let k = skip_ws(s, skip_opts(s, j));
            if let Some((s0, e0, a0)) = group(s, k) {
                acc.notes.push(clean(&s[s0..e0]));
                return a0;
            }
            j
        }
        "footnotemark" => skip_opts(s, j),
        "url" | "nolinkurl" => {
            if let Some((s0, e0, a0)) = group(s, skip_ws(s, j)) {
                let u = unescape_url(&s[s0..e0]);
                out.push_str(&u);
                push_unique(&mut acc.urls, u);
                return a0;
            }
            j
        }
        "href" => {
            let Some((s0, e0, a0)) = group(s, skip_ws(s, j)) else {
                return j;
            };
            push_unique(&mut acc.urls, unescape_url(&s[s0..e0]));
            if let Some((t0, t1, a1)) = group(s, skip_ws(s, a0)) {
                run(&s[t0..t1], out, acc);
                return a1;
            }
            a0
        }
        "hyperref" => {
            let k = skip_ws(s, skip_opts(s, j));
            if let Some((s0, e0, a0)) = group(s, k) {
                run(&s[s0..e0], out, acc);
                return a0;
            }
            j
        }
        "begin" | "end" => match group(s, j) {
            Some((_, _, a0)) if name == "begin" => skip_opts(s, a0).max(a0),
            Some((_, _, a0)) => a0,
            None => j,
        },
        "verb" => {
            let Some(d) = s[j..].chars().next() else {
                return j;
            };
            let from = j + d.len_utf8();
            match s[from..].find(d) {
                Some(p) => {
                    out.push_str(&s[from..from + p]);
                    from + p + d.len_utf8()
                }
                None => j,
            }
        }
        "c" | "v" => accent_arg(s, name, j, out),
        "enlargethispage" | "addvspace" | "vskip" | "hskip" | "kern" | "penalty" => {
            // `\enlargethispage{2\baselineskip}`, `\vskip -2pt`: layout only, no text
            let k = skip_ws(s, j1);
            match group(s, k) {
                Some((_, _, a0)) => a0,
                None => skip_dimen(s, k),
            }
        }
        _ if is_assignment(name) => skip_dimen(s, skip_ws(s, j)),
        _ => {
            if let Some(lit) = literal(name) {
                out.push_str(lit);
                return j;
            }
            if let Some((drop, keep)) = arg_spec(name) {
                let mut k = j1;
                for _ in 0..drop {
                    let k2 = skip_ws(s, skip_opts(s, k));
                    match group(s, k2) {
                        Some((_, _, a)) => k = a,
                        None => return k,
                    }
                }
                if keep {
                    let k2 = skip_ws(s, skip_opts(s, k));
                    if let Some((s0, e0, a0)) = group(s, k2) {
                        run(&s[s0..e0], out, acc);
                        return a0;
                    }
                }
                return k;
            }
            j
        }
    }
}

/// TeX parameter assignments that leak as `=-1` or `=2pt` when only the name is dropped.
fn is_assignment(name: &str) -> bool {
    matches!(
        name,
        "looseness"
            | "parindent"
            | "parskip"
            | "baselineskip"
            | "lineskip"
            | "tolerance"
            | "emergencystretch"
            | "hbadness"
            | "vbadness"
            | "hfuzz"
            | "vfuzz"
            | "widowpenalty"
            | "clubpenalty"
            | "spaceskip"
            | "xspaceskip"
            | "hsize"
            | "vsize"
            | "hoffset"
            | "voffset"
            | "linewidth"
            | "textwidth"
            | "abovedisplayskip"
            | "belowdisplayskip"
    )
}

/// Skip `=`, a signed number, a unit or a length macro, and a `plus`/`minus` part after `from`.
fn skip_dimen(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut i = from;
    let mut end = from;
    for part in 0..3 {
        if part > 0 {
            let rest = s[i..].trim_start();
            let off = s.len() - rest.len();
            if rest.starts_with("plus ") || rest.starts_with("minus ") {
                i = off + rest.find(' ').unwrap_or(0) + 1;
            } else {
                break;
            }
        }
        if i < b.len() && b[i] == b'=' {
            i = skip_ws(s, i + 1);
        }
        let start = i;
        while i < b.len() && matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        if i == start {
            break;
        }
        if i < b.len() && b[i] == b'\\' {
            if let Some((_, j)) = cmd_at(s, i) {
                i = j;
            }
        } else {
            let u = i;
            while i < b.len() && b[i].is_ascii_alphabetic() && i - u < 4 {
                i += 1;
            }
            if i > u
                && !matches!(
                    &s[u..i],
                    "pt" | "em" | "ex" | "cm" | "mm" | "in" | "bp" | "sp" | "pc" | "fil" | "fill" | "dd" | "cc" | "mu"
                )
            {
                i = u;
            }
        }
        end = i;
    }
    end
}

fn symbol(s: &str, name: &str, j: usize, out: &mut String) -> usize {
    match name {
        "%" | "&" | "$" | "#" | "_" | "{" | "}" => {
            out.push_str(name);
            j
        }
        "\\" => {
            out.push(' ');
            let k = j + usize::from(s.as_bytes().get(j) == Some(&b'*'));
            opt(s, k).map_or(k, |(_, _, a)| a)
        }
        " " | ";" | ":" => {
            out.push(' ');
            j
        }
        "'" | "`" | "\"" | "^" | "~" | "=" | "." => accent_arg(s, name, j, out),
        "(" | ")" => {
            out.push('$');
            j
        }
        "[" => s[j..].find("\\]").map_or(j, |p| j + p + 2),
        _ => j,
    }
}

fn accent_arg(s: &str, kind: &str, j: usize, out: &mut String) -> usize {
    let j0 = if kind == "c" || kind == "v" { skip_ws(s, j) } else { j };
    let (inner, k) = if let Some((s0, e0, a0)) = group(s, j0) {
        (s[s0..e0].trim(), a0)
    } else if let Some(c) = s[j0..].chars().next() {
        (&s[j0..j0 + c.len_utf8()], j0 + c.len_utf8())
    } else {
        ("", j0)
    };
    let inner = if inner == "\\i" { "i" } else { inner };
    match inner.chars().next() {
        Some(c) if c.is_alphabetic() => out.push(accent(kind, c)),
        _ if kind.len() == 1 && !kind.as_bytes()[0].is_ascii_alphabetic() => out.push_str(kind),
        _ => {}
    }
    k
}

fn accent(kind: &str, c: char) -> char {
    let table = match kind {
        "'" => "aáeéiíoóuúyýAÁEÉIÍOÓUÚYÝcćnńsśzźCĆNŃSŚZŹ",
        "`" => "aàeèiìoòuùAÀEÈIÌOÒUÙ",
        "\"" => "aäeëiïoöuüyÿAÄEËIÏOÖUÜ",
        "^" => "aâeêiîoôuûAÂEÊIÎOÔUÛ",
        "~" => "aãnñoõAÃNÑOÕ",
        "c" => "cçCÇsşSŞ",
        "v" => "cčsšzžrřeěnňdďtťCČSŠZŽRŘEĚNŇ",
        _ => "",
    };
    let cs: Vec<char> = table.chars().collect();
    cs.chunks(2).find(|p| p[0] == c).map_or(c, |p| p[1])
}

fn unescape_url(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut it = raw.trim().chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' && it.peek().is_some_and(|n| "_%#&~${}".contains(*n)) {
            continue;
        }
        out.push(c);
    }
    out
}

/// Collapse whitespace; drop spaces before closing punctuation and empty `()` / `[]` left by dropped cites.
fn tidy(buf: &str) -> String {
    let mut out = String::with_capacity(buf.len());
    let mut pending = false;
    let mut in_math = false;
    for c in buf.chars() {
        if c == '$' {
            in_math = !in_math;
        }
        if in_math || c == '$' {
            if pending && !out.is_empty() {
                out.push(' ');
            }
            pending = false;
            out.push(c);
            continue;
        }
        if c.is_whitespace() {
            pending = !out.is_empty();
            continue;
        }
        if matches!(c, ')' | ']') {
            let open = if c == ')' { '(' } else { '[' };
            if out.ends_with(open) {
                out.pop();
                if out.ends_with(' ') {
                    out.pop();
                    pending = true;
                }
                continue;
            }
        }
        if pending && !matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']') && !out.ends_with(['(', '[']) {
            out.push(' ');
        }
        pending = false;
        out.push(c);
    }
    out
}

fn bare_urls(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for scheme in ["https://", "http://"] {
        let mut from = 0;
        while let Some(p) = text[from..].find(scheme) {
            let start = from + p;
            let end = text[start..]
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '{' | '}' | '$'))
                .map_or(text.len(), |e| start + e);
            let mut u = &text[start..end];
            while let Some(last) = u.chars().last() {
                let drop = matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ']' | '”' | '’')
                    || (last == ')' && !u.contains('('));
                if !drop {
                    break;
                }
                u = &u[..u.len() - last.len_utf8()];
            }
            if u.len() > scheme.len() {
                push_unique(&mut found, u.to_string());
            }
            from = end.max(start + scheme.len());
        }
    }
    found
}
