-- Contamination evidence, corpus ancestry/overlap and data-repetition evidence. Filled by scripts/load_overlap.py from
-- library/arxiv/*/*/extract/{contam,overlap,repeat}.v1.json (Haiku, verbatim-quote checked) and seeds/repeat_evidence.csv, never hand-edited.
CREATE TABLE IF NOT EXISTS contam_evidence (
  uid text NOT NULL, paper text NOT NULL, anchor text,           -- anchor in parsed/doc.json (read view #/read/<paper>?a=<anchor>)
  benchmark_label text, benchmark_id integer,                    -- null label = all evaluation sets in general
  subject_label text, subject_kind text, dataset_id integer, model_id integer,
  kind text NOT NULL,        -- decontaminated | overlap_found | clean_dirty_gap | known_contaminated | no_contamination
  value double precision, unit text, method text, quote text NOT NULL,
  check_by text, check_ok smallint, check_note text,             -- Sonnet spot check
  PRIMARY KEY (paper, uid));
CREATE INDEX IF NOT EXISTS contam_bench ON contam_evidence (benchmark_id);
CREATE INDEX IF NOT EXISTS contam_ds ON contam_evidence (dataset_id);
CREATE TABLE IF NOT EXISTS corpus_source (
  uid text NOT NULL, paper text NOT NULL, anchor text, dataset_label text NOT NULL, dataset_id integer,
  source text NOT NULL,      -- common_crawl | wikipedia | github | arxiv | stackexchange | books | other_corpus | ...
  source_name text, source_dataset_id integer, relation text, detail text, n_dumps double precision, first text, last text, quote text NOT NULL,
  PRIMARY KEY (paper, uid));
CREATE TABLE IF NOT EXISTS corpus_overlap (
  uid text NOT NULL, paper text NOT NULL, anchor text, a_label text NOT NULL, a_id integer, b_label text NOT NULL, b_id integer,
  pct double precision, what text, method text, quote text NOT NULL, PRIMARY KEY (paper, uid));
CREATE TABLE IF NOT EXISTS repeat_evidence (
  uid text NOT NULL, paper text NOT NULL, anchor text, kind text NOT NULL, epochs double precision, unique_tokens double precision, total_tokens double precision,
  data text, model_params double precision, metric text, value double precision, baseline_value double precision, effect text, claim text, quote text NOT NULL, url text,
  origin text,               -- haiku | seed
  PRIMARY KEY (paper, uid));
