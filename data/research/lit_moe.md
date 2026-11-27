# Literature survey: Mixture-of-Experts at SMALL scale on one 24 GB GPU

Date of survey: 2026-11-26. Topic: MoE with total <= ~4B, active <= ~0.5B, trained from scratch on one RTX 4090.
Convention: **[M]** = measured in the cited source, **[I]** = my inference/arithmetic, **UNVERIFIED** = not opened/confirmed.

---------------------------------------------------------------------
## 1. Executive summary

1. **Recommendation: build the MoE, but as a gated bet, not a default.** Run the 1-GPU-h kernel microbenchmark and the ~8 GPU-h tiny-scale MoE-vs-dense pair (section 7) first. Confidence that MoE beats dense at equal GPU-hours on a 4090: **~50%**. Confidence that it beats dense at equal tokens and equal active params: **~95%**.
2. **Memory, not FLOPs, is the binding constraint.** With fp32 master weights and AdamW (16 B/param) only ~1.1B *total* params fit in 24 GB. With Muon (12 B/param) ~1.5B fit. The "<= 4B total" envelope is unreachable without CPU offload or 6-8 B/param tricks (section 4).
3. **Equal-token advantage is large and well measured, equal-wall-clock advantage is much smaller.** OLMoE at 1.3B active/6.9B total reached dense quality with ~3x fewer tokens but ran at 23.6k vs 37.5k tok/s/GPU (63% of dense) [M], so net ~1.9x wall-clock. Marin's OLMoE-vs-OLMo 1B run on TPU needed ~20 h before MoE overtook dense on wall-clock [M].
4. **At our scale the leverage is modest.** Fitted Efficiency-Leverage law: loss falls monotonically as activation ratio falls (0.8% best), but the compute-budget term reduces EL at small budgets. Our full run is ~1e20 FLOPs, the bottom of the tested 3e17-3e20 range. For a 25% activation ratio expect EL of only ~1.5-2x [I].
5. **Best-validated small config: MobileMoE-S (Meta, 2026)**: d=768, 20 layers, 60 routed experts (hidden 384, i.e. granularity 8) top-4 + 1 shared, sigmoid router, aux-loss-free bias, z-loss 1e-4. 272M active/1.3B total. It matches Qwen3.5-0.8B (749M active): 46.5 vs 46.4 base average [M].
6. **Router recipe consensus (DeepSeek-V3/V4, MobileMoE, NanoColibri): sigmoid-type scoring + per-expert bias for balancing (update ~1e-3) + tiny z-loss, dropless.** Do not use per-micro-batch aux loss on a code-heavy mixture (Qwen "Demons in the Detail": it forces code tokens to spread across all experts).
7. **Shared experts: exactly one** (Ling: best non-zero ratio; MobileMoE: chosen; OLMoE: neutral/slightly worse; Qwen3: none). **Granularity: g about 8** (Ling optimum 8-12 in their definition; MobileMoE g=8, g=16 costs +50% step time for no loss gain). **Dense-first layers: 0-1** at our compute (Ling: optimum 0 at 1e18 FLOPs).
8. **Upcycling**: at <=100B tokens upcycling is probably competitive early, but OLMoE saw scratch MoE overtake upcycled after ~500-600B tokens (25% of dense compute) [M]. We have no big dense checkpoint, so only worth testing if the dense run already exists. Cheap ablation in section 7.
9. **Does MoE help code?** No direct evidence found. Qwen3-30B-A3B base EvalPlus 71.45 vs Qwen3-14B dense 72.23 [M]: code is "1/5 active params" like everything else. OLMoE shows GitHub-specialized experts exist [M]; OpenMoE saw almost none [M, via search].
10. **Inference on Mac**: the only direct small-MoE llama.cpp measurement (OLMoE-1B-7B on M2 Pro) shows MoE ~10% *slower* than a same-active-params dense 1B [M]. MoE wins only against dense models of equal *quality* (bigger active). Expect no big decode win for a 1B-total MoE; a modest one if comparing against a 0.6-0.8B dense [I].

---------------------------------------------------------------------
## 2. Paper table

| Title | arXiv / URL | Date | Key finding (numbers) | Relevance | Verified |
|---|---|---|---|---|---|
| OLMoE: Open MoE Language Models | 2409.02060 | 2024-09 (v2 2025-03) | 1.3B active/6.9B total, 64 experts top-8, dropless token-choice, LBL a=0.01, z-loss 0.001 (2% slower). MoE = dense quality with 3x fewer tokens; 23.6k vs 37.5k tok/s/GPU. 8 -> 32 experts ~+10% HellaSwag/MMLU; 32 -> 64 +1-2%. Shared expert slightly worse. Upcycling: scratch overtakes at ~500-600B tokens. QK-norm -10% throughput; trunc-normal init std 0.02 | Highest: ablations at ~1B active | Y (opened, first 100k chars) |
| Scaling Laws for Fine-Grained MoE | 2402.07871 | 2024-02 | L(N,D,G); optimal G=8 at 3e18 FLOPs, G=16 at 2e20-1e21 (E=64 expansion); MoE can under-perform dense on short schedules; routing cost bottlenecks at high G | Granularity; warns of small-scale regime | Y |
| Towards Greater Leverage: Scaling Laws for Efficient MoE (Ling, Efficiency Leverage) | 2507.17702 | 2025-07 (rev 2025-10) | 300+ models up to 28B; EL=C_dense/C_moe; optimal granularity ~12 (their G=2*d_model/d_expert); lowest activation ratio always best in loss; 1 shared expert (16.7% share <1e20 FLOPs); dense-first 0 at 1e18, 2-3/60 at 3e20; Ling-mini-beta 0.85B active matches 6.1B dense (>7x) | Design-space guide | Y (opened; router appendix truncated) |
| Joint MoE Scaling Laws: MoE Can Be Memory Efficient | 2502.05172 | 2025-02 | Up to 2.7B active/5.0B total (280+ runs). For fixed memory, E<=8 MoE beats dense overtrained; at 1e22 FLOPs memory-optimal E=4 for a 24 GB GPU (inference memory), 16 for 80 GB | Memory-constrained E choice | Y |
| Auxiliary-Loss-Free Load Balancing | 2408.15664 | 2024-08 | Bias on routing scores, updated from recent load; better loss and balance than aux-loss on 1B (100B tok) and 3B (300B tok) MoEs | Router | Y (abstract via search) |
| DeepSeek-V3 Technical Report | 2412.19437 | 2024-12 | 1 shared + 256 routed, top-8, expert dim 2048, first 3 layers dense, sigmoid affinity, bias speed 1e-3 (0 for last 500B), seq-wise loss 1e-4, no token dropping, FP8 | Reference recipe | Y |
| DeepSeek-V4 | 2606.19348 | 2026 | 1.6T/49B and 284B/13B; Muon; sqrt(softplus) affinity instead of sigmoid; first layers = hash-routed MoE (secondary sources) | Router/optimizer trend | Y for abstract; routing details from secondary sources only (UNVERIFIED) |
| Qwen3 Technical Report | 2505.09388 | 2025-05 | 30B-A3B: 48 layers, 128 experts top-8, **no shared expert**, global-batch LBL. MoE base ~= dense with 1/5 active params. EvalPlus 71.45 (30B-A3B) vs 72.23 (14B dense); MBPP 74.40 vs 73.40 | Code relevance | Y |
| Demons in the Detail: Load Balancing Loss | 2501.11873 | 2025-01 | Micro-batch LBL forces domain tokens (code) across all experts; global-batch LBL improves ppl and specialization (up to 42.8B/400B tok) | Code specialization | Y (search abstract) |
| MobileMoE: Scaling On-Device MoE (Meta) | 2605.27358 | 2026-05 (v2 2026-11-24) | S/M/L 0.27/0.53/0.92B active, 1.3/2.8/5.3B total; 6T tokens; sweet spot E=4-8, g=8, 1 shared; sigmoid + aux-free bias 1e-3 + z-loss 1e-4, fp32 router; g=16 = +50% step time; S 46.5 vs Qwen3.5-0.8B 46.4; decode 2.2-3.4x vs dense MobileLLM-Pro on phones | Closest to our target | Y (opened; appendices truncated) |
| CoSMoEs: Compact Sparse MoE | 2503.00245 | 2025-02 | At 200M and 1.4B active, MoE > FLOP-aligned dense by >=2.35% avg abs. | Small-scale support | Y (abstract only) |
| Does MoE Actually Help Inference on Consumer/Edge HW? | 2606.21428 | 2026-06 | OLMoE-1B-7B vs dense, llama.cpp: M2 Pro ~10% slower than Llama-3.2-1B; Jetson Orin Nano -31%, 2.1x energy; routing <9% of MoE block | Mac inference | Y (abstract) |
| Revisiting MoE and Dense Speed-Accuracy Comparisons | 2405.15052 | 2024-05 | Compares by step time; 3D sharding keeps MoE step-time overhead within ~20%; 1.6B/256E 2.06x faster than dense 6.4B at better CoreEN | Wall-clock framing (TPU, large) | Y |
| Marin: MoE vs Dense 1B (W&B report) | wandb.ai/marin-community | 2025 | 2T tokens, TPU v5e-128; dense much faster per step, MoE overtakes on wall-clock at ~20 h; small experts lower MFU | Wall-clock reality | Y (no MFU numbers) |
| MegaBlocks | 2211.15841 | 2022-11 | Dropless block-sparse MoE; up to 40% over Tutel, 1.8-2.4x over dense for same loss (A100) | Kernel baseline; sparse kernels A100-only in some forks | Y (search abstract) |
| Scattered MoE (ScatterMoE) | 2403.08245 | 2024-03 | Triton fused grouped GEMM+scatter; +38.1% vs MegaBlocks (8xA100), lower memory, better with granularity | Kernel candidate | Y (search abstract) |
| Scaling Laws for Upcycling MoE LMs | 2502.03009 | 2025-02 | Upcycling better below a token threshold, scratch wins above; interaction term limits upcycling at large budgets (no numeric cutoff in abstract) | Upcycling | Y (abstract only) |
| Upcycling LLMs into MoE (NVIDIA, virtual-group init) | 2410.07524 | 2024-10 | Fine-grained upcycling init; better than continued dense training | Upcycling method | UNVERIFIED beyond search snippet |
| Sparse Upcycling (Google) | 2212.05055 | 2022-12 | Original method | Background | search only |
| Muon is Scalable (Moonlight 3B/16B-active... i.e. 16B total, 3B active) | 2502.16982 | 2025-02 | Muon ~2x sample efficiency vs AdamW (~52% FLOPs); 5.7T tokens; MIT license | Muon on MoE | Y (search; model card numbers) |
| Hyperparameter Transfer with MoE Layers | 2601.20205 | 2026-01 | muP-like transfer of init scale and LR across width, depth, sparsity, expert width; tested with AdamW and Muon baselines | Cheap HP tuning | Y (search only) |
| NanoColibri (HF blog "2.7B MoE for $200") | huggingface.co/blog/vovaRL/hybernation-models-blog | 2026 | 2.7B/0.34B active, 24 layers (1 dense), d=1024, 64 experts of width 512 top-2 + shared 2048, sigmoid + aux-free bias; 5.2B tokens, ~90 H100-h; beats Pythia-410M (6.3B tok) on 5/7 tasks. Top-1 training starves router of gradient | Direct small-budget analogue; blog, not peer reviewed | Y (opened) |
| OpenMoE | 2402.01739 | 2024-02 | Little domain specialization even for code languages | Code specialization | search snippet only |
| gpt-oss model card | 2508.10925 | 2025-08 | 120b: 128 experts, 5.1B active; 20b: 32 experts, 3.6B active; MXFP4 expert weights | Context | Y (partial; top-4 UNVERIFIED) |
| Granite 3.0 MoE (1B-A400M, 3B-A800M) | IBM announcement | 2024-10 | 1B/0.4B and 3B/0.8B active, >10T tokens | Existence proof at our active size; expert counts UNVERIFIED | Partial |
| Mixtral, DeepSeek-V2, Phi-3.5-MoE, Llama 4, MiniCPM-MoE | not opened | - | Not checked in this session; no numbers used | - | UNVERIFIED |

---------------------------------------------------------------------
## 3. Findings by sub-question

### 3.1 Design space

**Number of experts / sparsity.**
- OLMoE [M]: 8 experts top-1 -> 32 top-4 gives ~10% on HellaSwag/MMLU at 130B tokens; 32 -> 64 top-8 only +1-2%.
- MobileMoE [M]: sweet spot is E (expansion, total/active expert params) of 4-8, diminishing beyond 8; sweep E in {1..32}, g in {1..16}, 100-500B tokens, 0.3/0.5/0.9B active. They capped E at 32 only for INT4 memory. This is the only scaling study I found with active <= 0.9B.
- Ling [M]: lower activation ratio is always better in loss at fixed compute (tested 0.8%-100%), so the limit on sparsity for us is memory, not quality.
- Joint MoE laws [M]: at fixed memory, E<=8 beats dense even if the dense is overtrained; the memory-optimal E depends on the budget (24 GB inference memory -> E=4 at 1e22 FLOPs).
- Our regime [I]: memory cap ~1.1-1.5B total, so total/active ~4-5 is what is reachable. That sits at the lower end of the sweet spot, so we are not sparsity-limited in the "too sparse" direction.

**Granularity / expert size.**
- Krajewski [M]: standard "expert = dense FFN size" is rarely optimal; optimal G=8 at 3e18 FLOPs and 16 at >=2e20 (their G is d_ff/d_expert). Ling [M]: ~12 in their halved definition (G=2*d_model/d_expert), stable. MobileMoE [M]: g=8, g=16 costs +50% step time with negligible gain. OLMoE: 64 experts of d_ff/8 = granularity 8 (experts 1024 wide at d=2048).
- Warning [M, Krajewski]: at high G, routing/dispatch cost dominates wall-clock. On one GPU with small d_model this is worse, because expert matrices (e.g. 1024x512) are tiny and grouped-GEMM tiles are poorly filled [I]. Practical optimum for us is probably g=4-8 and expert hidden >= 512 [I].

**Shared experts.** Ling: zero is suboptimal, best is the lowest non-zero share (~1/6 of active expert compute below 1e20 FLOPs). MobileMoE: 1 shared (4x routed width) lowers loss at fixed compute. OLMoE: slightly worse, no clear gain. Qwen3: dropped them, relying on global-batch LBL. DeepSeek-V3/V4: 1 shared. Verdict: 1 shared expert, cheap, helps small-scale loss [consensus of 3 studies].

**Top-k.** Typical 4 (MobileMoE, with 60 routed) or 8 (OLMoE, Qwen3, DeepSeek). NanoColibri: train with top-2 even if serving top-1, because with top-1 and renormalized gates the gate value is constant and the router gets almost no LM gradient [M, blog]. Our pick top-4 + shared.

**Dense-first layers.** DeepSeek-V3: 3 dense; Ling [M]: effect minor, optimum 0 at 1e18 FLOPs, 2-3 of 60 at 3e20. NanoColibri: 1 dense of 24. OLMoE [M]: without balancing loss all first-layer tokens go to one expert (collapse is worst in layer 0). Pick: layer 0 dense (cheap: 1 of ~18 layers) [I].

**Router.** Softmax top-k (OLMoE, Mixtral, Qwen3) vs sigmoid + bias (DeepSeek-V3, MobileMoE, NanoColibri) vs sqrt-softplus (DeepSeek-V4). I found no clean small-scale softmax-vs-sigmoid ablation (the OLMoE page did not cover it). Evidence for aux-loss-free bias: DeepSeek 1B/3B ablations better than LBL [M, abstract]; MobileMoE and NanoColibri use it successfully at 0.3B-0.9B active with healthy load [M]. Z-loss: OLMoE 0.001 (2% throughput, fewer spikes, better loss) [M]; MobileMoE 1e-4 with fp32 router [M]; DeepSeek-V3 uses a tiny seq-wise loss 1e-4 on top of bias.

**Capacity/dropless.** OLMoE and DeepSeek-V3: dropless. MobileMoE pretrains with drop-and-pad, capacity factor 1.5 (needed for expert-parallel static shapes), dropless in SFT [M]. On one GPU, dropless via grouped GEMM is natural and removes a quality concern; capacity-padded is only useful for static-shape `torch.compile` [I].

### 3.2 MoE vs dense at equal FLOPs and equal GPU-hours

**Equal tokens (measured).** OLMoE: ~3x fewer tokens to match [M, 1.3B active]. Qwen3: 1/5 active params matches dense [M, large]. MobileMoE: 0.27B active ~= 0.75B dense on a 14-benchmark average (46.5 vs 46.4); 0.53B ~ beats 1.9B (55.4 vs 53.3) [M, but different data/recipes, so not a controlled ablation]. CoSMoEs: >= +2.35% abs vs FLOP-matched dense at 0.2B and 1.4B active [M, abstract].

**Equal wall-clock (measured, but only on big hardware).**
- OLMoE: throughput 63% of dense -> ~1.9x net [M].
- Apple axlearn: step-time overhead 6-17% with tuned 3D sharding at small scales, up to 20% [M, TPU]. They conclude MoE is 2-3.5x faster at equal quality.
- Marin: dense much faster per step; crossover at ~20 h on v5e-128; small experts lower MFU [M].
- MobileMoE: g=16 -> +50% step time [M].
- All of these use hundreds of accelerators with EP/all-to-all. **Single-GPU is different: no all-to-all, but also no EP to give each GPU large per-expert batches.** Per-expert token count = tokens_per_step * k / E. With 32k tokens, k=4, E=32 -> 4k tokens per expert, so GEMMs are 4096 x 1024 x 512: small but acceptable for grouped GEMM [I].

**Single-GPU kernel numbers I could find: essentially none.** I did not find any published tokens/s or MFU for training a <1B-active MoE on a single consumer GPU.
- PyTorch Triton persistent grouped GEMM: 1.42-2.62x over a naive loop on 16B DeepSeek-V3-style, 8xH100, FSDP2 [M, blog]. Naive per-expert loop is the thing to beat.
- `torch.nn.functional.grouped_mm` (bf16, SM>=80) exists in PyTorch >= 2.11 docs: it supports jagged expert groups, so Ada (SM89) qualifies [M, docs listing; docs disagree on mat_b layout, check at use].
- ScatterMoE: +38.1% over MegaBlocks sparse on 8xA100, lower memory [M, search]. MegaBlocks block-sparse kernels were A100-only in the Databricks README, and Hopper users are told to use grouped GEMM [M]; Ada support UNVERIFIED.
- FusedXpert (SC25 poster): single-GPU but for inference/fine-tuning, A30 [M, search].
- Liger-Kernel, FlashMoE, torchtitan 4090 MoE MFU: **no data found**.
- Kernels exist, so the cost is not impossible, but the number I need (MFU of a d=1024, expert 512 grouped GEMM on Ada) must be measured: ablation A1.

**Estimates for us [I]**: 4090 effective dense ~66 TFLOPs (40% MFU, per BRIEF).
- Dense 0.6B (non-emb ~0.5B): ~6*0.55e9=3.3 GF/token -> ~20k tok/s. 500 GPU-h = 36B tokens, ~1.2e20 FLOPs.
- MoE 1.06B total/0.22B non-emb active (+0.05B emb): ~1.6 GF/token ideal -> ~41k tok/s at 40% MFU. If MoE layers reach only ~60% of dense efficiency and attention/embeddings stay efficient, ~25-30k tok/s -> 500 GPU-h = 45-54B tokens.
- Equal-token loss of a 0.22B-active, 1.06B-total MoE at E~4 plausibly sits between a 0.5B and 0.8B dense [I, from OLMoE 3x/MobileMoE]. So at 500 GPU-h, MoE ~ matches or slightly beats a 0.6B dense *if* kernel efficiency holds; if it falls to 40%, it loses. That is why A1 is a go/no-go gate.

### 3.3 Upcycling vs scratch

- OLMoE [M]: OLMo-1B (2T tokens) upcycled to 8 experts top-2 and trained 610B more tokens; scratch MoE catches up at ~500B and overtakes at ~600B, i.e. after ~25% of the dense model's compute (vs the 120% Komatsuzaki reported). So upcycling is only an early advantage.
- Liew et al. 2502.03009 [M, abstract]: upcycling better below a token budget, scratch better above; interaction between dense and upcycled data limits it at large budgets.
- NVIDIA 2410.07524: fine-grained experts need virtual-group init + weight scaling, otherwise performance drops after the structure change [snippet only, UNVERIFIED].
- Ours [I]: total budget ~50B tokens is below OLMoE's 500B crossover, so upcycling would be ahead in time-to-loss. But (a) the resulting MoE inherits the dense d_model/layers and its dense FFN is cut into fine-grained pieces, and a 0.6B dense checkpoint partitioned 8x plus replicated experts exceeds our memory cap unless total stays ~1.2B; (b) it entangles the "one dense and one MoE" comparison (the MoE is no longer independent). Recommend: test only if the dense run already exists (ablation A5).

### 3.4 Stability, collapse, specialization on code vs NL

- Balance collapse: OLMoE [M] without LBL, all layer-0 tokens go to one expert. DeepSeek bias method [M] avoids interfering gradients. NanoColibri [M, blog] aux-free kept dead-expert fraction low at 2.7B.
- Stability tricks at ~1B scale (OLMoE [M]): z-loss 0.001, QK-norm (-10% throughput, helps stability), truncated-normal init std 0.02 (plain normal diverged at ~450B tokens), AdamW eps 1e-8 (1e-5 hurt), grad clip 1.0, RMSNorm (-15% vs non-parametric LN). At our 20-50B-token scale the divergence risk is lower [I], but z-loss and fp32 router are cheap insurance.
- Router in fp32 [M, MobileMoE]; keep router and embeddings out of FP8.
- Muon + MoE: Moonlight trained 16B/3B-active MoE with Muon [M]; DeepSeek-V4 uses Muon [M, abstract]. A 2026 ICML paper argues Muon gives more balanced expert usage (search snippet, UNVERIFIED). Some implementations use AdamW for the 2D router weight and report no significant difference [search snippet, UNVERIFIED].
- Global vs micro-batch balancing [M, Qwen]: micro-batch LBL forces each micro-batch (even a code-only one) to use all experts; global-batch improves ppl and specialization. With bias-based balancing, the load statistic is naturally accumulated over the whole optimizer step (as DeepSeek does), so this is a point in favor of aux-free for a code-heavy mix [I]. If LBL is used, accumulate counts over gradient-accumulation micro-batches.
- Specialization: OLMoE [M]: strong domain/vocabulary specialization (a layer-0 expert ~100% arXiv; GitHub/arXiv experts co-activate in layer 7), while Mixtral showed near-uniform domain routing. OpenMoE [snippet]: no code-language specialization. **No paper I found shows MoE helps code more than natural language.** MobileMoE evaluated HumanEval/MBPP but its code deltas were not in the parts I read.
- Code relevance [I]: code needs capacity for many languages and APIs (memorization), which is where total params (not active) help; so a 1B-total/0.25B-active MoE is a plausible fit for knowledge-heavy code, but reasoning-heavy HumanEval-type skill tracks active compute and depth. Qwen3: EvalPlus 71.45 (A3B) vs 72.23 (14B dense) [M] says "1/5 active" holds for code at 30B scale.

### 3.5 Inference on Mac / llama.cpp

- Direct measurement [M]: OLMoE-1B-7B (1.3B active/6.9B total) under llama.cpp on M2 Pro is ~10% slower than Llama-3.2-1B; on Jetson Orin Nano 31% slower with 2.1x energy per token; routing <9% of MoE-block compute; cost follows total params on bandwidth-bound devices (single-batch decode touches many experts per token after prefill/long context, KV cache, dispatch).
- MobileMoE [M]: vs dense MobileLLM-Pro at comparable INT4 weight memory and accuracy (44.0 vs 45.5), 2.2-3.4x faster decode and 1.8-3.8x faster prefill on phone CPUs. So MoE wins when the baseline dense model must be larger in total weight memory to reach the same quality.
- Large-MoE Apple numbers (secondary, unreliable): Qwen3-30B-A3B ~35-42 tok/s on M4 Pro/Max, ~62 on M5 Max (Ollama), MLX ~3x faster than llama.cpp Metal in some blog reports [search snippets, UNVERIFIED]. Not comparable to our scale. No M5 llama.cpp numbers for 1-3B MoE exist in what I found.
- Our expectation [I]: single-token decode is memory-bandwidth bound. A 1.06B-total MoE at Q4 (~0.6 GB) reads ~0.15-0.25 GB per token and for 0.27B active with 4 of 32 experts+shared; a 0.6-0.8B dense at Q4 reads ~0.35-0.45 GB. Both should reach hundreds of tok/s on an M5, dominated by Metal kernel-launch and mul_mat_id overhead rather than bandwidth. Do not expect more than ~1.2-1.5x decode advantage; expect equal or worse for batch>1. Convert test is cheap: llama.cpp supports OLMoE, Qwen3-MoE, Granite-MoE (arch support for our custom config needs a converter, UNVERIFIED).

---------------------------------------------------------------------
## 4. Memory math (24 GB RTX 4090, ~23.5 GB usable)

Bytes per parameter (P = total params incl. all experts; embeddings small, ignored in optimizer split):

| Recipe | Weights | Grads | Optimizer state | Total B/param |
|---|---|---|---|---|
| R1 AdamW, fp32 master, fp32 grads, fp32 m+v | 4 | 4 | 8 | **16** |
| R2 AdamW, fp32 master, bf16 grads, fp32 m+v | 4 | 2 | 8 | 14 |
| R3 AdamW fp32 master, bf16 grads, 8-bit m+v (bitsandbytes-style) | 4 | 2 | 2 | 8 |
| R4 Muon, fp32 master, fp32 grads, fp32 momentum (router/emb/norms on AdamW, small) | 4 | 4 | 4 | **12** |
| R5 Muon, fp32 master, bf16 grads, bf16 momentum | 4 | 2 | 2 | 8 |
| R6 Muon, pure bf16 weights (+stochastic rounding/Kahan), bf16 grad, bf16 momentum | 2 | 2 | 2 | 6 |

Plus a working bf16 weight copy if using autocast with fp32 masters (+2 B/param, R1/R4 add this unless the model casts per-op; I assume per-op casts are fused/recomputed and do NOT add it, so R1 = 16 is optimistic by up to 2).

Non-state reservations [I]: CUDA context + allocator slack ~1.5 GB; activations with gradient checkpointing per block at 16k tokens/micro-batch, d=1024, 18 layers ~2-3 GB plus MoE dispatch buffers (k=4 copies of hidden: 16k*4*1024*2 B = 134 MB per layer, fine); logits: 16k tokens x 49k vocab x 4 B = 3.2 GB if fully materialized, so use chunked/fused cross-entropy (Liger-style) to cut to <0.5 GB. Budget ~6 GB total non-state -> **~17.5 GB for states**.

| P (total) | R1 AdamW (16) | R4 Muon (12) | R5 Muon/bf16 mom (8) | R6 pure bf16 (6) |
|---|---|---|---|---|
| 1.0B | 16.0 GB fits | 12.0 fits | 8.0 | 6.0 |
| 1.1B | 17.6 GB tight | 13.2 | 8.8 | 6.6 |
| 1.3B | 20.8 no | 15.6 fits | 10.4 | 7.8 |
| 1.5B | 24 no | 18 borderline | 12 | 9 |
| 2.0B | 32 no | 24 no | 16 fits | 12 |
| 2.7B | no | no | 21.6 no | 16.2 fits |
| 4.0B | no | no | no | 24 no |

Takeaways [I, arithmetic]: (1) AdamW fp32 caps total at ~1.1B. (2) Muon fp32 caps at ~1.4-1.5B (12 B/param is Muon's advantage: one momentum buffer instead of two; consistent with the "50% memory" claim for Muon vs Adam's two states, here 12 vs 16 because master+grad dominate). (3) Total 2-3B requires R5/R6-style bf16 states, whose stability at this scale I have not seen validated; (4) 4B total is not possible on-GPU; CPU-offloaded optimizer would work in principle (only a fraction of experts get non-zero gradient/step, but dense updates still touch all) but PCIe makes it unattractive and I have no data. **So "<=4B total" collapses to ~1.0-1.5B for us.** Joint-MoE-law memory framing (MoE can be memory efficient) is about inference/serving memory; for training the state multiplier makes the MoE penalty ~16x its extra params in bytes.

---------------------------------------------------------------------
## 5. Contradictions / open questions

- OLMoE: "shared expert slightly worse" vs Ling/MobileMoE "one shared lowers loss". Probably scale/recipe dependent; test cheaply (A3).
- Krajewski: MoE under-performs on short schedules; OLMoE/Ling: leverage positive from the start. At <=1e20 FLOPs we sit where both claims might be right.
- Efficiency leverage at small budgets: the fitted exponent alpha = 1.23 - 0.0761*ln... (alpha depends on log C with negative slope d=-0.076) means leverage grows with compute; our smallest-compute regime has the smallest leverage [M, formula; numeric EL not in text].
- Wall-clock: no one measures MoE on a single consumer GPU. Everything about our throughput is [I].
- Router type (softmax vs sigmoid vs sqrt-softplus): no small-scale controlled ablation found.
- Muon on experts: whether to orthogonalize each expert matrix separately (batched Newton-Schulz on a [E, d, d_e] tensor) vs reshaped; not covered in sources found.
- Code-specific benefit of MoE: no direct evidence.
- DeepSeek-V4 routing details (hash-routed early layers) come only from secondary summaries.
- arXiv ids found with future-looking dates (2605.27358, 2606.19348, 2606.21428) were opened and appear real on arxiv.org as served; the V4 page's date field looked inconsistent with the ID, treat dates loosely.

---------------------------------------------------------------------
## 6. Recommended first-try MoE config (fits 24 GB)

**"MoE-1.06B-A0.27B"** (a MobileMoE-S relative, scaled up in width, shortened in depth)

| Item | Value |
|---|---|
| d_model | 1024 |
| Layers | 18 (layer 0 dense FFN d_ff 2816-3072; layers 1-17 MoE) |
| Attention | GQA 16 query / 4 KV heads, head dim 64, QK-norm, RoPE, FA2 |
| Routed experts | 32, SwiGLU, hidden 512 (granularity 4 relative to d_ff 2048-ish; raise to 64 x 256 only if A1 shows kernels handle it) |
| Top-k | 4 |
| Shared experts | 1, hidden 1024 (2x routed) |
| Router | sigmoid score, top-k then normalize; fp32; aux-loss-free bias (update 1e-3 -> small decay late); z-loss 1e-4; optional seq-wise balance loss 1e-4; dropless |
| Vocab | ~49k code-oriented BPE, tied embeddings |
| Params | per MoE layer: attn ~2.6M + 32*1.57M + shared 3.1M = ~56M; 17 MoE layers ~0.95B + dense layer ~0.01B + emb 50M = **~1.06B total** |
| Active/token | attn 2.6M + 4*1.57M + 3.1M = 12M/layer x17 + dense layer + emb = ~0.26-0.27B (non-embedding ~0.22B) |
| Optimizer | Muon on 2D hidden/expert matrices (R4, 12 B/param -> 12.7 GB), AdamW for embeddings/router/norms; fall back to AdamW (R1, ~17 GB) if Muon breaks |
| Precision | bf16 compute (FP8 later for experts only; router fp32) |
| Tokens/step | ~0.5M-1M tokens via grad accumulation; global-batch (whole-step) bias/load statistics |
| Budget | ~45-54B tokens at 25-30k tok/s in 500 GPU-h [I] |

Sanity check against MobileMoE-S (d=768, 20L, 60 experts hidden 384 top-4 + 1 shared, 272M active/1.3B total [M]): ours has wider/shorter layers and fewer, larger experts, which is kinder to small-matrix GEMM efficiency on one GPU but moves away from the validated granularity 8. If A1 shows 64 x 256-wide experts reach >=75% of 32 x 512-wide throughput, take the MobileMoE-like granularity.

**Dense comparator**: ~0.6B (d=1280, ~16-18L, ~0.5B non-emb), same tokens/data. Also train "dense-A0.27B" (same active FLOPs) to show the MoE-vs-same-FLOPs gap.

---------------------------------------------------------------------
## 7. Cheapest ablations (each <= 10 GPU-h) to decide MoE vs dense

**A1. Kernel go/no-go (~0.5 GPU-h).** Microbenchmark one MoE layer fwd+bwd, d=1024, E=32 hidden 512 top-4 + shared, 16k-32k tokens: (a) per-expert loop, (b) `torch.nn.functional.grouped_mm` (bf16), (c) ScatterMoE Triton, (d) MegaBlocks if Ada-supported; also E=64 hidden 256. Report achieved TFLOPs vs a dense FFN with the same active FLOPs. **Decision rule:** MoE layer >= 60% of the dense-equivalent MFU -> proceed; < 40% -> drop MoE (or use only E<=16, bigger experts).

**A2. Matched pair at small scale (~8 GPU-h total).** Dense (~60M non-emb, d=512) vs MoE (same active FLOPs, ~240M total, 16 experts hidden 256... top-4 + shared, same recipe as section 6) vs dense-2x (equal measured wall-clock to the MoE). Train each on the same code-heavy mixture for ~1.5-2B tokens (2-3 GPU-h each). Plot loss vs tokens and vs GPU-seconds. **Decision rule:** if MoE wall-clock-matched loss < dense-2x loss by >= 1% at the end, or the curves have crossed, go MoE. Caveat: Krajewski found MoE needs longer schedules, so repeat the last point with 2x tokens if borderline [uncertainty acknowledged; small-scale result may under-state MoE benefit].

**A3. Router and shared-expert micro-ablation (~3 GPU-h, tiny model, 0.5B tokens each).** (i) aux-free bias vs global-batch LBL (a=0.01) vs per-micro-batch LBL; (ii) +/- shared expert; (iii) +/- z-loss. Metrics: loss, expert-load CV, dead-expert fraction, per-domain (code vs English) expert-usage entropy.

**A4. Granularity vs throughput (~2 GPU-h).** Same active/total params, experts 16x1024, 32x512, 64x256 (top-k scaled). Measure tokens/s and loss at 0.5B tokens; pick the knee.

**A5. Upcycling test (~4 GPU-h, only if a dense ckpt exists).** From a dense small ckpt at ~1B tokens, upcycle (virtual-group init) vs scratch MoE; train both for +1B tokens. Check how fast scratch catches up.

**A6. Code-vs-text specialization (~0 extra; eval on A2 models).** Compare per-domain loss gap (code vs prose) of MoE vs dense, and expert-usage divergence per domain. Tells whether MoE capacity helps code disproportionately.

**A7. Mac inference check (~0.5 GPU-h + local).** Export the A2 MoE and dense-2x to GGUF (or use OLMoE-1B-7B as proxy), Q4_K_M, measure llama.cpp tok/s on the M5 for batch 1 prefill and decode. If MoE is not faster at equal quality, the Mac argument for MoE vanishes.

---------------------------------------------------------------------
## 8. Honest limits of this survey

- Many search results were abstracts only; where a number is not from an opened page I marked it. I did not open Mixtral, DeepSeek-V2, Phi-3.5-MoE, Llama 4, or MiniCPM-MoE papers, so I make no claims from them.
- OLMoE page was read only in its first 100k of 247k characters; the Ling and MobileMoE pages were truncated in appendices (router and dense-first ablations not seen).
- No single-GPU MoE training MFU exists in the literature I found. Every wall-clock estimate for the 4090 is my arithmetic.
