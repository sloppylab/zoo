# Fast pretraining of a <=1.5B model on ONE RTX 4090 - literature survey

Date: 2026-11-26. Scope: throughput/MFU, FP8, optimizers, memory, data pipeline, power, compute budget allocation.
Legend: [M] = measured in a source I opened; [I] = my inference/computation; UNVERIFIED = could not open the page.
Reliability note: I verified arXiv ids by opening the abs pages (except where flagged). I did NOT find measured nanochat/modded-nanogpt/torchtitan numbers on a 4090, so those are not used for numbers.

## 1. Executive summary

1. **Best measured evidence for our hardware is LLMQ (Schultheis & Alistarh, arXiv 2512.15306, Dec 2025)**: on a single RTX 4090 it reaches [M] BF16 39k tok/s (0.5B, 73% MFU), 14k tok/s (1.5B, 81% MFU); FP8 47k (0.5B, 58% MFU) and 20k (1.5B, 69% MFU). It is a custom CUDA/C++ trainer, not PyTorch, and its MFU appears to be against the nominal peak. Treat it as a ceiling; PyTorch+compile will likely land lower (assume 40-55%) [I].
2. **FP8 on Ada gives a real speedup that grows with model size**: [M] +20% (0.5B), +42% (1.5B), +51% (3B), +59% (7B) tok/s over BF16 in LLMQ, with 1.5B/10B-token validation loss "closely tracking BF16" when E4M3 is used in fwd and bwd (E5M2 for activation grads gave a minor degradation). But FP8 MFU is lower than BF16 MFU, small matmuls are overhead-bound (torchao's H100 microbench shows 0.77x at 1024^3 per search snippet of arXiv 2507.16099, not fully verified), and the evidence is one paper at <=10B tokens. For a 0.5-0.7B model the FP8 gain is only ~20-30%: **start BF16, treat FP8 as an A/B test.**
3. **Optimizer: Muon (or NorMuon) with AdamW for embeddings/norms is the default choice, but expect ~1.1-1.3x token efficiency, not 2x.** Wen et al. (arXiv 2509.02046) [M]: speedup of Muon/SOAP over a *well-tuned* AdamW is ~1.4x at 0.1B and decays to ~1.1x at 1.2B; Moonshot's "2x" (2502.02737-style claims, arXiv 2502.16982) is against a weaker baseline. Muon is still free (one momentum buffer instead of two [I]) and the modded-nanogpt/nanochat community uses it.
4. **Memory is not the binding constraint up to ~1B.** [I] 1B params with fp32 AdamW + bf16 params/grads is ~16 GB of states + activations; use selective recompute, fused CE (Liger/CCE), bf16 moments or Muon. 1.5B needs bf16/8-bit states or offload (LLMQ offloads m,v even at 3B BF16).
5. **Budget recommendation (confidence medium): dense ~0.5-0.7B (non-embedding), 40-60B tokens, i.e. ~70-100 tokens/param, in ~400-500 GPU-h** at ~25-35k tok/s. Larger (1-1.5B) models fit but can only see ~20-40B tokens (15-30 tok/param) in 800 h, which for a code model is in the regime where over-trained smaller models usually win on quality per deploy-FLOP [I from 2403.08540, 2401.00448].
6. **Distillation does not obviously help a single-student, single-4090 budget**: Busbridge et al. (2502.08606) find supervised pretraining generally preferable if you must also train the teacher for one student; distillation wins when a teacher already exists. A frozen Qwen teacher exists, but its forward pass costs 2*N_teacher FLOP/token (7B teacher = ~14 GFLOP vs ~3.6 GFLOP for the 0.6B student's 6N) [I], so *online* distillation would cut student tokens ~4-5x. Only **offline top-k logit caching** or distilling on a small token subset is plausible. Measure before committing.
7. First 10 GPU-h: benchmark PyTorch compile BF16 vs FP8 at 0.35/0.6/1.0B, Muon vs AdamW step overhead, data loader stall, 380 W vs 450 W throughput (section 7).

## 2. Paper / source table

| Title | arXiv / URL | Date | Key finding (numbers) | Relevance | Verified |
|---|---|---|---|---|---|
| LLMQ: Efficient Lower-Precision Pretraining for Consumer GPUs (Schultheis, Alistarh) | 2512.15306 | 2025-12-17 | 1x4090: 0.5B 39k BF16/47k FP8 tok/s; 1.5B 14k/20k; 3B 7.0k/10.6k; 7B 2.7k/4.3k. 4x4090 0.5B 154k/181k. FP8 loss tracks BF16 at 1.5B/10B tokens. Recompute + offload table for 3B-14B | Highest: same GPU, same sizes | Y (abs + html) |
| Muon is Scalable for LLM Training (Moonlight) | 2502.16982 | 2025-02-24 | ~2x compute efficiency vs AdamW (their baseline); keys: weight decay + per-param update-scale matching; Moonlight 3B/16B MoE, 5.7T tok | Muon recipe for MoE too | Y (abs); 2x is authors' claim |
| Fantastic Pretraining Optimizers and Where to Find Them (Wen, Hall, Ma, Liang) | 2509.02046 | 2025-09-02 | 10 optimizers, 0.1-1.2B, 1-8x Chinchilla. Muon/SOAP best: ~1.4x at 0.1B -> ~1.1x at 1.2B vs tuned AdamW; claimed 2x are weak baselines; must tune per optimizer; judge at end of decay | Most honest numbers at our scale | Y |
| Fantastic Pretraining Optimizers II: Hyperball Optimization | 2606.16899 | 2026 | (search snippet) MuonW ~10% token-equivalent speedup at 1.2B; MuonH 20-30% | Possible newer variant | UNVERIFIED (snippet only) |
| NorMuon: Making Muon more efficient and scalable | 2510.05491 | 2025-10 | Used in current modded-nanogpt records (neuron-wise renormalization) | Optimizer variant | N (snippet only) |
| modded-nanogpt / Epoch AI record page | github.com/KellerJordan/modded-nanogpt ; epoch.ai/data/nanogpt-speedrun-record-time | updated 2026-10-06 | 124M to val loss 3.28: wall-clock record ~40 s on 8xH100 by Aug 2026 (Epoch); steps ~2930-3325 (third-party posts); older config 5100 steps / 2.67B tokens | Source of tricks (Muon, FP8 head, fused kernels, long-short window attention), but 124M only | Partial |
| nanochat (Karpathy) | github.com/karpathy/nanochat | 2026-03 README | GPT-2-level (d24-26) in ~1.5-2 h on 8xH100 (~$48); AdamW+Muon (`optim.py`); fp8 entry on leaderboard; runs on 1 GPU with 8x longer wait; no MFU stated | Reference training harness | Y (README) |
| Language models scale reliably with over-training... (Gadre et al.) | 2403.08540 | 2024-03 | 104 models 0.011-6.9B; loss predictable up to 32x over-training (1.4B on 900B tokens) | Justifies over-training | Y |
| Beyond Chinchilla-Optimal: Accounting for Inference (Sardana et al.) | 2401.00448 | 2023-12-31, ICML'24 | With heavy inference demand train smaller & longer; gains continue to 10,000 tok/param | Deployable small model => over-train | Y |
| Distillation Scaling Laws (Busbridge et al.) | 2502.08606 | 2025-02-12, ICML'25 | Distillation beats supervised only if teacher exists/amortized over many students up to a compute level that scales with student size; if you must train teacher for one student, supervised is generally better | Teacher cost accounting | Y (abs) |
| SmolLM2 (1.7B) | 2502.02737 | 2025-02-04 | 1.7B on ~11T tokens (~6,500 tok/param); Stack-Edu code data | Token-budget precedent | Y |
| SmolLM3 | HF blog | 2025 | 3B, ~11.2T tokens | Precedent | Y (search snippet) |
| Qwen2.5-Coder report | 2409.12186 | 2024-09 | 0.5B-32B, >5.5T tokens, tied embeddings for small | Small-code-model precedent | Y (snippet) |
| MiniCPM4 | 2506.07900 | 2025-06 | 8B model comparable to Qwen3-8B with 22% of data; 8T-token budget | Data-efficiency precedent | Y (snippet); 0.5B budget not found |
| Cut Your Losses in Large-Vocabulary LMs (CCE) | 2411.09009 | 2024-11, ICLR'25 oral | Gemma2-2B loss memory 24 GB -> 1 MB; batch size 1.5-10x larger; no speed/convergence penalty claimed | Large-vocab (Qwen 151k) CE memory | Y |
| Liger Kernel | 2410.10989 | 2024-10 | ~20% throughput, ~60% memory avg (HF baselines); Llama3-8B +42.8% / -54.8% mem. Gains relative to unfused HF code, so smaller vs a compiled own model [I] | Fused CE/RMSNorm/SwiGLU/RoPE | Y |
| 8-bit Optimizers via Block-wise Quantization | 2110.02861 | 2021, ICLR'22 | Matches 32-bit quality with a fraction of state memory (no exact % in abstract; 2x 8-bit = 2 B/param vs 8 B) | Memory trick | Y |
| $100K or 100 Days (Khandelwal et al.) | 2410.23261 | 2024-10 | Pythia-1B replicated on 4 GPUs in 18 days; 3x fewer GPU-days via speed settings. (Consumer-GPU table not seen on abs page) | Academic-scale sanity | Y (abs) |
| TorchAO | 2507.16099 | 2025-07 | float8 training; H100 microbench speedup <1 at small shapes, up to ~1.5 large | FP8 small-shape caveat | partial (snippet) |

## 3. Findings per sub-question

### 3.1 Throughput / MFU on a 4090 (and FP8)

LLMQ Table 1, single RTX 4090 [M] (MFU is the paper's own definition):

| Size | BF16 tok/s | BF16 MFU | FP8 tok/s | FP8 MFU | FP8 speedup | LLaMA-Factory tok/s |
|---|---|---|---|---|---|---|
| 0.5B | 39k | 73% | 47k | 58% | +20% | 30.4k |
| 1.5B | 14k | 81% | 20k | 69% | +42% | 9.5k |
| 3B | 7.0k | 80% | 10.6k | 68% | +51% | 5.4k |
| 7B | 2.7k | 71% | 4.3k | 61% | +59% | 2.5k |

Observations:
- Sanity check [I]: 6*0.5e9*39k = 117 TFLOP/s = 71% of 165 TFLOPS: MFU numbers are consistent with 6ND on the nominal 165 TFLOPS dense peak. 80% of nominal peak sustained on a 450 W consumer card is surprisingly high; I could not verify power draw/clocks. Treat as upper bound and re-measure.
- LLMQ's strengths: hand-written CUDA, fused kernels, fp8 matmuls with own scaling, activation checkpointing/offload with copy engines. PyTorch+torch.compile+FA2/SDPA is known to reach roughly 40-55% MFU on Ada/Ampere for this size range [I; not measured in a source I opened].
- LLMQ is Llama/Qwen-shaped dense transformers. **No MoE numbers**: MoE (grouped GEMM, routing, all-to-all-free but small experts) will have lower MFU; expect 20-35% [I].
- FP8 convergence: LLMQ says 1.5B/10B tokens E4M3-everywhere tracks BF16, E5M2 grads slightly worse. No evidence at >10B tokens for <1B models from this paper. DeepSeek-V3 style fine-grained FP8 works at scale but is a different recipe (not opened here).
- torchao float8 / TransformerEngine: both support Ada (sm_89) per Forgather/NeMo docs (search snippets); both stress `torch.compile` is needed and that small matmuls lose. Forgather notes a recipe bug in torchao 0.16.0 (`rowwise_with_gw_hp` with 3D inputs). No published 4090 benchmark found.
- FlashAttention-2 works on Ada; FA3/Hopper kernels do not. PyTorch SDPA picks FA2 or cuDNN backend; test both.
- modded-nanogpt / nanochat: both are Muon-based; nanochat runs single-GPU unchanged (8x slower than 8xH100 node). They do not publish 4090 numbers. Useful as code references, not as throughput sources.
- Liger / CCE: fused linear-cross-entropy matters most with Qwen-size vocab (151k); at 0.6B with vocab 151k the LM head is ~25% of the params [I: 151,646 x d]. Use a smaller vocab (e.g., 32-64k code tokenizer) to save FLOPs and memory [I].

### 3.2 Optimizers

- Muon/SOAP are the only optimizers that beat tuned AdamW substantially (Wen et al. [M]); Lion and Schedule-Free: **not reported in what I read**; the paper's own conclusion is that most alternatives gain <=1.1-1.2x. Don't spend budget on them.
- Gain shrinks with scale: ~1.4x (0.1B) -> ~1.1x (1.2B) at up to 8x Chinchilla. At our 0.35-0.7B this suggests ~1.15-1.3x [I interpolation].
- Moonlight (2502.16982): matching AdamW update RMS (scale 0.2*sqrt(max(A,B))) and decoupled weight decay lets you reuse AdamW LR/wd; ~2x claim vs their AdamW baseline. Open code: github.com/MoonshotAI/Moonlight.
- Memory [I]: AdamW keeps m,v (8 B/param fp32; 4 B bf16; ~2 B 8-bit). Muon keeps one momentum (4 B fp32 / 2 B bf16) for matrices; embeddings/lm_head/norms still use AdamW. Newton-Schulz step costs a few % of step time at this size (**measure**; not sourced).
- Per-step caveat: NS iterations on large batch-accumulated updates run only once per optimizer step, so overhead falls with grad accumulation [I].
- Hyperparameter tuning is needed per optimizer (Wen et al.). Plan a tiny LR/WD sweep at 100M scale (a few GPU-h) and transfer with muP-like scaling (not verified here).

### 3.3 Memory tricks for 1B+ on 24 GB

Rough budget [I], 1.0B params, bf16 weights + fp32 master + fp32 AdamW: 2+4+8+2 (grads) = 16 GB; Muon: ~12 GB; bf16 moments or 8-bit: ~9-10 GB. 1.5B: 24 / 18 / ~14 GB. Activations at seq 2048, per-layer, scale with micro-batch; use selective recompute (SwiGLU/norm) before full block recompute.
- LLMQ Table 7 [M]: on the 4090, 0.5B and 1.5B need no recompute/offload at batch 16/4; 3B BF16 needs SwiGLU recompute + offload m,v; 3B FP8 offloads m,v,master; 7B needs block recompute + offloading everything. So **<=1.5B is comfortably in-GPU; 3B+ requires offload**.
- Costs [I; sourced throughput only in aggregate]: full-block recompute ~ +25-33% FLOPs (~-20-25% tok/s); selective recompute ~ +5-10%; PCIe offload hidden by copy engines in LLMQ but ~-10-30% elsewhere. 8-bit Adam (bitsandbytes) saves ~6 B/param with ~no quality loss in the paper, small time overhead.
- Fused CE (Liger / CCE) removes the logits tensor: at vocab 151k, micro-batch 8x2048 tokens, fp32 logits = ~9.9 GB without fusion [I computed]. Essential unless vocab is shrunk.
- Sequence packing with document masks (varlen FA2) avoids padding waste; gradient accumulation is free apart from the optimizer-step amortization.

### 3.4 Data pipeline

[I] Needs: 30k tok/s x 4 B (uint32 ids, Qwen vocab) = 120 KB/s: trivial. Use pre-tokenized `np.memmap` shards (uint16 if vocab<65,536 else uint32), pre-shuffled at document-chunk granularity, a shard index for resume, pinned-memory prefetch thread (2-4 batches ahead), `torch.compile`-safe fixed shapes. The only real risk is on-the-fly tokenization or disk random reads; pre-tokenize everything offline, keep the shards on NVMe. FIM transformation and document packing should happen at pretokenization time. Verify GPU never waits via `nvidia-smi dmon`/profiler: stall <1%.

### 3.5 Power, thermals, reliability

No source gives a 380 W result. LLMQ reports **no power-limit experiments** [M] and only notes thermal/power throttling on L40S. [I] Perf-per-watt on Ada is concave: a 380 W cap on a 450 W card typically costs a few percent throughput (UNVERIFIED, measure; see 7e). Long-run: checkpoint every 15-30 min (model, optimizer, RNG, data-loader shard/offset, step), keep 2 rotating + milestone saves, atomic write (tmp then rename), auto-resume wrapper script, NaN/loss-spike guard (skip step, roll back), log GPU temp/clocks/ECC-less memory errors; run `torch.cuda.memory` fragmentation guard (`expandable_segments:True`). With a 2-4 week run, plan for at least one reboot/crash.

### 3.6 Compute-optimal vs over-trained: model size x tokens

Hardware: 165 TFLOPS BF16 dense peak, 330 FP8 dense. 6ND (ignores attention, ~5-15% extra at seq 2k for these sizes). N = non-embedding-ish effective params.

Throughput columns: **A = conservative** = 40% MFU BF16 PyTorch+compile (I; 66 TFLOPS), **B = LLMQ-class** = measured BF16 (0.5B,1.5B rows [M]; 0.35B and 1.0B [I] interpolated at 70-75% MFU), **C = LLMQ FP8** (0.5B,1.5B [M]; 1.0B [I]).

| N (model) | A tok/s (40% MFU) | B tok/s (BF16 ceiling) | C tok/s (FP8 ceiling) | Tokens in 300 / 500 / 800 GPU-h: A | B | C |
|---|---|---|---|---|---|---|
| 0.35B | 31k | ~55k [I] | ~65k [I] | 34 / 57 / 90 B | 59 / 99 / 158 B | 70 / 117 / 187 B |
| 0.5B | 22k | 39k [M] | 47k [M] | 24 / 40 / 63 B | 42 / 70 / 112 B | 51 / 85 / 135 B |
| 0.6B | 18k | ~32k [I] | ~40k [I] | 20 / 33 / 53 B | 35 / 58 / 92 B | 43 / 72 / 115 B |
| 1.0B | 11k | ~21k [I] | ~29k [I] | 12 / 20 / 32 B | 23 / 38 / 60 B | 31 / 52 / 84 B |
| 1.5B | 7.3k | 14k [M] | 20k [M] | 8 / 13 / 21 B | 15 / 25 / 40 B | 22 / 36 / 58 B |

Tokens/param at 500 GPU-h (A / C): 0.35B 163 / 334; 0.5B 80 / 170; 0.6B 55 / 120; 1.0B 20 / 52; 1.5B 9 / 24. Chinchilla optimum is ~20 tok/param.

Considerations:
- Over-training is well-behaved: loss extrapolates reliably up to 32x over-training at 1.4B (Gadre) and, for deployment-heavy use, smaller+longer is right (Sardana; improvements up to 10,000 tok/param). Production small models are 1000s of tok/param (SmolLM2 1.7B: 11T tokens; Qwen2.5-Coder: >5.5T).
- Our budget (20-150B tokens) is 100-1000x below those; so at our scale **we are in the regime where more parameters at fixed compute usually still lowers loss** until ~20-50 tok/param, beyond which diminishing returns favor smaller. [I] A defensible compromise: ~0.6-0.8B at ~60-100 tok/param (500 GPU-h => 45-70B tokens with FP8/optimized stack).
- Code specifics: a code-first small model gets most skill from data quality (Stack-Edu-style filtering) and from repeated epochs of high-quality code (Muennighoff data-constrained scaling, not re-verified here). Mixing ~10-20% general text/math is typical [I].
- Distillation (2502.08606 [M abstract only]): for one student with a teacher that already exists, distillation outperforms supervised up to a compute level scaling with student size; the paper does not make our 4090 teacher-inference cost free. Teacher forward cost 2*N_t per token; with a 7B teacher on the same 4090, teacher throughput is ~2.7k-4.3k tok/s FP8 training-equivalent (LLMQ 7B numbers; inference is ~3x cheaper than training per token, i.e. ~10-15k tok/s [I]) which is below the student's own 30k tok/s, so online KD would be teacher-bound. Prefer: cache top-k (k~32-64) teacher logits for a 5-20B-token subset (disk: 20B x 64 x (2+2 B) = ~5 TB [I]: too big; use k=16 and 5B tokens ~ 0.3 TB), or use a small teacher (<=1.5B). Evaluate in a small ablation first.

## 4. Contradictions / open questions

- LLMQ MFU of 70-80% BF16 on a 4090 is much higher than typical PyTorch reports (~40-55%) and may rely on boost clocks/lower effective power; verify on our card at 380 W.
- Muon "2x" (Moonshot) vs "<=1.1x at 1.2B" (Wen et al.). Resolution likely: baseline tuning and tokens/param. Our 0.5-1B scale should land ~1.1-1.3x.
- FP8 benefit: +20% at 0.5B vs +42% at 1.5B (LLMQ) but LLMQ's FP8 has lower MFU; torchao on H100 shows <1x at small shapes. For d_model <= 1024 FP8 may be a wash in PyTorch.
- FP8 convergence evidence is only 1.5B/10B tokens; effect on code evals at 50B+ tokens unknown.
- MoE efficiency on a 4090 is unmeasured in all sources I opened.
- No measured source for 380 W cap, long-run reliability of a single 4090 for weeks.
- Not covered/opened: torchtitan numbers, Karpathy llm.c 4090 numbers, SOAP paper, Schedule-Free paper, Lion paper (cited only through Wen et al. summary). Mark any claims about them UNVERIFIED.

## 5. Recommended stack (first try) [partly I]

- **Framework**: PyTorch (latest stable, pin exact version in lockfile; need >=2.4 for good compile/FlexAttention), CUDA 12.x, Triton matching; own ~600-line trainer in nanochat/modded-nanogpt style (do not use HF Trainer: LLMQ shows LLaMA-Factory ~25-35% slower).
- **Attention**: FlashAttention-2 (`flash-attn` 2.x varlen with document masking) or SDPA FA2/cuDNN backend; test both; window/short-long attention as in modded-nanogpt only if cheap.
- **Kernels**: `torch.compile` for the full model; Liger-Kernel (RMSNorm, SwiGLU, RoPE, fused linear CE) or Apple cut-cross-entropy for the loss; shrink vocab to 32-64k.
- **Precision**: BF16 baseline; A/B torchao `float8` rowwise (or TransformerEngine, or port LLMQ ideas) for linears with E4M3 fwd/bwd, master weights bf16/fp32, LM head and embeddings in bf16. Switch to FP8 only if >=15% end-to-end gain and loss gap <0.01 nats at 1B tokens.
- **Optimizer**: Muon/NorMuon for 2D hidden matrices (Moonlight scaling, wd ~0.1, lr via AdamW-matched RMS) + AdamW for embeddings/head/norms; WSD (warmup-stable-decay) schedule so you can branch decay anytime; bf16 states.
- **Batch/seq**: seq 2048-4096, ~0.5M tokens/step via grad accumulation; micro-batch as large as fits with selective recompute.
- **Data**: pre-tokenized uint16 memmap shards, doc-packing with masks, resumable sampler.
- **Ops**: GPU power limit 380 W via `nvidia-smi -pl 380` (verify), checkpoint every 20 min, watchdog + auto-resume.

## 6. Not-to-do list
No 8-bit Adam if using Muon (state already small). No CPU offload below 3B. No Lion/Schedule-Free experiments (no evidence of gain at our scale in what I read).

## 7. Benchmarks <=10 GPU-h total (settle the unknowns)

a. (1.5 h) **BF16 MFU ladder**: 0.35/0.6/1.0/1.5B dense, seq 2048, compile on, FA2 vs SDPA, micro-batch sweep, 200 steps each; record tok/s, MFU, peak memory, clocks, watts. Compare to LLMQ table.
b. (1.5 h) **FP8 A/B**: same models with torchao float8 rowwise (and TE if installable); also 300M-token loss comparison at 0.35B (BF16 vs FP8) to see loss gap and speedup at d_model 1024-2048.
c. (1 h) **Fused CE**: vocab 32k vs 151k, Liger vs CCE vs compiled naive: tok/s and memory.
d. (1.5 h) **Optimizer step overhead & quality**: AdamW vs Muon vs NorMuon at 0.12B/2-3B tokens, tuned LR each; measure step-time overhead of Newton-Schulz; expect 1.1-1.4x token efficiency.
e. (1 h) **Power**: 450/400/380/330 W cap vs tok/s and temperature, 20 min each on the 1B model.
f. (1 h) **Memory/recompute**: 1.0B and 1.5B with none/selective/full recompute and bf16 vs fp32 states: find the max micro-batch and cost.
g. (1 h) **MoE probe**: tiny MoE (e.g., 8 or 16 small experts, top-2, ~0.3B active-equivalent) with grouped GEMM/MegaBlocks-style kernels: MFU vs dense; decides whether MoE is feasible at all.
h. (0.5 h) **Data loader stall**: run with real shards, confirm GPU util >98%, test kill/resume reproducibility.
i. (optional, 1 h) Teacher throughput: Qwen teacher forward tok/s on the 4090 to price online KD vs cached logits.
