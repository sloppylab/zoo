# Model Registry — Full Field Catalog

Every aspect of an ML model that the registry can record, grouped by area.
For each technical field: **key** (our canonical name), **type/unit**, **example**,
and **autofill sources**:

- `HF:` key in Hugging Face `config.json` (aliases from older archs in parentheses)
- `GGUF:` key in a GGUF header (`{a}` = value of `general.architecture`, e.g. `llama`, `qwen3moe`, `deepseek2`)
- `ST:` derivable from the safetensors header (tensor names / shapes / dtypes)
- `Card:` Hugging Face model card YAML / API
- `Epoch:` Epoch AI "AI Models" dataset
- `calc:` computed from other fields

Technical params are stored as rows in `model_params` (key → value), defined once in
`param_definitions` (see `sql/schema.sql`). So adding a new architecture never needs a schema change.

---

## 1. Identity & versioning

| key | type | example |
|---|---|---|
| name | text | Llama 3.1 8B Instruct |
| slug | text | llama-3.1-8b-instruct |
| aliases | list | meta-llama/Meta-Llama-3.1-8B-Instruct |
| family | ref | Llama 3 |
| series / generation | text | 3.1 |
| size_label | text | 8B, 70B, "A22B" |
| variant | enum | base, instruct, chat, reasoning, code, vision, embedding, reward, guard |
| version / revision | text | v0.3, git sha of HF repo |
| checkpoint_step | int | 1430000 (for intermediate checkpoints, e.g. Pythia) |
| status | enum | active, deprecated, superseded, retracted, leaked |
| description | text | |
| external ids | list | HF repo, Epoch row, Wikidata Q-id, arXiv id, Ollama tag, OpenRouter id |

## 2. People, organization, provenance

organization(s) (with role: developer / funder / compute provider) · org type (company, academia, nonprofit, government, community) · country · authors (with order, affiliation) · contact · paper(s) (arXiv, DOI, venue, year) · technical report / system card URL · blog / announcement · code repo · project page · model card URL · demo URL.

## 3. Release & access

release_date (announce / weights / API, separately) · access_type: `open_weights`, `open_source` (weights + code + data), `api_only`, `closed`, `research_only` · gated (bool, terms) · distribution channels (HF, GitHub, Ollama, Kaggle, torch hub, cloud marketplaces) · regions blocked · API: provider, model id, price input/output/cached per 1M tokens, price per image / per second of audio, rate limits, batch discount, fine-tuning API available.

## 4. License & governance

license (SPDX id or custom: Llama 3.1 Community, Gemma ToS, OpenRAIL-M, Apache-2.0, MIT, CC-BY-NC-4.0) · commercial_use · user-count limits (e.g. 700M MAU) · derivatives allowed · naming requirement for derivatives · output-use restrictions · acceptable-use policy URL · OSI-approved · data license · EU AI Act: GPAI, systemic-risk flag (training compute > 1e25 FLOP) · intended use · out-of-scope use · known limitations · bias / fairness notes · red-teaming done · safety evals (refusal rate, jailbreak robustness) · watermarking · CBRN / cyber eval notes.

---

## 5. Architecture — overview

| key | type | example | autofill |
|---|---|---|---|
| model_type | text | llama, mistral, qwen3_moe, deepseek_v3, gpt2, bert, t5, vit, whisper | HF `model_type` · GGUF `general.architecture` |
| hf_architectures | list | LlamaForCausalLM | HF `architectures` |
| architecture_class | enum | transformer, cnn, rnn, lstm, ssm, hybrid, diffusion, gan, vae, gnn, mlp, tree/boosting | calc from model_type |
| paradigm | enum | decoder_only, encoder_only, encoder_decoder, dual_encoder, diffusion_denoiser | calc |
| objective_family | enum | causal_lm, masked_lm, seq2seq, contrastive, diffusion, flow_matching, classification, regression, rl_policy | |
| is_moe | bool | true | calc (expert tensors in ST) |
| is_hybrid | bool | true (Jamba, Qwen3-Next, Nemotron-H) | calc from `layer_types` |
| is_multimodal | bool | | |
| reference_impl | text | transformers, llama.cpp, megatron, jax, custom code (`trust_remote_code`) | HF `auto_map` |

## 6. Size / parameter accounting

| key | unit | example | autofill |
|---|---|---|---|
| params_total | count | 8 030 261 248 | ST: Σ prod(shape) · HF API `safetensors.total` · Epoch |
| params_active | count | 37B of 671B (MoE) | calc: total − (experts − top_k)·expert_params·moe_layers |
| params_embedding | count | vocab × hidden | calc |
| params_non_embedding | count | used in scaling laws | calc |
| params_by_component | json | {attn, mlp, experts, router, norm, embed, lm_head, vision, projector} | ST by tensor name prefix |
| n_tensors | count | 291 | ST / GGUF |
| weights_dtype_release | enum | bf16, fp16, fp32, fp8_e4m3, mxfp4 | HF `torch_dtype`/`dtype` · ST dtypes |
| weights_size_bytes | bytes | 16.1 GB | file sizes |

## 7. Transformer core dimensions

| key | example | HF | GGUF |
|---|---|---|---|
| hidden_size (d_model) | 4096 | `hidden_size` (`n_embd`, `d_model`, `dim`) | `{a}.embedding_length` |
| num_layers | 32 | `num_hidden_layers` (`n_layer`, `num_layers`) | `{a}.block_count` |
| num_encoder_layers / num_decoder_layers | 24 / 24 | `encoder_layers`, `decoder_layers`, `num_decoder_layers` | |
| intermediate_size (d_ff) | 14336 | `intermediate_size` (`n_inner`, `d_ff`, `ffn_dim`) | `{a}.feed_forward_length` |
| vocab_size | 128256 | `vocab_size` | `{a}.vocab_size` / len(`tokenizer.ggml.tokens`) |
| max_position_embeddings | 131072 | `max_position_embeddings` (`n_positions`, `n_ctx`) | `{a}.context_length` |
| tie_word_embeddings | false | `tie_word_embeddings` | ST: lm_head tensor missing |
| embedding_multiplier / scale | √d (Gemma) | `embedding_multiplier`, `scale_embedding` | |
| initializer_range | 0.02 | `initializer_range` | |
| dropout / hidden_dropout / attention_dropout | 0.0 | `hidden_dropout`, `attention_dropout`, `resid_pdrop`, `embd_pdrop` | |
| use_cache | true | `use_cache` | |
| parallel_block (attn ∥ MLP) | true (GPT-J, Falcon) | `parallel_attn`, `use_parallel_residual` | |
| residual_scaling | | `residual_multiplier` (Granite), `depth scaling` | |
| logits_scaling | | `logits_scaling`, `final_logit_softcapping` | `{a}.final_logit_softcapping` |

## 8. Attention

| key | example | HF | GGUF |
|---|---|---|---|
| attention_type | MHA, MQA, GQA, MLA, linear, sparse, sliding+global | calc: kv_heads vs heads; `kv_lora_rank` ⇒ MLA | |
| num_attention_heads | 32 | `num_attention_heads` (`n_head`) | `{a}.attention.head_count` |
| num_key_value_heads | 8 | `num_key_value_heads` (`multi_query` ⇒ 1) | `{a}.attention.head_count_kv` |
| gqa_group_size | 4 | calc heads / kv_heads | |
| head_dim | 128 | `head_dim` (else hidden / heads) | `{a}.attention.key_length`, `.value_length` |
| attention_bias (qkv bias) | false (Qwen2: true) | `attention_bias`, `qkv_bias` | ST: `*.q_proj.bias` |
| o_proj bias | | ST | |
| qk_norm | true (Qwen3, OLMo 2, Gemma 3) | `use_qk_norm` / ST `q_norm.weight` | ST |
| query_pre_attn_scalar / softmax scale | 256 (Gemma 2) | `query_pre_attn_scalar` | `{a}.attention.scale` |
| attn_logit_softcapping | 50.0 | `attn_logit_softcapping` | `{a}.attn_logit_softcapping` |
| sliding_window | 4096 | `sliding_window` | `{a}.attention.sliding_window` |
| sliding_window_pattern | 1 global per 6 layers (Gemma 3) | `sliding_window_pattern`, `layer_types` | `{a}.attention.sliding_window_pattern` |
| chunked_attention | 8192 (Llama 4) | `attention_chunk_size` | |
| nope_layers | every 4th layer w/o RoPE (Llama 4) | `no_rope_layers` | |
| attention_sinks | true (gpt-oss) | ST `sinks` | |
| **MLA:** kv_lora_rank | 512 (DeepSeek-V3) | `kv_lora_rank` | `{a}.attention.kv_lora_rank` |
| **MLA:** q_lora_rank | 1536 | `q_lora_rank` | `{a}.attention.q_lora_rank` |
| **MLA:** qk_rope_head_dim / qk_nope_head_dim / v_head_dim | 64 / 128 / 128 | same names | `{a}.rope.dimension_count`, key/value_length |
| sparse attention | DSA indexer top-k (DeepSeek-V3.2), BigBird, Longformer patterns | `index_topk`, `attention_type` | |
| linear attention variant | RWKV, RetNet, GLA, Gated DeltaNet, Lightning | `linear_*` keys | |
| flash/sdpa support | | `_attn_implementation` support | |

## 9. Positional encoding

| key | example | HF | GGUF |
|---|---|---|---|
| position_type | rope, alibi, learned_absolute, sinusoidal, relative_bias (T5), nope, m-rope | calc | |
| rope_theta | 500000 | `rope_theta` | `{a}.rope.freq_base` |
| rotary_dim / partial_rotary_factor | 0.25 (Phi-2, GPT-NeoX) | `partial_rotary_factor`, `rotary_dim`, `rotary_pct` | `{a}.rope.dimension_count` |
| rope_scaling.type | linear, dynamic, yarn, longrope, llama3, su | `rope_scaling.rope_type` | `{a}.rope.scaling.type` |
| rope_scaling.factor | 8.0 | `rope_scaling.factor` | `{a}.rope.scaling.factor` |
| original_max_position_embeddings | 8192 | `rope_scaling.original_max_position_embeddings` | `{a}.rope.scaling.original_context_length` |
| yarn beta_fast / beta_slow / mscale | 32 / 1 / 1.0 | `rope_scaling.*` | `{a}.rope.scaling.yarn_*` |
| llama3 low/high_freq_factor | 1 / 4 | `rope_scaling.*` | |
| longrope short/long factors | arrays | `rope_scaling.short_factor` | |
| mrope_section (multimodal) | [16,24,24] (Qwen2-VL) | `rope_scaling.mrope_section` | `{a}.rope.dimension_sections` |
| relative_attention_num_buckets / max_distance | 32 / 128 (T5) | same | |

## 10. Normalization

norm_type (layernorm, rmsnorm, scalenorm, deepnorm, none) · norm_eps (`rms_norm_eps`, `layer_norm_eps`, `layer_norm_epsilon` / GGUF `{a}.attention.layer_norm_rms_epsilon`) · placement: pre-norm, post-norm, sandwich / pre+post (Gemma 2/3, OLMo 2) · norm has bias · qk_norm (above) · final_norm · norm weight offset (+1 in Gemma) · per-layer norm detection from ST (`input_layernorm`, `post_attention_layernorm`, `pre_feedforward_layernorm`, `post_feedforward_layernorm`).

## 11. Feed-forward (MLP)

| key | example | HF |
|---|---|---|
| activation | silu, gelu, gelu_new, gelu_pytorch_tanh, relu, relu², swiglu, geglu | `hidden_act` (`activation_function`, `hidden_activation`) |
| gated_mlp (GLU) | true | ST: `gate_proj` present |
| mlp_bias | false | `mlp_bias` |
| ffn_ratio | 3.5 | calc d_ff / d_model |
| swiglu_limit / clamp | 7.0 (gpt-oss) | `swiglu_limit` |

## 12. Mixture of Experts (MoE)

| key | meaning | HF (aliases) | GGUF |
|---|---|---|---|
| num_experts | routed experts per MoE layer | `num_local_experts` (Mixtral, gpt-oss), `num_experts` (Qwen-MoE, OLMoE), `n_routed_experts` (DeepSeek), `moe_num_experts` | `{a}.expert_count` |
| num_experts_per_tok (top-k) | experts activated per token | `num_experts_per_tok`, `moe_top_k`, `top_k` | `{a}.expert_used_count` |
| num_shared_experts | always-on experts | `n_shared_experts`, `num_shared_experts` (Qwen2-MoE uses `shared_expert_intermediate_size`) | `{a}.expert_shared_count` |
| moe_intermediate_size | d_ff of one expert | `moe_intermediate_size` | `{a}.expert_feed_forward_length` |
| shared_expert_intermediate_size | d_ff of shared expert | same | `{a}.expert_shared_feed_forward_length` |
| first_k_dense_layers | leading dense layers before MoE | `first_k_dense_replace` | `{a}.leading_dense_block_count` |
| moe_layer_frequency | MoE every N layers | `moe_layer_freq`, `decoder_sparse_step`, `expert_layer_period`/`offset` (Jamba), `interleave_moe_layer_step` (Llama 4) | |
| mlp_only_layers | explicit dense layers | `mlp_only_layers` | |
| num_moe_layers | | calc | |
| router_type / scoring | softmax top-k, sigmoid, expert-choice, hash | `scoring_func`, `topk_method` | `{a}.expert_gating_func` |
| norm_topk_prob | renormalize top-k weights | `norm_topk_prob` | `{a}.expert_weights_norm` |
| routed_scaling_factor | | `routed_scaling_factor` | `{a}.expert_weights_scale` |
| expert groups / group-limited routing | n_group / topk_group (8 / 4 in DeepSeek-V3) | `n_group`, `topk_group` | `{a}.expert_group_count`, `.expert_group_used_count` |
| load_balancing | aux loss, aux-loss-free bias, z-loss, none | `router_aux_loss_coef`, `aux_loss_alpha`, `router_z_loss_coef`, ST `e_score_correction_bias` | |
| capacity_factor / token dropping | 1.25 (Switch) | `expert_capacity`, `capacity_factor` | |
| router_jitter | | `router_jitter_noise` | |
| expert_granularity | fine-grained vs coarse (calc d_ff_expert / d_ff_dense) | calc | |
| sparsity ratio | active / total params | calc | |
| expert_parallel_size (training) | | tech report | |

### "How many experts?" — it varies a lot, which is why it is a field

| model | routed experts | shared | top-k | total / active params |
|---|---|---|---|---|
| Switch Transformer (2021) | up to 2048 | 0 | 1 | 1.6T (largest) |
| GShard | 2048 | 0 | 2 | 600B |
| Mixtral 8x7B | 8 | 0 | 2 | 46.7B / 12.9B |
| Mixtral 8x22B | 8 | 0 | 2 | 141B / 39B |
| Grok-1 | 8 | 0 | 2 | 314B / ~86B |
| DBRX | 16 | 0 | 4 | 132B / 36B |
| OLMoE-1B-7B | 64 | 0 | 8 | 6.9B / 1.3B |
| Qwen1.5-MoE-A2.7B | 60 | 4 (as 1 merged) | 4 | 14.3B / 2.7B |
| DeepSeek-V2 | 160 | 2 | 6 | 236B / 21B |
| DeepSeek-V3 / R1 | 256 | 1 | 8 | 671B / 37B |
| Qwen3-30B-A3B | 128 | 0 | 8 | 30.5B / 3.3B |
| Qwen3-235B-A22B | 128 | 0 | 8 | 235B / 22B |
| Llama 4 Scout | 16 | 1 | 1 | 109B / 17B |
| Llama 4 Maverick | 128 | 1 | 1 | 400B / 17B |
| Kimi K2 | 384 | 1 | 8 | ~1T / 32B |
| gpt-oss-20b | 32 | 0 | 4 | 21B / 3.6B |
| gpt-oss-120b | 128 | 0 | 4 | 117B / 5.1B |

(Values from public configs/tech reports; the importer re-reads them from `config.json`/GGUF, this table is only for orientation.)

## 13. State-space / recurrent / hybrid layers

ssm_type (mamba1, mamba2, s4, rwkv6/7, retnet, griffin/rg-lru, xlstm, gated-deltanet) · d_state (`state_size`, GGUF `{a}.ssm.state_size`) · d_conv (`conv_kernel`, `{a}.ssm.conv_kernel`) · expand (`expand`, `{a}.ssm.inner_size`) · dt_rank (`time_step_rank`, `{a}.ssm.time_step_rank`) · ssm heads / head_dim · n_groups · chunk_size · dt_min/dt_max · **layer pattern**: `layer_types` list, `attn_layer_period` / `attn_layer_offset` (Jamba), attention:ssm ratio (e.g. 1:7) · RNN/LSTM: hidden units, cell type, bidirectional, num layers.

## 14. Per-layer layout (heterogeneous models)

Stored in table `model_layers`, one row per layer: layer_index · block_type (attention, ssm, linear_attn, conv, cross_attn) · attention_scope (global, sliding, chunked) · window · uses_rope · ffn_type (dense, moe) · num_experts in that layer · d_ff. Autofill: HF `layer_types`, Gemma `sliding_window_pattern`, DeepSeek `first_k_dense_replace`, or ST tensor names per `layers.{i}`.

## 15. Output heads & extra prediction

lm_head tied/untied · num labels / id2label (classifiers, HF `id2label`) · pooling (cls, mean, last-token) for embedding models · embedding dimension, Matryoshka dims, normalized output · **multi-token prediction**: `num_nextn_predict_layers` (DeepSeek-V3 = 1; GGUF `{a}.nextn_predict_layers`) · Medusa / EAGLE heads · value head (reward models) · reranker type.

## 16. Tokenizer

tokenizer_class (HF `tokenizer_config.json`) · algorithm: BPE, byte-level BPE, WordPiece, Unigram, SentencePiece, tiktoken, char, byte (GGUF `tokenizer.ggml.model`) · vocab_size · merges count · special tokens: bos/eos/pad/unk/mask ids (`tokenizer.ggml.*_token_id`) · added tokens · chat template (Jinja, `tokenizer.chat_template`) · chat format name (ChatML, Llama 3, Harmony, Mistral [INST]) · byte fallback · normalizer / pre-tokenizer (digit split, regex) · add_bos/add_eos · tool-call / thinking tokens · FIM tokens · languages coverage · avg chars per token (calc on reference text) · shared-with (tokenizer reused from another model).

## 17. Context, generation & capabilities

max_context (config) · trained_context · effective_context (needle / RULER results) · max_output_tokens · generation defaults from `generation_config.json`: temperature, top_p, top_k, min_p, repetition_penalty, max_new_tokens, eos ids · stop sequences · reasoning / thinking mode (on/off, budget, effort levels) · tool calling · structured output / JSON mode · fill-in-the-middle · system prompt support · multilingual · code languages · knowledge cutoff.

## 18. Vision (CNN / ViT / vision encoders)

image_size (`image_size`), patch_size (`patch_size`), num_channels · num_patches (calc) · cls token, register tokens, pooling · CNN: stem type, stages, depth per stage, widths (`hidden_sizes`, `block_out_channels`), kernel sizes, strides, dilation, groups/depthwise, SE blocks, residual type, width/depth multiplier, receptive field · normalization (BN/GN/LN), input mean/std (`preprocessor_config.json`) · resize/crop policy · FLOPs/MACs per image at reference resolution · task head (classification, detection: anchors, num_queries (DETR), segmentation mask head) · num_classes and label set (ImageNet-1k, COCO-80).

## 19. Multimodal composition

Stored in `model_components` (component role → another model in the registry):
vision_encoder (e.g. SigLIP-So400m) · audio_encoder (Whisper encoder) · text_encoder(s) (CLIP-L, T5-XXL for diffusion) · projector type (linear, MLP 2-layer, Q-Former, Perceiver resampler, cross-attention layers) · image tokens per image · max images · dynamic resolution / tiling (AnyRes, max tiles) · video: fps, max frames · fusion: early (native) vs late · output modalities (text, image, audio, video) · audio: sample_rate, n_mels (`num_mel_bins`), hop length, chunk length (30 s Whisper), codec (EnCodec, SNAC, Mimi), codebooks, frame rate.

## 20. Diffusion / generative image-video

denoiser type: UNet, DiT, MMDiT, U-ViT · `diffusers` config: `sample_size`, `in_channels`, `out_channels`, `block_out_channels`, `layers_per_block`, `attention_head_dim`, `cross_attention_dim`, `num_layers`, `joint_attention_dim` · VAE: latent_channels, `scaling_factor`, `shift_factor`, downsampling factor · text encoders (component refs) · scheduler (DDPM, DDIM, Euler, DPM++, FlowMatchEuler) · prediction_type (epsilon, v_prediction, sample, flow) · num_train_timesteps · default steps · default guidance scale · guidance distilled (bool) · native resolution(s), aspect buckets · LoRA/ControlNet compatibility.

## 21. Numerics, quantization & artifacts

**Per artifact (file / file set):** format (safetensors, gguf, onnx, pt/bin, keras, h5, tflite, coreml, openvino, tensorrt engine, mlx, executorch) · shard count · total size · sha256 per file · URL · dtype(s) · tensor list (name, shape, dtype, bytes) · header json.

**Quantization:** method (none, GPTQ, AWQ, bitsandbytes nf4/int8, HQQ, EXL2, GGUF k-quants/i-quants, FP8, MXFP4, NVFP4, SmoothQuant, QAT) · bits / bpw · group size · symmetric · desc_act · calibration dataset · modules kept in high precision · KV-cache quant · GGUF `general.file_type` (e.g. Q4_K_M), imatrix used · quality delta (perplexity / benchmark change vs base) · `quantization_config` (HF).

## 22. Training data

datasets (ref, with role: pretrain, midtrain, SFT, preference, RL, eval) · total training tokens / samples · epochs over data · data cutoff date · language distribution · domain mix (web, code, math, books, papers, synthetic %) · data mixture weights · filtering (quality classifiers, dedup method) · decontamination · PII handling · data license / provenance · synthetic data generator (model ref).

## 23. Training procedure

stages (pretrain → long-context extension → anneal → SFT → RLHF/DPO/GRPO/RLVR → distillation), each with: objective · tokens · seq_len · global batch (tokens) · steps · optimizer (AdamW, Adafactor, Lion, Muon, Sophia) + betas, eps, weight decay · lr peak/min · schedule (cosine, linear, WSD, inverse-sqrt) · warmup steps · grad clipping · precision (bf16, fp8) · z-loss · label smoothing · dropout · μP / scaling params · parallelism (DP/FSDP/TP/PP/EP/CP sizes) · training framework (Megatron, DeepSpeed, JAX/T5X, torchtitan, NeMo) · reward model ref · teacher model ref (distillation) · checkpoints released · training logs URL (W&B).

## 24. Compute & environment

training_compute_flop (Epoch, or calc ≈ 6 · N_active · D) · hardware type (H100, A100, TPU v5p, …) · hardware count · GPU-hours · wall-clock days · MFU % · cluster / datacenter · cost USD (estimated) · energy kWh · CO₂e (location-based) · tokens-per-parameter ratio (calc, vs Chinchilla ≈ 20).

## 25. Inference characteristics (mostly calc + measured)

| key | how |
|---|---|
| flops_per_token | calc ≈ 2 · N_active (+ attention term) |
| kv_cache_bytes_per_token | calc 2 · layers · kv_heads · head_dim · bytes (MLA: layers · (kv_lora_rank + rope_dim) · bytes; sliding layers capped) |
| kv_cache_at_max_context | calc |
| weight_memory by dtype | calc params × {4, 2, 1, 0.5} bytes |
| min hardware | e.g. "1× 24 GB GPU at Q4" |
| throughput / TTFT / latency | measured, with hardware + engine + batch |
| supported engines | transformers, vLLM, SGLang, TensorRT-LLM, llama.cpp, Ollama, MLX, ONNX Runtime, TGI |
| speculative draft model | ref |
| on-device suitability | phone / laptop / server |

## 26. Evaluation

Per result (`eval_results`): benchmark (+ version/subset) · metric (accuracy, pass@1, F1, BLEU, WER, FID, CLIPScore, Elo, perplexity) · value · n_shot · CoT on/off · prompt format · harness (lm-eval-harness, HELM, OpenCompass, lighteval) · model variant/quant evaluated · date · source (self-reported, paper, leaderboard, own run) · contamination flag · URL. Leaderboards: LMArena Elo, Open LLM Leaderboard (archived), MTEB, ImageNet top-1, COCO mAP.

## 27. Popularity & impact

HF downloads (30 d / all-time), likes, number of derivative models (fine-tunes, quants, adapters, merges — from HF model tree), GitHub stars/forks, paper citations, Ollama pulls, trending rank, notable-model flag (Epoch).

## 28. Lineage (graph, table `model_relations`)

finetune_of · instruct_of · quantized_from · merged_from (with merge method: slerp, TIES, DARE, task arithmetic) · distilled_from · adapter_of (LoRA rank, alpha, target modules) · pruned_from · upcycled_from (dense → MoE) · continued_pretrain_of · successor_of · uses_component (vision encoder, tokenizer). Autofill: HF card `base_model` + `base_model_relation`.

## 29. Education layer (our own)

difficulty (intro / intermediate / advanced) · key innovations (tags: "first GQA at scale", "MLA", "aux-loss-free balancing") · historical significance · era · concepts taught (glossary refs → `param_definitions`) · prerequisites · tutorials / notebooks / courses / videos · "run it yourself" recipe (hardware, command) · diagrams · quiz questions · comparison notes vs predecessor · teacher notes.

## 30. Record metadata

per field: source, source URL, fetched_at, raw value, normalized value, confidence, method (api, file_header, calc, manual), is_override, reviewer · per record: created/updated, completeness score (% of applicable fields filled), last sync per source.

---

## Autofill pipeline

```
sources ─► importer adapters ─► raw_imports (payload as-is, hashed)
                                   │
                                   ▼
                     normalizer (alias map from param_definitions:
                     hf_keys / gguf_keys / st_rule → canonical key, unit conversion)
                                   │
                                   ▼
            merge by priority: manual > file header > HF config > card > Epoch > other
                                   │
                                   ▼
           model_params / models / relations  +  field_provenance  +  calc fields
```

**From databases:** Hugging Face Hub API (`model_info`, `config.json`, `generation_config.json`, `tokenizer_config.json`, card YAML, model tree), Epoch AI CSV, arXiv / Semantic Scholar / OpenAlex, GitHub API, OpenRouter `/models` (context, pricing), Ollama library, Wikidata SPARQL, Papers with Code archive dumps, SPDX license list, diffusers `model_index.json`.

**From files (header-only, no full download):**
- **safetensors** — 8-byte little-endian length + JSON header → every tensor's name, dtype, shape, offsets; read with an HTTP `Range` request. Gives exact params, MoE expert count (`experts.{N}`), layers, tied embeddings, qk-norm, biases.
- **GGUF** — header KV metadata (all `{a}.*` keys above) + tensor infos; `gguf` Python package.
- **ONNX** — opset, producer, IO shapes, op histogram, `metadata_props` (load without external data).
- **Keras / H5 / TFLite / CoreML / OpenVINO** — embedded config JSON / model spec / XML.
- **PyTorch pickle (.pt/.bin)** — only with `torch.load(weights_only=True)` or by listing zip entries; never unpickle untrusted files normally.
