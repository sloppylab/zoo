-- runs.db: our own benchmark runs. NOT rebuilt by build.sh (registry.db is). Attach registry.db for joins.
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS eval_runs (            -- one model x benchmark x configuration
  id TEXT PRIMARY KEY,                    -- e.g. 20261127-haiku55-gpqa-max
  model_slug TEXT NOT NULL,               -- registry models.slug
  benchmark TEXT NOT NULL, benchmark_version TEXT, subset_spec TEXT,
  provider TEXT NOT NULL, endpoint TEXT NOT NULL,
  requested_model TEXT NOT NULL, served_model TEXT, system_fingerprint TEXT,
  reasoning_effort TEXT, thinking_mode TEXT, temperature REAL, top_p REAL, max_tokens INTEGER,
  n_samples INTEGER, n_epochs INTEGER, concurrency INTEGER, subset_seed INTEGER,
  harness TEXT, harness_version TEXT, task_version TEXT, runner_git_sha TEXT, requirements_sha256 TEXT,
  dataset_sha256 TEXT, prompt_template_sha256 TEXT, scorer TEXT, scorer_version TEXT,
  judge_model TEXT, judge_prompt_sha256 TEXT,
  plan TEXT,                              -- payg | opencode-go | subscription | local
  hardware TEXT, hardware_count INTEGER, quantization TEXT, engine TEXT, engine_version TEXT,
  host TEXT, started_at TEXT, ended_at TEXT,
  status TEXT DEFAULT 'running',          -- running | done | degraded | aborted
  log_path TEXT, log_sha256 TEXT, notes TEXT
);

CREATE TABLE IF NOT EXISTS eval_samples (          -- one question x one repeat
  run_id TEXT REFERENCES eval_runs ON DELETE CASCADE, sample_id TEXT, epoch INTEGER,
  target TEXT, answer_raw TEXT, answer_extracted TEXT, score REAL, correct INTEGER,
  judge_verdict TEXT, judge_explanation TEXT,
  n_turns INTEGER, n_requests INTEGER, n_retries INTEGER,
  tokens_in INTEGER, tokens_cached INTEGER, tokens_cache_write INTEGER, tokens_out INTEGER, tokens_reasoning INTEGER,
  wall_ms INTEGER, working_ms INTEGER, cost_usd_reported REAL, cost_usd_list REAL,
  finish_reason TEXT, truncated INTEGER DEFAULT 0, refused INTEGER DEFAULT 0, errored INTEGER DEFAULT 0, error_text TEXT,
  PRIMARY KEY (run_id, sample_id, epoch)
);

CREATE TABLE IF NOT EXISTS eval_requests (         -- one HTTP call, from the proxy
  id INTEGER PRIMARY KEY, run_id TEXT, sample_id TEXT, epoch INTEGER, turn INTEGER, attempt INTEGER,
  role TEXT,                              -- solver | judge | fingerprint
  t_sent_ns INTEGER, t_first_byte_ns INTEGER, t_first_token_ns INTEGER, t_done_ns INTEGER,
  ttft_ms REAL, decode_ms REAL, out_tok_per_s REAL, itl_p50_ms REAL, itl_p99_ms REAL, n_chunks INTEGER,
  http_status INTEGER, finish_reason TEXT, error_type TEXT,
  tokens_in INTEGER, tokens_cached INTEGER, tokens_cache_write INTEGER, tokens_out INTEGER, tokens_reasoning INTEGER,
  context_tokens INTEGER, price_window TEXT,
  cost_usd_reported REAL, cost_usd_list REAL,
  served_model TEXT, request_id TEXT, served_by TEXT,
  ratelimit_remaining_req INTEGER, ratelimit_remaining_tok INTEGER, ratelimit_reset TEXT,
  tokens_cache_miss INTEGER, cache_write_5m INTEGER, cache_write_1h INTEGER, service_tier TEXT, inference_geo TEXT, speed TEXT,
  message_id TEXT, stop_details JSON,
  usage_json JSON,   -- full usage object as returned (every field, incl. ones we have no column for)
  meta_json JSON,    -- response metadata (id, system_fingerprint, created, container, ...)
  params_json JSON,  -- request parameters except message content (effort, thinking, temperature, max_tokens, n_messages, n_tools)
  headers JSON, raw_request_path TEXT, raw_request_sha256 TEXT, raw_response_path TEXT, raw_response_sha256 TEXT
);
CREATE INDEX IF NOT EXISTS ix_req_sample ON eval_requests(run_id, sample_id, epoch);

CREATE TABLE IF NOT EXISTS hw_samples (
  host TEXT, ts_ns INTEGER, device_index INTEGER, power_w REAL, util_pct REAL, mem_used_gb REAL, mem_bw_util_pct REAL, temp_c REAL, clock_mhz REAL,
  PRIMARY KEY (host, ts_ns, device_index));
CREATE TABLE IF NOT EXISTS quota_snapshots (plan TEXT, taken_at TEXT, window TEXT, used REAL, quota_limit REAL, unit TEXT, run_id TEXT, notes TEXT);
CREATE TABLE IF NOT EXISTS question_sets (name TEXT, sample_id TEXT, position INTEGER, dataset_sha256 TEXT, PRIMARY KEY (name, sample_id));

-- ===== derived views (computed, never stored) =====
-- per sample (collapse epochs per question for clustered SE)
CREATE VIEW IF NOT EXISTS v_run_summary AS
WITH s AS (
  SELECT run_id, count(*) n, sum(errored) errored, sum(truncated) truncated, sum(refused) refused,
         sum(CASE WHEN errored=0 THEN 1 ELSE 0 END) n_ok,
         sum(CASE WHEN errored=0 THEN coalesce(score,correct,0) ELSE 0 END) pts,
         avg(tokens_out) mean_out, avg(tokens_reasoning) mean_reason, avg(wall_ms) mean_wall_ms,
         sum(cost_usd_reported) cost_reported, sum(cost_usd_list) cost_list
  FROM eval_samples GROUP BY run_id)
SELECT r.id run_id, r.model_slug, r.benchmark, r.reasoning_effort, r.status, s.n, s.n_ok, s.errored, s.truncated, s.refused,
  1.0*s.pts/NULLIF(s.n_ok,0) AS accuracy,
  s.mean_out, s.mean_reason, s.mean_wall_ms, s.cost_reported, s.cost_list,
  s.cost_list/NULLIF(s.pts,0) AS usd_per_correct, 1.0*s.mean_out*s.n_ok/NULLIF(s.pts,0) AS tokens_per_correct
FROM eval_runs r JOIN s ON s.run_id=r.id;

-- paired outcomes for two runs on the same questions/epochs (use: WHERE a=:runA AND b=:runB)
CREATE VIEW IF NOT EXISTS v_paired AS
SELECT x.run_id a, y.run_id b, x.sample_id, x.epoch, x.correct ca, y.correct cb
FROM eval_samples x JOIN eval_samples y ON y.sample_id=x.sample_id AND y.epoch=x.epoch AND y.run_id<>x.run_id
WHERE x.errored=0 AND y.errored=0;

CREATE VIEW IF NOT EXISTS v_request_latency AS
SELECT run_id, role, count(*) n, avg(ttft_ms) ttft_mean, avg(out_tok_per_s) tps_mean, avg(itl_p50_ms) itl_p50, max(itl_p99_ms) itl_p99_max,
       sum(CASE WHEN http_status<>200 THEN 1 ELSE 0 END) non200
FROM eval_requests GROUP BY run_id, role;
