-- Papers subsystem (docs/PAPERS.md). Applied by `zoo init` after schema_ext.sql; `zoo paper migrate` applies it to an
-- existing database (ALTERs whose column exists are skipped), so every CREATE is IF NOT EXISTS.
-- The existing `papers`, `model_papers` and `dataset_papers` tables stay as they are, because Python scripts write them.
-- `zoo paper load` mirrors them into `paper_links`.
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

CREATE TABLE IF NOT EXISTS paper_ids (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  scheme TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scheme, value));   -- arxiv|doi|s2|openalex|acl|url

CREATE TABLE IF NOT EXISTS authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL, hf_user TEXT, orcid TEXT);
-- org_id references organizations (PAPERS.md wrote `orgs`, which does not exist: with foreign keys on, any insert would fail)
CREATE TABLE IF NOT EXISTS paper_authors (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  author_id INTEGER NOT NULL REFERENCES authors, pos INTEGER NOT NULL, affiliation_raw TEXT,
  org_id INTEGER REFERENCES organizations, PRIMARY KEY (paper_id, pos));

CREATE TABLE IF NOT EXISTS extractions (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  step TEXT NOT NULL, input_sha TEXT NOT NULL, version TEXT NOT NULL, file TEXT NOT NULL, run_at TEXT, tokens INTEGER,
  UNIQUE (paper_id, step, input_sha, version));                              -- step: meta|parse|ideas|tables

CREATE TABLE IF NOT EXISTS paper_chunks (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  anchor TEXT NOT NULL, kind TEXT, section TEXT, text TEXT NOT NULL, UNIQUE (paper_id, anchor));
CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(text, content='paper_chunks', content_rowid='id');

-- Title + abstract search (external content: filled by `zoo paper discover --source kaggle-arxiv`).
CREATE VIRTUAL TABLE IF NOT EXISTS papers_fts USING fts5(title, abstract, content='papers', content_rowid='id');
CREATE INDEX IF NOT EXISTS papers_doi_lower ON papers(lower(doi));

CREATE TABLE IF NOT EXISTS paper_links (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  target_kind TEXT NOT NULL,   -- model|dataset|benchmark|code_repo|hf_repo|org|url
  target_id INTEGER, target_raw TEXT,
  role TEXT NOT NULL,          -- introduces|evaluates|trains_on|uses|uses_as_judge|uses_as_simulator|baseline|code_for|data_for|mentions|references
  method TEXT NOT NULL,        -- hf_tag|hf_repos|hf_paper|latex_url|dictionary|benchmark_info|llm|manual|oss_research
  chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER,
  extraction_id INTEGER REFERENCES extractions, confidence REAL);
CREATE UNIQUE INDEX IF NOT EXISTS ux_plinks ON paper_links(paper_id, target_kind, coalesce(target_id, target_raw), role);
CREATE INDEX IF NOT EXISTS ix_plinks_target ON paper_links(target_kind, target_id);

CREATE TABLE IF NOT EXISTS citations (citing_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  cited_id INTEGER REFERENCES papers, cited_raw TEXT, bib_key TEXT, chunk_id INTEGER REFERENCES paper_chunks,
  UNIQUE (citing_id, bib_key, chunk_id));
CREATE INDEX IF NOT EXISTS ix_cit_cited ON citations(cited_id);

-- ideas (extraction phase; tables created now)
CREATE TABLE IF NOT EXISTS ideas (id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
  area TEXT NOT NULL,          -- arch|data|training|inference|eval|agents|alignment|theory
  kind TEXT NOT NULL,          -- method|design|metric|protocol|framing
  parent_id INTEGER REFERENCES ideas, aliases TEXT, summary TEXT,
  status TEXT NOT NULL DEFAULT 'candidate');   -- candidate|accepted|merged (accepted/merged from seeds/ideas.csv)
CREATE TABLE IF NOT EXISTS idea_links (id INTEGER PRIMARY KEY, idea_id INTEGER NOT NULL REFERENCES ideas,
  from_kind TEXT NOT NULL, from_id INTEGER NOT NULL,      -- paper|idea|model|dataset|benchmark
  role TEXT NOT NULL,          -- proposes|uses|improves|refutes|variant_of
  centrality TEXT, chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER,
  extraction_id INTEGER REFERENCES extractions, UNIQUE (idea_id, from_kind, from_id, role));
CREATE INDEX IF NOT EXISTS ix_il_from ON idea_links(from_kind, from_id);
CREATE TABLE IF NOT EXISTS findings (id INTEGER PRIMARY KEY, paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  slug TEXT, claim TEXT NOT NULL, idea_id INTEGER REFERENCES ideas,
  effect TEXT, causal INTEGER, metric TEXT, value REAL, unit TEXT, conditions JSON, provisional INTEGER,
  chunk_id INTEGER REFERENCES paper_chunks, quote TEXT, verified INTEGER, extraction_id INTEGER REFERENCES extractions,
  UNIQUE (paper_id, slug));
CREATE INDEX IF NOT EXISTS ix_findings_idea ON findings(idea_id);

ALTER TABLE eval_results ADD COLUMN paper_id INTEGER REFERENCES papers;
ALTER TABLE eval_results ADD COLUMN paper_anchor TEXT;
ALTER TABLE eval_results ADD COLUMN scaffold TEXT;      -- claude-code|codex|openhands|...
ALTER TABLE eval_results ADD COLUMN provisional INTEGER;
CREATE INDEX IF NOT EXISTS ix_eval_paper ON eval_results(paper_id);

-- Where a paper was found (zoo paper discover --source ...): one row per (paper, source).
CREATE TABLE IF NOT EXISTS paper_sources (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  source TEXT NOT NULL,        -- hf-daily|arxiv|openalex-refs|openalex-venues|hf-cards
  first_seen TEXT NOT NULL,    -- YYYY-MM-DD
  detail TEXT,                 -- source-specific JSON or text (HF upvotes, arXiv categories, "ref_of:<id>", venue and year)
  PRIMARY KEY (paper_id, source));

-- Citation counts (zoo paper counts, OpenAlex works by arXiv DOI 10.48550/arXiv.<id>). papers.citations = total cited_by_count.
ALTER TABLE papers ADD COLUMN fwci REAL;               -- OpenAlex field-weighted citation impact (1.0 = field average)
ALTER TABLE papers ADD COLUMN cite_pct REAL;           -- OpenAlex citation_normalized_percentile.value (0..1)
ALTER TABLE papers ADD COLUMN citations_at TEXT;       -- YYYY-MM-DD the counts were fetched
CREATE TABLE IF NOT EXISTS paper_citation_years (paper_id INTEGER NOT NULL REFERENCES papers ON DELETE CASCADE,
  year INTEGER NOT NULL, n INTEGER NOT NULL,           -- citations received in that calendar year (OpenAlex counts_by_year)
  PRIMARY KEY (paper_id, year));
