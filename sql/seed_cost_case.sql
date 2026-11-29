-- Facts not present in config.json, each with a source. Run AFTER import_hf.py for both repos.
-- Values marked kind='assumption' / basis='estimated' are ours, not published by the model authors.

-- ───── hardware specs (dense peak, vendor datasheets)
INSERT OR IGNORE INTO hardware(name,vendor,memory_gb,mem_bandwidth_tbs,bf16_tflops,fp8_tflops,fp4_tflops,tdp_watts) VALUES
 ('H800 SXM','NVIDIA',80,3.35,989,1979,NULL,700),
 ('H100 SXM','NVIDIA',80,3.35,989,1979,NULL,700),
 ('H200 SXM','NVIDIA',141,4.8,989,1979,NULL,700),
 ('B200','NVIDIA',180,8.0,2250,4500,9000,1000);

-- ───── GPU-hour prices: ASSUMPTIONS, replace with real quotes
INSERT OR REPLACE INTO hardware_prices(hardware_id,provider,usd_per_hour,as_of,kind,source_url)
SELECT id,'deepseek-v3-report',2.00,'2024-12','assumption','https://arxiv.org/abs/2412.19437' FROM hardware WHERE name='H800 SXM';
INSERT OR REPLACE INTO hardware_prices(hardware_id,provider,usd_per_hour,as_of,kind)
SELECT id,'assumed-market',3.00,'2026-11','assumption' FROM hardware WHERE name='H200 SXM';
INSERT OR REPLACE INTO hardware_prices(hardware_id,provider,usd_per_hour,as_of,kind)
SELECT id,'assumed-market',4.50,'2026-11','assumption' FROM hardware WHERE name='B200';

-- ───── reported model facts
UPDATE models SET name='DeepSeek-V4.1-Flash', release_date='2026-09-10',
  knowledge_cutoff=NULL, params_active=16000000000,
  description='552B "backbone" MoE; causal encoder-decoder; CSA2 compressed sparse attention with cross-layer KV reuse'
  WHERE slug='deepseek-v4.1-flash';
UPDATE models SET name='Qwen3.8-27B', release_date='2026-08-13', params_active=27000000000,
  description='Dense 27B hybrid: 48 Gated DeltaNet + 16 gated full-attention layers; vision encoder'
  WHERE slug='qwen3.8-27b';

INSERT OR REPLACE INTO model_params(model_id,key,stage,value_int,value_real,source_id)
SELECT id,'params_active_prefill','',8000000000::bigint,NULL::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash' UNION ALL
SELECT id,'params_active_decode','',16000000000::bigint,NULL::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash' UNION ALL
SELECT id,'kv_bytes_per_token_reported','',NULL::bigint,890::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash' UNION ALL
-- tech report: 20-layer causal encoder + 20-layer decoder; consistent with tensors (layers 0-19 => 7.89B active = reported 8B prefill)
SELECT id,'encoder_layers','',20::bigint,NULL::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash';

-- Parameter accounting: built from real tensor headers by physics.py (param_breakdown)

-- ───── API prices: imported live from OpenRouter (import_benchmarks.py --sources openrouter)

-- ───── measured throughput (only what is published)
DELETE FROM inference_measurements WHERE model_id IN (SELECT id FROM models WHERE slug='qwen3.8-27b');
INSERT INTO inference_measurements(model_id,engine,hardware_id,hardware_count,batch_size,tokens_per_s,measured_at,notes)
SELECT id,'vLLM (Unsloth bench)',NULL::bigint,1,64,3048.5,'2026','BF16, total decode tok/s; GPU model not stated by source' FROM models WHERE slug='qwen3.8-27b' UNION ALL
SELECT id,'vLLM (Unsloth bench)',NULL::bigint,1,64,4407.2,'2026','NVFP4 (Blackwell), total decode tok/s; GPU model not stated' FROM models WHERE slug='qwen3.8-27b';

-- ───── reference workloads
INSERT OR REPLACE INTO workloads(name,description,input_tokens,cached_input_fraction,output_tokens,requests) VALUES
 ('1M in + 1M out','plain price comparison',1000000,0,1000000,1),
 ('chat turn','2k prompt, 500 answer',2000,0,500,1),
 ('RAG query','20k context, half cached, 800 answer',20000,0.5,800,1),
 ('coding agent session','40 calls x 60k ctx, 90% cache hits, 1.5k out each',60000,0.9,1500,40),
 ('1M chat turns / month','product at scale',2000,0.3,500,1000000);

-- ───── training compute
-- calibration: DeepSeek-V3 report: 2.664M H800 GPU-hours pretraining, 14.8T tokens, 37B active, $2/GPU-h
INSERT OR IGNORE INTO models(slug,name,model_type,is_moe,params_total,params_active,release_date,access_type)
VALUES ('deepseek-v3','DeepSeek-V3','deepseek_v3',1,671000000000,37000000000,'2024-12-26','open_weights');
DELETE FROM training_compute WHERE basis='reported' AND model_id IN (SELECT id FROM models WHERE slug='deepseek-v3');
INSERT INTO training_compute(model_id,scope,basis,method,training_tokens,params_active_used,hardware_id,gpu_hours,usd_per_gpu_hour,cost_usd,source_url,notes)
SELECT m.id,'pretrain','reported','gpu_hours*price',14.8e12,37e9,h.id,2664000,2.00,5328000,'https://arxiv.org/abs/2412.19437',
 'Report: 2.664M pretrain + 0.119M context ext + 0.005M post = 2.788M H800-h ($5.576M). Excludes research/ablations.'
FROM models m, hardware h WHERE m.slug='deepseek-v3' AND h.name='H800 SXM';
UPDATE training_compute SET compute_flop=6*params_active_used*training_tokens,
  effective_tflops_per_gpu=6*params_active_used*training_tokens/(gpu_hours*3600)/1e12
  WHERE basis='reported' AND model_id=(SELECT id FROM models WHERE slug='deepseek-v3');

-- per-model estimates: physics.py (tokens from Epoch AI Models / reports / parent model)

-- ───── latest checkpoints (separate HF repos)
-- DeepSeek-V4.1-Flash-1017: config identical to V4.1-Flash (checked), post-training update of the same base
UPDATE models SET name='DeepSeek-V4.1-Flash-1017' WHERE slug='deepseek-v4.1-flash-1017';
INSERT OR REPLACE INTO model_params(model_id,key,stage,value_int,value_real,source_id)
SELECT id,'encoder_layers','',20::bigint,NULL::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash-1017' UNION ALL
SELECT id,'kv_bytes_per_token_reported','',NULL::bigint,890::double precision,(SELECT id FROM sources WHERE name='manual') FROM models WHERE slug='deepseek-v4.1-flash-1017';
INSERT OR REPLACE INTO model_relations(child_id,parent_id,relation,details)
SELECT c.id,p.id,'finetune','{"kind":"post-training update, same pretraining","source":"HF repo DeepSeek-V4.1-Flash-1017"}'
FROM models c, models p WHERE c.slug='deepseek-v4.1-flash-1017' AND p.slug='deepseek-v4.1-flash';

-- DeepSeek-V4-Pro-0813 (V4 architecture, decoder-only, CSA ratio 4 + HCA ratio 128 layers).
-- KV/token NOT published in bytes. DeepSeek: "~10% of V3.2's KV cache at 1M context" (HF blog deepseekv4).
-- V3.2 MLA cache = 61 layers x (512 latent + 64 rope) x 2 B = 70,272 B/token  ->  ~7,027 B/token (DERIVED, +-40%)
UPDATE models SET paradigm='decoder_only', name='DeepSeek-V4-Pro-0813' WHERE slug='deepseek-v4-pro-0813';
INSERT OR REPLACE INTO model_params(model_id,key,stage,value_int,value_real,source_id)
SELECT id,'kv_bytes_per_token_reported','',NULL::bigint,7027::double precision,(SELECT id FROM sources WHERE name='calc') FROM models WHERE slug='deepseek-v4-pro-0813';
