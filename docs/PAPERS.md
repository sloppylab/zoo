# Papers: storage, parsing, ideas (design, 2026-11-28)

Goal: every paper the registry touches is an entity, stored locally once, parsed once, and linked by evidence to the
models, datasets, benchmarks and **ideas** it proposes, uses, improves or refutes.

## Why (state on 2026-11-28)
- `papers` has 150 rows. 79 have the title "arXiv:NNNN", and `doi`, `venue`, `year` and `citations` are all empty.
- `model_papers` has 25 rows, all typed `references`, built from noisy HF `arxiv:` tags. `py/load_oss.py` inserts papers
  but never links them, so 0 of 31 fully-open models have a paper.
- Paper IDs are scattered and not linked: `benchmark_info.arxiv_id` (2,420 distinct), `seeds/arch_concepts.csv`,
  `data/research/lit_*.md`, `data/research/paper_tables/*.json`, and the free-text `dataset_quality_evals.paper`.

## Principles
1. **Every expensive step writes a file and runs once.** Steps: fetch (network), parse (CPU), extract (LLM). Each
   output file is keyed by its input sha and its tool version, and a step re-runs only when one of those changes.
   `build.sh` deletes the DB, so LLM output must never live only in the DB.
2. **The DB is rebuilt from files**, with no network and no LLM: `zoo paper load` reads `library/` and `seeds/`.
3. **Human decisions live in `seeds/`**: accepted or merged ideas, and manual links.
4. **Every link has evidence**: a chunk id and a verbatim quote. The quote is checked mechanically against the
   macro-stripped chunk text.
5. **SQLite, not Postgres.** The registry is a single rebuildable file. FTS5 handles text search. `sqlite-vec` is an
   optional later step for semantic search. No separate vector DB: 2,600 papers × about 30 chunks is small.

## Library on disk
`$ZOO_LIBRARY` (default `zoo/library/`, gitignored). One directory per paper:

```
library/arxiv/2611/2611.20218/
  meta/arxiv.xml          arXiv API Atom entry, as fetched
  meta/hf.json            huggingface.co/api/papers/<id>  (authors, org, githubRepo, ai_keywords, ...)
  meta/hf_repos.json      huggingface.co/api/arxiv/<id>/repos (linked models/datasets/spaces)
  v1/source.tar.gz        arXiv e-print (LaTeX), only with --bulk (wifi)
  v1/paper.pdf            only with --bulk
  parsed/doc.json         parse output (format below)
  extract/<pass>.<ver>.json  one file per extraction pass: ideas | specs | data | evals (see "Extraction passes")
  status.json             {"fetched": {...}, "parsed": {"input_sha":..,"version":..}, ...}
```
Non-arXiv papers go under `library/doi/<urlencoded-doi>/`. Network rules:
- Metadata fetches are small and fine on mobile data.
- Bodies are fetched only with `--bulk`.
- Requests to one host are spaced at least 3 s apart for arXiv and 1 s for HF.
- The arXiv API takes up to 100 ids per request (`id_list=`).

### `parsed/doc.json`
```json
{"version": "latex-4", "input_sha": "<sha256 of source.tar.gz>", "main_tex": "main.tex",
 "title": "...", "abstract": "...",
 "chunks": [{"anchor": "abstract", "kind": "abstract", "section": null, "role": "abstract", "text": "..."},
            {"anchor": "s3.1p2", "kind": "para", "section": "3.1 Digital employees", "role": "architecture", "text": "..."},
            {"anchor": "F2", "kind": "caption", "section": "6.1 Results", "role": "eval", "text": "..."},
            {"anchor": "T3", "kind": "table", "section": "6.1 Results", "role": "eval",
             "caption": "Main results (%).", "text": "Main results (%).\nModel | AIME | GSM8K\nQwen3 8B | 70.1 | 93.2",
             "table": {"columns": ["Model", "Math / AIME", "Math / GSM8K"],
                       "header": [[{"text": "Model"}, {"text": "Math"}, {"text": "Math", "span": "col"}], ...],
                       "rows": [[{"text": "Qwen3 8B"}, {"text": "70.1", "bold": true}, {"text": "93.2", "underline": true, "mark": "†"}]]}}],
 "bib":  [{"key": "jimenez2024swebench", "raw": "...", "arxiv_id": "2310.06770", "doi": null, "title": "..."}],
 "cites": [{"key": "jimenez2024swebench", "anchor": "s2p1"}],
 "urls": [{"url": "https://github.com/...", "anchor": "s1p3"}]}
```
Chunk text is macro-stripped: `\provisional{49}` becomes `49`, `\emph{x}` becomes `x`, `\cite{..}` is dropped,
and user `\newcommand`s with no arguments are expanded (`\bench` becomes `SWE-CoWork`). Anchors are stable for a
given source.

### PDF fallback (`pdf-1`, `src/papers/pdf.rs`)
When the e-print is itself a PDF (no LaTeX source), `zoo paper parse` reads `v<N>/paper.pdf` with `pdftotext -bbox-layout` (poppler) and writes the same `doc.json`
with `"version": "pdf-1"`, `main_tex: "paper.pdf"`. Headings come from taller lines or numbered titles, paragraphs from blocks (merged across column
and page breaks), running headers and page numbers are dropped. Every chunk has `"source": "pdf"` and `"confidence"` (0.6 text, 0.4 tables). Tables are
caption plus rows split at wide word gaps in `text`; there is no `table` structure, so table rules skip them. `cites` is empty; `bib` is split from the reference list.

### Tables and roles (parser `latex-2` to `latex-4`)
**Tables.** `tabular`, `tabularx`, `tabular*`, `tabulary`, `longtable`, `xltabular`, `supertabular` and `NiceTabular` are parsed
into a chunk of kind `table` whose anchor is the caption's (`T3`; a second tabular in the same float is `T3.2`; a tabular without
a caption is `U1`). It replaces the caption chunk, so old code that reads `text` still sees the caption (first line) and the
rows. A float with a caption but no tabular (an image) stays a `caption` chunk.
- `text` = caption, then one line per row, cells joined by ` | `. This is what quote checks and prompts use.
- `table.header` / `table.rows`: rows of cells `{text, bold?, underline?, mark?, span?}`. `text` is macro-stripped (`$\pm$` is
  `±`, `$\times$` is `×`, `\checkmark` is `✓`); a trailing footnote mark (`$^\dagger$`, `\tnote{a}`) moves to `mark`.
  `\multicolumn` and `\multirow` are expanded into the grid: the copies carry `span: "col"` (blank in the rendering) or
  `span: "row"` (shown). Every row has the same number of cells.
- The header is the rows before the first `\midrule` or `\hline` after row 0 (a `\cmidrule` does not end it); without rules, the
  leading rows without numbers; a first row that is mostly numbers is data, not a header (key/value tables).
  `table.columns` = the header cells of each column joined by ` / `.
- A table quote is valid when it sits inside the caption or inside ONE row.
- Not parsed: tables built from macros the parser cannot see through, `tabu`, `tblr`, tables pasted as images.

**Roles.** `role` is set on every chunk from the headings, deterministically (`src/papers/latex/role.rs`, rule table in code with
tests): `abstract intro related architecture data training infra eval ablation safety limitations conclusion references other`;
inside an appendix `appendix-<role>` (plain `appendix` when the heading says nothing). A rule is a list of keywords matched
as word prefixes of the heading; rules are tried in order (references, limitations, safety, ablation, eval, infra, data,
training, architecture, related, intro, conclusion). A subsection whose heading matches nothing keeps its parent's role.
A table or figure caption that names a role of its own (hyperparameters, ablation, GPU hours, results) overrides the section.
Check what a paper got with `python3 -I -c 'import json,collections;d=json.load(open("parsed/doc.json"));print(collections.Counter(c["role"] for c in d["chunks"]))'`.

## Extract facts (pipeline stage `extract`, #/stage/extract)
`scripts/extract_facts.sh` runs the passes on the parsed papers of (a) registry model tech reports (`model_papers` role tech_report/introduces): specs, data, evals; (b) dataset papers: data; (c) papers that introduce a benchmark: evals. `zoo paper load` then turns verified items into catalogue rows, always as source `paper`, never overwriting another source: specs and `knowledge_cutoff` into `field_provenance` (`model_params` / `models`), training datasets into `field_provenance(models, training_dataset)` plus a `model_datasets` row only when the model has none for that dataset and role (marked in `raw_value`, removed on the next load), dataset composition into `dataset_components` (source paper), scores into `eval_results` (`source_id` paper, `paper_id`, `paper_anchor`, quote in `notes`). Models, datasets and benchmarks are matched by exact normalised name or alias; a fact with no model name applies to all own models of the paper (data pass only). Precision audit: `scripts/extract_audit_sample.py`, verdicts in `tests/audit/extract_audit.json`; coverage before: `tests/audit/extract_coverage_before.json`.

## Extraction passes (`zoo paper extract --pass ...`)
One LLM request per paper was too much: `deepseek-v4.1-flash` spends most of its output on reasoning, so a full paper overflowed
and unrelated tasks competed. Now each pass is independent:

| Pass | Reads (role, kind) | Output array |
|---|---|---|
| `ideas` | abstract, intro, architecture (not appendix); abstract, para, caption | `ideas`, `findings`, `entities` |
| `specs` | abstract, intro, architecture, training, infra (also in appendices); para, caption, table | `facts` |
| `data` | abstract, data, training; para, caption, table (appendix data: tables only) | `datasets` |
| `evals` | tables in eval, ablation, safety, training, other sections | `results` |

- **File**: `extract/<pass>.<model>.<hash>.json`. `<hash>` covers the pass's static prompt, schema revision and (specs) the rule
  version. The spec key list is read from `param_definitions` (DB copy) for the prompt but is not part of the hash: unknown
  keys come back as `other:<name>` and a longer catalogue does not re-run old papers.
- **Input sha** = sha256 of exactly what the pass would send (blocks of the selected chunks, the rule line). A pass is skipped
  when its file has the same input sha and `complete: true`. A new parser version that changes nothing in the selected chunks
  re-runs nothing. A request that failed leaves `complete: false` and `errors`; the next run redoes the paper.
- **Requests**: blocks are grouped under 40,000 characters (about 11k tokens in). A bigger table is split by rows with its
  header repeated (`[T3] (table, part 2 of 5)`). `--dry-run` prints requests and sizes per pass without sending.
- **Rules first (specs)**: `latex`-independent code in `extract/rules.rs`, version `r1`. Text: "we pre-train on 36T tokens"
  (needs a train verb, a preposition and a first-person or "the model" subject, and at least 100M tokens), "supports 119
  languages", "context length of 128K" (K and M are binary). Tables: hyperparameter tables with a row per parameter and a column
  per model, or a row per model and a column per parameter (labels mapped through an alias table to `param_definitions` keys,
  else `other:<name>`). A table the rules read to 60 percent or more is removed from the LLM input; the facts found are
  listed in its prompt so it does not repeat them. `--rules-only` runs only this part, free, and marks the file incomplete.
- **Every item** keeps `anchor` and a verbatim `quote`, checked by `verify_quote`; a table fact's quote must be inside one row
  (rule facts quote the whole row). An item whose quote is not in its anchor but in another sent chunk gets the anchor
  fixed (`anchor_fixed`); otherwise `verified: false`. Unverified items stay in the file and are never loaded.

File format (all passes):
```json
{"paper": "2506.00338", "pass": "specs", "version": "deepseek-v4.1-flash.daf9626e", "model": "deepseek-v4.1-flash",
 "input_sha": "...", "doc_input_sha": "...", "doc_version": "latex-4", "complete": true, "run_at_unix": 1764300000,
 "chunks_selected": 29, "tables_covered_by_rules": 0, "request_count": 1, "requests": [{"chunks":..,"chars":..,"session":..,"usage":..}],
 "errors": [], "usage": {"prompt_tokens": 7293, "completion_tokens": 12407, "list_cost": 0.0085},
 "stats": {"items": 32, "verified": 32, "anchor_fixed": 0, "rule_items": 1},
 "facts": [{"model": "OWSM v4", "key": "optimizer", "value": "AdamW", "unit": "", "stage": "pretrain",
            "anchor": "s2.2p2", "quote": "We use the AdamW optimizer with a batch size of 320", "verified": true},
           {"model": null, "key": "languages", "value": 75, "unit": "count", "stage": "", "anchor": "abstract",
            "quote": "across 75 languages", "source": "rule", "rule": "text_languages", "verified": true}]}
```
`data`: `datasets: [{dataset, model, stage, role (trains_on|introduces|filtered_from), share, tokens, note, anchor, quote}]`.
`evals`: `results: [{model, benchmark, setting, score, unit, anchor, quote}]`. `ideas`: unchanged (`ideas`, `findings`, `entities`).

**Spec keys.** `param_definitions` keys when one fits (`hidden_size`, `num_layers`, `params_total`, ...), plus `training_tokens`,
`languages`, `tokenizer`, `vocab_size`, `context_length`, `batch_size_tokens`, `lr_schedule`, `optimizer`, `hardware`, `gpu_hours`,
`carbon_kgco2e`, `knowledge_cutoff`; anything else is `other:<snake_name>`. Data mix shares live in the `data` pass.

**Loading specs** (`zoo paper load`, `src/papers/specs_load.rs`): every `extract/*.json` becomes an `extractions` row; the
newest `specs` file's verified facts become `field_provenance` rows: `entity='model_params'`, `entity_id` = the model, `field` =
key as extracted, `value` JSON, `method='paper'`, `source_id` = source `paper`, `confidence` 0.9 (verified table rule), 0.8
(verified LLM fact), 0.7 (verified text rule), `is_selected=0` always, `raw_value` = `{paper, anchor, quote, stage, unit, model,
source, rule, pass_version}`. The model is resolved among the models linked to the paper (role other than `references` when
the paper has any): a fact without a model name needs exactly one candidate; a name matches by size token (`22B`) or by
containment of the normalised names, and only when exactly one candidate matches. Unresolved facts are counted and not loaded.
All `method='paper'` rows are deleted and rebuilt on every load. Choosing which source's value is selected is the selection
rule's job, not the loader's.

## Schema (`sql/schema_papers.sql`, applied by `zoo init`)
The existing `papers`, `model_papers` and `dataset_papers` tables stay as they are, because Python scripts write
them. `zoo paper load` mirrors them into `paper_links`.

```sql
ALTER TABLE papers ADD COLUMN kind TEXT;            -- tech_report|benchmark|dataset|method|survey|system_card|position|blog
ALTER TABLE papers ADD COLUMN abstract TEXT;
ALTER TABLE papers ADD COLUMN published TEXT;
ALTER TABLE papers ADD COLUMN updated TEXT;
ALTER TABLE papers ADD COLUMN latest_version INTEGER;
ALTER TABLE papers ADD COLUMN primary_category TEXT;
ALTER TABLE papers ADD COLUMN categories TEXT;      -- JSON array
ALTER TABLE papers ADD COLUMN license TEXT;
ALTER TABLE papers ADD COLUMN fetch_tier TEXT;      -- linked|ref_meta|count_only
ALTER TABLE papers ADD COLUMN hf_upvotes INTEGER;
ALTER TABLE papers ADD COLUMN hf_summary TEXT;      -- HF ai_summary (machine-written, labelled as such)

CREATE TABLE paper_ids (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  scheme TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scheme, value));   -- arxiv|doi|s2|openalex|acl|url

CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL, hf_user TEXT, orcid TEXT);
CREATE TABLE paper_authors (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  author_id INTEGER NOT NULL REFERENCES authors, pos INTEGER NOT NULL, affiliation_raw TEXT,
  org_id INTEGER REFERENCES orgs, PRIMARY KEY (paper_id, pos));

CREATE TABLE extractions (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  step TEXT NOT NULL, input_sha TEXT NOT NULL, version TEXT NOT NULL, file TEXT NOT NULL, run_at TEXT, tokens INTEGER,
  UNIQUE (paper_id, step, input_sha, version));                              -- step: meta|parse|ideas|tables

CREATE TABLE paper_chunks (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  anchor TEXT NOT NULL, kind TEXT, section TEXT, text TEXT NOT NULL, UNIQUE (paper_id, anchor));
CREATE VIRTUAL TABLE chunks_fts USING fts5(text, content='paper_chunks', content_rowid='id');

CREATE TABLE paper_links (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  target_kind TEXT NOT NULL,   -- model|dataset|benchmark|code_repo|hf_repo|org|url
  target_id INTEGER, target_raw TEXT,
  role TEXT NOT NULL,          -- introduces|evaluates|trains_on|uses|uses_as_judge|uses_as_simulator|baseline|code_for|data_for|mentions|references
  method TEXT NOT NULL,        -- hf_tag|hf_repos|hf_paper|latex_url|dictionary|benchmark_info|llm|manual|oss_research
  chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER,
  extraction_id INTEGER REFERENCES extractions, confidence REAL);
CREATE UNIQUE INDEX ux_plinks ON paper_links(paper_id, target_kind, coalesce(target_id, target_raw), role);
CREATE INDEX ix_plinks_target ON paper_links(target_kind, target_id);

CREATE TABLE citations (citing_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  cited_id INTEGER REFERENCES papers, cited_raw TEXT, bib_key TEXT, chunk_id INTEGER REFERENCES paper_chunks,
  UNIQUE (citing_id, bib_key, chunk_id));
CREATE INDEX ix_cit_cited ON citations(cited_id);

-- ideas (extraction phase; tables created now)
CREATE TABLE ideas (id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
  area TEXT NOT NULL,          -- arch|data|training|inference|eval|agents|alignment|theory
  kind TEXT NOT NULL,          -- method|design|metric|protocol|framing
  parent_id INTEGER REFERENCES ideas, aliases TEXT, summary TEXT,
  status TEXT NOT NULL DEFAULT 'candidate');   -- candidate|accepted|merged (accepted/merged from seeds/ideas.csv)
CREATE TABLE idea_links (id INTEGER PRIMARY KEY, idea_id INTEGER NOT NULL REFERENCES ideas,
  from_kind TEXT NOT NULL, from_id INTEGER NOT NULL,      -- paper|idea|model|dataset|benchmark
  role TEXT NOT NULL,          -- proposes|uses|improves|refutes|variant_of
  centrality TEXT, chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER,
  extraction_id INTEGER REFERENCES extractions, UNIQUE (idea_id, from_kind, from_id, role));
CREATE INDEX ix_il_from ON idea_links(from_kind, from_id);
CREATE TABLE findings (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  slug TEXT, claim TEXT NOT NULL, idea_id INTEGER REFERENCES ideas,
  effect TEXT, causal INTEGER, metric TEXT, value REAL, unit TEXT, conditions JSON, provisional INTEGER,
  chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER, extraction_id INTEGER REFERENCES extractions,
  UNIQUE (paper_id, slug));
CREATE INDEX ix_findings_idea ON findings(idea_id);

ALTER TABLE eval_results ADD COLUMN paper_id INTEGER REFERENCES papers;
ALTER TABLE eval_results ADD COLUMN paper_anchor TEXT;
ALTER TABLE eval_results ADD COLUMN scaffold TEXT;      -- claude-code|codex|openhands|...
ALTER TABLE eval_results ADD COLUMN provisional INTEGER;
CREATE INDEX ix_eval_paper ON eval_results(paper_id);
```

## Commands (`zoo paper …`)
| Command | Does | Network |
|---|---|---|
| `discover [--source S] [--since D] [--limit N] [--venue V]` | Default `--source local`: collects arXiv ids from the DB and checked-in files into `papers` + `paper_ids` (`papers`, `benchmark_info.arxiv_id`, `seeds/arch_concepts.csv`, `data/research/**`, `data/oss_research/*.json`), no network. Other sources: see "Discovery sources". | local: none |
| `fetch [--bulk] [--limit N] [--dry-run] [--hf-workers N] [--min-score S] [ids]` | Writes metadata to `library/` (arXiv batch, HF paper, HF repos), skipping what already exists, in priority order (registry links, benchmarks with results, datasets, open models first; `count_only` last), 100 papers per progress line. arXiv on one thread, HF on N threads with N requests per second at most, 429/503 back off per host (30 s to 10 min). `--bulk` also fetches source and PDF. | small / wifi |
| `counts [--limit N] [--force] [--dry-run]` | OpenAlex citation counts (total, FWCI, percentile, per year) for papers with an arXiv id: up to 100 DOIs per request (`filter=doi:10.48550/arXiv.<id>\|...`), raw responses cached in `library/_discovery/openalex-counts/`. Never-asked papers first, then the longest ago; papers asked less than 7 days ago are skipped unless `--force`; `--limit` bounds papers; `--dry-run` prints the request count, no network. `load` writes `papers.citations/fwci/cite_pct/citations_at` and `paper_citation_years`. See "Counts cache". | OpenAlex (about 106 requests per full pass; keyless use allows about 1000 a day) |
| `parse [--force] [ids]` | Turns `v1/source.tar.gz` into `parsed/doc.json` (tables, roles). Skips when `status.json` already has the same input sha and parser version (a new parser version re-parses everything); `--force` parses again. | none |
| `extract [--pass ideas,specs,data,evals\|all] [--dry-run] [--rules-only] [--limit N] ids` | Extraction passes into `extract/<pass>.<ver>.json` (default pass `ideas`). Claude Haiku through `claude -p` on the subscription (API key variables removed from the child env); 16 worker threads, gate 4 -> 8 -> 16 after clean streaks, pause and back to 4 on a rate limit; throughput per level appended to `library/_extract_runs.jsonl` (`scripts/extract_obs.py` records it in obs). Needs ids: an empty list means every parsed paper. See "Extraction passes" and "Extract facts". | LLM |
| `load` | Loads `library/` + `seeds/` into the DB, idempotently: metadata, authors, `paper_ids`, chunks + FTS, `paper_links` (HF repos, LaTeX URLs, the model/dataset_papers mirror), citations resolved through `paper_ids`, `extractions` rows for every extract file and verified `specs` facts as `field_provenance` (method `paper`). Run by `build.sh`. | none |
| `report` | Coverage: entities without papers, papers without metadata, unresolved links, and per extraction pass the papers, items, verified items, rule items, tokens and cost of the newest file per paper. | none |

## Discovery sources (`zoo paper discover --source ...`)
Every source writes its raw responses to `library/_discovery/<source>/<parameters>.<ext>` (one file per request) and skips a
request whose file exists, so nothing is fetched twice and a rebuilt DB is refilled from the files without network.
Open windows are asked again (hf-daily: today; arxiv: the last 4 days; openalex-venues: the current year). Found works go
into `papers` + `paper_ids` and `paper_sources(paper_id, source, first_seen, detail)`. A work is matched on **any** shared id
(arxiv, doi, openalex, openreview, acl); rows that turn out to be one work are merged. Papers without an arXiv id have
`arxiv_id` NULL. Bulk-discovered papers get `fetch_tier = 'count_only'`, or `linked` when they already link to a registry
entity. Rate limits: arXiv 3 s, HF 1 s, OpenAlex 0.25 s between requests. OpenAlex gets `mailto` only from `OPENALEX_MAILTO`
and `api_key` only from `OPENALEX_API_KEY` (keyless use now shares a small daily budget per IP; never hardcode either).

| Source | Finds | Request | Default window | Scale |
|---|---|---|---|---|
| `local` | ids in DB and checked-in files | none | all | 2.6k ids |
| `hf-daily` | HF daily papers: title, abstract, upvotes, comments, GitHub repo | `api/daily_papers?date=D&limit=100` (the default page of 50 truncates) | `--since` or 30 days | about 60 papers, 130-360 KB per weekday |
| `arxiv` | new submissions in cs.AI cs.LG cs.CL cs.CV stat.ML cs.NE cs.IR cs.RO cs.MA, with full metadata (also written to `meta/arxiv.xml`, so `fetch` does not ask again) | `api/query` `submittedDate:[D0000 TO D2359]`, 500 per page | `--since` or 7 days | about 600 per weekday, 1.4 MB per day |
| `openalex-refs` | references and first 200 citing works of `linked` papers, Computer Science only; citation rows (`bib_key 'openalex'`) | work by arXiv DOI, `filter=openalex:W..`, `filter=cites:W..` | `--limit N` papers per run | about 120 new papers and 130 KB per seed paper |
| `openalex-venues` | works of the venues in `seeds/paper_venues.csv` (NeurIPS, ICML, ICLR, ACL, EMNLP, NAACL, CVPR, AAAI; COLM is not an OpenAlex source), also those not on arXiv | `works?filter=primary_location.source.id:S..,publication_year:Y`, cursor | current year (`--since`) | 1.4 KB per work; a venue-year is 2-6k works |
| `hf-cards` | arXiv ids in text already in the DB (dataset cards, descriptions, source URLs, raw HF payloads) | none | all | one scan |
| OpenAlex counts | citation counts per paper (`zoo paper counts`, not a discovery source: finds no papers) | `works?filter=doi:<arXiv DOIs, 100 per request>&select=...` | papers never asked or asked over 7 days ago | about 12 KB per 3 papers, 106 requests for 10.5k papers |
| Semantic Scholar | | needs an API key | | pending owner (key) |
| `kaggle-arxiv` | arXiv bulk metadata (Kaggle dump), every `cs.*` paper plus `stat.ML`: title, abstract, first/latest version date, version count, categories, DOI. No authors (not imported). Existing papers only get empty fields filled and keep their tier; new rows are `count_only`; `paper_sources` source `kaggle-arxiv`. Abstracts and titles go into `papers_fts` (FTS5, external content `papers`); an index on `lower(papers.doi)` keeps DOI matching fast | the local `library/_discovery/kaggle-arxiv/*.zip` (1.9 GB, downloaded 2026-11-29), streamed with `unzip -p`, never unpacked | all | 1,072,847 papers in 90 s (first run: 1.06M new, 10.5k existing filled); DB 0.9 -> 3.5 GB; a re-run takes 30 s and writes nothing |
| OpenAlex snapshot | | multi-GB download | | pending owner |

Not found by any source yet: papers outside OpenAlex's computer-science field and venues without an OpenAlex source.
`update.sh` runs hf-daily (since yesterday), arxiv (the API lags the submission date by about 2 days, so the last 4 days) and
openalex-refs (`--limit 200`); venues and hf-cards are run by hand.

### Counts cache
`library/_discovery/openalex-counts/counts-<date>-<first id>-<n>.json`, one per request batch:
`{"fetched": "YYYY-MM-DD", "ids": [<requested arXiv ids>], "response": <raw OpenAlex response>}`. Works are matched to a
requested id again on every load (OpenAlex often returns the journal DOI for a merged work): by any arXiv DOI, `ids` entry
or `arxiv.org/abs|pdf/<id>` URL in `doi`, `ids`, `locations[]`; ids are compared lower case without `vN`. Unmatched works
are counted and skipped; requested ids that got no work are counted and not asked again for 7 days. The newest `fetched`
per paper wins on load. Other files (the old `counts-*.jsonl`) are ignored.

## Phases
1. **(now)** Schema, `discover`, `fetch` (metadata), `load`, LaTeX `parse`, and the missing link in `load_oss.py`.
2. Granular parsing: tables as structured chunks, section roles (`latex-2` to `latex-4`). **Done 2026-11-28.**
3. Multi-pass extraction (`ideas`, `specs`, `data`, `evals`), one model only: `deepseek-v4.1-flash` via OpenCode Go (owner
   decision 2026-11-28: no Pro tier); deterministic spec rules first; verified `specs` facts loaded as `field_provenance`
   rows. **Done for specs; `data` and `evals` write files only.** Next: load `data` into dataset links and `evals` into
   `eval_results` (with `scaffold` and `provisional`; needs model and benchmark name resolution like the specs loader), seed
   `ideas` from `seeds/arch_concepts.csv` with review through `seeds/ideas.csv`, link `dataset_quality_evals.paper` to `papers`.
   Open: store the chunk role in `paper_chunks` (schema change: owner), more rule shapes (training-compute and data-mix
   tables), a pass for `limitations`/`safety` sections.
4. Discovery from cited-by (OpenAlex) and the daily arXiv listing in `update.sh`. Paper and idea pages in the UI.
5. Optional: `sqlite-vec` embeddings for "papers like this".

Worked example: 2611.20218 (SWE-CoWork). The Sonnet extraction found 16 candidate ideas, 13 findings, 11 evaluated
models, 2 "used as" models (simulator and reviewer) and about 30 cited prior works. About 6 ideas are worth keeping.
Lessons:
- headline numbers sit in `\provisional{}`, so macros must be stripped before quote checks;
- the scaffold confounds models (Codex vs Claude Code);
- benchmark papers mostly yield `eval` and `agents` ideas.

## arXiv corpus sizes (measured 2026-11-29)

Paper counts from the Kaggle dump v314 (`arxiv-metadata-oai-snapshot.json`, 3.27M records, 5.7 GB unpacked, read from the zip).
Sizes extrapolated from the 311 papers fetched with `--bulk` (registry-linked LLM papers): median 2.3 MB per PDF and 2.3 MB
per LaTeX source, mean 5.1 MB each (large tech reports). Range below = median..mean; a typical arXiv paper is nearer the median.

| Set | Papers | LaTeX source only | Source + PDF |
|---|---|---|---|
| All arXiv | 3,269,967 | ~7.5–17 TB | ~15–33 TB |
| CS (any `cs.*` category) | 1,064,163 | ~2.5–5.5 TB | ~5–11 TB |
| AI/ML (cs.AI/CL/LG/CV/NE/IR + stat.ML) | 660,408 | ~1.5–3.4 TB | ~3–7 TB |
| Linked to registry entities (`fetch_tier = linked`) | 2,528 | | ~13 GB |
| Metadata only, all arXiv | 3.27M | | 1.9 GB zip (have it) |

CS papers per year (by last version): 2019 52K, 2020 67K, 2021 76K, 2022 80K, 2023 95K, 2024 121K, 2025 152K, 2026 225K.

- Speed: arXiv web fetch is 3 s/request, 2 requests per paper, so ~6 s/paper: CS alone ~74 days, and arXiv asks bulk users
  not to crawl. The supported bulk route is the requester-pays S3 bucket (paid egress, hundreds of dollars for CS), which
  conflicts with free-only.
- Decision so far: keep the full set as metadata only; fetch bodies for linked papers and for what extraction shows it
  needs. If a full CS corpus is ever wanted: source only, convert to text, delete archives as you go (tens of GB), on an
  external drive.

## Paragraph labels and the idea graph (pilot, 2026-11-29)

Goal (owner): every chunk of a significant paper classified and linked, so ideas can be followed across papers and over time.
Scripts: `scripts/pilot/label_v2.py` (current), `scripts/pilot/label_paragraphs.py` (v1, kept for comparison). Run with mop's
classifier venv (onnxruntime, tokenizers, numpy): `~/disk/sloppylab/mop/classifiers/v2/.venv/bin/python scripts/pilot/label_v2.py <zoo> <arxiv>`.
Output `library/arxiv/<yymm>/<id>/extract/paragraphs.v2.json` (+ `.raw.json` cache of the LLM labels; `REUSE=1` re-runs only the
idea resolution, `LABEL_ONLY=1` stops after labelling, `REASONING=low` sets the labelling reasoning effort). Viewer: `#/read/<arxiv>`
(v1/v2 switch), ideas: `#/ideas`, `#/idea/<slug>`; merge decisions persist in `seeds/idea_decisions.csv`.

- **Labelling (v2)**: one section per request (<= 4000 chars); per chunk: type (fixed list), plain summary, verbatim quote, weight 0-3,
  entities (benchmarks, datasets, models, hardware), <= 3 ideas (transferable techniques / design choices / methods / findings, not
  benchmarks or numbers) with relation and quote, evidence with quote, explicit intra-paper links. Checks: first words echoed
  (alignment), quotes found verbatim (normalised), unverified ideas/evidence dropped, summary-vs-chunk embedding similarity stored.
- **Accuracy** (hand check, 20 random chunks of 2401.02954): v1 13/20 (batches of 14K chars drift between chunks and fill gaps with
  outside knowledge), v2 20/20.
- **Cost**: OpenCode Go list price for deepseek-v4.1-flash, fitted from extract files: $0.15 / 1M in, $0.60 / 1M out. v2 on
  2401.02954 (168 chunks): 174K in, 208K out = $0.15, most of the output is reasoning.
- **Reasoning effort** (`REASONING=low`): same 20 chunks 20/20 correct, 165/168 aligned, 161 quotes verified; 129K in / 116K out =
  $0.09 per paper (40% cheaper). Default for bulk runs. Top-100 estimate: 99 papers, 19.3K chunks, 8.7M chars, about $9 labelling
  with low reasoning (about $15 at default); surveys are the most expensive and add few ideas.
- **Idea resolution**: the registry (`scripts/pilot/ideas_registry.json`, seeded from `seeds/ideas.csv` + `seeds/arch_concepts.csv`)
  grows with candidates. e5-small similarity is NOT usable as a threshold (unrelated short names score 0.82-0.90); it only proposes
  the 4 nearest neighbours per new idea; an LLM judges pairs (12 per request, reasoning low): same / child_of / parent_of /
  different; "same" joins via union-find, child/parent become parent links. Grouping 135 ideas in one request fails (flash spends all
  16K output tokens reasoning); with reasoning disabled it is fast but groups unrelated ideas. Pairwise + reasoning low is the compromise.
- **Selection** of significant papers: `#/papers` (24-month citations, builder citations, young-and-fast); top-100 list built from
  those three, language-model papers only.
- **v3: concepts and claims** (`scripts/pilot/label_v3.py`, chain `scripts/pilot/v3_chain.sh`, output `paragraphs.v3.json`): concepts
  are coarse (survey-heading level; paper settings go into `variant`), findings are claims `{claim, about, vs, direction
  positive|negative|neutral|mixed, outcome, conditions, basis measured|cited|asserted, numbers, quote}`; about/vs resolve through the
  same registry machinery. `py/ideas_api.py` lists claims per concept (a claim "A vs B" also appears on B, flipped) and flags
  concepts where two papers disagree. 5 pilot papers: 882 claims (98% quotes verified), 726 concepts, 48 in more than one paper.
  FineWeb's dedup collapsed into a few concepts, and global deduplication is flagged: DeepSeek LLM positive (more duplicates removed),
  FineWeb negative (worse downstream). Cost of the 5: labelling 880K in / 881K out = $0.66, matching 236K / 659K = $0.43 (pairwise
  judging is now 40% of the cost). Known gaps: synonyms left unmerged (single-dump vs individual-snapshot deduplication,
  mixture-of-experts vs mixture-of-experts-model); "disagree" also fires when the two claims measure different outcomes.

- **Measuring the linking** (`scripts/pilot/eval_linking.py`, free, no LLM): gold set `tests/ideas/gold_pairs.csv` (121 pairs from the 22 labelled
  papers: a_slug, b_slug, a_name, b_name, relation same|child_of|different, source known-failure|agent|owner, note). Rows with a_slug = b_slug are pairs
  the pipeline had merged (b_name is an alias); they are scored by name so the file survives registry rebuilds. The agent labels are a first pass:
  the 25 most uncertain are in `tests/ideas/owner_review.csv` and head the `#/ideas` queue (score 9, "gold set: owner label needed"); after the
  owner clicks, `scripts/pilot/gold_owner.py import` folds `seeds/idea_decisions.csv` into the gold file as `source=owner`. Judge decisions on the gold
  pairs are cached in `tests/ideas/judge_cache.json` (`--rejudge v3|v4`, about $0.01-0.02 each); label_v3.py now logs every pairwise decision
  to `scripts/pilot/judge_log.jsonl`. Report: (a) shortlist recall by k/floor, (b) judge precision/recall, (c) final registry merge, (d) a pipeline
  simulation (name match, else shortlist + cached judge).
  Findings on 2026-11-29 (registry of 2659 concepts): the registry merged only 43% of the gold "same" pairs (precision 0.84); e5 top-3 above 0.9
  reaches 76% of same/child partners (15% of true pairs score below 0.9; the rank is fine, median 1, the floor is what loses them); the judge
  says "same" for 61% of them and often "parent_of" for qualifier differences ("sandboxed code execution" vs "... for agents"); it over-merges
  metric variants ("pass@1" with "complete task pass rate"). A stricter judge prompt (v4) lowered recall without removing those errors, so it was not adopted.
  Changes in label_v3.py: order-free, plural-free, stop/generic-word-free name match key (`match_key`), shortlist k=4 floor 0.85 plus lexical
  neighbours (name word Jaccard >= 0.5). Offline simulation on gold: link recall 76% -> 93%, child links 13 -> 22 of 25, same precision/recall
  0.88/0.57 -> 0.89/0.63, at 2.3 -> 4.9 judged pairs per concept (judge cost about doubles). The existing registry is NOT re-resolved; a merge
  pass over its concepts would be about 7K pairs, roughly $1.3 via OpenCode Go. "Papers disagree" now needs the same counterpart AND the same outcome
  (stemmed outcome words overlap >= 50% or one contains the other): 49 flagged concepts -> 6 on the current 22 papers.

## Idea importance (`py/ideas_api.py`, shown on `#/ideas`)
`importance = evidence + citations + contested + mentions`. Evidence: per paper the strongest claim basis (measured 1, asserted .4, cited .2, mention-only .1), summed over papers.
Citations: 0.25 * sum of log1p(citations) over the idea's papers (`papers.citations`). Contested: +1.5 if papers disagree. Mentions: 0.5 * log1p(mentions).
Papers for/against and outcome balance are reported, not scored. Adoption by models is omitted: no concept-to-model mapping exists for ideas.

## Search (`/api/paper-search?q=`, `?mode=word` forces words only)
Three methods over the 1.07M papers, all in `py/papers_api.py`:
- **word**: FTS5 `papers_fts` (title+abstract, bm25 title weight 8), crude stem + prefix, all words required.
- **semantic**: `py/search_sem.py` + `py/search_models.py` (model table: path, pooling, prefixes, pgvector table). Live model: **BAAI/bge-small-en-v1.5** (fp32 ONNX in
  `~/backups/loppylab/models`, CLS pooling, query prefix "Represent this sentence for searching relevant passages: ", 384 dims, `"title. abstract"` first 256 tokens, int8 x300,
  halfvec in `paper_vec_bge_small`, HNSW cosine). It replaced multilingual-e5-small (`paper_vec`, scores compressed 0.80-0.89). Needs numpy, so `py/serve.py` (system python, no numpy)
  talks to one long-lived worker `py/search_worker.py` in mop's venv via `py/search_client.py`. No index, no venv or a dead worker: the route answers with words only.
- **expansion** (`py/search_expand.py`): one Claude Haiku call per short query through the `claude -p` CLI on the subscription (env without ANTHROPIC_API_KEY; about 8 s), cached by query in
  `data/search_index/expand.jsonl`. It yields 2-3 abstract-like descriptions (their embeddings are added to the query vector) and 4-8 title phrases/synonyms (an extra FTS list, weight `ZOO_PHRASE_W` 0.5).
  Too slow for the request path: an uncached query is searched plain and expanded in a background thread, so the next identical query is expanded. `ZOO_EXPAND=0` turns it off.
- **hybrid** (default): weighted reciprocal rank fusion, meaning list weight 1, word list 0.5 (`ZOO_WORD_W`); duplicate rows of one paper are merged by title;
  a query equal to a whole title, or a bare arXiv id, puts that paper first.

Index: `ZOO_SEARCH_MODEL=bge-small scripts/search_embed.py run priority|all` (resumable, chunks of 20000 in `data/search_index/<model>/` -> `~/backups/loppylab/zoo/search_index`, 170 MB int8 for
439k papers; each finished chunk is loaded into pgvector by `scripts/pg_load_vectors.py <model>`; old e5-small chunks sit in `data/search_index/` itself). Order: `fetch_tier='linked'` first, then cs.CL/AI/LG/SE/IR/CV + stat.ML from 2020 (newest first), then the rest. Throughput on the M5 CPU
bge-small about 30 papers/s (e5-small int8 was 15/s: the fp32 BERT-small is faster than the int8 multilingual one): priority subset (439k) ~4 h. The HNSW table for 1.07M would be about 2 GB, so only the priority subset goes into pgvector unless the owner raises the 1.5 GB budget. `search_embed.py gold` embeds the gold papers into chunk 900 so the eval works on a half-built index.
Papers not yet embedded are found by words only.

Gold set `tests/search/gold.csv` (query, expected arXiv ids, source, note): the owner's "Digital workers" case, 19 paraphrase queries whose expected papers were
checked by title in registry.db (source=agent), 3 exact titles, 2 arXiv-id forms. Expected lists are short, so recall is a lower bound (other relevant papers can outrank them).
`scripts/eval_search.py [-v]` (mop venv) prints recall@10, recall@50, MRR per method (~40 s).

Numbers, 2026-11-29, with only 20,085 papers embedded (newest 20k + the 92 gold papers, so the candidate pool is tiny and absolute values are NOT the final ones; rerun when the index is full):

| method | R@10 | R@50 | MRR |
|---|---|---|---|
| word | 0.200 | 0.200 | 0.200 |
| semantic | 0.299 | 0.433 | 0.354 |
| hybrid | 0.299 | 0.433 | 0.353 |

Word search finds none of the 20 paraphrase queries (only the 5 exact-title / id ones count for it).

### Search bake-off (2026-11-29, `scripts/search_bakeoff.py`, recorded in obs suite `search-bakeoff`)
Corpus: the 92 gold papers + 20,000 random papers; 21 gold queries without exact-title/id ones. hyb = RRF with the word list; +x = Haiku expansion; +t = title-phrase list.

| model | dim | papers/s | sem R@10 | hyb R@10 | hyb+x R@10 | hyb+x+t R@10 / R@50 / MRR | "Digital workers" rank (hyb+x+t) |
|---|---|---|---|---|---|---|---|
| e5-small int8 (old) | 384 | 15 | .179 | .189 | .313 | .452 / .610 / .546 | 25 |
| bge-small-en-v1.5 | 384 | 32 | .265 | .285 | .507 | .605 / .883 / .717 | 6 |
gte-small, gte-base and e5-base were not finished (the first gte-small run was wrong: its tokenizer.json pads every input to 128 tokens, fixed by `no_padding()`); the base models would embed 2-3x slower.

## What's new feed (`#/new`, `scripts/daily_new.sh`)
Daily, metadata only, no LLM: `zoo paper discover --source hf-daily` and `--source arxiv` (arXiv API listing of cs.AI/LG/CL/CV/NE/IR/RO/MA + stat.ML, one
`submittedDate` window per day, from the newest `published` minus 2 days because the API lags about 2 days; 3 s between requests, no contact data sent;
raw pages cached in `library/_discovery/`), then `scripts/search_embed.py new 14` (vectors with the default model for papers that have none, chunks 910+,
loaded into pgvector), then `py/new_feed.py` (ranking). Every step runs under `py/obs.py run --step ingest`; the page `#/pipeline` shows the stage "Ingest new".
- **Score** (0-100, no citations): authors' track record 30 (builder-cited papers they wrote: `fetch_tier=linked` or tied to a model; names from `paper_authors` and the Atom of
  `library/`), HF upvotes 25 (log, saturates at 100), links 20 (code/HF repo in the abstract .4, release wording .2, a registry model or benchmark named .4), closeness to the papers of the
  30 top-importance ideas 25 (cosine, scaled within the week). Each part that fired is a chip on the page. Org track record is not scored: arXiv listings carry no affiliations.
- **Output**: `reports/new_feed.json` (read by `GET /api/new`), `reports/new_digest_<YYYY-Www>.md` (weekly digest), both gitignored. Clusters: k-means (k=10) over the top 400 vectors, named by title words.
- **Schedule**: `scripts/daily_new.sh` by hand, or daily 07:30 via launchd: `scripts/install-daily-new.sh` (not installed by default; `--remove` uninstalls). Log: `logs/daily-new-<date>.log`.


## Results with numbers (`idea_results`, 2026-11-30)
`scripts/extract_results.py` writes `extract/results.v1.json` per labelled paper: A vs baseline B, metric, benchmark, values, delta (abs and relative), direction
(better / worse / same, metric direction applied), scale, anchor, verbatim row(s). Sources: parsed tables of roles eval, ablation, training, data (Claude Haiku via the
subscription CLI only points at cells: idea, A, B, with copied names that are checked against the table; code reads the numbers) and v3 claims with a numeric value and a
named numeric baseline (both numbers must sit in the verbatim quote). Cached per paper by input sha plus code version; Haiku answers are cached in `results.v1.raw.json`.
`scripts/load_idea_results.py` loads them (schema `schema/idea_results.sql`), `py/results_api.py` serves `/api/idea-results?slug=` and `/api/idea-evidence`; the idea page has an
Evidence forest plot and the ranked list shows results, median gain and % better. `scripts/judge_results.py` = Sonnet judge of a seeded sample (obs eval suite `idea-results`).
Links to a table row: `#/read/<paper>?a=<anchor>`.

## Effects ledger (`effects`, 2026-11-30)
"Does it work?" for every change tested in an ablation table, over all parsed papers (not only labelled ones). `scripts/extract_effects.py` (Haiku points at rows/columns, names the change, code verifies numbers) -> `extract/effects.v1.json`; `scripts/consolidate_effects.py` maps change names to registry ideas or one canonical name (`library/_effects_concepts.json`); `scripts/fit_effects.py` judges whether A vs B isolates the change (fit / partial / nofit); `scripts/load_effects.py` loads table `effects` (schema/effects.sql; drops opaque A/B label pairs and signed-delta cells, applies ↓/↑ header direction). `py/effects_api.py`: `GET /api/effects` (ranked concepts: papers, results, helped/same/hurt, median gain, conflict = one paper median >= +1% and another <= -1%), `GET /api/effect?key=` (rows of one concept; key = registry slug or `c:<name>`). Pages: `#/effects`, `#/effect/<key>`, and a section on `#/idea/<slug>` (strip plot per model-size bucket, symmetric-log axis, dot = one result linking to `#/read/<paper>?a=<table anchor>`). Model size comes from the table/caption/setting text (about 20% of rows), else "unknown scale".
