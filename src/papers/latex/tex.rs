//! Low-level TeX text helpers for the LaTeX parser: brace groups, comments, conditionals, `\input`
//! inlining and user macro definitions. Pure string work: no I/O, no panics on malformed input.

use std::collections::{BTreeMap, HashMap};

/// Source files of one e-print: normalised path to text.
pub type Files = BTreeMap<String, String>;

/// Control sequence at `i` (`s[i] == '\\'`): its name (letters, or one symbol char) and the index after it.
pub fn cmd_at(s: &str, i: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'\\') || i + 1 >= b.len() {
        return None;
    }
    let mut j = i + 1;
    if b[j].is_ascii_alphabetic() {
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        return Some((&s[i + 1..j], j));
    }
    j += s[j..].chars().next()?.len_utf8();
    Some((&s[i + 1..j], j))
}

pub fn skip_ws(s: &str, mut i: usize) -> usize {
    let b = s.as_bytes();
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// `{...}` at `i`: (inner start, inner end, index after the closing brace).
pub fn group(s: &str, i: usize) -> Option<(usize, usize, usize)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut j = i;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((i + 1, j, j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// `[...]` at `i` (brackets inside braces do not close it).
pub fn opt(s: &str, i: usize) -> Option<(usize, usize, usize)> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut depth = 0i32;
    let mut j = i + 1;
    while j < b.len() && j < i + 600 {
        match b[j] {
            b'\\' => j += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            b']' if depth == 0 => return Some((i + 1, j, j + 1)),
            _ => {}
        }
        j += 1;
    }
    None
}

/// Index after any run of `[..]` options (with whitespace between); `i` itself when there are none.
pub fn skip_opts(s: &str, mut i: usize) -> usize {
    loop {
        match opt(s, skip_ws(s, i)) {
            Some((_, _, after)) => i = after,
            None => return i,
        }
    }
}

/// First `\name` (exact control word) at or after `from`: (start, index after the name).
pub fn find_cmd(s: &str, name: &str, from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while let Some(p) = s.get(i..)?.find('\\') {
        let at = i + p;
        let (n, after) = cmd_at(s, at)?;
        if n == name {
            return Some((at, after));
        }
        i = after;
    }
    None
}

/// For a `\begin{name}` that ends at `from`: (start of the matching `\end{name}`, index after it).
pub fn env_end(s: &str, from: usize, name: &str) -> Option<(usize, usize)> {
    let begin = format!("\\begin{{{name}}}");
    let end = format!("\\end{{{name}}}");
    let mut depth = 1;
    let mut i = from;
    loop {
        let nb = s.get(i..)?.find(&begin).map(|p| p + i);
        let ne = s.get(i..)?.find(&end).map(|p| p + i)?;
        match nb {
            Some(b) if b < ne => {
                depth += 1;
                i = b + begin.len();
            }
            _ => {
                depth -= 1;
                if depth == 0 {
                    return Some((ne, ne + end.len()));
                }
                i = ne + end.len();
            }
        }
    }
}

/// Drop unescaped `%` comments. Whole-line comments vanish with their newline; trailing ones keep the newline.
pub fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.split_inclusive('\n') {
        match comment_start(line) {
            None => out.push_str(line),
            Some(p) => {
                let head = &line[..p];
                if head.trim().is_empty() {
                    continue;
                }
                out.push_str(head);
                if line.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn comment_start(line: &str) -> Option<usize> {
    let mut backslashes = 0;
    for (i, &c) in line.as_bytes().iter().enumerate() {
        match c {
            b'\\' => {
                backslashes += 1;
                continue;
            }
            b'%' if backslashes % 2 == 0 => return Some(i),
            _ => {}
        }
        backslashes = 0;
    }
    None
}

/// Remove `\begin{comment}..\end{comment}` and `\iffalse .. \fi` (keeping an `\else` branch).
pub fn strip_conditionals(text: &str) -> String {
    let mut cur = text.to_string();
    while let Some((start, after)) = find_cmd(&cur, "iffalse", 0) {
        let Some((fi, else_at)) = iffalse_end(&cur, after) else {
            break;
        };
        let kept = else_at.map(|k| cur[k..fi.0].to_string()).unwrap_or_default();
        cur = format!("{}{}{}", &cur[..start], kept, &cur[fi.1..]);
    }
    while let Some(p) = cur.find("\\begin{comment}") {
        let from = p + "\\begin{comment}".len();
        let Some((_, after)) = env_end(&cur, from, "comment") else {
            break;
        };
        cur.replace_range(p..after, "");
    }
    cur
}

/// Matching `\fi` of an `\iffalse` whose name ends at `from`: ((fi start, fi end), start of the `\else` branch).
fn iffalse_end(s: &str, from: usize) -> Option<((usize, usize), Option<usize>)> {
    let mut depth = 1;
    let mut else_at = None;
    let mut i = from;
    while let Some(p) = s.get(i..)?.find('\\') {
        let at = i + p;
        let (name, after) = cmd_at(s, at)?;
        if name == "fi" {
            depth -= 1;
            if depth == 0 {
                return Some(((at, after), else_at));
            }
        } else if name == "else" && depth == 1 && else_at.is_none() {
            else_at = Some(after);
        } else if name.starts_with("if") && !matches!(name, "iff" | "ifthenelse") {
            depth += 1;
        }
        i = after;
    }
    None
}

/// Like [`resolve_path`], but an argument that starts with a path macro (`\input{\root sec/intro}`) is retried
/// without it.
fn resolve(files: &Files, from: &str, arg: &str) -> Option<String> {
    let mut arg = arg.trim();
    loop {
        if let Some(k) = resolve_path(files, from, arg) {
            return Some(k);
        }
        let rest = arg.strip_prefix('\\')?;
        let n = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        if n == 0 {
            return None;
        }
        arg = rest[n..].trim_start();
    }
}

fn resolve_path(files: &Files, from: &str, arg: &str) -> Option<String> {
    let dir = from.rsplit_once('/').map_or("", |x| x.0);
    for base in ["", dir] {
        let joined = if base.is_empty() {
            arg.to_string()
        } else {
            format!("{base}/{arg}")
        };
        let n = norm_path(&joined);
        for cand in [n.clone(), format!("{n}.tex")] {
            if files.contains_key(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

pub fn norm_path(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    parts.join("/")
}

/// The comment-stripped text of `key` with every `\input` / `\include` replaced by its file (cycle-guarded).
pub fn inline_inputs(files: &Files, key: &str) -> String {
    inline_rec(files, key, &mut Vec::new())
}

fn inline_rec(files: &Files, key: &str, stack: &mut Vec<String>) -> String {
    let Some(src) = files.get(key) else {
        return String::new();
    };
    if stack.len() >= 24 || stack.iter().any(|k| k == key) {
        return String::new();
    }
    stack.push(key.to_string());
    let text = strip_comments(src);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let Some(p) = text[i..].find('\\') else {
            out.push_str(&text[i..]);
            break;
        };
        out.push_str(&text[i..i + p]);
        let at = i + p;
        match cmd_at(&text, at) {
            Some((name @ ("input" | "include" | "subfile" | "import" | "subimport"), after)) => {
                let mut g = group(&text, skip_ws(&text, after));
                let mut arg = g.map(|(s0, e0, _)| text[s0..e0].to_string());
                if matches!(name, "import" | "subimport") {
                    // \import{dir/}{file}
                    g = g.and_then(|(_, _, a0)| group(&text, skip_ws(&text, a0)));
                    arg = arg
                        .zip(g)
                        .map(|(d, (s1, e1, _))| format!("{}/{}", d.trim_end_matches('/'), &text[s1..e1]));
                }
                if g.is_none() && matches!(name, "input" | "include") {
                    // \input file.tex (no braces): the name runs to whitespace or a backslash
                    let st = skip_ws(&text, after);
                    let en = text[st..]
                        .find(|c: char| c.is_whitespace() || matches!(c, '\\' | '{' | '}'))
                        .map_or(text.len(), |p| st + p);
                    if en > st {
                        g = Some((st, en, en));
                        arg = Some(text[st..en].to_string());
                    }
                }
                if let (Some((_, _, a0)), Some(arg)) = (g, arg) {
                    if let Some(k) = resolve(files, key, &arg) {
                        let sep = if name == "include" { "\n\n" } else { "\n" };
                        out.push_str(sep);
                        out.push_str(&inline_rec(files, &k, stack));
                        out.push_str(sep);
                    }
                    i = a0;
                } else {
                    out.push_str(&text[at..after]);
                    i = after;
                }
            }
            Some((_, after)) => {
                out.push_str(&text[at..after]);
                i = after;
            }
            None => {
                out.push('\\');
                i = at + 1;
            }
        }
    }
    stack.pop();
    out
}

pub struct Macro {
    pub nargs: usize,
    pub body: String,
}
pub type Macros = HashMap<String, Macro>;

/// Remove `\newcommand` / `\def` / `\newenvironment` definitions from `text` and return the usable macros
/// (no optional-argument macros; names for which `skip` is true are removed but not recorded).
pub fn collect_macros(text: &str, skip: &dyn Fn(&str) -> bool) -> (String, Macros) {
    let mut out = String::with_capacity(text.len());
    let mut macros = Macros::new();
    let mut i = 0;
    while i < text.len() {
        let Some(p) = text[i..].find('\\') else {
            out.push_str(&text[i..]);
            break;
        };
        let at = i + p;
        out.push_str(&text[i..at]);
        match cmd_at(text, at) {
            Some((name, after)) => match parse_def(text, name, after) {
                Some((def, end)) => {
                    if let Some((n, m)) = def.filter(|(n, _)| !skip(n)) {
                        macros.insert(n, m);
                    }
                    i = end;
                }
                None => {
                    out.push_str(&text[at..after]);
                    i = after;
                }
            },
            None => {
                out.push('\\');
                i = at + 1;
            }
        }
    }
    (out, macros)
}

type Def = (Option<(String, Macro)>, usize);

fn parse_def(text: &str, name: &str, after: usize) -> Option<Def> {
    let b = text.as_bytes();
    match name {
        "newcommand" | "renewcommand" | "providecommand" | "DeclareRobustCommand" => {
            let mut j = after + usize::from(b.get(after) == Some(&b'*'));
            j = skip_ws(text, j);
            let (cname, mut j) = if let Some((s0, e0, a0)) = group(text, j) {
                (text[s0..e0].trim().trim_start_matches('\\').to_string(), a0)
            } else {
                let (n, a) = cmd_at(text, j)?;
                (n.to_string(), a)
            };
            j = skip_ws(text, j);
            let mut nargs = 0;
            let mut has_default = false;
            if let Some((s0, e0, a0)) = opt(text, j) {
                nargs = text[s0..e0].trim().parse().unwrap_or(0);
                j = skip_ws(text, a0);
                if let Some((_, _, a1)) = opt(text, j) {
                    has_default = true;
                    j = skip_ws(text, a1);
                }
            }
            let (s0, e0, a0) = group(text, j)?;
            let usable = !has_default && !cname.is_empty() && cname.bytes().all(|c| c.is_ascii_alphabetic());
            let def = usable.then(|| {
                (
                    cname,
                    Macro {
                        nargs,
                        body: text[s0..e0].replace("\\xspace", ""),
                    },
                )
            });
            Some((def, a0))
        }
        "def" | "gdef" => {
            let j = skip_ws(text, after);
            let (cname, a) = cmd_at(text, j)?;
            let k = a + text[a..].find('{').filter(|&p| p < 40)?;
            let params = &text[a..k];
            let (s0, e0, a0) = group(text, k)?;
            let plain = params
                .bytes()
                .all(|c| c == b'#' || c.is_ascii_digit() || c.is_ascii_whitespace());
            let usable = plain && cname.bytes().all(|c| c.is_ascii_alphabetic());
            let nargs = params.bytes().filter(|&c| c == b'#').count();
            let def = usable.then(|| {
                (
                    cname.to_string(),
                    Macro {
                        nargs,
                        body: text[s0..e0].replace("\\xspace", ""),
                    },
                )
            });
            Some((def, a0))
        }
        "newenvironment" | "renewenvironment" => {
            let mut j = after + usize::from(b.get(after) == Some(&b'*'));
            j = skip_ws(text, j);
            let (_, _, mut j) = group(text, j)?;
            j = skip_opts(text, j);
            let (_, _, j) = group(text, skip_ws(text, j))?;
            let (_, _, j) = group(text, skip_ws(text, j))?;
            Some((None, j))
        }
        _ => None,
    }
}

fn subst(body: &str, args: &[String]) -> String {
    let b = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' && i + 1 < b.len() {
            let d = b[i + 1];
            if d == b'#' {
                out.push('#');
                i += 2;
                continue;
            }
            if d.is_ascii_digit() && d != b'0' {
                out.push_str(args.get(usize::from(d - b'1')).map_or("", String::as_str));
                i += 2;
                continue;
            }
        }
        let n = body[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&body[i..i + n]);
        i += n;
    }
    out
}

/// Expand user macros (up to 8 nested passes; stops when the text grows 8x).
pub fn expand_macros(text: &str, macros: &Macros) -> String {
    if macros.is_empty() {
        return text.to_string();
    }
    let limit = text.len().saturating_mul(8).max(1 << 20);
    let mut cur = text.to_string();
    for _ in 0..8 {
        let (next, changed) = expand_pass(&cur, macros);
        cur = next;
        if !changed || cur.len() > limit {
            break;
        }
    }
    cur
}

fn expand_pass(text: &str, macros: &Macros) -> (String, bool) {
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < text.len() {
        let Some(p) = text[i..].find('\\') else {
            out.push_str(&text[i..]);
            break;
        };
        let at = i + p;
        out.push_str(&text[i..at]);
        let Some((name, after)) = cmd_at(text, at) else {
            out.push('\\');
            i = at + 1;
            continue;
        };
        let Some(m) = macros.get(name) else {
            out.push_str(&text[at..after]);
            i = after;
            continue;
        };
        let mut j = after;
        let mut args = Vec::new();
        if m.nargs == 0 {
            if text[j..].starts_with("{}") {
                j += 2;
            }
        } else {
            for _ in 0..m.nargs {
                j = skip_ws(text, j);
                if let Some((s0, e0, a0)) = group(text, j) {
                    args.push(text[s0..e0].to_string());
                    j = a0;
                } else if let Some((_, a)) = cmd_at(text, j) {
                    args.push(text[j..a].to_string());
                    j = a;
                } else if let Some(c) = text[j..].chars().next() {
                    args.push(c.to_string());
                    j += c.len_utf8();
                }
            }
        }
        out.push_str(&subst(&m.body, &args));
        changed = true;
        i = j;
    }
    (out, changed)
}
