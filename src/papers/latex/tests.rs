#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;

use super::*;

fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn tar_gz(files: &[(&str, &str)]) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    for (name, text) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(text.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, name, text.as_bytes()).unwrap();
    }
    gz(&b.into_inner().unwrap())
}

fn chunk<'a>(d: &'a Doc, anchor: &str) -> &'a Chunk {
    d.chunks
        .iter()
        .find(|c| c.anchor == anchor)
        .unwrap_or_else(|| panic!("no chunk {anchor}: {:?}", d.chunks))
}

#[test]
fn single_gzipped_tex() {
    let tex = "\\documentclass{article}\n\\title{A \\emph{Fine} Paper}\n\\begin{document}\n\\begin{abstract}\nWe study 50\\% of things~here \\cite{k1}.\n\\end{abstract}\n\\section{Intro}\nHello \\textbf{world}, see \\url{https://example.org/x_y}. % comment\n\nSecond para.\n\\end{document}\n";
    let d = parse_eprint(&gz(tex.as_bytes())).unwrap();
    assert_eq!(d.version, "latex-7");
    assert_eq!(d.input_sha.len(), 64);
    assert_eq!(d.title.as_deref(), Some("A Fine Paper"));
    assert_eq!(chunk(&d, "abstract").text, "We study 50% of things here.");
    assert_eq!(chunk(&d, "s1p1").text, "Hello world, see https://example.org/x_y.");
    assert_eq!(chunk(&d, "s1p1").section.as_deref(), Some("1 Intro"));
    assert_eq!(chunk(&d, "s1p2").text, "Second para.");
    assert_eq!(
        d.cites,
        vec![CiteRef {
            key: "k1".into(),
            anchor: "abstract".into()
        }]
    );
    assert_eq!(
        d.urls[0],
        UrlRef {
            url: "https://example.org/x_y".into(),
            anchor: "s1p1".into()
        }
    );
    let json = serde_json::to_value(&d).unwrap();
    assert!(json.get("abstract").is_some());
    assert_eq!(json["chunks"][0]["kind"], "abstract");
}

#[test]
fn tar_with_inputs_macros_bbl_and_appendix() {
    let main = "\\documentclass{article}\n\\input{macros}\n\\begin{document}\n\\input{content/intro}\n\\section{Method}\n\\subsection{Setup}\nOur \\bench has \\provisional{49} tasks\\footnote{Roughly, see \\cite{b}.} here.\n\\begin{figure}\\includegraphics{a.pdf}\\caption{A \\textit{figure}.}\\end{figure}\n\\begin{table}\\begin{tabular}{l}x\\end{tabular}\\caption{A table.}\\end{table}\n\\iffalse hidden \\fi\n\\begin{comment}\nalso hidden\n\\end{comment}\n\\begin{itemize}\n\\item First item.\n\\item Second item.\n\\end{itemize}\n\\appendix\n\\section{More}\nAppendix text.\n\\subsection{Sub}\nSub text.\n\\input{main.bbl}\n\\end{document}\n";
    let macros =
        "\\newcommand{\\bench}{\\textsc{SWE-CoWork}\\xspace}\n\\newcommand{\\provisional}[1]{#1}\n\\def\\n{3}\n";
    let intro = "\\section{Intro}\nFirst paragraph.\n";
    let bbl = "\\begin{thebibliography}{2}\n\\bibitem[A(2024)]{a}\nA. Author.\n\\newblock {A title here}.\n\\newblock arXiv preprint arXiv:2310.06770, 2023.\n\n\\bibitem[B(2020)]{b}\nB. Author.\n\\newblock Other work.\n\\newblock \\url{https://arxiv.org/abs/2001.01234v2}. doi: 10.1145/3366423.3380211.\n\\end{thebibliography}\n";
    let d = parse_eprint(&tar_gz(&[
        ("main.tex", main),
        ("macros.tex", macros),
        ("content/intro.tex", intro),
        ("main.bbl", bbl),
    ]))
    .unwrap();
    assert_eq!(d.main_tex, "main.tex");
    assert_eq!(chunk(&d, "s1p1").text, "First paragraph.");
    assert_eq!(chunk(&d, "s2.1p1").text, "Our SWE-CoWork has 49 tasks here.");
    assert_eq!(chunk(&d, "s2.1p1").section.as_deref(), Some("2.1 Setup"));
    let note = chunk(&d, "s2.1p1f1");
    assert_eq!(note.kind, ChunkKind::Footnote);
    assert_eq!(note.text, "Roughly, see.");
    assert!(d.cites.contains(&CiteRef {
        key: "b".into(),
        anchor: "s2.1p1f1".into()
    }));
    assert_eq!(chunk(&d, "F1").text, "A figure.");
    assert_eq!(chunk(&d, "F1").kind, ChunkKind::Caption);
    assert_eq!(chunk(&d, "T1").text, "A table.\nx");
    assert_eq!(chunk(&d, "s2.1p2").text, "First item.");
    assert_eq!(chunk(&d, "s2.1p3").text, "Second item.");
    assert_eq!(chunk(&d, "sAp1").text, "Appendix text.");
    assert_eq!(chunk(&d, "sA.1p1").text, "Sub text.");
    assert_eq!(chunk(&d, "sA.1p1").section.as_deref(), Some("A.1 Sub"));
    assert!(d.chunks.iter().all(|c| !c.text.contains("hidden")));
    assert_eq!(d.bib.len(), 2);
    assert_eq!(d.bib[0].key, "a");
    assert_eq!(d.bib[0].arxiv_id.as_deref(), Some("2310.06770"));
    assert_eq!(d.bib[0].title.as_deref(), Some("A title here"));
    assert_eq!(d.bib[1].arxiv_id.as_deref(), Some("2001.01234"));
    assert_eq!(d.bib[1].doi.as_deref(), Some("10.1145/3366423.3380211"));
}

#[test]
fn bib_file_used_without_bbl() {
    let main =
        "\\documentclass{article}\n\\begin{document}\n\\section{S}\nText \\citep[see][p.~2]{x,y}.\n\\end{document}\n";
    let bib = "@article{x,\n  title={Nice {Title}},\n  author={A. B.},\n  eprint={2310.06770},\n  archivePrefix={arXiv},\n  doi={10.1/abc.def}\n}\n@misc{y, title = \"Plain\", url = {https://arxiv.org/abs/2201.00001}}\n";
    let d = parse_eprint(&tar_gz(&[("main.tex", main), ("refs.bib", bib)])).unwrap();
    assert_eq!(d.cites.len(), 2);
    assert_eq!(d.bib[0].arxiv_id.as_deref(), Some("2310.06770"));
    assert_eq!(d.bib[0].title.as_deref(), Some("Nice Title"));
    assert_eq!(d.bib[1].arxiv_id.as_deref(), Some("2201.00001"));
    assert_eq!(chunk(&d, "s1p1").text, "Text.");
}

#[test]
fn input_cycle_terminates_and_pdf_errors() {
    let a = "\\documentclass{article}\n\\begin{document}\nA \\input{b}\n\\end{document}\n";
    let d = parse_eprint(&tar_gz(&[("a.tex", a), ("b.tex", "B \\input{a}\n")])).unwrap();
    assert!(d.chunks.iter().any(|c| c.text.contains('B')));
    assert!(parse_eprint(b"%PDF-1.5 ...").unwrap_err().to_string().contains("PDF"));
}

#[test]
fn verify_quote_is_lenient() {
    let t = "The \u{201c}rule-governed\u{201d} models \u{2014} colleagues";
    assert!(verify_quote(t, "The"));
    assert!(verify_quote(t, "\"rule-governed\" models --- colleagues"));
    assert!(verify_quote(
        "The rule-governed models",
        "\\emph{rule-governed}   models"
    ));
    assert!(!verify_quote(t, "rule governed"));
    assert!(!verify_quote(t, ""));
}

/// Real-paper smoke test (source not committed). `ZOO_SMOKE_SRC=<src.tar.gz> ZOO_SMOKE_OUT=<doc.json>`.
#[test]
#[ignore]
fn real_paper_smoke() {
    let Ok(src) = std::env::var("ZOO_SMOKE_SRC") else {
        return;
    };
    let d = parse_eprint(&std::fs::read(src).unwrap()).unwrap();
    if let Ok(out) = std::env::var("ZOO_SMOKE_OUT") {
        std::fs::write(out, serde_json::to_string_pretty(&d).unwrap()).unwrap();
    }
    eprintln!(
        "chunks={} bib={} bib_arxiv={} cites={} urls={}",
        d.chunks.len(),
        d.bib.len(),
        d.bib.iter().filter(|b| b.arxiv_id.is_some()).count(),
        d.cites.len(),
        d.urls.len()
    );
    for q in [
        "Among 826 requirements reported as completed at handoff",
        "Requirement acquisition is strongly associated with F2P",
        "rule-governed, LLM-backed models of colleagues",
    ] {
        let hit = d.chunks.iter().find(|c| verify_quote(&c.text, q));
        eprintln!("quote {q:?}: {:?}", hit.map(|c| &c.anchor));
    }
}

#[test]
fn refs_resolve_to_numbers_including_forward_refs() {
    let tex = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\\label{sec:intro}\nSee \\autoref{tab:main}, Fig.~\\ref{fig:a}, \\cref{sec:method,sec:intro} and \\S~\\ref{sec:method}; Eq.~\\eqref{eq:b} and \\Cref{eq:a}. Unknown: Table~\\ref{tab:nope}, \\ref{fig:zzz}.\n\\section{Method}\\label{sec:method}\n\\begin{equation}\\label{eq:a} x=1 \\end{equation}\n\\begin{align} y&=2 \\label{eq:b}\\\\ z&=3 \\nonumber\\\\ w&=4\\end{align}\n\\subsection{Sub}\n\\begin{figure}\\includegraphics{a.pdf}\\caption{A.}\\label{fig:a}\\end{figure}\n\\begin{table}\\caption{T.}\\label{tab:main}\\begin{tabular}{l}x\\end{tabular}\\end{table}\n\\appendix\n\\section{Extra}\\label{app:x}\nSee \\ref{app:x} and \\autoref{app:x}.\n\\end{document}\n";
    let d = parse_eprint(&gz(tex.as_bytes())).unwrap();
    assert_eq!(
        chunk(&d, "s1p1").text,
        "See Table 1, Fig. 1, Sections 2 and 1 and Section 2; Eq. 2 and Eq. 1. Unknown: Table, the figure."
    );
    assert!(
        chunk(&d, "sAp1").text.contains("See Appendix A and Appendix A."),
        "{}",
        chunk(&d, "sAp1").text
    );
}

#[test]
fn input_without_braces_and_with_path_macro() {
    let main = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\input intro.tex\n\\input{\\root sec/two}\n\\end{document}\n";
    let tar = tar_gz(&[
        ("main.tex", main),
        ("intro.tex", "First para.\n"),
        (
            "sec/two.tex",
            "\\begin{tabular}{ll} a & 1 \\\\ b & 2 \\\\ \\end{tabular}\n",
        ),
    ]);
    let d = parse_eprint(&tar).unwrap();
    assert!(d.chunks.iter().any(|c| c.text == "First para."));
    assert!(d.chunks.iter().any(|c| c.kind == ChunkKind::Table));
}

fn parse_body(body: &str) -> Doc {
    let tex = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{Introduction}}\n{body}\n\\end{{document}}\n"
    );
    parse_eprint(&gz(tex.as_bytes())).unwrap()
}

#[test]
fn layout_macros_do_not_leak() {
    // audited p6-18: `\looseness=-1` left "=-1" at the start of the paragraph
    let d = parse_body(
        "\\needspace{2\\baselineskip}\n\\looseness=-1\nTogether, we help.\n\n\\enlargethispage{2\\baselineskip}\\vspace*{-2pt}\\vskip 3pt plus 1pt\nNext one.",
    );
    assert_eq!(chunk(&d, "s1p1").text, "Together, we help.");
    assert_eq!(chunk(&d, "s1p2").text, "Next one.");
}

#[test]
fn verbatim_and_terminal_blocks_are_code() {
    // audited p6-17: agent terminal output inside a custom code environment, kept as prose
    let tex = "\\newenvironment{trajectoryCode}{}{}\nBefore.\n\n\\begin{trajectoryCode}\\begin{quote}\\noindent stray processes: 0\n0 runners\nTASK COMPLETE\\end{quote}\\end{trajectoryCode}\n\nAfter.\n\n\\begin{lstlisting}[language=Python]\nx = 1\n\\end{lstlisting}";
    let d = parse_body(tex);
    let kinds: Vec<_> = d.chunks.iter().map(|c| (c.kind, c.text.as_str())).collect();
    assert!(
        kinds
            .iter()
            .any(|(k, t)| *k == ChunkKind::Code && t.contains("stray processes")),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|(k, t)| *k == ChunkKind::Code && *t == "x = 1"),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|(k, t)| *k == ChunkKind::Para && *t == "After."),
        "{kinds:?}"
    );
}

#[test]
fn json_paragraph_is_code() {
    // audited p6-21: a prompt's JSON example
    let d = parse_body(
        "Prose here.\n\n\"vignette\": \"I've just got an email\", \"fraud victim\": \"Visa Inc.\", \"actual facts\": \"x\"",
    );
    assert_eq!(chunk(&d, "s1p1").kind, ChunkKind::Para);
    assert_eq!(chunk(&d, "s1p2").kind, ChunkKind::Code);
}

#[test]
fn equation_leaves_a_referent() {
    // audited p6-15: "Where U and W ..." had lost the equation it explains
    let d = parse_body(
        "It can be expressed as:\n\n\\begin{equation}\nA = \\sum_d V_d\n\\end{equation}\n\nWhere $U$ and $W$ are trainable.",
    );
    assert!(
        d.chunks.iter().any(|c| c.text.starts_with("[equation] Where $U$")),
        "{:?}",
        d.chunks
    );
    assert!(!d.chunks.iter().any(|c| c.text == "[equation]"));
}
