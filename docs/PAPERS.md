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
  extract/ideas.<ver>.json  LLM idea/finding extraction (later phase)
  status.json             {"fetched": {...}, "parsed": {"input_sha":..,"version":..}, ...}
```
Non-arXiv papers go under `library/doi/<urlencoded-doi>/`. Network rules:
- Metadata fetches are small and fine on mobile data.
- Bodies are fetched only with `--bulk`.
- Requests to one host are spaced at least 3 s apart for arXiv and 1 s for HF.
- The arXiv API takes up to 100 ids per request (`id_list=`).

### `parsed/doc.json`
```json
{"version": "latex-1", "input_sha": "<sha256 of source.tar.gz>", "main_tex": "main.tex",
 "title": "...", "abstract": "...",
 "chunks": [{"anchor": "abstract", "kind": "abstract", "section": null, "text": "..."},
            {"anchor": "s3.1p2", "kind": "para", "section": "3.1 Digital employees", "text": "..."},
            {"anchor": "T2", "kind": "caption", "section": "6.1", "text": "..."}],
 "bib":  [{"key": "jimenez2024swebench", "raw": "...", "arxiv_id": "2310.06770", "doi": null, "title": "..."}],
 "cites": [{"key": "jimenez2024swebench", "anchor": "s2p1"}],
 "urls": [{"url": "https://github.com/...", "anchor": "s1p3"}]}
```
Chunk text is macro-stripped: `\provisional{49}` becomes `49`, `\emph{x}` becomes `x`, `\cite{..}` is dropped,
and user `\newcommand`s with no arguments are expanded (`\bench` becomes `SWE-CoWork`). Anchors are stable for a
given source.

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
| `discover` | Collects arXiv ids from the DB and checked-in files into `papers` + `paper_ids`. Sources: `papers`, `benchmark_info.arxiv_id`, `seeds/arch_concepts.csv`, `data/research/**`, `data/oss_research/*.json`. | none |
| `fetch [--bulk] [--limit N] [ids]` | Writes metadata to `library/` (arXiv batch, HF paper, HF repos), skipping what already exists. `--bulk` also fetches source and PDF. | small / wifi |
| `parse [ids]` | Turns `v1/source.tar.gz` into `parsed/doc.json`. Skips when `status.json` already has the same input sha and parser version. | none |
| `load` | Loads `library/` + `seeds/` into the DB, idempotently: metadata, authors, `paper_ids`, chunks + FTS, `paper_links` (HF repos, LaTeX URLs, the model/dataset_papers mirror), citations resolved through `paper_ids`. Run by `build.sh`. | none |
| `report` | Coverage: entities without papers, papers without metadata, unresolved links. | none |

## Phases
1. **(now)** Schema, `discover`, `fetch` (metadata), `load`, LaTeX `parse`, and the missing link in `load_oss.py`.
2. Idea and finding extraction. One model only: `deepseek-v4.1-flash` via OpenCode Go (owner decision 2026-11-28: no
   Pro tier). It reads the abstract plus intro for every linked paper, and the full `doc.json` for core papers. The output goes to `extract/ideas.<ver>.json`. Seed `ideas` from
   `seeds/arch_concepts.csv`, with review through `seeds/ideas.csv`.
3. Tables to `eval_results` (with `scaffold` and `provisional`). Link `dataset_quality_evals.paper` to `papers`.
4. Discovery from cited-by (OpenAlex) and the daily arXiv listing in `update.sh`. Paper and idea pages in the UI.
5. Optional: `sqlite-vec` embeddings for "papers like this".

Worked example: 2611.20218 (SWE-CoWork). The Sonnet extraction found 16 candidate ideas, 13 findings, 11 evaluated
models, 2 "used as" models (simulator and reviewer) and about 30 cited prior works. About 6 ideas are worth keeping.
Lessons:
- headline numbers sit in `\provisional{}`, so macros must be stripped before quote checks;
- the scaffold confounds models (Codex vs Claude Code);
- benchmark papers mostly yield `eval` and `agents` ideas.
