-- Natural languages (docs/LANGUAGES.md). Applied by `zoo init` after schema_papers.sql, and by py/import_languages.py to an existing
-- database, so every CREATE is IF NOT EXISTS. Code system: ISO 639-1 where one exists, else ISO 639-3; 'mul' = "multilingual,
-- languages not listed". Programming languages are not languages here. seeds/languages.csv fills `languages`.
CREATE TABLE IF NOT EXISTS languages (
  code TEXT PRIMARY KEY, name TEXT NOT NULL, iso3 TEXT, family TEXT, script TEXT, aliases TEXT);   -- aliases: '|'-separated

-- One row per piece of evidence. Three kinds, never merged:
--   claimed   what the maker says (HF model card `language` list; later model card prose and papers)
--   trained   languages of the training datasets the model used (via dataset_languages; roles pretrain..rl, not eval)
--   measured  a multilingual benchmark result (via benchmark_languages / seeds/bench_languages.csv)
CREATE TABLE IF NOT EXISTS model_languages (
  model_id INTEGER NOT NULL REFERENCES models ON DELETE CASCADE,
  lang TEXT NOT NULL,             -- languages.code, or 'mul'
  evidence TEXT NOT NULL CHECK (evidence IN ('claimed','trained','measured')),
  source TEXT NOT NULL,           -- hf_card | paper | prose | dataset | benchmark
  ref TEXT NOT NULL DEFAULT '',   -- hf repo | dataset id | benchmark name | field_provenance id
  role TEXT,                      -- trained: model_datasets.role
  value REAL,                     -- measured: score in percent (best over reasoning efforts / harnesses, see raw)
  n INTEGER,                      -- 'mul' rows: stated number of languages ("supports 119 languages")
  raw TEXT,                       -- the original token / quote / condition of the picked score
  url TEXT,                       -- where to read it
  eval_id INTEGER,                -- measured: eval_results.id of the picked row
  PRIMARY KEY (model_id, lang, evidence, source, ref));
CREATE INDEX IF NOT EXISTS ix_modlang_lang ON model_languages(lang, evidence);

-- Normalised languages of a dataset (datasets.languages is free text and stays as published).
CREATE TABLE IF NOT EXISTS dataset_languages (
  dataset_id INTEGER NOT NULL REFERENCES datasets ON DELETE CASCADE, lang TEXT NOT NULL,
  share REAL,                     -- fraction of the dataset when published (e.g. "en (~80%)")
  n INTEGER,                      -- 'mul' rows: stated number of languages
  raw TEXT,                       -- original text of datasets.languages
  source TEXT NOT NULL,           -- parsed | seed (seeds/dataset_languages.csv)
  PRIMARY KEY (dataset_id, lang));

-- Which languages a benchmark tests (seeds/bench_languages.csv; per-language subsets add their own rows from the results).
CREATE TABLE IF NOT EXISTS benchmark_languages (
  benchmark_id INTEGER NOT NULL REFERENCES benchmarks ON DELETE CASCADE, lang TEXT NOT NULL, n INTEGER, note TEXT,
  PRIMARY KEY (benchmark_id, lang));

-- Counts per model: claimed (named languages), claimed_n (the stated number when the maker only gives a count), trained, measured.
CREATE VIEW IF NOT EXISTS v_model_language_counts AS
SELECT m.id AS model_id,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='claimed'  AND l.lang!='mul') AS n_claimed,
  (SELECT max(n)               FROM model_languages l WHERE l.model_id=m.id AND l.evidence='claimed'  AND l.lang='mul')  AS claimed_n,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='trained'  AND l.lang!='mul') AS n_trained,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='measured' AND l.lang!='mul') AS n_measured
FROM models m;
