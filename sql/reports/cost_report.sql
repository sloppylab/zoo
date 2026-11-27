-- Cost comparison report. sqlite3 -box registry.db < cost_report.sql
.print ''
.print '== 1. What is inside each model (params by component)'
SELECT m.name, b.component, printf('%.1fB', b.params_logical/1e9) AS params, b.dtype,
       CASE WHEN b.bytes IS NULL THEN 'n/a' ELSE printf('%.1f GB', b.bytes/1e9) END AS bytes, b.used_per_token
FROM param_breakdown b JOIN models m ON m.id=b.model_id ORDER BY m.name, b.params_logical DESC;

.print ''
.print '== 2. Architecture facts that drive inference cost'
SELECT m.name,
  printf('%.0fB', m.params_total/1e9) AS stored_params,
  printf('%.0fB', m.params_active/1e9) AS active_per_out_token,
  (SELECT value_int FROM model_params WHERE model_id=m.id AND key='num_layers') AS layers,
  (SELECT value_int FROM model_params WHERE model_id=m.id AND key='num_experts') AS experts,
  (SELECT value_int FROM model_params WHERE model_id=m.id AND key='num_shared_experts') AS shared,
  (SELECT value_int FROM model_params WHERE model_id=m.id AND key='num_experts_per_tok') AS top_k,
  printf('%.1f GB', a.total_size_bytes/1e9) AS weights_on_disk,
  coalesce((SELECT printf('%.0f B (reported)', value_real) FROM model_params WHERE model_id=m.id AND key='kv_bytes_per_token_reported'),
           (SELECT printf('%d B (calc)', value_int) FROM model_params WHERE model_id=m.id AND key='kv_cache_bytes_per_token')) AS kv_per_token,
  (SELECT printf('%.0f MB', value_int/1e6) FROM model_params WHERE model_id=m.id AND key='state_bytes_per_sequence') AS fixed_state_per_seq
FROM models m JOIN artifacts a ON a.model_id=m.id
WHERE m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b');

.print ''
.print '== 3. Memory per concurrent user at 128K context, and min GPUs just to hold weights'
WITH k AS (
  SELECT m.id, m.name, a.total_size_bytes AS wbytes,
    coalesce((SELECT value_real FROM model_params WHERE model_id=m.id AND key='kv_bytes_per_token_reported'),
             (SELECT value_int FROM model_params WHERE model_id=m.id AND key='kv_cache_bytes_per_token')) AS kvt,
    coalesce((SELECT value_int FROM model_params WHERE model_id=m.id AND key='state_bytes_per_sequence'),0) AS st
  FROM models m JOIN artifacts a ON a.model_id=m.id WHERE m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b'))
SELECT k.name, printf('%.2f GB', (k.kvt*131072 + k.st)/1e9) AS mem_per_user_128k,
  h.name AS gpu, CAST((CAST(k.wbytes/(h.memory_gb*1e9*0.9) AS INT)+1) AS INT) AS min_gpus_for_weights,
  CAST((((CAST(k.wbytes/(h.memory_gb*1e9*0.9) AS INT)+1)*h.memory_gb*1e9*0.9) - k.wbytes) / (k.kvt*131072 + k.st) AS INT) AS max_users_128k_on_that_node
FROM k, hardware h WHERE h.name IN ('H200 SXM','B200');

.print ''
.print '== 4. API cost per workload (USD), cheapest window first'
WITH pr AS (
  SELECT o.id, m.name AS model, o.provider, w.time_window,
    max(CASE WHEN p.token_kind='input' THEN p.usd_per_mtok END) AS pin,
    max(CASE WHEN p.token_kind='cached_input' THEN p.usd_per_mtok END) AS pcache,
    max(CASE WHEN p.token_kind='output' THEN p.usd_per_mtok END) AS pout
  FROM api_offerings o JOIN models m ON m.id=o.model_id
  JOIN (SELECT DISTINCT offering_id, time_window FROM api_prices) w ON w.offering_id=o.id
  JOIN api_prices p ON p.offering_id=o.id AND p.time_window=w.time_window
  GROUP BY o.id, w.time_window)
SELECT wl.name AS workload, pr.model, pr.provider, pr.time_window AS window,
  printf('$%.4f', wl.requests * (wl.input_tokens*(1-wl.cached_input_fraction)*pr.pin
        + wl.input_tokens*wl.cached_input_fraction*coalesce(pr.pcache, pr.pin)
        + wl.output_tokens*pr.pout)/1e6) AS cost,
  CASE WHEN pr.pcache IS NULL AND wl.cached_input_fraction>0 THEN 'no cache price listed: billed as input' ELSE '' END AS note
FROM workloads wl, pr
ORDER BY wl.id, wl.requests * (wl.input_tokens*(1-wl.cached_input_fraction)*pr.pin
        + wl.input_tokens*wl.cached_input_fraction*coalesce(pr.pcache, pr.pin) + wl.output_tokens*pr.pout);

.print ''
.print '== 5. Self-hosting: $ per 1M output tokens'
-- (a) measured where a benchmark exists; (b) compute-bound ceiling = GPU fp8 peak * 40% MFU / (2 * active params)
SELECT m.name, 'measured: '||im.notes AS basis, im.tokens_per_s AS tok_s_per_gpu,
  printf('$%.3f', hp.usd_per_hour/3600/im.tokens_per_s*1e6) AS usd_per_mtok_at_gpu_price
FROM inference_measurements im JOIN models m ON m.id=im.model_id
JOIN hardware h ON h.name='H200 SXM' JOIN hardware_prices hp ON hp.hardware_id=h.id
UNION ALL
SELECT m.name, 'theoretical ceiling, '||h.name||' fp8, 40% MFU', CAST(h.fp8_tflops*1e12*0.40/(2*m.params_active) AS INT),
  printf('$%.4f', hp.usd_per_hour/3600/(h.fp8_tflops*1e12*0.40/(2*m.params_active))*1e6)
FROM models m, hardware h JOIN hardware_prices hp ON hp.hardware_id=h.id
WHERE m.slug IN ('deepseek-v4.1-flash','qwen3.8-27b') AND h.name IN ('H200 SXM','B200');

.print ''
.print '== 6. Training (pretraining only, final run)'
SELECT m.name, tc.basis, printf('%.1fT', tc.training_tokens/1e12) AS tokens, printf('%.0fB', tc.params_active_used/1e9) AS N_active,
  printf('%.2e', tc.compute_flop) AS flop, printf('%.0f', tc.effective_tflops_per_gpu) AS eff_tflops_gpu,
  printf('%.2fM', tc.gpu_hours/1e6) AS h800_gpu_hours, printf('$%.1fM', tc.cost_usd/1e6) AS cost, tc.notes
FROM training_compute tc JOIN models m ON m.id=tc.model_id ORDER BY m.name, tc.cost_usd;

.print ''
.print '== 7. Data gaps (what the registry knows it does not know)'
SELECT m.name, g.missing FROM models m JOIN (
  SELECT 'deepseek-v4.1-flash' slug, 'published training FLOPs / GPU-hours / $' missing UNION ALL
  SELECT 'deepseek-v4.1-flash', 'measured throughput on any GPU' UNION ALL
  SELECT 'qwen3.8-27b', 'pretraining token count' UNION ALL
  SELECT 'qwen3.8-27b', 'training FLOPs / GPU-hours / $' UNION ALL
  SELECT 'qwen3.8-27b', 'GPU used in the published throughput benchmark' UNION ALL
  SELECT 'qwen3.8-27b', 'first-party cached-input price'
) g ON g.slug=m.slug;

.print ''
.print '== 8. Physics view: training (no dollars)'
-- energy = GPU-hours * TDP * PUE(1.2 assumed); H800 TDP 700 W
SELECT m.name, tc.basis, printf('%.2e', tc.compute_flop) AS train_flop,
  printf('%.1f', tc.compute_flop/3.2856e24) AS x_deepseek_v3,
  printf('%.2fM', tc.gpu_hours/1e6) AS h800_hours,
  printf('%.0f', tc.gpu_hours/2048/24) AS days_on_2048_gpus,
  printf('%.1f GWh', tc.gpu_hours*h.tdp_watts*1.2/1e9) AS energy,
  printf('%.0f', tc.compute_flop/tc.training_tokens/1e9) AS gflop_per_train_token
FROM training_compute tc JOIN models m ON m.id=tc.model_id JOIN hardware h ON h.id=tc.hardware_id
ORDER BY tc.compute_flop;

.print ''
.print '== 9. Physics view: inference (exact weights from tensors; roofline in derived_metrics, run physics.py)'
SELECT m.name, json_extract(d.scenario,'$.hw') hw, json_extract(d.scenario,'$.ctx') ctx, json_extract(d.scenario,'$.B') batch,
  printf('%.0f', d.value) tok_s_per_gpu,
  printf('%.3f', (SELECT value FROM derived_metrics j WHERE j.model_id=d.model_id AND j.metric='joules_per_token' AND j.scenario=d.scenario)) J_per_token,
  printf('%.4f', 1e6/(d.value*3600)) gpu_hours_per_1M_tokens
FROM derived_metrics d JOIN models m ON m.id=d.model_id
WHERE d.metric='decode_tok_s_per_gpu' AND json_extract(d.scenario,'$.B') IN (1,32,2048) AND json_extract(d.scenario,'$.hw') LIKE '%H200%'
ORDER BY ctx, m.name, batch;
