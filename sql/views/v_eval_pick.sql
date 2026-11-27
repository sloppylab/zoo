-- v_eval_pick: one row per (model_id, bench_id, subset, effort, checkpoint, variant, harness, n_shot, cot, tools).
-- Spec: docs/rules/compare.md section 1. Applied after py/apply_bench_identity.py (needs benchmarks.merged_into).
DROP VIEW IF EXISTS v_eval_pick;
CREATE VIEW v_eval_pick AS
WITH base AS (
  SELECT
    e.id AS eval_id, e.model_id,
    -- identity: merged_into is never chained in the data (checked: 0 chains); COALESCE resolves one hop.
    COALESCE(b.merged_into, b.id) AS bench_id,
    e.subset,
    -- Effort normalisation to none|low|medium|high|xhigh|max|default. Mappings from the data:
    --   NULL, '', 'unknown', U+2014 dash, '0.99' (junk value), 'extended thinking enabled', 'thinking'  -> default
    --       (effort not stated; a bare 'thinking' is a mode, not a level, and the mode lives in variant)
    --   'no extended thinking (...)' -> none      (Anthropic no-think mode)
    --   'minimal'                    -> none      (below 'low'; the enum has no 'minimal'. glm-5.2 has both, pick rule decides)
    --   'thinking 1k|8k|16k|32k'     -> low|medium|high|xhigh  (Anthropic thinking budgets in tokens; rank guess, ordered by budget)
    --   none|low|medium|high|xhigh|max -> as is (case-insensitive)
    --   no effort stated but '(xHigh)' in raw_model_label -> xhigh (the only 2 rows where the label carries it)
    CASE
      WHEN lower(trim(e.reasoning_effort)) IN ('none','low','medium','high','xhigh','max') THEN lower(trim(e.reasoning_effort))
      WHEN lower(e.reasoning_effort) = 'minimal' THEN 'none'
      WHEN lower(e.reasoning_effort) LIKE 'no extended thinking%' THEN 'none'
      WHEN lower(e.reasoning_effort) = 'thinking 1k' THEN 'low'
      WHEN lower(e.reasoning_effort) = 'thinking 8k' THEN 'medium'
      WHEN lower(e.reasoning_effort) = 'thinking 16k' THEN 'high'
      WHEN lower(e.reasoning_effort) = 'thinking 32k' THEN 'xhigh'
      WHEN COALESCE(trim(e.reasoning_effort),'') IN ('','unknown','thinking','extended thinking enabled','0.99',char(8212))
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
