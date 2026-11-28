//! The extraction passes: for each one the chunks it reads (by role and chunk kind), its system prompt, the arrays it
//! returns and a version. Passes are independent: own schema, own output file `extract/<pass>.<ver>.json`, own re-run
//! condition (docs/PAPERS.md "Extraction passes").

use clap::ValueEnum;
use sha2::{Digest, Sha256};

use crate::papers::latex::{Chunk, ChunkKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum, Hash)]
pub enum Pass {
    /// Named reusable ideas, measured findings, entities (abstract, introduction, method sections).
    Ideas,
    /// Atomic facts about the models the paper describes (architecture, training, compute).
    Specs,
    /// Datasets used and their mix shares and token counts.
    Data,
    /// Benchmark scores from result tables.
    Evals,
}

pub const ALL: &[Pass] = &[Pass::Ideas, Pass::Specs, Pass::Data, Pass::Evals];

/// Bump when a pass's schema or selection changes in a way the prompt text does not show.
const SCHEMA_REV: &str = "1";

impl Pass {
    pub fn name(self) -> &'static str {
        match self {
            Pass::Ideas => "ideas",
            Pass::Specs => "specs",
            Pass::Data => "data",
            Pass::Evals => "evals",
        }
    }

    /// Arrays of items in the reply (each item has `anchor` and `quote`).
    pub fn arrays(self) -> &'static [&'static str] {
        match self {
            Pass::Ideas => &["ideas", "findings", "entities"],
            Pass::Specs => &["facts"],
            Pass::Data => &["datasets"],
            Pass::Evals => &["results"],
        }
    }

    pub fn system_static(self) -> &'static str {
        match self {
            Pass::Ideas => IDEAS,
            Pass::Specs => SPECS,
            Pass::Data => DATA,
            Pass::Evals => EVALS,
        }
    }

    /// The system prompt as sent. The specs prompt lists the spec keys; they are not part of the version, so a longer
    /// key list does not re-run old papers (unknown keys come back as `other:<name>`).
    pub fn system(self, keys: &[String]) -> String {
        match self {
            Pass::Specs => format!("{}{SPEC_COMMON}", SPECS.replace("{KEYS}", &keys.join(", "))),
            Pass::Ideas => IDEAS.to_string(),
            p => format!("{}\n{SPEC_COMMON}", p.system_static()),
        }
    }

    /// Does this pass read the chunk? Only roles and kinds: nothing is decided by the text.
    pub fn selects(self, c: &Chunk) -> bool {
        let role = c.role.as_deref().unwrap_or("");
        let base = role.strip_prefix("appendix-").unwrap_or(role);
        let appendix = role.starts_with("appendix");
        let prose = matches!(c.kind, ChunkKind::Abstract | ChunkKind::Para | ChunkKind::Caption);
        match self {
            Pass::Ideas => prose && !appendix && matches!(base, "abstract" | "intro" | "architecture"),
            Pass::Specs => {
                matches!(
                    c.kind,
                    ChunkKind::Abstract | ChunkKind::Para | ChunkKind::Table | ChunkKind::Caption
                ) && matches!(base, "abstract" | "intro" | "architecture" | "training" | "infra")
            }
            Pass::Data => {
                // appendix data sections are long catalogues: only their tables are read
                (prose || c.kind == ChunkKind::Table)
                    && (!appendix || c.kind == ChunkKind::Table)
                    && matches!(base, "abstract" | "data" | "training")
            }
            Pass::Evals => {
                c.kind == ChunkKind::Table && matches!(base, "eval" | "ablation" | "safety" | "training" | "other")
            }
        }
    }

    /// Version tag in the file name: model, schema revision and a short hash of the static prompt (and the rule
    /// version for passes that run rules first).
    pub fn version(self, model: &str) -> String {
        let mut h = Sha256::new();
        h.update(self.system_static());
        h.update(SPEC_COMMON);
        h.update(SCHEMA_REV);
        if self == Pass::Specs {
            h.update(super::rules::VERSION);
        }
        let short: String = h.finalize().iter().take(4).map(|b| format!("{b:02x}")).collect();
        format!("{model}.{short}")
    }
}

const SPEC_COMMON: &str = r#"Rules for anchor and quote: anchor is the bracketed anchor of the line the evidence is in. quote is a verbatim excerpt copied exactly from that line (same characters, no ellipsis, no paraphrase): at most 30 words in prose; in a table, copy ONE row line verbatim including its " | " separators, never two rows."#;

const IDEAS: &str = r#"You extract reusable research ideas, measured findings and named entities from one scientific paper. The paper is given as lines "[anchor] text". Answer with ONE JSON object and nothing else:

{"ideas":[{"slug","name","area","kind","role","centrality","parent","builds_on":[{"name","arxiv_id"}],"anchor","quote"}],
 "findings":[{"slug","claim","idea_slug","effect","causal","metric","value","unit","conditions":{},"provisional","anchor","quote"}],
 "entities":[{"name","kind","role","anchor","quote"}]}

Fields:
- ideas.slug: lowercase-kebab, stable and specific (swe-cowork-benchmark, digital-employee-simulator). ideas.name: how the paper names it.
- ideas.area: arch | data | training | inference | eval | agents | alignment | theory.
- ideas.kind: method | design | metric | protocol | framing.
- ideas.role: proposes (the paper introduces it) | uses (it relies on someone else's) | improves (a better version of an existing one) | refutes (the paper argues it is wrong).
- ideas.centrality: core (the paper is about it) | supporting | background.
- ideas.parent: free text, the broader family the idea belongs to (for example "user simulators"), or "" if none.
- ideas.builds_on: prior work it extends or contrasts with: name, and arxiv_id if the paper gives or you are sure of one (else omit it).
- findings: one measured, checkable result. effect: improves | hurts | none | correlates (relative to idea_slug, "" if no idea). causal: true only for a controlled comparison, false for correlations. metric, value (number), unit, conditions (object: models, settings, n). provisional: true if the paper marks the number as provisional or preliminary.
- entities: models, datasets, benchmarks and code repos the paper names. kind: model | dataset | benchmark | code_repo. role: evaluates (a model under test) | uses_as_judge | uses_as_simulator | baseline | introduces | trains_on.
- anchor: the bracketed anchor of the line the evidence is in. quote: a verbatim excerpt of at most 30 words copied exactly from that line (same characters, no ellipsis, no paraphrase).

Rules:
- An idea is a NAMED THING another paper could reuse or compare against (a method, benchmark design, metric, protocol, framing). A topic, a field, a result or a generic technique name is not an idea. Prefer few strong ideas (3 to 10) over many weak ones; most should be role proposes.
- Findings state numbers or relations the text measured; copy numbers exactly as written. Do not invent values.
- List every model, dataset and benchmark the paper names with a role, including each model under evaluation, the simulator and the judge.
- Use only information present in the given lines. Output valid JSON only."#;

const SPECS: &str = r#"You extract atomic, checkable specifications of the models a scientific paper introduces or releases. The paper is given as lines "[anchor] text"; a table is given as "[anchor] (table) caption" followed by one line per row with cells joined by " | ". Answer with ONE JSON object and nothing else:

{"facts":[{"model","key","value","unit","stage","anchor","quote"}]}

Fields:
- model: the model the fact is about, as the paper names it ("Olmo 3 7B", "9B"); "" when the paper describes one model and the line does not name it. Only the paper's own models: skip baselines, competitors and cited work.
- key: one of the known keys when it fits, else "other:<snake_case_name>". Known keys: {KEYS}. Also allowed: training_tokens (tokens seen in training), languages (number of languages), tokenizer (name or type), vocab_size, context_length (tokens), batch_size_tokens, lr_schedule, optimizer, hardware (GPU/TPU type and count), gpu_hours, carbon_kgco2e, knowledge_cutoff (YYYY-MM).
- value: a number with no separators, units expanded (36T tokens -> 36000000000000; 128K context -> 131072), or a short string (names, schedules, dates), or true/false.
- unit: tokens | count | hours | kg | flop | "" and so on.
- stage: pretrain | midtrain | sft | dpo | rl | distill | context_extension, or "" when the fact is about the model as a whole.
- One fact per number. Use only what the given lines state; never invent or compute values. Skip a fact whose value is missing or "-".
- Datasets and benchmark scores are other tasks: do not list them.

"#;

const DATA: &str = r#"You extract which datasets a scientific paper trains its models on, with mix shares and sizes. The paper is given as lines "[anchor] text"; a table is given as "[anchor] (table) caption" followed by one line per row with cells joined by " | ". Answer with ONE JSON object and nothing else:

{"datasets":[{"dataset","model","stage","role","share","tokens","note","anchor","quote"}]}

Fields:
- dataset: the dataset or corpus name as the paper writes it (one entry per dataset and stage). Include the paper's own new datasets.
- model: the model trained on it as the paper names it, or "" when the paper has one model or the line does not say.
- stage: pretrain | midtrain | sft | preference | rl | distill | context_extension, or "".
- role: trains_on (used to train the model) | introduces (the paper creates and releases it) | filtered_from (the source a new dataset is derived from).
- share: the percentage (0-100) of the stage's mix as a number, or null. tokens: the number of tokens or examples as a number with units expanded (2.1T -> 2100000000000), or null; note: "tokens" or "examples" or "documents" for the count in tokens.
- Use only what the given lines state; never invent or compute values. Benchmarks used only for evaluation are not datasets here.

"#;

const EVALS: &str = r#"You extract benchmark scores from the result tables of a scientific paper. A table is given as "[anchor] (table) caption" followed by one line per row with cells joined by " | " (the first lines are the header). A part of a long table repeats its header. Answer with ONE JSON object and nothing else:

{"results":[{"model","benchmark","setting","score","unit","anchor","quote"}]}

Fields:
- model: the model the score belongs to, as the table writes it (a column header or a row label).
- benchmark: the benchmark or metric as the table writes it; a subtask is "Parent / subtask" only when the table shows the parent.
- setting: shots, mode or variant when the table or caption states it ("5-shot", "pass@1", "with tools", "thinking", "0-shot CoT"), else "".
- score: the number in the cell as a number (no % sign; the unit field says it). Skip cells that are empty, "-", "--" or not numbers. For "a ± b" give a. Include average rows (benchmark "Average").
- unit: "%" or "score" or "pass@1" or "Elo" and so on.
- One result per numeric cell, every model in the table. Use only what the table shows; never invent or recompute values.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::latex::ChunkKind;

    fn chunk(kind: ChunkKind, role: &str) -> Chunk {
        let mut c = Chunk::new("x", kind, None, "t".into());
        c.role = Some(role.into());
        c
    }

    #[test]
    fn selection_is_by_role_and_kind_only() {
        let para = |r| chunk(ChunkKind::Para, r);
        let table = |r| chunk(ChunkKind::Table, r);
        assert!(Pass::Ideas.selects(&para("intro")));
        assert!(Pass::Ideas.selects(&chunk(ChunkKind::Abstract, "abstract")));
        assert!(!Pass::Ideas.selects(&para("appendix-architecture")));
        assert!(!Pass::Ideas.selects(&table("architecture")));
        assert!(!Pass::Ideas.selects(&para("eval")));
        assert!(Pass::Specs.selects(&table("appendix-training")));
        assert!(Pass::Specs.selects(&para("infra")));
        assert!(!Pass::Specs.selects(&para("data")));
        assert!(!Pass::Specs.selects(&para("eval")));
        assert!(!Pass::Specs.selects(&chunk(ChunkKind::Footnote, "training")));
        assert!(!Pass::Data.selects(&para("appendix-data")));
        assert!(Pass::Data.selects(&table("appendix-data")));
        assert!(!Pass::Data.selects(&para("architecture")));
        assert!(Pass::Evals.selects(&table("appendix-eval")));
        assert!(!Pass::Evals.selects(&para("eval")));
        assert!(!Pass::Evals.selects(&table("related")));
    }

    #[test]
    fn versions_differ_per_pass_and_are_stable() {
        let v: Vec<String> = ALL.iter().map(|p| p.version("m")).collect();
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                assert_ne!(v[i], v[j]);
            }
        }
        assert_eq!(Pass::Specs.version("m"), Pass::Specs.version("m"));
        assert!(v[0].starts_with("m."));
    }

    #[test]
    fn specs_prompt_lists_keys_without_changing_the_version() {
        let a = Pass::Specs.system(&["hidden_size".into(), "num_layers".into()]);
        assert!(a.contains("hidden_size, num_layers"));
        assert!(!a.contains("{KEYS}"));
        assert_eq!(Pass::Specs.version("m"), Pass::Specs.version("m"));
    }
}
