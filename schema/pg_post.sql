-- Post-load schema: indexes, views, full-text, vectors. Idempotent enough for a fresh build schema (search_path set by the caller).
-- Generated skeleton from the SQLite schema; edited by hand. FKs are in pg_fk.sql.

CREATE INDEX ix_eval_model_bench ON eval_results(model_id, benchmark_id);
CREATE INDEX ix_prov_field ON field_provenance(entity, entity_id, field);
CREATE INDEX ix_params_key ON model_params(key);
CREATE INDEX ix_pipe_model ON pipeline_steps(model_id, step_order);
CREATE INDEX ix_pipe_ds ON pipeline_steps(dataset_id, step_order);
CREATE UNIQUE INDEX ux_plinks ON paper_links(paper_id, target_kind, coalesce(target_id::text, target_raw), role);
CREATE INDEX ix_plinks_target ON paper_links(target_kind, target_id);
CREATE INDEX ix_cit_cited ON citations(cited_id);
CREATE INDEX ix_il_from ON idea_links(from_kind, from_id);
CREATE INDEX ix_findings_idea ON findings(idea_id);
CREATE INDEX ix_eval_paper ON eval_results(paper_id);
CREATE INDEX ix_modlang_lang ON model_languages(lang, evidence);
CREATE INDEX papers_doi_lower ON papers(lower(doi));

CREATE VIEW v_models_tech AS
SELECT m.id, m.slug, m.name, m.model_type, m.paradigm, m.params_total, m.params_active,
  MAX(CASE WHEN p.key='num_layers' THEN p.value_int END) AS num_layers,
  MAX(CASE WHEN p.key='hidden_size' THEN p.value_int END) AS hidden_size,
  MAX(CASE WHEN p.key='num_attention_heads' THEN p.value_int END) AS heads,
  MAX(CASE WHEN p.key='num_key_value_heads' THEN p.value_int END) AS kv_heads,
  MAX(CASE WHEN p.key='num_experts' THEN p.value_int END) AS experts,
  MAX(CASE WHEN p.key='num_shared_experts' THEN p.value_int END) AS shared_experts,
  MAX(CASE WHEN p.key='num_experts_per_tok' THEN p.value_int END) AS top_k,
  MAX(CASE WHEN p.key='max_position_embeddings' THEN p.value_int END) AS max_ctx,
  MAX(CASE WHEN p.key='vocab_size' THEN p.value_int END) AS vocab
FROM models m LEFT JOIN model_params p ON p.model_id = m.id AND p.stage = ''
GROUP BY m.id;

CREATE VIEW v_model_openness AS
WITH req AS (
  SELECT m.id mid, c.name comp, c.license_gate gate, i.status, i.osi_ok, c.ctid AS ord
  FROM models m JOIN openness_components c ON c.required_for_true_oss=1
  LEFT JOIN model_openness_items i ON i.model_id=m.id AND i.component=c.name
  WHERE COALESCE(i.status,'') <> 'na')
SELECT m.id AS model_id, m.slug,
  (SELECT count(*) FROM req r WHERE r.mid=m.id) AS n_required,
  (SELECT count(*) FROM req r WHERE r.mid=m.id AND r.status='open' AND (r.gate=0 OR COALESCE(r.osi_ok,1)=1)) AS n_open,
  (SELECT count(*) FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) AS n_closed,
  (SELECT string_agg(r.comp, ',' ORDER BY r.ord) FROM req r WHERE r.mid=m.id AND (r.status IS NULL OR r.status='unknown')) AS unchecked,
  (SELECT string_agg(r.comp, ',' ORDER BY r.ord) FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) AS blockers,
  CASE WHEN EXISTS (SELECT 1 FROM req r WHERE r.mid=m.id AND (r.status IN ('closed','partial') OR (r.status='open' AND r.gate=1 AND r.osi_ok=0))) THEN 0
       WHEN NOT EXISTS (SELECT 1 FROM req r WHERE r.mid=m.id AND (r.status IS NULL OR r.status<>'open')) THEN 1
       ELSE NULL END AS true_oss   -- 1 yes, 0 a required part is closed/partial/non-OSI software, NULL = not fully checked
FROM models m;

CREATE VIEW v_eval_clean AS SELECT e.*, b.name bench_name, b.version bench_version FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id
    WHERE e.dup_of IS NULL AND coalesce(e.qa_flag,'') NOT IN ('junk');

CREATE VIEW v_model_language_counts AS
SELECT m.id AS model_id,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='claimed'  AND l.lang!='mul') AS n_claimed,
  (SELECT max(n)               FROM model_languages l WHERE l.model_id=m.id AND l.evidence='claimed'  AND l.lang='mul')  AS claimed_n,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='trained'  AND l.lang!='mul') AS n_trained,
  (SELECT count(DISTINCT lang) FROM model_languages l WHERE l.model_id=m.id AND l.evidence='measured' AND l.lang!='mul') AS n_measured
FROM models m;

CREATE VIEW v_eval_pick AS
WITH base AS (
  SELECT
    e.id AS eval_id, e.model_id,
    -- identity: merged_into is never chained in the data (checked: 0 chains); COALESCE resolves one hop.
    COALESCE(b.merged_into, b.id) AS bench_id,
    e.subset,
    -- Effort normalisation to none|minimal|low|medium|high|xhigh|max|default. Mappings from the data:
    --   NULL, '', 'unknown', U+2014 dash, '0.99' (junk value), 'extended thinking enabled', 'thinking'  -> default
    --       (effort not stated; a bare 'thinking' is a mode, not a level, and the mode lives in variant)
    --   'no extended thinking (...)' -> none      (Anthropic no-think mode)
    --   'minimal'                    -> minimal   (own level between none and low: glm-5.2 publishes both)
    --   'thinking 1k|8k|16k|32k'     -> low|medium|high|xhigh  (Anthropic thinking budgets in tokens; rank guess, ordered by budget)
    --   none|minimal|low|medium|high|xhigh|max -> as is (case-insensitive)
    --   no effort stated but '(xHigh)' in raw_model_label -> xhigh (the only 2 rows where the label carries it)
    CASE
      WHEN lower(trim(e.reasoning_effort)) IN ('none','minimal','low','medium','high','xhigh','max') THEN lower(trim(e.reasoning_effort))
      WHEN lower(e.reasoning_effort) LIKE 'no extended thinking%' THEN 'none'
      WHEN lower(e.reasoning_effort) = 'thinking 1k' THEN 'low'
      WHEN lower(e.reasoning_effort) = 'thinking 8k' THEN 'medium'
      WHEN lower(e.reasoning_effort) = 'thinking 16k' THEN 'high'
      WHEN lower(e.reasoning_effort) = 'thinking 32k' THEN 'xhigh'
      WHEN COALESCE(trim(e.reasoning_effort),'') IN ('','unknown','thinking','extended thinking enabled','0.99',chr(8212))
           AND lower(e.raw_model_label) LIKE '%(xhigh)%' THEN 'xhigh'
      ELSE 'default'
    END AS effort,
    e.checkpoint, e.variant, e.harness, e.n_shot, e.cot, e.tools,
    e.value_pct, e.stderr, e.source_kind, e.trust_tier, e.eval_date, e.source_id,
    b.higher_is_better, b.category
  FROM eval_results e
  JOIN benchmarks b ON b.id = e.benchmark_id
  WHERE e.dup_of IS NULL AND e.mirror_of IS NULL AND e.value_pct IS NOT NULL
),
ranked AS (
  SELECT base.*,
    -- Pick rule: source_kind independent_run > leaderboard > human_preference > third_party_paper > self_reported;
    -- trust_tier A > B > C; latest eval_date (NULL last); lowest id.
    ROW_NUMBER() OVER (
      PARTITION BY model_id, bench_id, subset, effort, checkpoint, variant, harness, n_shot, cot, tools
      ORDER BY
        CASE source_kind WHEN 'independent_run' THEN 1 WHEN 'leaderboard' THEN 2 WHEN 'human_preference' THEN 3
                         WHEN 'third_party_paper' THEN 4 WHEN 'self_reported' THEN 5 ELSE 6 END,
        CASE trust_tier WHEN 'A' THEN 1 WHEN 'B' THEN 2 WHEN 'C' THEN 3 ELSE 4 END,
        eval_date IS NULL, eval_date DESC,
        eval_id
    ) AS rn
  FROM base
)
SELECT eval_id, model_id, bench_id, subset, effort, checkpoint, variant, harness, n_shot, cot, tools,
       value_pct, stderr, source_kind, trust_tier, eval_date, source_id, higher_is_better, category
FROM ranked WHERE rn = 1;

-- Full text: generated tsvector columns + GIN (replaces FTS5 papers_fts / chunks_fts; rank with ts_rank_cd).
ALTER TABLE papers ADD COLUMN tsv tsvector GENERATED ALWAYS AS (
  setweight(to_tsvector('english', coalesce(title,'')), 'A') || setweight(to_tsvector('english', coalesce(abstract,'')), 'B')) STORED;
CREATE INDEX papers_tsv ON papers USING gin (tsv);
ALTER TABLE paper_chunks ADD COLUMN tsv tsvector GENERATED ALWAYS AS (to_tsvector('english', coalesce(text,''))) STORED;
CREATE INDEX paper_chunks_tsv ON paper_chunks USING gin (tsv);

-- Fuzzy lookup on short names.
CREATE INDEX models_name_trgm ON models USING gin (name gin_trgm_ops);
CREATE INDEX models_slug_trgm ON models USING gin (slug gin_trgm_ops);
-- /api/papers cold start (py/papers_api.py _loaded): kind candidates by title substring / prefix, library lookups by lower(arxiv_id).
CREATE INDEX papers_title_trgm ON papers USING gin (title gin_trgm_ops);
CREATE INDEX papers_title_lower ON papers (lower(title) text_pattern_ops);
CREATE INDEX papers_arxiv_lower ON papers (lower(arxiv_id));

-- Other models (py/search_models.py): paper_vec_<model> + <table>_loaded are created on demand by scripts/pg_load_vectors.py <model>.
-- Meaning search: e5-small vectors (data/search_index/*.npy dequantized, loaded by scripts/pg_load_vectors.py).
CREATE TABLE IF NOT EXISTS paper_vec (paper_id bigint PRIMARY KEY, emb halfvec(384) NOT NULL);
CREATE INDEX IF NOT EXISTS paper_vec_hnsw ON paper_vec USING hnsw (emb halfvec_cosine_ops) WITH (m = 16, ef_construction = 64);
CREATE TABLE IF NOT EXISTS paper_vec_loaded (chunk text PRIMARY KEY, n bigint NOT NULL, loaded_at text DEFAULT to_char(now() at time zone 'utc','YYYY-MM-DD HH24:MI:SS'));
