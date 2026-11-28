#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;

use super::*;

fn doc_of(body: &str) -> Doc {
    let tex =
        format!("\\documentclass{{article}}\n\\begin{{document}}\n\\section{{Results}}\n{body}\n\\end{{document}}\n");
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(tex.as_bytes()).unwrap();
    parse_eprint(&e.finish().unwrap()).unwrap()
}

fn chunk<'a>(d: &'a Doc, anchor: &str) -> &'a Chunk {
    d.chunks.iter().find(|c| c.anchor == anchor).unwrap_or_else(|| {
        panic!(
            "no chunk {anchor}: {:?}",
            d.chunks.iter().map(|c| &c.anchor).collect::<Vec<_>>()
        )
    })
}

#[test]
fn booktabs_table_with_multirow_multicolumn_bold_and_marks() {
    let d = doc_of(
        r"\begin{table*}[t]
\centering
\caption{Main results (\%). Best in \textbf{bold}.}
\label{tab:main}
\resizebox{\textwidth}{!}{%
\begin{tabular}{l|cc|c}
\toprule
\multirow{2}{*}{Model} & \multicolumn{2}{c|}{Math} & \multirow{2}{*}{Avg} \\
\cmidrule(lr){2-3}
 & AIME & GSM8K & \\
\midrule
Llama-3 8B$^\dagger$ & 12.5 & 79.6 $\pm$ 0.3 & -- \\
\addlinespace[2pt]
Qwen3 8B & \textbf{70.1} & \underline{93.2} & 81.65$^{*}$ \\
\bottomrule
\end{tabular}}
\end{table*}",
    );
    let c = chunk(&d, "T1");
    assert_eq!(c.kind, ChunkKind::Table);
    assert_eq!(c.caption.as_deref(), Some("Main results (%). Best in bold."));
    assert_eq!(c.section.as_deref(), Some("1 Results"));
    let t = c.table.as_ref().unwrap();
    assert_eq!(t.header.len(), 2);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.columns, ["Model", "Math / AIME", "Math / GSM8K", "Avg"]);
    assert_eq!(t.header[1][0].text, "Model");
    assert_eq!(t.header[1][0].span, Some(table::Span::Row));
    assert_eq!(t.header[0][2].span, Some(table::Span::Col));
    let r0 = &t.rows[0];
    assert_eq!(r0[0].text, "Llama-3 8B");
    assert_eq!(r0[0].mark.as_deref(), Some("†"));
    assert_eq!(r0[2].text, "79.6 ± 0.3");
    assert_eq!(r0[2].number(), Some(79.6));
    assert!(r0[3].is_empty() && r0[3].number().is_none());
    let r1 = &t.rows[1];
    assert!(r1[1].bold && !r1[1].underline);
    assert!(r1[2].underline);
    assert_eq!(r1[3].text, "81.65");
    assert_eq!(r1[3].mark.as_deref(), Some("*"));
    assert!(c.text.starts_with("Main results (%). Best in bold.\nModel | Math"));
    assert!(c.text.contains("Qwen3 8B | 70.1 | 93.2 | 81.65*"));
    assert!(verify_quote(&c.text, "Qwen3 8B | 70.1"));
}

#[test]
fn hline_table_without_header_and_key_value_shape() {
    let d = doc_of(
        r"\begin{table}
\caption{Hyperparameters.}
\begin{tabular}{ll}
\hline
Layers & 32 \\ \hline
Hidden size & 4{,}096 \\ \hline
Peak LR & $3\times 10^{-4}$ \\
Optimizer & AdamW \\ \hline
\end{tabular}
\end{table}",
    );
    let t = chunk(&d, "T1").table.as_ref().unwrap();
    assert!(t.header.is_empty(), "first row is data, not a header: {:?}", t.header);
    assert_eq!(t.rows.len(), 4);
    assert_eq!(t.rows[0][1].text, "32");
    assert_eq!(t.rows[1][1].number(), Some(4096.0));
    assert!(t.rows[2][1].text.contains('×'));
}

#[test]
fn two_tabulars_in_one_float_and_uncaptioned_tabular() {
    let d = doc_of(
        r"\begin{table}
\begin{subtable}{.5\textwidth}\begin{tabular}{lc}\toprule A & B \\ \midrule x & 1 \\ \bottomrule\end{tabular}\end{subtable}
\begin{subtable}{.5\textwidth}\begin{tabular}{lc}\toprule C & D \\ \midrule y & 2 \\ \bottomrule\end{tabular}\end{subtable}
\caption{Pair.}
\end{table}
Text between.

\begin{tabular}{lc}
k & 7 \\
\end{tabular}",
    );
    assert_eq!(chunk(&d, "T1").table.as_ref().unwrap().header[0][0].text, "A");
    assert_eq!(chunk(&d, "T1.2").table.as_ref().unwrap().header[0][0].text, "C");
    assert_eq!(chunk(&d, "U1").table.as_ref().unwrap().rows[0][1].text, "7");
}

#[test]
fn longtable_drops_repeated_head_and_takes_its_caption() {
    let d = doc_of(
        r"\begin{longtable}{lr}
\caption{Languages.}\\
\toprule Language & Share \\ \midrule
\endfirsthead
\toprule Language & Share \\ \midrule
\endhead
English & 40\% \\
German & 5\% \\
\bottomrule
\end{longtable}",
    );
    let c = chunk(&d, "T1");
    let t = c.table.as_ref().unwrap();
    assert_eq!(c.caption.as_deref(), Some("Languages."));
    assert_eq!(t.columns, ["Language", "Share"]);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0][1].number(), Some(40.0));
}

#[test]
fn caption_without_tabular_stays_a_caption_and_doc_roundtrips() {
    let d = doc_of("\\begin{table}\\includegraphics{t.png}\\caption{Image table.}\\end{table}");
    assert_eq!(chunk(&d, "T1").kind, ChunkKind::Caption);
    let d = doc_of(
        "\\begin{table}\\caption{T.}\\begin{tabular}{l}\\toprule H \\\\ \\midrule 5 \\\\ \\end{tabular}\\end{table}",
    );
    let json = serde_json::to_string(&d).unwrap();
    let back: Doc = serde_json::from_str(&json).unwrap();
    assert_eq!(back, d);
    assert_eq!(chunk(&d, "T1").table.as_ref().unwrap().header[0][0].text, "H");
}

#[test]
fn nested_math_marks_are_split_off() {
    let d = doc_of(
        r"\begin{table}\caption{C.}\begin{tabular}{lc}\toprule M & GPU h \\ \midrule A & 1.0k$^{$\dagger$}$ \\ B & 2.0k \\ \bottomrule\end{tabular}\end{table}",
    );
    let t = chunk(&d, "T1").table.as_ref().unwrap();
    assert_eq!(t.rows[0][1].text, "1.0k");
    assert_eq!(t.rows[0][1].mark.as_deref(), Some("†"));
}

#[test]
fn numbers_parse_with_units_spreads_and_marks() {
    use table::number;
    assert_eq!(number("85.3"), Some(85.3));
    assert_eq!(number("85.3%"), Some(85.3));
    assert_eq!(number("1,024"), Some(1024.0));
    assert_eq!(number("36T"), Some(36.0));
    assert_eq!(number("1.5e-4"), Some(1.5e-4));
    assert_eq!(number("Qwen3"), None);
    assert_eq!(number("7B-instruct"), None);
    assert_eq!(number("--"), None);
    assert_eq!(number(""), None);
}
