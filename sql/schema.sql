-- Model Registry — SQLite schema (MVP). Field catalog: docs/model-registry-spec.md
PRAGMA foreign_keys = ON;

-- ───────────── reference tables ─────────────
CREATE TABLE organizations (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, org_type TEXT, -- company|academia|nonprofit|government|community
  country TEXT, website TEXT, hf_org TEXT
);
CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT NOT NULL, orcid TEXT, homepage TEXT);
CREATE TABLE licenses (
  id INTEGER PRIMARY KEY, spdx_id TEXT UNIQUE, name TEXT NOT NULL, url TEXT,
  osi_approved INTEGER, commercial_use INTEGER, derivatives_allowed INTEGER, notes TEXT
);
CREATE TABLE papers (
  id INTEGER PRIMARY KEY, title TEXT NOT NULL, arxiv_id TEXT UNIQUE, doi TEXT, venue TEXT,
  year INTEGER, url TEXT, citations INTEGER
);
CREATE TABLE datasets (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, hf_id TEXT UNIQUE, url TEXT, license_id INTEGER REFERENCES licenses,
  size_tokens INTEGER, size_samples INTEGER, modality TEXT, languages TEXT, description TEXT
);
CREATE TABLE tasks (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, modality_in TEXT, modality_out TEXT);
CREATE TABLE benchmarks (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, version TEXT, subset TEXT, task_id INTEGER REFERENCES tasks,
  default_metric TEXT, higher_is_better INTEGER DEFAULT 1, url TEXT,
  category TEXT,                -- knowledge|reasoning|math|coding|agentic|multimodal|long_context|human_preference|...
  scale REAL, random_baseline REAL, score_ceiling REAL, release_date TEXT, superseded_by TEXT,
  hf_dataset_id TEXT, UNIQUE(name, version, subset)
);
-- every spelling of a benchmark seen in any source -> one canonical benchmark
CREATE TABLE benchmark_aliases (
  source_id INTEGER REFERENCES sources, alias TEXT NOT NULL, benchmark_id INTEGER REFERENCES benchmarks,
  PRIMARY KEY (source_id, alias)
);
-- every spelling of a model seen in any source -> registry model (+ checkpoint / effort parsed out)
CREATE TABLE model_aliases (
  source_id INTEGER REFERENCES sources, alias TEXT NOT NULL, model_id INTEGER REFERENCES models,
  checkpoint TEXT, reasoning_effort TEXT, variant TEXT, PRIMARY KEY (source_id, alias)
);
CREATE TABLE hardware (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, vendor TEXT,
  memory_gb REAL, mem_bandwidth_tbs REAL,
  bf16_tflops REAL, fp8_tflops REAL, fp4_tflops REAL,   -- dense peak, no sparsity
  tdp_watts REAL, source_url TEXT
);
-- Rental / ownership price of hardware over time (needed for any $ estimate)
CREATE TABLE hardware_prices (
  hardware_id INTEGER REFERENCES hardware, provider TEXT, usd_per_hour REAL NOT NULL,
  as_of TEXT, kind TEXT DEFAULT 'rental',   -- rental|spot|reserved|assumption
  source_url TEXT, PRIMARY KEY (hardware_id, provider, as_of)
);
-- Reference workloads so "cost of inference" means something concrete
CREATE TABLE workloads (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, description TEXT,
  input_tokens INTEGER, cached_input_fraction REAL DEFAULT 0, output_tokens INTEGER, requests INTEGER DEFAULT 1
);
CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, kind TEXT); -- innovation|concept|domain|era|...
CREATE TABLE sources (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, base_url TEXT, priority INTEGER NOT NULL,
  license TEXT,                 -- e.g. CC-BY-4.0; NULL = mixed / per-row
  default_trust_tier TEXT,      -- A independent run w/ public logs | B independent leaderboard | C self-reported
  cost TEXT DEFAULT 'free', notes TEXT
);
-- priority: lower wins. e.g. manual=0, file_header=10, hf_config=20, hf_card=30, epoch=40, other=90

-- ───────────── core ─────────────
CREATE TABLE model_families (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, org_id INTEGER REFERENCES organizations, description TEXT
);

CREATE TABLE models (
  id INTEGER PRIMARY KEY,
  slug TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  family_id INTEGER REFERENCES model_families,
  series TEXT, size_label TEXT,
  variant TEXT,                 -- base|instruct|chat|reasoning|code|vision|embedding|reward|guard
  revision TEXT, checkpoint_step INTEGER,
  status TEXT DEFAULT 'active', -- active|deprecated|superseded|retracted|leaked
  description TEXT,
  -- hot fields (also present in model_params; denormalized for fast filtering)
  model_type TEXT,              -- llama, qwen3_moe, deepseek_v3, bert, vit, whisper ...
  architecture_class TEXT,      -- transformer|cnn|rnn|ssm|hybrid|diffusion|gan|vae|gnn|...
  paradigm TEXT,                -- decoder_only|encoder_only|encoder_decoder|dual_encoder|diffusion_denoiser
  is_moe INTEGER, is_multimodal INTEGER,
  params_total INTEGER, params_active INTEGER,
  context_length INTEGER,
  -- release / access / governance
  release_date TEXT, weights_release_date TEXT, api_release_date TEXT,
  access_type TEXT,             -- open_weights|open_source|api_only|closed|research_only
  gated INTEGER, license_id INTEGER REFERENCES licenses,
  knowledge_cutoff TEXT,
  intended_use TEXT, out_of_scope_use TEXT, limitations TEXT,
  model_card_url TEXT, system_card_url TEXT, repo_url TEXT, demo_url TEXT,
  extra JSON,                   -- anything not yet modeled
  created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE model_orgs (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, org_id INTEGER REFERENCES organizations,
  role TEXT DEFAULT 'developer', PRIMARY KEY (model_id, org_id, role)
);
CREATE TABLE model_authors (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, person_id INTEGER REFERENCES people,
  position INTEGER, affiliation_org_id INTEGER REFERENCES organizations, PRIMARY KEY (model_id, person_id)
);
CREATE TABLE model_papers (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, paper_id INTEGER REFERENCES papers,
  role TEXT DEFAULT 'introduces', PRIMARY KEY (model_id, paper_id)  -- introduces|tech_report|evaluates|uses
);
CREATE TABLE model_tasks (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, task_id INTEGER REFERENCES tasks, PRIMARY KEY (model_id, task_id)
);
CREATE TABLE model_tags (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, tag_id INTEGER REFERENCES tags, PRIMARY KEY (model_id, tag_id)
);
-- model_languages: see sql/schema_lang.sql
CREATE TABLE external_ids (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, source_id INTEGER REFERENCES sources,
  external_id TEXT NOT NULL, url TEXT, PRIMARY KEY (source_id, external_id)
);

-- ───────────── technical parameters (EAV with a dictionary) ─────────────
-- One row per parameter KIND: this is also the educational glossary.
CREATE TABLE param_definitions (
  key TEXT PRIMARY KEY,         -- canonical: num_experts, num_key_value_heads, rope_theta ...
  section TEXT NOT NULL,        -- core|attention|position|norm|ffn|moe|ssm|vision|audio|diffusion|tokenizer|generation|training|compute|inference|quant
  value_type TEXT NOT NULL,     -- int|real|text|bool|json
  unit TEXT,                    -- count|tokens|bytes|flop|usd|kwh|...
  description TEXT,
  applies_to TEXT,              -- json list of architecture_class / paradigm
  hf_keys JSON,                 -- ["num_local_experts","num_experts","n_routed_experts"]
  gguf_keys JSON,               -- ["{a}.expert_count"]
  st_rule TEXT,                 -- name of derivation function over safetensors header
  calc_rule TEXT,               -- name of formula for computed params
  -- spec catalogue (seeds/spec_fields.csv, loaded by `zoo derive spec-fields`; docs/SPECS.md)
  spec_group TEXT,              -- identity|architecture|attention|moe|tokenizer|context|weights|multimodal|training|release|usage|api
  spec_order INTEGER,           -- position inside the group
  label TEXT,                   -- human name
  store TEXT,                   -- param | models:<column> | sql:<query with ?1 = model id>
  sources TEXT,                 -- ordered methods that may fill it: file_header|config|calc|measured|api|card|paper|manual (first wins)
  derivable TEXT,               -- how it can be derived offline, or 'no'
  spec_applies TEXT,            -- all|open|api|moe|multimodal
  needs TEXT                    -- source classes that could still fill it: config,tensors,tree,small_files,tokenizer_json,api,card,paper
);

CREATE TABLE model_params (
  model_id INTEGER REFERENCES models ON DELETE CASCADE,
  key TEXT REFERENCES param_definitions,
  stage TEXT NOT NULL DEFAULT '', -- '' or training stage / component name ('pretrain','sft','vision_encoder')
  value_int INTEGER, value_real REAL, value_text TEXT, value_json JSON,
  source_id INTEGER REFERENCES sources, is_computed INTEGER DEFAULT 0,
  PRIMARY KEY (model_id, key, stage)
);

-- Heterogeneous layer stacks (sliding vs global, dense vs MoE, attention vs Mamba)
CREATE TABLE model_layers (
  model_id INTEGER REFERENCES models ON DELETE CASCADE,
  layer_index INTEGER, stack TEXT NOT NULL DEFAULT 'decoder', -- encoder|decoder|vision|audio
  block_type TEXT,              -- attention|ssm|linear_attn|conv|cross_attn
  attention_scope TEXT,         -- global|sliding|chunked
  window INTEGER, uses_rope INTEGER,
  ffn_type TEXT,                -- dense|moe
  num_experts INTEGER, top_k INTEGER, d_ff INTEGER,
  PRIMARY KEY (model_id, stack, layer_index)
);

-- Multimodal / pipeline composition: a model built from other registry models
CREATE TABLE model_components (
  model_id INTEGER REFERENCES models ON DELETE CASCADE,
  role TEXT NOT NULL,           -- vision_encoder|audio_encoder|text_encoder|vae|projector|tokenizer|draft_model|reward_model
  component_model_id INTEGER REFERENCES models, description TEXT, config JSON,
  PRIMARY KEY (model_id, role, component_model_id)
);

-- Lineage graph
CREATE TABLE model_relations (
  child_id INTEGER REFERENCES models ON DELETE CASCADE,
  parent_id INTEGER REFERENCES models ON DELETE CASCADE,
  relation TEXT NOT NULL,       -- finetune|instruct|quantized|merge|distill|adapter|pruned|upcycled|continued_pretrain|successor
  details JSON,                 -- {"merge_method":"ties"} / {"lora_rank":16,"alpha":32}
  PRIMARY KEY (child_id, parent_id, relation)
);

-- ───────────── training ─────────────
CREATE TABLE training_stages (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  stage_order INTEGER, name TEXT,  -- pretrain|long_context|anneal|sft|dpo|rlhf|grpo|distill
  objective TEXT, tokens INTEGER, seq_len INTEGER, global_batch_tokens INTEGER, steps INTEGER,
  optimizer TEXT, lr_peak REAL, lr_min REAL, lr_schedule TEXT, warmup_steps INTEGER,
  weight_decay REAL, grad_clip REAL, precision TEXT, framework TEXT, parallelism JSON,
  teacher_model_id INTEGER REFERENCES models, reward_model_id INTEGER REFERENCES models, extra JSON
);
CREATE TABLE model_datasets (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, dataset_id INTEGER REFERENCES datasets,
  role TEXT NOT NULL,           -- pretrain|midtrain|sft|preference|rl|eval
  tokens INTEGER, weight REAL, epochs REAL, PRIMARY KEY (model_id, dataset_id, role)
);
-- Several rows per model allowed: reported figures AND our estimates, per scope
CREATE TABLE training_compute (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  scope TEXT NOT NULL,          -- pretrain|post_train|final_run_total|full_program (incl. ablations, failed runs)
  basis TEXT NOT NULL,          -- reported|estimated
  method TEXT,                  -- e.g. '6*N_active*D', 'gpu_hours*price', 'calibrated:deepseek-v3'
  training_tokens REAL, params_active_used REAL,
  compute_flop REAL, hardware_id INTEGER REFERENCES hardware, hardware_count INTEGER,
  gpu_hours REAL, effective_tflops_per_gpu REAL, wallclock_days REAL, mfu REAL,
  usd_per_gpu_hour REAL, cost_usd REAL, energy_kwh REAL, co2e_kg REAL,
  source_url TEXT, notes TEXT
);

-- ───────────── artifacts / files ─────────────
CREATE TABLE artifacts (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  format TEXT NOT NULL,         -- safetensors|gguf|onnx|pt|keras|h5|tflite|coreml|openvino|mlx|tensorrt
  dtype TEXT, quant_method TEXT, quant_bits REAL, quant_group_size INTEGER, quant_config JSON,
  gguf_file_type TEXT,          -- Q4_K_M ...
  total_size_bytes INTEGER, shard_count INTEGER, url TEXT,
  header JSON,                  -- raw metadata read from file header
  quality_delta JSON,           -- {"ppl_delta":0.05}
  fetched_at TEXT
);
CREATE TABLE artifact_files (
  artifact_id INTEGER REFERENCES artifacts ON DELETE CASCADE, path TEXT,
  size_bytes INTEGER, sha256 TEXT, PRIMARY KEY (artifact_id, path)
);
CREATE TABLE tensors (
  artifact_id INTEGER REFERENCES artifacts ON DELETE CASCADE, name TEXT,
  dtype TEXT, shape JSON, n_params INTEGER, layer_index INTEGER, component TEXT, -- attn|mlp|expert|router|norm|embed|lm_head|vision
  expert_index INTEGER, bytes INTEGER, shard TEXT,
  params_logical INTEGER,       -- unpacked: FP4-in-I8 counts x2; quant scale tensors count 0
  PRIMARY KEY (artifact_id, name)
);

-- ───────────── evaluation, runtime, access ─────────────
CREATE TABLE eval_results (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  benchmark_id INTEGER REFERENCES benchmarks, artifact_id INTEGER REFERENCES artifacts,
  subset TEXT,                  -- task / split / category inside the benchmark
  metric TEXT, value REAL,      -- as published
  value_pct REAL,               -- normalized 0-100 when the metric is a fraction/percent; NULL for Elo/ratings
  stderr REAL, ci95 REAL, n_runs INTEGER,
  rank INTEGER, rank_of INTEGER, -- position among all models in that source/benchmark/subset
  -- conditions: results are only comparable when these match
  checkpoint TEXT, variant TEXT, reasoning_effort TEXT, harness TEXT, tools INTEGER, judge TEXT,
  n_shot INTEGER, cot INTEGER, prompt_format TEXT, quantization TEXT,
  mean_output_tokens REAL, mean_cost_usd REAL,  -- token efficiency: drives real cost per task
  eval_date TEXT, source_kind TEXT, -- independent_run|leaderboard|human_preference|self_reported
  trust_tier TEXT,              -- A|B|C (see sources.default_trust_tier)
  verified INTEGER, source_id INTEGER REFERENCES sources, origin TEXT, url TEXT, log_url TEXT,
  raw_model_label TEXT, notes TEXT, contamination_flag INTEGER, raw_import_id INTEGER REFERENCES raw_imports
);
CREATE INDEX ix_eval_model_bench ON eval_results(model_id, benchmark_id);
CREATE TABLE inference_measurements (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE, artifact_id INTEGER REFERENCES artifacts,
  engine TEXT, hardware_id INTEGER REFERENCES hardware, hardware_count INTEGER, batch_size INTEGER,
  context_tokens INTEGER, tokens_per_s REAL, ttft_ms REAL, memory_gb REAL, measured_at TEXT, notes TEXT
);
CREATE TABLE api_offerings (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE, provider TEXT NOT NULL,
  api_model_id TEXT, is_first_party INTEGER DEFAULT 0, context_length INTEGER, max_output_tokens INTEGER,
  quantization TEXT, concurrency_limit INTEGER, features JSON, as_of TEXT, source_url TEXT
);
-- Real price sheets are tiered: by token kind, time window, context length
CREATE TABLE api_prices (
  offering_id INTEGER REFERENCES api_offerings ON DELETE CASCADE,
  token_kind TEXT NOT NULL,     -- input|cached_input|cache_write|output|reasoning
  time_window TEXT NOT NULL DEFAULT 'any',  -- any|peak|off_peak
  context_min INTEGER NOT NULL DEFAULT 0, context_max INTEGER,
  usd_per_mtok REAL NOT NULL,
  PRIMARY KEY (offering_id, token_kind, time_window, context_min)
);
-- Parameter accounting by component: logical params vs stored elements vs bytes
CREATE TABLE param_breakdown (
  model_id INTEGER REFERENCES models ON DELETE CASCADE,
  component TEXT NOT NULL,      -- routed_experts|shared_experts|attention|embeddings|lookup_tables|mtp|vision|norms_misc
  params_logical INTEGER,       -- unpacked count (FP4 packed in I8 counts x2)
  dtype TEXT, bytes INTEGER,
  used_per_token TEXT,          -- all|top_k|lookup_only|draft_only|images_only
  PRIMARY KEY (model_id, component)
);
CREATE TABLE popularity_snapshots (
  model_id INTEGER REFERENCES models ON DELETE CASCADE, source_id INTEGER REFERENCES sources, taken_at TEXT,
  downloads_30d INTEGER, downloads_all INTEGER, likes INTEGER, stars INTEGER, derivatives INTEGER, citations INTEGER,
  PRIMARY KEY (model_id, source_id, taken_at)
);

-- ───────────── education layer ─────────────
CREATE TABLE edu_notes (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  difficulty TEXT, significance TEXT, key_innovations TEXT, prerequisites TEXT,
  run_recipe TEXT, comparison_notes TEXT, quiz JSON
);
CREATE TABLE edu_resources (
  id INTEGER PRIMARY KEY, model_id INTEGER REFERENCES models ON DELETE CASCADE,
  kind TEXT, title TEXT, url TEXT  -- tutorial|notebook|course|video|diagram|blog
);

-- ───────────── import & provenance ─────────────
CREATE TABLE raw_imports (
  id INTEGER PRIMARY KEY, source_id INTEGER REFERENCES sources, external_id TEXT,
  payload JSON NOT NULL, payload_sha256 TEXT, fetched_at TEXT DEFAULT CURRENT_TIMESTAMP,
  UNIQUE (source_id, external_id, payload_sha256)
);
CREATE TABLE field_provenance (
  id INTEGER PRIMARY KEY,
  entity TEXT NOT NULL, entity_id INTEGER NOT NULL, field TEXT NOT NULL, -- e.g. ('model_params', 42, 'num_experts')
  value JSON, raw_value JSON, source_id INTEGER REFERENCES sources, raw_import_id INTEGER REFERENCES raw_imports,
  method TEXT,                  -- api|file_header|calc|manual
  confidence REAL, is_override INTEGER DEFAULT 0, is_selected INTEGER DEFAULT 0, fetched_at TEXT
);
CREATE INDEX ix_prov_field ON field_provenance(entity, entity_id, field);
CREATE INDEX ix_params_key ON model_params(key);

-- ───────────── seed: sources + a sample of param definitions ─────────────
INSERT INTO sources (name, base_url, priority) VALUES
 ('manual', NULL, 0), ('file_header', NULL, 10), ('hf_config', 'https://huggingface.co', 20),
 ('hf_card', 'https://huggingface.co', 30), ('epoch_ai', 'https://epoch.ai/data', 40),
 ('semantic_scholar', 'https://api.semanticscholar.org', 60),
 ('github', 'https://api.github.com', 60), ('calc', NULL, 15);
INSERT INTO sources (name, base_url, priority, license, default_trust_tier, notes) VALUES
 ('epoch_benchmarks', 'https://epoch.ai/benchmarks', 25, 'CC-BY-4.0', 'A',
  'Own runs (Inspect logs public) = tier A; *_external.csv rows curated from benchmark leaderboards = tier B'),
 ('lmarena', 'https://huggingface.co/datasets/lmarena-ai/leaderboard-dataset', 26, 'CC-BY-4.0', 'B',
  'Blind pairwise human votes, Bradley-Terry ratings with CI'),
 ('openrouter', 'https://openrouter.ai/api/v1/models', 27, NULL, 'B', 'Live provider price sheets incl. peak/off-peak overrides'),
 ('hf_eval_results', 'https://huggingface.co/docs/hub/eval-results', 35, NULL, 'C',
  'Per-row source: leaderboard URL => B, model card / tech report => C; verified flag from HF');

INSERT INTO param_definitions (key, section, value_type, unit, description, hf_keys, gguf_keys, st_rule, calc_rule) VALUES
 ('hidden_size','core','int','count','Model width d_model','["hidden_size","n_embd","d_model","dim"]','["{a}.embedding_length"]','embed_shape_1',NULL),
 ('num_layers','core','int','count','Number of transformer blocks','["num_hidden_layers","n_layer","num_layers"]','["{a}.block_count"]','max_layer_index_plus_1',NULL),
 ('intermediate_size','ffn','int','count','Dense FFN width d_ff','["intermediate_size","n_inner","d_ff","ffn_dim"]','["{a}.feed_forward_length"]','mlp_up_shape_0',NULL),
 ('vocab_size','tokenizer','int','count','Vocabulary size','["vocab_size"]','["{a}.vocab_size"]','embed_shape_0',NULL),
 ('max_position_embeddings','core','int','tokens','Max context in config','["max_position_embeddings","n_positions","n_ctx"]','["{a}.context_length"]',NULL,NULL),
 ('num_attention_heads','attention','int','count','Query heads','["num_attention_heads","n_head"]','["{a}.attention.head_count"]',NULL,NULL),
 ('num_key_value_heads','attention','int','count','KV heads (GQA/MQA)','["num_key_value_heads"]','["{a}.attention.head_count_kv"]','k_proj_shape_0_div_head_dim',NULL),
 ('head_dim','attention','int','count','Per-head dimension','["head_dim"]','["{a}.attention.key_length"]',NULL,'hidden_size/num_attention_heads'),
 ('sliding_window','attention','int','tokens','Local attention window','["sliding_window"]','["{a}.attention.sliding_window"]',NULL,NULL),
 ('kv_lora_rank','attention','int','count','MLA latent KV rank','["kv_lora_rank"]','["{a}.attention.kv_lora_rank"]',NULL,NULL),
 ('rope_theta','position','real',NULL,'RoPE base frequency','["rope_theta","rope_parameters.rope_theta"]','["{a}.rope.freq_base"]',NULL,NULL),
 ('rope_scaling','position','json',NULL,'RoPE scaling config (type, factor, ...)','["rope_scaling"]','["{a}.rope.scaling.type","{a}.rope.scaling.factor"]',NULL,NULL),
 ('norm_eps','norm','real',NULL,'Norm epsilon','["rms_norm_eps","layer_norm_eps","layer_norm_epsilon"]','["{a}.attention.layer_norm_rms_epsilon","{a}.attention.layer_norm_epsilon"]',NULL,NULL),
 ('activation','ffn','text',NULL,'FFN activation','["hidden_act","activation_function","hidden_activation"]',NULL,NULL,NULL),
 ('num_experts','moe','int','count','Routed experts per MoE layer','["num_local_experts","num_experts","n_routed_experts","moe_num_experts"]','["{a}.expert_count"]','count_expert_indices',NULL),
 ('num_experts_per_tok','moe','int','count','Experts activated per token (top-k)','["num_experts_per_tok","moe_top_k"]','["{a}.expert_used_count"]',NULL,NULL),
 ('num_shared_experts','moe','int','count','Always-active shared experts','["n_shared_experts","num_shared_experts"]','["{a}.expert_shared_count"]','count_shared_expert_tensors',NULL),
 ('moe_intermediate_size','moe','int','count','d_ff of one expert','["moe_intermediate_size"]','["{a}.expert_feed_forward_length"]','expert_up_shape_0',NULL),
 ('first_k_dense_layers','moe','int','count','Leading dense layers before MoE','["first_k_dense_replace"]','["{a}.leading_dense_block_count"]','first_layer_with_experts',NULL),
 ('moe_layer_frequency','moe','int','count','MoE every N layers','["moe_layer_freq","decoder_sparse_step","interleave_moe_layer_step"]',NULL,NULL,NULL),
 ('router_scoring','moe','text',NULL,'softmax|sigmoid|...','["scoring_func"]','["{a}.expert_gating_func"]',NULL,NULL),
 ('n_expert_groups','moe','int','count','Expert groups for group-limited routing','["n_group"]','["{a}.expert_group_count"]',NULL,NULL),
 ('topk_groups','moe','int','count','Groups selected per token','["topk_group"]','["{a}.expert_group_used_count"]',NULL,NULL),
 ('load_balancing','moe','text',NULL,'aux_loss | noaux bias (aux-loss-free) | none','["topk_method"]',NULL,'has_e_score_correction_bias',NULL),
 ('router_aux_loss_coef','moe','real',NULL,'Load-balancing aux loss weight','["router_aux_loss_coef","aux_loss_alpha"]',NULL,NULL,NULL),
 ('ssm_state_size','ssm','int','count','SSM state dimension d_state','["state_size"]','["{a}.ssm.state_size"]',NULL,NULL),
 ('num_nextn_predict_layers','core','int','count','Multi-token prediction modules','["num_nextn_predict_layers","mtp_num_hidden_layers"]','["{a}.nextn_predict_layers"]',NULL,NULL),
 ('params_total','core','int','count','Total parameters',NULL,NULL,'sum_tensor_numel',NULL),
 ('params_active','core','int','count','Parameters used per token',NULL,NULL,NULL,'params_total - (num_experts - num_experts_per_tok) * expert_params * num_moe_layers'),
 ('kv_cache_bytes_per_token','inference','int','bytes','KV cache per token at bf16',NULL,NULL,NULL,'2 * num_layers * num_key_value_heads * head_dim * 2'),
 ('training_compute_flop','compute','real','flop','Training compute',NULL,NULL,NULL,'6 * params_active * training_tokens'),
 ('params_active_prefill','core','int','count','Active params per input token (if different from decode)',NULL,NULL,NULL,NULL),
 ('params_active_decode','core','int','count','Active params per generated token',NULL,NULL,NULL,NULL),
 ('params_active_draft','core','int','count','Active params per drafted token (MTP / speculative module)',NULL,NULL,NULL,NULL),
 ('kv_bytes_per_token_reported','inference','real','bytes','KV cache per token as reported by authors',NULL,NULL,NULL,NULL),
 ('state_bytes_per_sequence','inference','int','bytes','Fixed recurrent/linear-attention state per sequence',NULL,NULL,NULL,'linear_layers * v_heads * k_dim * v_dim * bytes'),
 ('weights_dtype','quant','text',NULL,'Released weight dtype','["dtype","torch_dtype"]',NULL,'dominant_dtype',NULL),
 ('quant_method','quant','text',NULL,'Quantization of released checkpoint','["quantization_config.quant_method"]','["general.file_type"]',NULL,NULL),
 ('expert_dtype','quant','text',NULL,'Expert weight dtype if different','["quantization_config.expert_dtype","expert_dtype"]',NULL,NULL,NULL),
 ('q_lora_rank','attention','int','count','Low-rank query projection rank','["q_lora_rank"]','["{a}.attention.q_lora_rank"]',NULL,NULL),
 ('o_lora_rank','attention','int','count','Low-rank output projection rank','["o_lora_rank"]',NULL,NULL,NULL),
 ('qk_rope_head_dim','attention','int','count','Rotary part of head dim','["qk_rope_head_dim"]','["{a}.rope.dimension_count"]',NULL,NULL),
 ('sparse_attn_topk','attention','int','count','Tokens/blocks selected by sparse-attention indexer','["index_topk"]',NULL,NULL,NULL),
 ('kv_compress_ratios','attention','json',NULL,'Per-layer KV compression schedule','["compress_ratios"]',NULL,NULL,NULL),
 ('kv_shared_source_layers','attention','json',NULL,'Layers whose KV is reused cross-layer','["kv_source_layer_ids"]',NULL,NULL,NULL),
 ('partial_rotary_factor','position','real',NULL,'Fraction of head dim that is rotated','["partial_rotary_factor","rope_parameters.partial_rotary_factor"]',NULL,NULL,NULL),
 ('full_attention_interval','attention','int','count','Full-attention layer every N layers (hybrid)','["full_attention_interval"]',NULL,NULL,NULL),
 ('linear_num_key_heads','ssm','int','count','Linear-attention (DeltaNet) QK heads','["linear_num_key_heads"]',NULL,NULL,NULL),
 ('linear_num_value_heads','ssm','int','count','Linear-attention V heads','["linear_num_value_heads"]',NULL,NULL,NULL),
 ('linear_key_head_dim','ssm','int','count','Linear-attention key head dim','["linear_key_head_dim"]',NULL,NULL,NULL),
 ('linear_value_head_dim','ssm','int','count','Linear-attention value head dim','["linear_value_head_dim"]',NULL,NULL,NULL),
 ('linear_conv_kernel','ssm','int','count','Short conv kernel in linear-attention block','["linear_conv_kernel_dim","conv_kernel"]','["{a}.ssm.conv_kernel"]',NULL,NULL),
 ('ssm_state_dtype','ssm','text',NULL,'dtype of recurrent state','["mamba_ssm_dtype"]',NULL,NULL,NULL),
 ('lookup_table_layers','core','json',NULL,'Layers with n-gram/engram memory tables','["engram_layer_ids"]',NULL,NULL,NULL),
 ('lookup_table_rows','core','json','count','Rows per lookup table','["engram_num_embeddings"]',NULL,NULL,NULL),
 ('encoder_layers','core','int','count','Layers in the causal encoder of a causal encoder-decoder (input tokens stop here)',NULL,NULL,NULL,NULL),
 ('lookup_table_dim','core','int','count','Width of one lookup-table row (engram head dim)','["engram_head_dim"]',NULL,NULL,NULL),
 ('lookup_heads','core','int','count','Lookup heads per memory layer','["engram_n_heads"]',NULL,NULL,NULL),
 ('lookup_max_ngram','core','int','count','Longest n-gram hashed into the memory tables','["engram_max_ngram_size"]',NULL,NULL,NULL),
 ('lookup_hash_vocab','core','int','count','Hash space of n-gram ids','["engram_vocab_size"]',NULL,NULL,NULL),
 ('lookup_compressed_vocab','core','int','count','Compressed token vocabulary used for n-gram hashing','["engram_compressed_vocab_size"]',NULL,NULL,NULL),
 ('residual_streams','core','int','count','Parallel residual streams (hyper-connections); 1 = standard residual','["hc_mult"]',NULL,NULL,NULL),
 ('residual_mixing_sinkhorn_iters','core','int','count','Sinkhorn iterations constraining stream-mixing matrix (manifold-constrained HC)','["hc_sinkhorn_iters"]',NULL,NULL,NULL),
 ('o_groups','attention','int','count','Groups in low-rank grouped output projection','["o_groups"]',NULL,NULL,NULL),
 ('sparse_attn_indexer_heads','attention','int','count','Heads of the sparse-attention indexer','["index_n_heads"]',NULL,NULL,NULL),
 ('sparse_attn_indexer_head_dim','attention','int','count','Head dim of the sparse-attention indexer','["index_head_dim"]',NULL,NULL,NULL),
 ('sparse_attn_index_layers','attention','json',NULL,'Layers whose indexer selections are used','["index_source_layer_ids"]',NULL,NULL,NULL),
 ('sparse_attn_candidate_layer','attention','int',NULL,'Layer producing the candidate block set','["candidate_source_layer_id"]',NULL,NULL,NULL),
 ('sparse_attn_candidate_blocks','attention','int','count','Candidate KV blocks kept per query','["candidate_topk_blocks"]',NULL,NULL,NULL),
 ('sparse_attn_block_size','attention','int','tokens','Tokens per candidate block','["candidate_block_size"]',NULL,NULL,NULL),
 ('compressed_kv_rope_theta','position','real',NULL,'RoPE base for compressed (global) KV','["compress_rope_theta"]',NULL,NULL,NULL),
 ('attn_output_gate','attention','bool',NULL,'Gated attention: output multiplied by a learned gate','["attn_output_gate"]',NULL,NULL,NULL),
 ('attn_output_gate_type','attention','text',NULL,'Gate nonlinearity','["output_gate_type"]',NULL,NULL,NULL),
 ('mrope_section','position','json',NULL,'Multimodal RoPE split (time,height,width)','["rope_parameters.mrope_section","rope_scaling.mrope_section"]',NULL,NULL,NULL),
 ('mrope_interleaved','position','bool',NULL,'Interleaved multimodal RoPE','["rope_parameters.mrope_interleaved"]',NULL,NULL,NULL),
 ('layer_types','core','json',NULL,'Per-layer block type list','["layer_types"]',NULL,NULL,NULL),
 ('draft_block_size','core','int','tokens','Tokens drafted per speculative step','["dspark_block_size"]',NULL,NULL,NULL),
 ('draft_experts','moe','int','count','Routed experts in the draft (MTP) module','["dspark_n_routed_experts"]',NULL,NULL,NULL),
 ('draft_experts_per_tok','moe','int','count','Experts per token in the draft module','["dspark_num_experts_per_tok"]',NULL,NULL,NULL),
 ('draft_target_layers','core','json',NULL,'Main-model layers whose states feed the draft module','["dspark_target_layer_ids"]',NULL,NULL,NULL),
 ('draft_markov_rank','core','int','count','Rank of the draft module Markov head','["dspark_markov_rank"]',NULL,NULL,NULL),
 ('mtp_dedicated_embeddings','core','bool',NULL,'MTP module has its own embeddings','["mtp_use_dedicated_embeddings"]',NULL,NULL,NULL),
 ('norm_topk_prob','moe','bool',NULL,'Renormalize top-k router weights','["norm_topk_prob"]','["{a}.expert_weights_norm"]',NULL,NULL),
 ('routed_scaling_factor','moe','real',NULL,'Scale on routed expert output','["routed_scaling_factor"]','["{a}.expert_weights_scale"]',NULL,NULL),
 ('swiglu_limit','ffn','real',NULL,'Clamp on SwiGLU activations','["swiglu_limit"]',NULL,NULL,NULL),
 ('tie_word_embeddings','core','bool',NULL,'Input embedding shared with lm_head','["tie_word_embeddings"]',NULL,NULL,NULL),
 ('attention_bias','attention','bool',NULL,'Bias on QKV projections','["attention_bias"]',NULL,NULL,NULL),
 ('initializer_range','training','real',NULL,'Init std','["initializer_range"]',NULL,NULL,NULL),
 ('quant_block_size','quant','json',NULL,'Quantization block shape','["quantization_config.weight_block_size"]',NULL,NULL,NULL),
 ('quant_scale_format','quant','text',NULL,'Scale dtype (ue8m0 = power-of-two scales)','["quantization_config.scale_fmt"]',NULL,NULL,NULL),
 ('hash_routed_layers','moe','int','count','First N MoE layers route by token-id hash instead of a learned router','["num_hash_layers"]',NULL,NULL,NULL),
 ('quant_format','quant','text',NULL,'FP8 element format','["quantization_config.fmt"]',NULL,NULL,NULL),
 ('quant_activation_scheme','quant','text',NULL,'static|dynamic activation quantization','["quantization_config.activation_scheme"]',NULL,NULL,NULL);

-- Convenience view: one wide row per model for browsing (extend as needed)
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
