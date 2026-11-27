-- Benchmarks report. sqlite3 -box registry.db < bench_report.sql
.print '== 1. Coverage: where the numbers come from (tier A = independent run w/ public logs, B = independent leaderboard, C = self-reported)'
SELECT s.name AS source, s.license, e.trust_tier AS tier, m.name AS model, count(*) AS results, count(DISTINCT e.benchmark_id) AS benchmarks
FROM eval_results e JOIN sources s ON s.id=e.source_id JOIN models m ON m.id=e.model_id
WHERE m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b') GROUP BY 1,2,3,4 ORDER BY 3,1,4;

.print ''
.print '== 2. Head-to-head, same source + same benchmark (each model at its best reported setting; original checkpoints only)'
WITH best AS (
  SELECT e.*, b.name AS bench, b.version, s.name AS src,
    row_number() OVER (PARTITION BY e.model_id, e.benchmark_id, coalesce(e.subset,''), e.source_id, coalesce(e.tools,0) ORDER BY e.value DESC) AS rn
  FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN sources s ON s.id=e.source_id
  WHERE e.checkpoint IS NULL AND (e.subset IS NULL OR e.subset='overall')
)
SELECT d.bench || coalesce(' '||d.version,'') || coalesce(' ['||d.subset||']','') || CASE WHEN d.tools=1 THEN ' w/ tools' ELSE '' END AS benchmark, d.src AS source, d.trust_tier AS tier,
  CASE WHEN abs(coalesce(d.value_pct,d.value))<5 THEN printf('%.3f',d.value) ELSE printf('%.1f', coalesce(d.value_pct, d.value)) END || coalesce(' ('||d.reasoning_effort||')','') AS deepseek,
  CASE WHEN abs(coalesce(q.value_pct,q.value))<5 THEN printf('%.3f',q.value) ELSE printf('%.1f', coalesce(q.value_pct, q.value)) END || coalesce(' ('||q.reasoning_effort||')','') AS qwen,
  CASE WHEN abs(coalesce(d.value_pct,d.value))<5 THEN printf('%+.3f', d.value-q.value) ELSE printf('%+.1f', coalesce(d.value_pct, d.value) - coalesce(q.value_pct, q.value)) END AS ds_minus_qwen,
  CASE WHEN d.ci95 IS NOT NULL AND q.ci95 IS NOT NULL AND abs(d.value-q.value) <= d.ci95+q.ci95 THEN 'within CI' ELSE '' END AS sig,
  coalesce(d.rank||'/'||d.rank_of,'') AS ds_rank, coalesce(q.rank||'/'||q.rank_of,'') AS qw_rank,
  CASE WHEN coalesce(d.harness,'') <> coalesce(q.harness,'') THEN 'harness differs: '||coalesce(d.harness,'?')||' vs '||coalesce(q.harness,'?') ELSE '' END AS caveat
FROM best d JOIN best q ON q.benchmark_id=d.benchmark_id AND coalesce(q.subset,'')=coalesce(d.subset,'') AND q.source_id=d.source_id
  AND coalesce(q.tools,0)=coalesce(d.tools,0)
WHERE d.rn=1 AND q.rn=1
  AND d.model_id=(SELECT id FROM models WHERE slug='deepseek-v4.1-flash') AND q.model_id=(SELECT id FROM models WHERE slug='qwen3.8-27b')
ORDER BY d.trust_tier, d.src, benchmark;

.print ''
.print '== 3. Reasoning effort vs score vs tokens (Epoch, same benchmark): capability is bought with tokens'
SELECT b.name AS benchmark, m.name AS model, coalesce(e.checkpoint,'orig') AS ckpt, e.reasoning_effort AS effort,
  printf('%.1f', e.value_pct) AS score, e.trust_tier AS tier,
  CASE WHEN e.mean_output_tokens IS NOT NULL THEN printf('%.0f', e.mean_output_tokens) ELSE '' END AS out_tokens_per_task,
  CASE WHEN e.mean_cost_usd IS NOT NULL THEN printf('$%.3f', e.mean_cost_usd) ELSE '' END AS cost_per_task
FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN models m ON m.id=e.model_id JOIN sources s ON s.id=e.source_id
WHERE s.name='epoch_benchmarks' AND m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b')
  AND e.benchmark_id IN (SELECT benchmark_id FROM eval_results WHERE reasoning_effort IS NOT NULL GROUP BY benchmark_id
                         HAVING count(DISTINCT model_id)=2 OR count(DISTINCT reasoning_effort)>=3)
ORDER BY b.name, m.name, ckpt, e.value_pct;

.print ''
.print '== 4. Same model, same benchmark, different sources: self-reported vs independent'
SELECT m.name AS model, b.name || coalesce(' '||b.version,'') AS benchmark, s.name AS source, e.trust_tier AS tier,
  printf('%.1f', coalesce(e.value_pct,e.value)) AS score, coalesce(e.reasoning_effort,'') AS effort, coalesce(e.harness,'') AS harness,
  coalesce(e.checkpoint,'orig') AS ckpt, substr(coalesce(e.origin,''),1,45) AS origin
FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN models m ON m.id=e.model_id JOIN sources s ON s.id=e.source_id
WHERE m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b') AND (e.subset IS NULL)
  AND (e.model_id, e.benchmark_id) IN (SELECT model_id, benchmark_id FROM eval_results GROUP BY 1,2 HAVING count(DISTINCT trust_tier) > 1)
ORDER BY m.name, benchmark, e.trust_tier, e.value DESC;

.print ''
.print '== 5. Human preference (LMArena, overall category; Elo-like rating with 95% CI, task score for agent arena)'
SELECT b.name AS arena, m.name AS model, coalesce(e.checkpoint,'orig') AS ckpt, coalesce(e.reasoning_effort,'') AS effort,
  CASE WHEN abs(e.value)<5 THEN printf('%.3f', e.value) ELSE printf('%.1f', e.value) END AS score,
  CASE WHEN abs(e.value)<5 THEN printf('±%.3f', e.ci95) ELSE printf('±%.1f', e.ci95) END AS ci95,
  e.rank || '/' || e.rank_of AS rank, e.n_runs AS votes_or_sessions,
  CASE WHEN e.mean_cost_usd IS NOT NULL THEN printf('$%.3f / %.0f tok', e.mean_cost_usd, e.mean_output_tokens) ELSE '' END AS per_task
FROM eval_results e JOIN benchmarks b ON b.id=e.benchmark_id JOIN models m ON m.id=e.model_id JOIN sources s ON s.id=e.source_id
WHERE s.name='lmarena' AND e.subset='overall' AND m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b')
ORDER BY b.name, e.value DESC;
