//! Section roles: what a chunk is about, from the heading text alone (deterministic, no LLM). The extraction passes
//! choose their chunks by role. Rules are tried in order and the first one with a matching keyword wins, so specific
//! roles (safety, ablation, infra) come before generic ones (eval, architecture). A keyword matches a word of the
//! title by prefix (`evaluat` matches "Evaluations"); a keyword with a space matches as a phrase.
//! A subsection whose heading matches nothing keeps the role of its parent section.

/// Role names as they appear in `doc.json`. In an appendix the role is prefixed `appendix-` (plain `appendix` when the
/// heading says nothing).
#[allow(dead_code)] // used by the extraction passes
pub const ROLES: &[&str] = &[
    "abstract",
    "intro",
    "related",
    "architecture",
    "data",
    "training",
    "infra",
    "eval",
    "ablation",
    "safety",
    "limitations",
    "conclusion",
    "references",
    "other",
];

/// (role, keywords), in priority order.
const RULES: &[(&str, &[&str])] = &[
    ("references", &["reference", "bibliograph"]),
    (
        "limitations",
        &[
            "limitation",
            "threats to validity",
            "broader impact",
            "ethic",
            "societal",
            "future work",
        ],
    ),
    (
        "safety",
        &[
            "safety",
            "red team",
            "red-team",
            "redteam",
            "jailbreak",
            "toxic",
            "harm",
            "bias",
            "fairness",
            "privacy",
            "security",
            "refusal",
            "responsible",
            "trustworth",
            "guardrail",
            "misuse",
            "copyright",
            "licens",
        ],
    ),
    (
        "ablation",
        &[
            "ablation",
            "what matters",
            "design choices",
            "sensitivity",
            "scaling law",
            "lessons",
            "negative result",
        ],
    ),
    (
        // dataset facts, not results: "Benchmark Statistics", "Full Corpus Statistics", "Repository Selection"
        "data",
        &[
            "statistics",
            "benchmark construction",
            "dataset construction",
            "repository selection",
            "task selection",
            "instance selection",
            "data selection",
        ],
    ),
    (
        "eval",
        &[
            "pipeline validation",
            "convergence",
            "evaluat",
            "result",
            "experiment",
            "benchmark",
            "performance",
            "comparison",
            "leaderboard",
            "finding",
            "accuracy",
            "analysis",
            "analyses",
            "case stud",
            "qualitative",
            "human study",
            "main result",
        ],
    ),
    (
        "infra",
        &[
            "infrastructure",
            "compute",
            "hardware",
            "gpu",
            "tpu",
            "cluster",
            "throughput",
            "parallelism",
            "carbon",
            "energy",
            "environmental",
            "cost",
            "kernel",
            "inference",
            "serving",
            "deployment",
            "quantiz",
            "latency",
            "memory footprint",
            "engineering",
        ],
    ),
    (
        "data",
        &[
            "data",
            "corpus",
            "corpora",
            "curation",
            "decontamination",
            "synthetic",
            "mixture",
            "filtering",
            "dedup",
            "crawl",
            "annotation",
            "collection",
            "source",
        ],
    ),
    (
        "training",
        &[
            "training",
            "pre-training",
            "pretraining",
            "post-training",
            "posttraining",
            "midtraining",
            "mid-training",
            "fine-tun",
            "finetun",
            "sft",
            "rlhf",
            "rlvr",
            "grpo",
            "dpo",
            "reinforcement",
            "optimiz",
            "hyperparameter",
            "recipe",
            "distillation",
            "alignment",
            "annealing",
            "curriculum",
            "learning rate",
            "schedule",
            "preference",
            "reward",
            "implementation detail",
            "continual",
            "continued",
        ],
    ),
    (
        "architecture",
        &[
            "architecture",
            "tokenizer",
            "tokenization",
            "vocabulary",
            "method",
            "attention",
            "transformer",
            "mixture-of-experts",
            "moe",
            "backbone",
            "encoder",
            "decoder",
            "position",
            "embedding",
            "model description",
            "model overview",
            "modeling",
            "the model",
            "model",
            "framework",
            "formulation",
            "system",
        ],
    ),
    (
        "related",
        &[
            "related",
            "prior work",
            "literature",
            "background",
            "preliminar",
            "overview of",
            "survey",
        ],
    ),
    (
        "intro",
        &[
            "introduction",
            "motivation",
            "overview",
            "summary of contributions",
            "contributions",
        ],
    ),
    (
        "conclusion",
        &["conclusion", "discussion", "concluding", "summary", "outlook"],
    ),
];

fn words(title: &str) -> Vec<String> {
    title
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Keys that match a whole word only: "Models" (a list of the models run) is not an architecture section.
const WHOLE_WORD: &[&str] = &["model"];

fn matches(lower: &str, ws: &[String], key: &str) -> bool {
    if key.contains(' ') {
        lower.contains(key)
    } else if WHOLE_WORD.contains(&key) {
        ws.iter().any(|w| w == key)
    } else {
        ws.iter().any(|w| w.starts_with(key))
    }
}

/// Role named by a heading (or a caption), if any keyword matches.
pub fn classify(title: &str) -> Option<&'static str> {
    let lower = title.to_lowercase();
    let ws = words(title);
    // Strip the number a caller may have left in front ("3.2 Data").
    RULES
        .iter()
        .find(|(_, keys)| keys.iter().any(|k| matches(&lower, &ws, k)))
        .map(|(role, _)| *role)
}

/// Role of a figure or table from its caption: only the first sentence counts, and only the roles a caption can
/// reliably name. Anything else keeps the section's role.
pub fn classify_caption(caption: &str) -> Option<&'static str> {
    let first = caption.split(['.', '\n']).next().unwrap_or(caption);
    let first: String = first.chars().take(160).collect();
    classify(&first).filter(|r| matches!(*r, "ablation" | "safety" | "infra" | "data" | "training" | "eval"))
}

/// Role of a chunk given the roles of its enclosing headings (outermost first; `None` for a heading without a rule).
/// The deepest heading with a role wins; a top-level heading with none is `other`.
pub fn from_stack(stack: &[Option<&'static str>], appendix: bool) -> String {
    let role = stack.iter().rev().find_map(|r| *r);
    match (appendix, role) {
        (false, r) => r.unwrap_or("other").to_string(),
        (true, Some(r)) => format!("appendix-{r}"),
        (true, None) => "appendix".to_string(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn headings_map_to_roles() {
        for (title, want) in [
            ("Introduction", Some("intro")),
            ("Related Work", Some("related")),
            ("Model Architecture", Some("architecture")),
            ("Tokenizer", Some("architecture")),
            ("Pre-training Data", Some("data")),
            ("Data Curation and Filtering", Some("data")),
            ("Training Infrastructure", Some("infra")),
            ("Compute and Carbon Footprint", Some("infra")),
            ("Pretraining", Some("training")),
            ("Post-Training: SFT and RLVR", Some("training")),
            ("Hyperparameters", Some("training")),
            ("Evaluation", Some("eval")),
            ("Main Results", Some("eval")),
            ("Safety Evaluation", Some("safety")),
            ("Ablation Study", Some("ablation")),
            ("Ablations on Data Mixture", Some("ablation")),
            ("Limitations", Some("limitations")),
            ("Ethics Statement", Some("limitations")),
            ("Conclusion", Some("conclusion")),
            ("References", Some("references")),
            ("Acknowledgments", None),
            ("Contributors", None),
        ] {
            assert_eq!(classify(title), want, "{title}");
        }
    }

    #[test]
    fn audited_headings_no_longer_misfire() {
        for (title, want) in [
            // 2203.15556 s3.2: "Approach 2" is not an architecture
            ("Approach 2: IsoFLOP profiles", None),
            (
                "Approach 1: Fix model sizes and vary number of training tokens",
                Some("training"),
            ),
            // 2608.09072 s3.3, 2609.04611 appendix B: dataset statistics are data, not eval
            ("Benchmark Statistics and Characteristics", Some("data")),
            ("Full Corpus Statistics", Some("data")),
            ("Repository Selection", Some("data")),
            ("Pipeline Validation", Some("eval")),
            ("Designing for Human-AI Agents", None),
            ("Single-Turn Setting", None),
            ("Configuration", None),
            ("Ablation: design choices", Some("ablation")),
            // 2211.01786 s3.2 "Models" lists the finetuned models: inherit the parent role, not architecture
            ("Models", None),
            ("Baseline Models", None),
            ("Model", Some("architecture")),
            ("Model Architecture", Some("architecture")),
            // 2608.15073 appendix: convergence plots are results
            ("Convergence", Some("eval")),
        ] {
            assert_eq!(classify(title), want, "{title}");
        }
    }

    #[test]
    fn prefix_match_does_not_fire_inside_words() {
        // "result" must not match "resulting"-less words by substring; "data" must not match "update" or "metadata"
        assert_eq!(classify("Update schedule"), Some("training"));
        assert_eq!(classify("Updates"), None);
        assert_eq!(classify("Metadata"), None);
    }

    #[test]
    fn captions_only_override_for_reliable_roles() {
        assert_eq!(
            classify_caption("Hyperparameters used for SFT. Longer text."),
            Some("training")
        );
        assert_eq!(classify_caption("Ablation of the learning rate."), Some("ablation"));
        assert_eq!(classify_caption("Results on MMLU."), Some("eval"));
        assert_eq!(classify_caption("Model architecture overview."), None);
        assert_eq!(classify_caption("Total GPU hours per stage."), Some("infra"));
    }

    #[test]
    fn every_rule_names_a_known_role() {
        for (r, _) in RULES {
            assert!(ROLES.contains(r), "{r}");
        }
    }

    #[test]
    fn chunks_of_a_parsed_document_get_roles() {
        use std::io::Write;
        let tex = "\\documentclass{article}\n\\begin{document}\n\\begin{abstract}A.\\end{abstract}\n\\section{Introduction}\nHi.\n\\section{Experiments}\nWe run.\n\\subsection{Main Results}\nNumbers.\n\\subsection{Setup}\nSettings.\n\\begin{table}\\caption{Hyperparameters.}\\begin{tabular}{ll}a&1\\\\\\end{tabular}\\end{table}\n\\section*{Acknowledgments}\nThanks.\n\\appendix\n\\section{Additional Results}\nMore.\n\\section{Misc}\nStuff.\n\\end{document}\n";
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(tex.as_bytes()).unwrap();
        let d = crate::papers::latex::parse_eprint(&e.finish().unwrap()).unwrap();
        let role = |a: &str| {
            d.chunks
                .iter()
                .find(|c| c.anchor == a)
                .and_then(|c| c.role.clone())
                .unwrap_or_default()
        };
        assert_eq!(role("abstract"), "abstract");
        assert_eq!(role("s1p1"), "intro");
        assert_eq!(role("s2p1"), "eval");
        assert_eq!(role("s2.1p1"), "eval");
        // "Setup" names no role (it was a training keyword): it keeps the parent's, and a caption names its own role
        assert_eq!(role("s2.2p1"), "eval");
        assert_eq!(role("T1"), "training");
        assert_eq!(role("u1p1"), "other");
        assert_eq!(role("sAp1"), "appendix-eval");
        assert_eq!(role("sBp1"), "appendix");
    }

    #[test]
    fn stack_inherits_and_prefixes_appendix() {
        assert_eq!(from_stack(&[Some("eval"), None], false), "eval");
        assert_eq!(from_stack(&[Some("eval"), Some("ablation")], false), "ablation");
        assert_eq!(from_stack(&[None], false), "other");
        assert_eq!(from_stack(&[], false), "other");
        assert_eq!(from_stack(&[Some("data")], true), "appendix-data");
        assert_eq!(from_stack(&[None], true), "appendix");
    }
}
