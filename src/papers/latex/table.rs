//! Tabular environments (`tabular`, `tabularx`, `tabular*`, `tabulary`, `longtable`) to structured tables: a grid of
//! cells with the `\multicolumn` / `\multirow` spans expanded, booktabs and `\hline` rules used to split the header
//! from the body, bold and underline kept as flags, trailing footnote marks split off, and a plain-text rendering.
//! Pure string work, no I/O.

use serde::{Deserialize, Serialize};

use super::inline::{Inline, clean};
use super::tex::{cmd_at, env_end, find_cmd, group, opt, skip_opts, skip_ws};

/// Which spanning cell a copied cell comes from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    /// Copy of a `\multicolumn` cell to its right neighbours (blank in the rendering).
    Col,
    /// Copy of a `\multirow` cell into the empty cells below it (shown in the rendering).
    Row,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Cell {
    /// Macro-stripped text; `$\pm$` becomes `±`, a trailing `$^\dagger$` moves to `mark`.
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    /// Footnote mark removed from the end of the text (`†`, `*`, `a`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Table {
    /// One name per column: the header cells of that column joined by " / ".
    pub columns: Vec<String>,
    pub header: Vec<Vec<Cell>>,
    pub rows: Vec<Vec<Cell>>,
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        let t = self.text.trim();
        t.is_empty() || matches!(t, "-" | "–" | "—" | "n/a" | "N/A" | "NA" | "/")
    }

    /// The leading number of the cell (`85.3`, `85.3%`, `85.3 ± 0.2`, `1,024`, `1.5e-4`), if the cell is one.
    /// A bare number (no size suffix like `7B`): what header cells never are.
    pub fn plain_number(&self) -> bool {
        self.number().is_some() && self.text.trim().chars().all(|c| !c.is_alphabetic() || c == 'e')
    }

    pub fn number(&self) -> Option<f64> {
        number(&self.text)
    }
}

pub fn number(text: &str) -> Option<f64> {
    let t = text.trim().trim_start_matches(['$', '~', '≈', '<', '>', '+']);
    let end = t
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_digit() || matches!(c, '.' | ',' | 'e' | 'E' | '-' | '–' | '−')))
        .map_or(t.len(), |(i, _)| i);
    let head = &t[..end];
    // What may follow the number: a unit sign, a spread, a mark, a bracketed value, nothing else.
    let tail = t[end..].trim_start();
    let tail_ok = tail.is_empty()
        || tail.starts_with(['%', '±', '(', '[', '†', '‡', '*', '^'])
        || tail.starts_with(['B', 'M', 'K', 'T', 'k', 'x', '×'])
            && tail.chars().nth(1).is_none_or(|c| !c.is_alphanumeric() && c != '-');
    if !tail_ok || head.is_empty() {
        return None;
    }
    let head = head.replace(',', "").replace(['–', '−'], "-");
    let head = head.trim_end_matches(['e', 'E', '-']);
    head.parse::<f64>().ok()
}

impl Table {
    pub fn all_rows(&self) -> impl Iterator<Item = &Vec<Cell>> {
        self.header.iter().chain(self.rows.iter())
    }

    /// One text line per row (header first); cells joined by " | ", colspan copies blank, trailing blanks dropped.
    pub fn row_texts(&self) -> Vec<String> {
        self.all_rows().map(|r| row_text(r)).filter(|l| !l.is_empty()).collect()
    }

    /// Plain text of the table, one row per line.
    pub fn render(&self) -> String {
        self.row_texts().join("\n")
    }
}

/// The rendering of one row: cells joined by " | ", colspan copies blank, footnote marks appended, trailing blanks
/// dropped. A quote of a table row must be a substring of this.
pub fn row_text(r: &[Cell]) -> String {
    let mut cells: Vec<String> = r
        .iter()
        .map(|c| {
            if c.span == Some(Span::Col) {
                String::new()
            } else {
                match &c.mark {
                    Some(m) => format!("{}{m}", c.text),
                    None => c.text.clone(),
                }
            }
        })
        .collect();
    while cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    cells.join(" | ")
}

const TABULAR: &[&str] = &[
    "tabular",
    "tabularx",
    "tabular*",
    "tabulary",
    "longtable",
    "longtable*",
    "xltabular",
    "supertabular",
    "NiceTabular",
    "NiceTabular*",
    "NiceTabularX",
    "tabu",
    "longtabu",
    "tblr",
    "longtblr",
    "talltblr",
];

pub fn is_tabular(name: &str) -> bool {
    TABULAR.contains(&name)
}

/// A tabular-like environment found in a float: byte range of the whole environment and of its body (after the
/// column spec).
#[derive(Debug, Clone, PartialEq)]
pub struct TabEnv {
    pub start: usize,
    pub end: usize,
    pub body: (usize, usize),
    pub name: String,
}

/// Outermost tabular-like environments of `s`, in order.
pub fn find_tabulars(s: &str) -> Vec<TabEnv> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = s.get(i..).and_then(|r| r.find("\\begin{")) {
        let at = i + p;
        let Some((n0, n1, a0)) = group(s, at + "\\begin".len()) else {
            i = at + 1;
            continue;
        };
        let name = &s[n0..n1];
        if !is_tabular(name) {
            i = a0;
            continue;
        }
        match env_end(s, a0, name) {
            Some((ie, ae)) => {
                out.push(TabEnv {
                    start: at,
                    end: ae,
                    body: (body_start(s, a0, name), ie),
                    name: name.to_string(),
                });
                i = ae;
            }
            None => i = a0,
        }
    }
    out
}

/// Skip `[pos]` and the column spec group(s) after `\begin{name}`.
fn body_start(s: &str, a0: usize, name: &str) -> usize {
    let mut k = skip_opts(s, a0);
    if matches!(name, "tabu" | "longtabu") {
        // `\begin{tabu} to 0.9\textwidth {X X}` / `spread 2pt`: skip the width up to the column spec
        let rest = s[k..].trim_start();
        if (rest.starts_with("to ") || rest.starts_with("to\\") || rest.starts_with("spread"))
            && let Some(p) = s[k..].find('{')
        {
            k += p;
        }
    }
    let groups = match name {
        "tabularx" | "tabular*" | "tabulary" | "longtable*" | "xltabular" | "NiceTabular*" | "NiceTabularX" => 2,
        _ => 1,
    };
    for _ in 0..groups {
        match group(s, skip_ws(s, k)) {
            Some((_, _, a)) => k = skip_opts(s, a),
            None => break,
        }
    }
    k
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Rule {
    Major,
    Weak,
}

struct RawRow {
    rules: Vec<Rule>,
    cells: Vec<String>,
}

/// Split a tabular body at top-level `\\` (and `\tabularnewline`) into rows and at `&` into cells.
fn split_rows(body: &str) -> Vec<Vec<String>> {
    let b = body.as_bytes();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let (mut depth, mut envs) = (0i32, 0i32);
    let (mut start, mut i) = (0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'&' if depth <= 0 && envs <= 0 => {
                cells.push(body[start..i].to_string());
                start = i + 1;
            }
            b'\\' => {
                let Some((name, j)) = cmd_at(body, i) else {
                    i += 1;
                    continue;
                };
                if name == "\\" || name == "tabularnewline" {
                    if depth <= 0 && envs <= 0 {
                        cells.push(body[start..i].to_string());
                        rows.push(std::mem::take(&mut cells));
                        let mut k = j + usize::from(b.get(j) == Some(&b'*'));
                        if let Some((_, _, a)) = opt(body, skip_ws(body, k)) {
                            k = a;
                        }
                        start = k;
                        i = k;
                        continue;
                    }
                } else if name == "begin" {
                    envs += 1;
                } else if name == "end" {
                    envs -= 1;
                }
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    cells.push(body[start..].to_string());
    rows.push(cells);
    rows
}

/// Leading rule commands of a row (`\hline`, `\toprule`, `\cmidrule(lr){2-3}`, ...), with the rest of the text.
fn take_rules(s: &str) -> (Vec<Rule>, &str) {
    let mut rules = Vec::new();
    let mut i = skip_ws(s, 0);
    while let Some((name, j)) = cmd_at(s, i).filter(|_| s.as_bytes().get(i) == Some(&b'\\')) {
        let (rule, args) = match name {
            "hline" | "toprule" | "midrule" | "bottomrule" | "Hline" => (Rule::Major, 0),
            "cmidrule" | "cline" => (Rule::Weak, 1),
            "specialrule" => (Rule::Major, 3),
            "hhline" => (Rule::Major, 1),
            "addlinespace" | "morecmidrules" | "bigskip" | "medskip" | "smallskip" | "endhead" | "endfirsthead"
            | "endfoot" | "endlastfoot" | "centering" | "noalign" => (Rule::Weak, usize::from(name == "noalign")),
            _ => break,
        };
        let mut k = j;
        if name == "cmidrule" {
            // `\cmidrule(lr){2-3}`: optional width, trim spec in parentheses, then the range.
            k = skip_opts(s, k);
            let t = skip_ws(s, k);
            if s.as_bytes().get(t) == Some(&b'(') {
                k = s[t..].find(')').map_or(t, |p| t + p + 1);
            }
        } else {
            k = skip_opts(s, k);
        }
        for _ in 0..args {
            match group(s, skip_ws(s, k)) {
                Some((_, _, a)) => k = a,
                None => break,
            }
        }
        if name == "addlinespace" {
            k = skip_opts(s, k);
        }
        if rule == Rule::Major
            || !matches!(
                name,
                "centering" | "endhead" | "endfirsthead" | "endfoot" | "endlastfoot"
            )
        {
            rules.push(rule);
        }
        i = skip_ws(s, k);
    }
    (rules, &s[i..])
}

/// `\endfirsthead .. \endhead` and `\endfoot .. \endlastfoot` are repeated page headers and footers: keep the first head.
fn longtable_body(body: &str) -> String {
    let mut s = body.to_string();
    if let Some(p) = s.find("\\endfirsthead") {
        let rest = p + "\\endfirsthead".len();
        match s[rest..].find("\\endhead") {
            Some(q) => s.replace_range(p..rest + q + "\\endhead".len(), "\\\\"),
            None => s.replace_range(p..rest, ""),
        }
    } else if let Some(p) = s.find("\\endhead") {
        s.replace_range(p..p + "\\endhead".len(), "");
    }
    if let Some(p) = s.find("\\endfoot") {
        let end = s[p..]
            .find("\\endlastfoot")
            .map_or(p + "\\endfoot".len(), |q| p + q + "\\endlastfoot".len());
        s.replace_range(p..end, "");
    }
    // Captions inside the environment are emitted by the caller.
    while let Some((at, after)) = find_cmd(&s, "caption", 0) {
        let k = skip_ws(
            &s,
            skip_opts(&s, after + usize::from(s.as_bytes().get(after) == Some(&b'*'))),
        );
        let end = group(&s, k).map_or(after, |g| g.2);
        s.replace_range(at..end, "");
    }
    s
}

struct Parsed {
    cell: Cell,
    colspan: usize,
    rowspan: usize,
    inline: Inline,
}

/// Bold and underline flags from the leading wrappers of a raw cell (`\textbf{..}`, `{\bfseries ..}`,
/// `\cellcolor{..}\underline{..}`, `$\mathbf{..}$`).
fn flags(raw: &str) -> (bool, bool) {
    let (mut bold, mut ul) = (false, false);
    let mut s = raw.trim();
    for _ in 0..12 {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '{' || c == '$');
        let Some((name, j)) = cmd_at(s, 0).filter(|_| s.starts_with('\\')) else {
            break;
        };
        match name {
            "textbf" | "mathbf" | "boldsymbol" | "bm" | "bfseries" | "bf" | "textbfit" | "mathbfit" => {
                bold = true;
                s = group(s, skip_ws(s, j)).map_or(&s[j..], |g| &s[g.0..g.1]);
            }
            "underline" | "ul" | "uline" | "uuline" | "dashuline" | "ulem" => {
                ul = true;
                s = group(s, skip_ws(s, j)).map_or(&s[j..], |g| &s[g.0..g.1]);
            }
            "textit" | "emph" | "textsc" | "mathrm" | "text" | "textrm" | "mathit" | "texttt" | "small"
            | "footnotesize" | "scriptsize" | "tiny" | "normalsize" | "large" | "itshape" => {
                s = group(s, skip_ws(s, j)).map_or(&s[j..], |g| &s[g.0..g.1]);
            }
            "cellcolor" | "rowcolor" | "columncolor" | "color" => {
                let mut k = skip_opts(s, j);
                k = group(s, skip_ws(s, k)).map_or(k, |g| g.2);
                s = &s[k..];
            }
            "textcolor" | "colorbox" => {
                let mut k = skip_opts(s, j);
                k = group(s, skip_ws(s, k)).map_or(k, |g| g.2);
                s = group(s, skip_ws(s, k)).map_or(&s[k..], |g| &s[g.0..g.1]);
            }
            _ => break,
        }
    }
    (bold, ul)
}

/// Inner text and span of `\multicolumn{n}{spec}{text}` or `\multirow{n}{width}[fix]{text}` at the start of `raw`.
fn spanning<'a>(raw: &'a str, cmd: &str) -> Option<(usize, &'a str)> {
    let s = raw.trim();
    let (at, after) = find_cmd(s, cmd, 0)?;
    // Only wrappers (`\cellcolor`, braces) may precede the command.
    if !s[..at].chars().all(|c| c.is_whitespace() || c == '{') && !s[..at].contains("\\cellcolor") {
        return None;
    }
    let mut k = skip_opts(s, after);
    let (n0, n1, a) = group(s, skip_ws(s, k))?;
    let n: i64 = s[n0..n1].trim().parse().ok()?;
    k = a;
    // the alignment spec (`multicolumn`) or the width (`multirow`)
    let (_, _, a) = group(s, skip_ws(s, skip_opts(s, k)))?;
    k = a;
    let k2 = skip_ws(s, skip_opts(s, k));
    let (t0, t1, _) = group(s, k2)?;
    Some((usize::try_from(n.unsigned_abs()).unwrap_or(1).clamp(1, 64), &s[t0..t1]))
}

fn replace_symbols(raw: &str) -> String {
    let mut s = raw.to_string();
    for (a, b) in [
        // nested math in a mark: `$^{$\dagger$}$`
        ("$^{$", "$^{"),
        ("$}$", "}$"),
        ("\\checkmark", "✓"),
        ("\\cmark", "✓"),
        ("\\xmark", "✗"),
        ("\\ding{51}", "✓"),
        ("\\ding{55}", "✗"),
        ("\\ding{52}", "✓"),
        ("\\ding{56}", "✗"),
        ("\\pm", "±"),
        ("\\times", "×"),
        ("\\uparrow", "↑"),
        ("\\downarrow", "↓"),
        ("\\leq", "≤"),
        ("\\geq", "≥"),
        ("\\approx", "≈"),
        ("\\cdot", "·"),
        ("\\rightarrow", "→"),
        ("\\to ", "→ "),
        ("\\leftrightarrow", "↔"),
        ("\\Theta", "Θ"),
        ("\\theta", "θ"),
        ("\\alpha", "α"),
        ("\\beta", "β"),
        ("\\gamma", "γ"),
        ("\\lambda", "λ"),
        ("\\mu", "μ"),
        ("\\sigma", "σ"),
        ("\\blacklozenge", "◆"),
        ("\\blacksquare", "■"),
        ("\\bullet", "•"),
        ("\\Rightarrow", "⇒"),
        ("\\dagger", "†"),
        ("\\ddagger", "‡"),
        ("\\ast", "*"),
        ("\\star", "★"),
        ("\\sim", "~"),
        ("\\%", "%"),
    ] {
        if s.contains(a) {
            s = s.replace(a, b);
        }
    }
    // `\tnote{a}` (threeparttable) and `\textsuperscript{a}` are footnote marks.
    for cmd in ["tnote", "textsuperscript"] {
        while let Some((at, after)) = find_cmd(&s, cmd, 0) {
            let end = group(&s, skip_ws(&s, after)).map_or(after, |g| g.2);
            let mark = group(&s, skip_ws(&s, after)).map_or("", |g| &s[g.0..g.1]).to_string();
            s.replace_range(at..end, &format!("$^{{{mark}}}$"));
        }
    }
    s
}

/// Drop the `$` of a math span that holds only plain text after symbol replacement (`$85.3 ± 0.2$`).
fn flatten_math(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(p) = rest.find('$') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        match after.find('$') {
            Some(q) if !after[..q].contains('\\') && !after[..q].starts_with('^') => {
                out.push_str(&after[..q].replace(['{', '}'], ""));
                rest = &after[q + 1..];
            }
            Some(q) => {
                out.push('$');
                out.push_str(&after[..=q]);
                rest = &after[q + 1..];
            }
            None => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Split a trailing `$^{..}$` footnote mark off a cleaned cell text.
fn split_mark(text: &str) -> (String, Option<String>) {
    let t = text.trim_end();
    if t.ends_with('$')
        && let Some(p) = t[..t.len() - 1].rfind("$^")
    {
        let inner = t[p + 2..t.len() - 1].trim().trim_matches(['{', '}']).trim();
        let head = t[..p].trim_end();
        if !head.is_empty() && !inner.is_empty() && !inner.contains('\\') && inner.chars().count() <= 4 {
            return (head.to_string(), Some(inner.to_string()));
        }
    }
    (t.to_string(), None)
}

fn parse_cell(raw: &str) -> Parsed {
    let (mut colspan, mut rowspan) = (1, 1);
    let mut inner = raw.trim();
    if let Some((n, t)) = spanning(inner, "multicolumn") {
        colspan = n;
        inner = t;
    }
    if let Some((n, t)) = spanning(inner, "multirow") {
        rowspan = n;
        inner = t;
    }
    let (bold, underline) = flags(inner);
    let mut inline = clean(&flatten_math(&replace_symbols(inner)));
    let (text, mark) = split_mark(&inline.text);
    inline.text.clear();
    Parsed {
        cell: Cell {
            text: flatten_math(&text),
            bold,
            underline,
            mark,
            span: None,
        },
        colspan,
        rowspan,
        inline,
    }
}

/// Parse the body of one tabular-like environment. `name` is the environment name (`longtable` gets its repeated
/// page heads dropped). Cites, URLs and notes found in cells come back in the `Inline` (its text is empty).
pub fn parse(body: &str, name: &str) -> (Table, Inline) {
    let body = if name.starts_with("longtable") {
        longtable_body(body)
    } else {
        body.to_string()
    };
    let mut raw_rows: Vec<RawRow> = Vec::new();
    for cells in split_rows(&body) {
        let mut cells = cells;
        let (rules, rest) = take_rules(cells.first().map_or("", String::as_str));
        let rest = rest.to_string();
        if let Some(f) = cells.first_mut() {
            *f = rest;
        }
        raw_rows.push(RawRow { rules, cells });
    }
    let mut extras = Inline::default();
    let mut grid: Vec<Vec<Cell>> = Vec::new();
    let mut major_before: Vec<bool> = Vec::new();
    let mut carry_major = false;
    // column -> (rows still to fill, cell)
    let mut pending: Vec<Option<(usize, Cell)>> = Vec::new();
    for rr in raw_rows {
        carry_major |= rr.rules.contains(&Rule::Major);
        if rr.cells.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let mut row: Vec<Cell> = Vec::new();
        let mut fresh_rows: Vec<(usize, usize, Cell)> = Vec::new();
        for raw in &rr.cells {
            let p = parse_cell(raw);
            extras.cites.extend(p.inline.cites);
            extras.urls.extend(p.inline.urls);
            extras.notes.extend(p.inline.notes);
            let at = row.len();
            if p.rowspan > 1 {
                fresh_rows.push((at, p.rowspan - 1, p.cell.clone()));
            }
            for k in 0..p.colspan {
                let mut c = p.cell.clone();
                if k > 0 {
                    c.span = Some(Span::Col);
                }
                row.push(c);
            }
        }
        // Fill empty cells below a `\multirow` with a copy of it.
        for (col, c) in row.iter_mut().enumerate() {
            if let Some(Some((left, src))) = pending.get_mut(col)
                && *left > 0
                && c.text.trim().is_empty()
            {
                *c = Cell {
                    span: Some(Span::Row),
                    ..src.clone()
                };
                *left -= 1;
            }
        }
        for (col, left, cell) in fresh_rows {
            if pending.len() <= col {
                pending.resize(col + 1, None);
            }
            pending[col] = Some((left, cell));
        }
        major_before.push(carry_major);
        carry_major = false;
        grid.push(row);
    }
    let ncols = grid.iter().map(Vec::len).max().unwrap_or(0);
    for r in &mut grid {
        r.resize(ncols, Cell::default());
    }
    let split = header_len(&grid, &major_before);
    let rows = grid.split_off(split);
    let mut t = Table {
        columns: Vec::new(),
        header: grid,
        rows,
    };
    t.columns = column_names(&t, ncols);
    (t, extras)
}

fn numeric_cells(row: &[Cell]) -> (usize, usize) {
    let filled: Vec<&Cell> = row.iter().filter(|c| !c.is_empty()).collect();
    (filled.iter().filter(|c| c.plain_number()).count(), filled.len())
}

/// Number of leading header rows: up to the first rule after row 0 (a rule between header rows made with
/// `\cmidrule` does not count), else leading rows without numbers; 0 when the candidate looks like data.
fn header_len(grid: &[Vec<Cell>], major_before: &[bool]) -> usize {
    if grid.len() < 2 {
        return 0;
    }
    let by_rule = (1..grid.len()).find(|&i| major_before[i]);
    let n = by_rule.unwrap_or_else(|| {
        let mut n = 0;
        while n < grid.len() - 1 && n < 3 {
            let (nums, filled) = numeric_cells(&grid[n]);
            if nums > 0 && nums * 2 >= filled {
                break;
            }
            n += 1;
        }
        n
    });
    let data_like = grid[..n].iter().any(|r| {
        let (nums, filled) = numeric_cells(r);
        nums > 0 && nums * 2 >= filled
    });
    if data_like { 0 } else { n }
}

fn column_names(t: &Table, ncols: usize) -> Vec<String> {
    (0..ncols)
        .map(|c| {
            let mut parts: Vec<&str> = Vec::new();
            for r in &t.header {
                let txt = r[c].text.trim();
                if !txt.is_empty() && parts.last() != Some(&txt) {
                    parts.push(txt);
                }
            }
            parts.join(" / ")
        })
        .collect()
}
