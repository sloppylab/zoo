-- Extension: datasets / pipelines. Applied after schema.sql (idempotent: IF NOT EXISTS; columns added by import_meta.py).
CREATE TABLE IF NOT EXISTS dataset_splits (
  dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE, config TEXT NOT NULL, split TEXT NOT NULL,
  num_rows INTEGER, num_bytes INTEGER, PRIMARY KEY (dataset_id, config, split));
CREATE TABLE IF NOT EXISTS dataset_features (
  dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE, config TEXT NOT NULL, name TEXT NOT NULL, dtype TEXT,
  PRIMARY KEY (dataset_id, config, name));
-- composition of a mix / what is inside: parent mix -> component (another dataset or a free-text source)
CREATE TABLE IF NOT EXISTS dataset_components (
  id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES datasets ON DELETE CASCADE,
  child_id INTEGER REFERENCES datasets, name TEXT, weight REAL, tokens INTEGER, share_pct REAL,
  note TEXT, source_id INTEGER REFERENCES sources);
CREATE TABLE IF NOT EXISTS dataset_relations (
  child_id INTEGER REFERENCES datasets ON DELETE CASCADE, parent_id INTEGER REFERENCES datasets ON DELETE CASCADE,
  relation TEXT NOT NULL,  -- derived_from|filtered_from|translation_of|subset_of|synthetic_from
  PRIMARY KEY (child_id, parent_id, relation));
CREATE TABLE IF NOT EXISTS dataset_papers (dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE, paper_id INTEGER REFERENCES papers, PRIMARY KEY (dataset_id, paper_id));
CREATE TABLE IF NOT EXISTS dataset_tags (dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE, tag TEXT, PRIMARY KEY (dataset_id, tag));
-- one dataset can be used by a benchmark (eval) -- benchmarks.hf_dataset_id already holds the id; this is the resolved link
CREATE TABLE IF NOT EXISTS benchmark_datasets (benchmark_id INTEGER REFERENCES benchmarks ON DELETE CASCADE, dataset_id INTEGER REFERENCES datasets, PRIMARY KEY (benchmark_id, dataset_id));
-- standardized pipeline vocabulary (same steps for data pipelines and training pipelines)
CREATE TABLE IF NOT EXISTS pipeline_step_types (
  name TEXT PRIMARY KEY, phase TEXT NOT NULL, description TEXT); -- phase: data|train|post|eval|serve
CREATE TABLE IF NOT EXISTS pipeline_steps (
  id INTEGER PRIMARY KEY,
  model_id INTEGER REFERENCES models ON DELETE CASCADE,       -- exactly one of model_id / dataset_id
  dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE,
  step_order INTEGER NOT NULL, step_type TEXT REFERENCES pipeline_step_types,
  tool TEXT, params JSON, input_dataset_id INTEGER REFERENCES datasets, output_dataset_id INTEGER REFERENCES datasets,
  docs_in INTEGER, docs_out INTEGER, tokens_in INTEGER, tokens_out INTEGER,
  source_id INTEGER REFERENCES sources, url TEXT, notes TEXT);
CREATE INDEX IF NOT EXISTS ix_pipe_model ON pipeline_steps(model_id, step_order);
CREATE INDEX IF NOT EXISTS ix_pipe_ds ON pipeline_steps(dataset_id, step_order);
INSERT OR IGNORE INTO pipeline_step_types VALUES
 ('crawl','data','web/common-crawl/repo collection'),('extract','data','HTML/PDF -> text'),('language_id','data','language identification'),
 ('heuristic_filter','data','rule-based quality filters'),('classifier_filter','data','model-scored quality filter'),
 ('dedup_exact','data','exact / URL / hash dedup'),('dedup_fuzzy','data','MinHash / embedding near-dup'),
 ('pii_scrub','data','PII / toxicity removal'),('decontaminate','data','remove benchmark overlap'),
 ('synthetic_gen','data','LLM-generated data'),('rewrite','data','LLM rewriting / translation'),('mix','data','source mixing / reweighting'),
 ('tokenize','data','tokenization / packing'),
 ('pretrain','train','next-token pretraining'),('long_context','train','context extension'),('anneal','train','LR decay on high-quality mix'),
 ('midtrain','train','mid-training / continued pretraining'),('sft','post','supervised fine-tuning'),('preference','post','DPO/RLHF/preference opt'),
 ('rlvr','post','RL with verifiable rewards (GRPO etc.)'),('distill','post','distillation from teacher'),('merge','post','weight merging'),
 ('quantize','post','quantization'),('benchmark','eval','evaluation run');

-- ===================== TRUE OSS structure (user definition 2026-11-26) =====================
-- true OSS = every component below that a model needs is open AND under an OSI-approved license (or public domain / CC0 / CC-BY for data).
-- Code repositories: training framework, data pipeline, eval harness, tokenizer trainer, inference ...
CREATE TABLE IF NOT EXISTS code_repos (
  id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, name TEXT, org_id INTEGER REFERENCES organizations,
  kind TEXT,                  -- training|data_pipeline|eval|tokenizer|inference|rl|synthetic_data|utils
  license_id INTEGER REFERENCES licenses, language TEXT, framework TEXT, stars INTEGER, last_commit TEXT, notes TEXT);
-- which repo + exact commit/config reproduces which model stage or dataset
CREATE TABLE IF NOT EXISTS code_usage (
  id INTEGER PRIMARY KEY, repo_id INTEGER REFERENCES code_repos,
  model_id INTEGER REFERENCES models ON DELETE CASCADE, dataset_id INTEGER REFERENCES datasets ON DELETE CASCADE,
  stage_id INTEGER REFERENCES training_stages, step_id INTEGER REFERENCES pipeline_steps,
  commit_ref TEXT, entrypoint TEXT, config_url TEXT, role TEXT, notes TEXT);
-- intermediate checkpoints / training trajectory (needed for research reproducibility)
CREATE TABLE IF NOT EXISTS model_checkpoints (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE, stage_id INTEGER REFERENCES training_stages,
  step INTEGER, tokens_seen INTEGER, hf_revision TEXT, url TEXT, kind TEXT,   -- intermediate|final|optimizer_state|ema
  includes_optimizer INTEGER, UNIQUE(model_id, hf_revision, url));
-- training logs / curves / run configs
CREATE TABLE IF NOT EXISTS training_runs (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE, stage_id INTEGER REFERENCES training_stages,
  log_url TEXT, tracker TEXT,       -- wandb|tensorboard|mlflow|files
  config_url TEXT, hardware_id INTEGER REFERENCES hardware, n_devices INTEGER, gpu_hours REAL, wall_days REAL, seed INTEGER, notes TEXT);
-- per-component openness evidence (one row per model x component)
-- license_gate=1: component must also be under an OSI license (software/weights). Data/docs: must be PUBLICLY ACCESSIBLE with named sources;
-- upstream per-source licenses are recorded (osi_ok) but are informational, not gating.  status 'na' = not applicable (e.g. SFT data of a base model).
CREATE TABLE IF NOT EXISTS openness_components (name TEXT PRIMARY KEY, required_for_true_oss INTEGER NOT NULL, description TEXT, license_gate INTEGER NOT NULL DEFAULT 0);
INSERT OR IGNORE INTO openness_components(name,required_for_true_oss,description) VALUES
 ('weights',1,'final model weights downloadable'),('license',1,'weights license is OSI-approved (Apache-2.0, MIT, ...)'),
 ('pretrain_data',1,'full pretraining corpus (or exact public sources + build code) released'),
 ('post_train_data',1,'SFT / preference / RL data released'),
 ('data_pipeline_code',1,'filtering, dedup, synthetic-gen code released'),
 ('data_recipe',1,'mix weights, stage token budgets, thresholds documented'),
 ('train_code',1,'training framework + launch configs released'),
 ('hyperparams',1,'optimizer, LR schedule, batch, seq len published'),
 ('tokenizer',1,'tokenizer files + training recipe'),
 ('eval_code',1,'eval harness + prompts to reproduce reported scores'),
 ('tech_report',1,'paper / technical report'),
 ('intermediate_ckpts',0,'intermediate checkpoints (bonus)'),('train_logs',0,'loss curves / run logs (bonus)'),('optimizer_state',0,'optimizer states (bonus)'),
 ('contamination_report',0,'decontamination evidence (bonus)');
CREATE TABLE IF NOT EXISTS model_openness_items (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, component TEXT REFERENCES openness_components,
  status TEXT NOT NULL CHECK (status IN ('open','partial','closed','unknown','na')),
  license_id INTEGER REFERENCES licenses, osi_ok INTEGER,   -- 1 if license qualifies (OSI code / CC0,CC-BY,ODC-By data)
  url TEXT, evidence TEXT, source_id INTEGER REFERENCES sources, checked_at TEXT, notes TEXT,
  PRIMARY KEY (model_id, component));
-- verdict derived, never typed by hand
UPDATE openness_components SET license_gate=1 WHERE name IN ('weights','license','train_code','data_pipeline_code','eval_code');
UPDATE openness_components SET description='paper OR detailed blog/engineering report' WHERE name='tech_report';
UPDATE openness_components SET description='tokenizer files public (+ how it was trained or its source); its vocab license is informational' WHERE name='tokenizer';
DROP VIEW IF EXISTS v_model_openness;
CREATE VIEW v_model_openness AS
WITH req AS (
  SELECT m.id mid, c.name comp, c.license_gate gate, i.status, i.osi_ok
  FROM models m JOIN openness_components c ON c.required_for_true_oss=1
  LEFT JOIN model_openness_items i ON i.model_id=m.id AND i.component=c.name
  WHERE COALESCE(i.status,'') <> 'na')
SELECT m.id AS model_id, m.slug,
  (SELECT count(*) FROM req r WHERE r.mid=m.id) AS n_required,
  (SELECT count(*) FROM req r WHERE r.mid=m.id AND r.status='open' AND (r.gate=0 OR COALESCE(r.osi_ok,1)=1)) AS n_open,
  (SELECT count(*) FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) AS n_closed,
  (SELECT string_agg(r.comp, ',') FROM req r WHERE r.mid=m.id AND (r.status IS NULL OR r.status='unknown')) AS unchecked,
  (SELECT string_agg(r.comp, ',') FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) AS blockers,
  CASE WHEN EXISTS (SELECT 1 FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) THEN 0
       WHEN NOT EXISTS (SELECT 1 FROM req r WHERE r.mid=m.id AND (r.status IS NULL OR r.status<>'open')) THEN 1
       ELSE NULL END AS true_oss   -- 1 yes, 0 a required part is closed/partial/non-OSI software, NULL = not fully checked
FROM models m;

-- is the family still alive? (activity snapshot per family)
CREATE TABLE IF NOT EXISTS oss_family_status (family TEXT PRIMARY KEY, org TEXT, verdict TEXT, last_model_release TEXT, last_code_commit TEXT, last_data_release TEXT, evidence TEXT, checked_at TEXT);

-- families spotted but not yet researched/imported
CREATE TABLE IF NOT EXISTS oss_candidates (name TEXT PRIMARY KEY, org TEXT, verdict TEXT, evidence TEXT, checked_at TEXT);

-- external openness catalogues (other people's assessments) for cross-checking our own model_openness_items
CREATE TABLE IF NOT EXISTS ext_catalog_entries (
  source TEXT NOT NULL, name TEXT NOT NULL, maker TEXT, model_id INTEGER REFERENCES models,
  criteria JSON, url TEXT, fetched_at TEXT, PRIMARY KEY (source, name));

-- ===== Benchmark STANDARD: what it takes to run a benchmark ourselves (see BENCH_STANDARD.md) =====
-- one row per benchmark we can/want to run. `benchmarks` says what exists; `benchmark_specs` says how to run it faithfully.
CREATE TABLE IF NOT EXISTS benchmark_specs (
  benchmark_id INTEGER PRIMARY KEY REFERENCES benchmarks ON DELETE CASCADE,
  readiness TEXT NOT NULL DEFAULT 'cataloged',  -- cataloged | specced | piloted | trusted (see standard, section 2)
  harness TEXT,                  -- inspect_evals | lm-eval | helm | opencompass | custom
  task_id TEXT,                  -- e.g. inspect_evals/gpqa_diamond
  harness_version TEXT, task_version TEXT,
  n_questions INTEGER,           -- full set size; NULL unknown
  answer_format TEXT,            -- mcq | numeric | exact_match | free_text_judged | code_tests | agentic_env | preference
  scorer TEXT, judge_required INTEGER DEFAULT 0, judge_note TEXT,
  modality TEXT,                 -- text | vision | audio | video | multi
  interaction TEXT,              -- single_turn | multi_turn | tool_use | sandbox
  default_n_shot INTEGER, default_prompt_note TEXT,
  dataset_url TEXT, dataset_revision TEXT, dataset_sha256 TEXT,
  license TEXT, gated INTEGER DEFAULT 0, canary_string INTEGER DEFAULT 0,
  contamination TEXT,            -- public_static | public_dated | private_holdout | dynamic | unknown
  saturated INTEGER DEFAULT 0,   -- top models >= ~90% / near ceiling
  est_cost_usd_per_model REAL,   -- rough, from pilot
  reference_result_note TEXT,    -- published number we calibrate against (source + value)
  updated_at TEXT, notes TEXT
);

-- ===== Benchmark catalogue standardization =====
-- every external link for a benchmark: where it comes from / where it is ranked
CREATE TABLE IF NOT EXISTS benchmark_links (
  benchmark_id INTEGER REFERENCES benchmarks ON DELETE CASCADE,
  kind TEXT NOT NULL,            -- paper | dataset | repo | leaderboard | homepage | docs
  url TEXT NOT NULL, label TEXT, source_id INTEGER REFERENCES sources,
  PRIMARY KEY (benchmark_id, kind, url));
-- every way to run a benchmark (one benchmark can be runnable in several harnesses)
CREATE TABLE IF NOT EXISTS benchmark_run_methods (
  benchmark_id INTEGER REFERENCES benchmarks ON DELETE CASCADE,
  harness TEXT NOT NULL,         -- inspect_evals | lm-eval | helm | opencompass | bigbench | vendor_repo | custom
  task_id TEXT NOT NULL,         -- task / config name inside the harness
  url TEXT, config_path TEXT,
  n_shot INTEGER, metrics TEXT, output_type TEXT,   -- lm-eval: generate_until | multiple_choice | loglikelihood ...
  dataset_path TEXT, dataset_name TEXT,             -- where the harness loads data from (HF path)
  needs_judge INTEGER, needs_sandbox INTEGER, needs_gpu_local INTEGER,
  notes TEXT, source_id INTEGER REFERENCES sources,
  PRIMARY KEY (benchmark_id, harness, task_id));
-- standardized descriptive card
CREATE TABLE IF NOT EXISTS benchmark_info (
  benchmark_id INTEGER PRIMARY KEY REFERENCES benchmarks ON DELETE CASCADE,
  description TEXT, taxonomy TEXT,       -- controlled vocabulary (see BENCH_STANDARD.md section 9)
  task_types TEXT, languages TEXT, modalities TEXT,
  license TEXT, size_bucket TEXT, n_items INTEGER,
  arxiv_id TEXT, year INTEGER, org TEXT,
  hf_likes INTEGER, hf_downloads INTEGER, popularity_rank INTEGER, headline INTEGER DEFAULT 0,
  gated INTEGER, info_source TEXT, updated_at TEXT);
