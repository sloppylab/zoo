# Dense small-LM architecture and pretraining recipe (0.3-1.5B), survey for a single-4090 code LLM

Date: 2026-11-26. Topic: dense model only (MoE is covered by another agent).
Legend: **[M]** = measured/stated in the source I opened. **[I]** = my inference. **UNVERIFIED** = only seen in a secondary source or search snippet; do not rely on it.
Method note: papers were pulled as PDFs/HTML and grepped (arXiv ids below were opened). Official HF config.json files were fetched for the "what they actually use" table.

---------------------------------------------------------------------------------------------------

## 1. Executive summary

1. **Recommendation (confidence: medium-high on the shape, medium on the optimizer/LR numbers):** train a **~480M dense, deep-and-thin, GQA, SwiGLU, QK-norm, tied-embedding, RoPE, 49,152-vocab code-first-BPE** model (30 layers, d=1152). Spend the budget on tokens (**~35-60B tokens, 70-120 tokens/param**), not on a bigger model. A 1B (36 layers, d=1536) is the stretch variant only if >=800 GPU-h are available.
2. Pure-attention transformer is the right default on a 4090. Hybrids (Falcon-H1, LFM2, Qwen3.5 Gated-DeltaNet) are real and shipping at 0.5-0.8B, but their wins are mostly **inference latency / long-context memory**, not training loss per FLOP, and they need extra kernels (Mamba2/GDN triton) that lower training MFU on consumer GPUs [I]. Not worth the risk for a first run.
3. **Depth over width at <1B is the best-supported architectural claim**: MobileLLM (30-32 layers at 125M/350M, +2.7/+4.3 avg acc over 12-24 layer peers) and Falcon-H1 (87-layer d1536 beat 30-layer d2560 at 1.5B, at 25-30% lower training throughput). Take a moderate version (30-36 layers), because depth costs tokens/s on one GPU.
4. **Tied embeddings: yes** at this scale (Qwen3-0.6B/1.7B, SmolLM2, Llama-3.2-1B, MobileLLM all tie). MobileLLM: sharing saves 11.8% params for -0.2 pt, recovered by +2 layers (net +0.4 pt at lower params).
5. **qk-norm: yes** (Qwen3, Olmo 3, LFM2, IMU-1 all use it; largest single architecture gain in IMU-1's ablation, -0.63% train loss, kurtosis -58%). **Gated attention** (Qwen, NeurIPS 2025): >0.2 PPL gain at 15B-MoE/1.7B-dense, but IMU-1 saw ~0 at 70M, so treat as a cheap ablation, not a default.
6. **Optimizer: use Muon/NorMuon for 2D weights, AdamW for embeddings/norms** - but with realistic expectations: the best controlled study (Wen et al., Marin) finds matrix optimizers give **~1.3-1.4x at 0.1-0.5B shrinking to ~1.1x at 1.2B** vs a *tuned* AdamW, and AdamW can be as good at high tokens/param. IMU-1 reports -2.9% train loss for NorMuon at 70M proxy. At 0.5B with 80+ tokens/param the gain is likely small but positive; SmolLM3 kept AdamW because Muon variants diverged at 3B (secondary source).
7. **Schedule: WSD** (SmolLM2/3, MiniCPM4, IMU-1). 10-20% linear (or 1-sqrt) decay; IMU-1 found 20% decay matches cosine and 10% is 3.5% worse in loss. Do the code/math-heavy mix and highest-quality data in the decay phase. Add post-hoc checkpoint EMA (IMU-1: +0.014 avg benchmark).
8. **Skip MTP at this size.** Gloeckle et al. (Table S7, measured): at 0.3B and 0.6B, MTP (n=2,4) is *worse* on MBPP/HumanEval than next-token; break-even ~1.3B; gains appear at 3B+ (13B: MBPP@1 26.0 -> 30.5). Use MTP only later as a speculative-decoding draft head, not as the pretraining loss.
9. **Tokenizer (matters more for code than people think):** 32-49k BPE, split digits, split punctuation, **do not let the pre-tokenizer fuse punctuation with newlines/indent** (TokEval blog: MBPP 0.086 vs 0.230 for the same data/seed with fusing vs non-fusing regex; some tokenizers score 0.000). Do not use a 150-262k vocab at 0.5B (Gemma-3-270M: ~170M of 270M params are embeddings).
10. **Budget reality check [I]:** 66 TFLOPS effective is ~17-20k tok/s for the 480M (flops/token ~3.0 GFLOP + attention) and ~8-9k tok/s for the 1B. So 500 GPU-h = ~30-36B tokens (0.5B) or ~15B tokens (1B). A "0.6B on 85B tokens" plan would need ~1200+ GPU-h at that MFU unless FP8 or better MFU materialises. Compute-optimal (Chinchilla 20 tok/param) at 500 h is ~1B/20B, but inference cost, iteration speed and the evidence that small over-trained models stay on the same scaling curve (Gadre et al.) favour the 0.5B at 60-90 tok/param.

---------------------------------------------------------------------------------------------------

## 2. Paper / source table

| Title | arXiv / URL | Date | Key finding (numbers) | Relevance | Verified |
|---|---|---|---|---|---|
| MobileLLM: Optimizing Sub-billion Parameter LMs for On-Device Use | 2402.14905 | 2024-02 (ICML24, v2 Jun24) | 19 models at 125M/350M: deep-thin wins; 30-42 layers beat 12 layers at 125M. Table 3: MobileLLM-125M (30L) avg 46.3 vs OPT-125M 42.6; 350M (32L) 51.3 vs Pythia-410M 46.6. Emb-share: -16M params (11.8%), -0.2 pt, restored with +2 layers (+0.4 pt). GQA ratio ablation. Trained 0.25T-token ablations, 1T for final | Core evidence for depth>width at <=1B. NOTE: trained on 1T tokens, eval only zero-shot commonsense | Y (PDF text) |
| Falcon-H1 family | 2507.22448 | 2025-07 | Parallel attn+Mamba2 hybrid. 0.5B: 36L, d1024, 8/2 heads, 2.5T tokens, vocab 32,778, **untied**. 1.5B width-depth sweep W1536L87..W2560L30: depth consistently better; deep 87L ~matched 3B/7B refs (claim), but -25-30% training gtok/h. Released 1.5B (24L) and 1.5B-Deep (66L). Tokenizer: digit+punct splitting best on HumanEval. Channel alloc ~2:1:5 SSM:attn:MLP, attention fraction minimal | Best hybrid-at-small-scale paper; depth-vs-throughput trade-off measured | Y |
| SmolLM3 blog | huggingface.co/blog/smollm3 | 2025-07 | 3B: GQA 4 groups (matches MHA in 100B-token FineWeb-Edu ablation), NoPE every 4th layer, intra-doc masking, tied emb, no WD on embeddings; AdamW (0.9,0.95), wd 0.1, clip 1, peak LR 2e-4, batch 2.36M tok, seq 4096, WSD 2000 warmup + linear decay last 10%. 11.2T tokens; mix web85/code12/math3 -> 63/24/13 in decay. LC: +100B tokens (4k->32k theta 1.5M, 32k->64k theta 5M), YaRN to 128k | Recipe template, esp. staged code upsampling and LC extension | Y (blog fetched) |
| SmolLM2 | 2502.02737 | 2025-02 | 1.7B: 24L tied emb, WSD 2000 warmup, peak 5e-4, 10% decay, 11T tokens, vocab 49,152. 360M (32L d960, 15/5 heads, ffn 2560, 4T tokens) and 135M use GQA, WSD **20% decay, LR 3e-3** (per paper section 6) | Closest published recipe at 0.36B; tokens/param ~11,000 for 360M | Y (text + HF config) |
| IMU-1: Sample-efficient pre-training of small LMs | 2602.02522 | 2026-01 | 430M, 30L d1152, 18 heads/6 KV, SwiGLU, RoPE, vocab 49,152, QK-norm, per-head gates, value residual, LayerNorm scaling; NorMuon+cautious WD, muP, WSD, EMA. 72B tokens in 36.6 h on 8xH200 (MFU 26-36%). Avg 0.574 vs SmolLM2-360M 0.586 (4T tokens). 70M-proxy ablations (9000 steps, 1.4B tokens): QK-norm -0.63%, gating -0.05%, value-res -0.38%, LN-scale -0.36%, all -1.64%; NorMuon -2.88% further; cautious WD -0.97%; total -5.21%. WSD 20% decay = cosine, 10% +3.5% worse | Nearly our exact scale/recipe, on an open stack. Caveats: single author, benchmark set is small (HellaSwag, ARC, PIQA, Lambada - no code), ablations are 70M proxies | Y |
| Fantastic Pretraining Optimizers and Where to Find Them | 2509.02046 | 2025-09 (arXiv page shows later revision) | 11 optimizers, 0.1-1.2B, 1-8x Chinchilla. Claimed ~2x speedups come from weak baselines; best <=1.4x vs tuned AdamW; matrix optimizers ~1.3x below 520M, ~1.1x at 1.2B. Muon best at 1-4x Chinchilla; Soap/Kron overtake at >=8x; tuned LR matters up to 2x for 100M. 1.2B/8x downstream avg: AdamW 67.15, Muon 66.98 | Key honest data on Muon at our scale and over-training ratio | Y (abstract + text via fetch; per-ratio numbers only in figures) |
| Muon is Scalable for LLM Training (Moonlight) | 2502.16982 | 2025-02 | ~2x compute efficiency vs AdamW at compute-optimal; weight decay + update-RMS matching needed. 16B MoE | Supports Muon but vs possibly weaker AdamW baselines; MoE 16B | Y (abstract only) |
| Practical Efficiency of Muon for Pretraining | 2505.02222 | 2025-05 | Muon keeps data-efficiency beyond critical batch size; Muon+muP with telescoping HP transfer, up to 4B | Relevant for batch-size choice and muP transfer from proxies | Y (abstract only; no numbers read) |
| NorMuon | 2510.05491 | 2025-10 | Neuron-wise normalised Muon (used by IMU-1) | Variant to try | not read in detail; cited via IMU-1 only |
| Qwen3 technical report | 2505.09388 | 2025-05 | GQA, SwiGLU, RoPE, RMSNorm pre-norm, **QK-norm added, QKV-bias removed**; vocab 151,669 BBPE; 36T tokens (3 stages: 30T@4k, +5T reasoning/STEM/code with faster LR decay, then LC to 32k with ABF theta 1e6 + YaRN). 0.6B and 1.7B: 28 layers, 16/8 heads, tied. Config: 0.6B d1024 ffn3072 head_dim128; 1.7B d2048 ffn6144 | State of the art small dense; shows head_dim 128 with q-dim > d_model | Y (PDF + HF configs) |
| Gated Attention for LLMs (Qwen) | 2505.06708 | 2025-05 (NeurIPS25 oral) | Sigmoid head-wise gate after SDPA: >0.2 PPL and +2 MMLU at 15B MoE; also on 1.7B dense @3.5T tokens lower loss, fewer spikes, higher tolerable LR; attention sink 83% -> 4% | Cheap add-on; used by Qwen3.5 (`attn_output_gate`) | Y (text grep) |
| Better & Faster LLMs via Multi-token Prediction | 2404.19737 | 2024-04 | Table S7: 0.3B MBPP@1 1.8 (n=1) vs 1.7 (n=2) vs 1.0 (n=4); 0.6B 4.7/4.6/3.0; 1.3B 6.8/7.3/7.4; 13B 26.0/30.5/30.5. "Worse than baseline for small model sizes" | Direct evidence against MTP-as-loss at <=0.6B | Y |
| MiniCPM4 | 2506.07900 | 2025-06 | 0.5B/8B. WSD (8B: 7T stable + 1.3T anneal); muP architecture, "tiny GPU-hour muP search comparable to StepLaw" (Table 3: 150M-700M, loss within ~0.01-0.015); FP8 pretraining on linear layers; MTP head (1 layer, shared emb/head) adopted as objective **(not clear for the 0.5B; no ablation given)**; ModelTunnel v2 for predictable scaling. 0.5B trained 1T tokens per HF card (UNVERIFIED) | muP proxy-to-target transfer and FP8 on Ada are directly relevant | Y (PDF) except 0.5B details |
| Olmo 3 | 2512.13961 | 2025-12 | 7B/32B dense, SWA window 4096 on 3 of 4 layers with last layer global, 7700 tok/s/GPU = ~43% MFU, 5.93T pretrain + 100B midtrain + 50B LC. Dolma 3 mix code via Stack-Edu rebalanced (6.9% at stage 1). Small-model dev at <=1B, 5x Chinchilla | Training-recipe reference; QK-norm/post-norm per Raschka gallery **UNVERIFIED** | Y for SWA pattern & MFU |
| LFM2 Technical Report | 2511.23404 | 2025-11 | Hardware-in-the-loop search -> mostly gated short-conv blocks + a few GQA blocks (350M/700M/1.2B: 16 layers, 10 conv + 6 GQA per HF card, UNVERIFIED), QK-norm, SwiGLU, tied embedding; **adding linear-attention/SSM blocks did not improve quality-latency** once GQA present; 10-12T tokens; claims up to 2x faster CPU prefill/decode | Hybrid evidence from a team that searched widely - optimised for CPU latency, not training | Y (text grep) |
| Qwen3.5-0.8B (HF config) | huggingface.co/Qwen/Qwen3.5-0.8B | 2026 | 24L d1024 ffn3584; 6 x (3 Gated-DeltaNet + 1 gated full-attn); attn 8 heads/2 KV head_dim 256; linear heads 16 x 128; partial rotary 0.25, theta 1e7; vocab 248,320; tied; MTP layer=1; context 262k | Shows the 2026 frontier at 0.8B is a 3:1 linear/full hybrid; no tech report read | Y (config only) |
| Gemma 3 technical report | 2503.19786 | 2025-03 | 5:1 local(window 1024)/global layers; SentencePiece 262k vocab; 1B: 2T tokens, 32k ctx. HF 1B config: 26L d1152 ffn 6912, 4 heads/1 KV, head_dim 256, window 512 pattern 6 | Embedding-heavy vocab at 1B (262144x1152 = 302M of ~1B) | Y (report + config) |
| Gemma 3 270M | Raschka gallery / Google blog | 2025-08 | ~170M embedding + ~100M transformer, 6T tokens, 262k vocab, MQA; layer/width numbers UNVERIFIED | Cautionary: huge vocab dominating tiny models | blog snippet only |
| Llama 3.2 1B (HF config) | unsloth mirror | 2024-09 | 16L d2048 ffn 8192, 32/8 heads (hd 64), vocab 128,256, tied, theta 5e5 (llama3 scaling) | Wide+shallow baseline for contrast | Y (config) |
| Qwen2.5-Coder-0.5B (HF config) | Qwen repo | 2024 | 24L d896 ffn4864, 14/2 heads, vocab 151,936, tied | Existing small-coder baseline we compare to | Y (config) |
| SmolLM2-360M (HF config) | HF repo | 2024 | 32L d960 ffn2560 15/5 heads vocab 49,152 tied theta 1e5 | Reference | Y (config) |
| Language Models Scale Reliably with Over-Training | 2403.08540 | 2024-03 | 104 models 0.011-6.9B; scaling law extrapolates to 1.4B/900B-token (32x over-trained) run from 300x less compute; loss->downstream power law | Justifies planning with small proxies and over-training | Y (abstract) |
| Scaling Laws with Vocabulary | 2407.13623 | 2024-07 | Optimal vocab grows with compute; most LLMs under-size vocab; models 33M-3B | Argues larger vocab for big models; at 0.5B and short budgets stay moderate | Y (abstract via search) |
| Getting the Most out of Your Tokenizer | 2402.01035 | 2024-02 | Tokenizer can be swapped with little downstream impact if >=50B tokens (1.5B models, 32k vocab); vocabulary size has little impact on coding; code compression gains from larger vocab saturate | Supports vocab 32-49k | Y (grep; claim read from intro bullets) |
| TokEval (Meister) + blog on code tokenizers | 2608.18062; cimeister.github.io/blog/code_tokenizer_ablations | 2026-08/09 | 58 tokenizers, 70 runs, ~1.27B models, 20B tokens math/code: MBPP 0.000-0.248; line-break-containing vocab entries correlate rho=-0.72 with MBPP; fused punct+newline: 0.086 vs 0.230 non-fusing (3 seeds each); HumanEval barely sensitive (0.134-0.195) | Most relevant single result for a code tokenizer; **single scale/mixture, mostly single-seed** | Y (blog + abstract) |
| Hugging Face Smol Training Playbook (via reading note) | jianyuh.github.io note | 2025-11 | 1B Llama3.2-style ablation baseline on 45B tokens; tied emb saves 17% at 1.5B; extra depth > untied emb; Muon/AdEMAMix lower loss in small ablations but "prone to divergence" at 3B, AdamW kept | Secondary summary of the primary doc; primary Space not loadable | UNVERIFIED (secondary) |
| nanochat (Karpathy) | github.com/karpathy/nanochat | 2025-26 | d20 = 435M: 1280 hidden, 10 heads, vocab 32,768; ReLU^2, QK-norm, logit softcap, MuonAdamW, depth-driven muP-style auto-scaling | Community small-model speedrun reference; details from search snippets | UNVERIFIED |

---------------------------------------------------------------------------------------------------

## 3. Findings per sub-question

### 3.1 What do the best small dense LMs actually use? (verified configs)

| Model | L | d | ffn | Q/KV heads (hd) | Vocab | Tied | Other |
|---|---|---|---|---|---|---|---|
| Qwen3-0.6B | 28 | 1024 | 3072 | 16/8 (128) | 151,936 | yes | qk-norm, theta 1e6, 32k ctx (36T tok) |
| Qwen3-1.7B | 28 | 2048 | 6144 | 16/8 (128) | 151,936 | yes | same |
| Qwen2.5-Coder-0.5B | 24 | 896 | 4864 | 14/2 (64) | 151,936 | yes | |
| Qwen3.5-0.8B | 24 | 1024 | 3584 | 8/2 (256), 3:1 GDN:attn | 248,320 | yes | output gate, MTP layer, partial rotary 0.25 |
| SmolLM2-360M | 32 | 960 | 2560 | 15/5 (64) | 49,152 | yes | WSD, 4T tok |
| SmolLM2-1.7B | 24 | 2048 | 8192 | 32/32 MHA | 49,152 | yes | WSD, 11T tok |
| Llama-3.2-1B | 16 | 2048 | 8192 | 32/8 (64) | 128,256 | yes | |
| Gemma-3-1B | 26 | 1152 | 6912 | 4/1 (256) | 262,144 | (n/a) | 5:1 local(512)/global |
| Falcon-H1-0.5B | 36 | 1024 | - | 8/2 attn + 24 Mamba2 heads, parallel | 32,778 | **no** | 2.5T tok |
| LFM2-350M..1.2B | 16 | - | - | 6 GQA + 10 gated-conv blocks | 65,536 (UNVERIFIED) | yes | 10T tok |
| MobileLLM-125M/350M | 30/32 | 576/960 | - | GQA | 32k | yes | 1T tok |
| IMU-1 430M | 30 | 1152 | - | 18/6 (64) | 49,152 | n/a | 72B tok, NorMuon |
| nanochat d20 | 20 | 1280 | - | 10 (128) | 32,768 | UNVERIFIED | ReLU^2 |

Attention variant: **GQA everywhere** (MLA is used only at much larger scale; no <=1.5B open model I found uses MLA; DeepSeek MLA evidence is for the MoE agent). SmolLM3 ablation (3B, 100B tokens): GQA with 2/4/8 groups ~ MHA. MobileLLM figure 5: ratio of heads to kv-heads helps small models, "GQA as weight sharing". At 0.5B the KV cache is irrelevant for training, so the kv-ratio choice is about parameter reallocation; 3-5x ratio is the consensus.
Head dim: Qwen3 and Gemma use 128/256 even when q-dim > d_model; IMU-1/SmolLM use 64. For a 4090, FlashAttention-2 is fastest at hd 128 [I]. Not ablated anywhere I found at small scale.
Norm: RMSNorm pre-norm + QK-norm is the dominant choice (Qwen3, LFM2, Olmo 3 uses post-norm reordering per a secondary source). Not at issue for <1B.
Activation: SwiGLU universal (MobileLLM confirmed SwiGLU beats ReLU/GELU FFN at sub-billion). nanochat uses ReLU^2 (UNVERIFIED), skip.
Tied embeddings: all dense <=1.7B models tie, except Falcon-H1 (untied) - Falcon has vocab 32k so it can afford it.
Position: RoPE everywhere. SmolLM3's NoPE-every-4th layer (UNVERIFIED benefit size - blog gives no numbers). Sliding-window mixes (Gemma 5:1, Olmo 3 3:1, LFM2) are **inference/long-context** optimisations; at 4k-8k training context they cost little but save little. At ctx 4096 on a 4090 attention is ~15-20% of FLOPs [I], so SWA gains <10% throughput. Skip for pretraining; revisit at long-context extension.
Hybrid/SSM: see 3.4 below.

### 3.2 Training recipe

**LR schedule.** WSD is now standard (SmolLM2/3, MiniCPM4, IMU-1, Qwen3 uses faster-decay stage 2). IMU-1 (Table 7, 70M proxy, 9k steps): cosine 3.125, WSD 20% decay 3.125, 10% decay 3.234, 30% decay 3.172, stable-only 3.188. SmolLM2 small models used 20% decay; SmolLM3 10%. [I] Use 20% decay at 0.5B because we re-weight data in decay. Benefit of WSD for us: reuse the stable checkpoint for the long-context / code-annealing variants.

**Hyperparameters/muP.** MiniCPM4 Table 3: muP with an 32-GPU-hour proxy search matches StepLaw (needs ~1M GPU-hours) to within ~0.01-0.015 loss at 150M-700M. Falcon-H1 uses muP multipliers and scales LR ~1/width in its width-depth sweep. IMU-1 uses muP + NorMuon. [I] Implementation cost of muP is modest; but at one target size per model, a plain 3-point LR sweep on a proxy plus a width-scaling rule (LR ~ 1/d for matrices) is enough; full muP is only needed if we plan to ablate across widths.
Published peak LRs (AdamW): SmolLM2-1.7B 5e-4 (batch 2M tok); SmolLM3-3B 2e-4 (2.36M); SmolLM2-135M/360M 3e-3. IMU-1 (NorMuon) 0.0235 matrix LR and 0.007 for Adam params, stable-phase LR 55% of cosine peak (0.013), batch ~220-300k tokens x grad-accum 2.
**Batch size**: IMU-1 ~0.3-0.6M tokens/update at 430M; SmolLM3 2.36M at 3B (chosen for cluster throughput). [I] On one 4090, use 0.5M tokens/update (e.g. 4096 ctx x 128 sequences via micro-batch 8-16 + accumulation); smaller batches with more steps are better per token below the critical batch size (Essential AI paper claims Muon tolerates larger batches).

**Muon vs AdamW.** Mixed evidence:
 - Pro: Moonlight ~2x (compute-optimal, 16B MoE); Essential AI up to 4B; IMU-1 70M proxy -2.9% loss (-4.3% with CWD-baseline decomposition).
 - Anti/neutral: Wen et al. - with tuned baselines, matrix optimizers 1.4x at 0.1B -> 1.1x at 1.2B; at 8x Chinchilla Soap/Kron beat Muon; 1.2B downstream avg AdamW 67.15 vs Muon 66.98 (i.e. no benchmark gain). SmolLM3 team: divergence with Muon at 3B (secondary).
 - [I] For 0.5B at ~3-5x Chinchilla: expect 5-15% fewer tokens to reach the same loss, which is worth ~20-50 GPU-h of 500, at ~3% step-time overhead (IMU-1) and some stability risk. Worth one proxy ablation; adopt if >=1.15x. Need to use AdamW for embeddings/lm_head/norms. AF-Muon (arXiv id from search snippet, 2610.01395: "AdamW-free Muon for tied-embedding models") UNVERIFIED.

**Tokens per parameter actually used**: Qwen3-0.6B ~60,000; SmolLM2-360M ~11,000; Falcon-H1-0.5B ~5,000; Gemma-3-270M ~22,000; LFM2-350M ~30,000; MiniCPM4-0.5B ~2,000 (UNVERIFIED tokens); MobileLLM-125M/350M 1T = 8,000/2,900; IMU-1 167. Industry over-trains small models 100-1000x beyond Chinchilla; we cannot (budget 70-120 tok/param) so data quality and distillation-like curricula matter more than for them [I]. Gadre et al.: scaling-law fits with over-training are reliable (predicted 32x over-trained 1.4B run), so a cheap proxy ladder (e.g. 70M/150M/300M at 20-100 tok/param) can be extrapolated to choose tokens vs size.

**Annealing / cooldown data**: SmolLM3 decay stage 63% web / 24% code / 13% math (vs 85/12/3 initially); Qwen3 stage-2 5T tokens of STEM/code/reasoning at faster LR decay; MiniCPM4 annealing with 10B-token high-quality fine-tuning-style data; IMU-1 stage filter thresholds tighten across 3 stages (Stack-Edu >3.75 -> >4.25). For a code-first model, [I] plan ~40-50% of the final 20% on high-quality code+math+reasoning data.

**Long-context extension**: SmolLM3: ~100B extra tokens (2x50B), RoPE theta 1.5M then 5M, YaRN at inference; ablation: upsampling long data did not help further. Olmo 3 7B: 50B LC tokens. For a 0.5B model on code, 8-16k is realistic; [I] use ~1-2% of total tokens with theta raised 10x (1e4 -> 5e5/1e6; Qwen3 used ABF to 1e6) after the main run, optionally with NoPE layers, which is cheap to test only at the end.

**MTP**: negative at 0.3-0.6B (Gloeckle). Qwen3.5-0.8B and MiniCPM4 include an MTP head but publish no small-model ablation. [I] DeepSeek-style MTP uses one shared-embedding head and is mainly there for speculative decoding; skip during pretraining, add later as a distilled draft head if inference speed matters.

**FP8 on Ada**: MiniCPM4 uses block-wise FP8 for linears (DeepSeek-V3 style) and reports no loss degradation (no numbers read). RTX 4090 has FP8 tensor cores (about 2x bf16 peak) but no published small-LLM MFU on it. [I] Realistic gain 1.2-1.4x on tokens/s at d>=1152; test with TransformerEngine / torchao float8 as ablation (below).

### 3.3 What gives the biggest quality per FLOP at <=1B?

Ordered by evidence strength:
1. **Data quality/mixture and decay-phase upsampling** (SmolLM2, Qwen3, IMU-1: 430M at 72B tokens ~ SmolLM2-360M at 4T on those 5 benchmarks, i.e. data/recipe more important than architecture). IMU-1's own gap between its first and last stage is 0.461 -> 0.560 avg (stage/data effect) vs 5.2% train-loss from all architecture+optimizer changes [M]. Caveat: no code benchmarks; eval is knowledge-heavy.
2. **Depth-over-width** (MobileLLM 125M/350M; Falcon-H1 1.5B). Measured quality gain: MobileLLM +2.7/+4.3 pts vs peers (not a pure depth ablation; combined with emb-sharing/GQA/SwiGLU). Cost: Falcon -25-30% training tok/h for the deepest.
3. **Optimizer** (Muon family): 1.1-1.4x in the best controlled study, shrinking with scale.
4. **QK-norm, z-loss, no-WD on embeddings, intra-doc masking**: stability and ~0.5% loss each (IMU-1); they allow higher LR.
5. **Tied embeddings + reinvest params in depth**: +0.4 pt at 125M (MobileLLM), same direction in Smol playbook note.
6. Minor/uncertain: gated attention, value residuals, LN-scaling (IMU-1: <0.4% each), layer-sharing (MobileLLM-LS +0.7-0.8 pts; costs compute without params, bad for a FLOP-limited trainer), SWA/NoPE (long-context cost savers, not quality).
7. Not worth it at this scale: MTP-as-loss, MLA, MoE-in-dense, hybrids for quality [I].
Note: Falcon-H1 and Qwen/LFM data show the biggest "architecture" lever for tiny models is *tokens* (5k-60k tokens/param). Our 100x smaller token budget implies the best lever is data quality and mixing, not a clever block.

### 3.4 Hybrid attention/SSM at 0.5B on a 4090

 - Measured (Falcon-H1): parallel attn+Mamba2 beats pure Transformer in their ablations; optimal attention share is small (~1/8 of channels), SSM:attn:MLP ~2:1:5; SSM state size/groups tradeoffs; hd>=64 needed for GPU utilisation. 0.5B hybrid 2.5T tokens "on par with 2024 7B" (company claim).
 - Measured (LFM2): after adding ~6 GQA layers out of 16, extra SSM/linear-attention blocks gave no quality-latency gain; gated short-conv blocks suffice.
 - Qwen3.5 uses 3:1 Gated-DeltaNet:attention even at 0.8B.
 - [I] Costs for us: no cuDNN-grade kernels - needs `mamba-ssm`/`flash-linear-attention` Triton; Falcon needs special chunked-scan and doc-resetting hidden state; MFU on Ada unknown; code tasks (exact copying, long-range identifier lookup) are retrieval-heavy, which is where linear layers are weakest. All benefits (O(1) memory at long context) matter at inference, not for a 4k-ctx training budget. Verdict: **not for the first dense run**; keep a hybrid as the 6th ablation if we have spare GPU hours.

### 3.5 Tokenizer for code models

 - Vocabulary size: Tao et al. (2407.13623) - optimal vocab grows with compute; smaller models want smaller vocab (my reading; paper tested 33M-3B). Dagan et al. (2402.01035): >=50B tokens makes tokenizer swaps near-neutral; vocab size has little impact on coding; but bigger vocab improves code compression with diminishing returns beyond ~32-64k.
 - Embedding share: 49,152 x 1152 = 57M (12% of 481M); 151,936 x 1024 (Qwen3-0.6B) = 156M (~26% of 0.6B); 262,144 (Gemma 270M) = 63% of params.
 - Pre-tokenization: split digits individually and split punctuation (Falcon-H1: 1.8B Mamba models, 280GT, HumanEval consistently better with digit+punct splitting, despite worse fertility). TokEval (Meister 2026, 1.27B models, 20B tokens math/code): **do not let punctuation fuse with newline** (MBPP 0.230 vs 0.086, 3 seeds each) and do not fuse line break with the following indentation (86% IndentationError). Ensure byte-level coverage (one tokenizer lacking 32 byte values incl. `{` scored MBPP 0.212 vs 0.064 for its byte-complete rebuild - confounded, see open questions).
 - Training corpus for the tokenizer: Falcon found data volume has an optimum (14GB best for 135k vocab); use a balanced ~10GB sample ~ 40-50% code (TokEval's code-fraction variants: non-fusing tokenizer was always >= fusing at 0/5/30/50% code).
 - Existing: StarCoder2/SmolLM2 49,152 (Python-centric code-aware BPE); Qwen 151k. Reuse option: SmolLM2 tokenizer (verified 49,152; used by IMU-1) saves tokenizer work but its pre-tokenizer must be checked for the TokEval fusing defect [I - not tested].
 - Whitespace: add explicit tokens for runs of spaces (indent levels) and `\n`+indent only if the regex doesn't fuse them badly; test with MBPP-style generation (HumanEval masks the defect: 0-3.7% failure vs up to 86% on MBPP).

---------------------------------------------------------------------------------------------------

## 4. Contradictions and open questions

1. **Muon**: ~2x claims (Moonlight, small-proxy numbers) vs ~1.1x at 1.2B in Wen et al. with tuned AdamW. Our regime (0.5B, 3-5x Chinchilla) sits where both agree on a modest positive gain; downstream benchmark gain at 1.2B was ~0 (66.98 vs 67.15). Unknown: interaction with tied embeddings (AF-Muon claims a special problem; UNVERIFIED).
2. **Depth**: MobileLLM/Falcon say deeper is better, but both pay throughput (Falcon -25-30%) and MobileLLM's study used 125M/350M and 8 zero-shot tasks only. Per-GPU-hour on a 4090 the optimum may sit at 24-32 layers [I]; ablation 1 below answers it.
3. **MTP**: Gloeckle - negative below 1B; Qwen3.5/MiniCPM4/DeepSeek ship MTP heads. Reconcile by purpose (draft head vs loss) [I].
4. **Hybrids**: Falcon-H1 pro-hybrid; LFM2 says SSM adds nothing over conv+GQA; Qwen3.5 adopts GDN. All are inference-motivated. No clean small-scale pure-training-loss-per-FLOP comparison on consumer GPUs exists.
5. **Tokenizer**: TokEval's effect size (3x on MBPP) is from a single scale/mixture, mostly single-seed, with seed SD up to 0.10; it is directionally consistent with Falcon-H1 (digit+punct splitting) but confounded by token-count/bits-per-byte (it noted a partial-correlation caveat). Also HumanEval is insensitive. Treat as "avoid the defect", not "optimal tokenizer".
6. **WSD vs cosine**: IMU-1 says WSD(20%)=cosine, others imply WSD tolerates continued training. No numbers on WSD at >1B from my set.
7. **Muon/NorMuon peak LR transfer to our batch/seq** unknown; IMU-1's 0.0235 is specific to their scaling.
8. Many numbers above (IMU-1 ablations) are 70M proxies, 9k steps, 1.4B tokens - small-scale signals can flip at 10-100x scale and after LR decay (Wen et al. explicitly warn intermediate losses mislead, rankings flip during decay).
9. I did not read the primary Smol Training Playbook (page failed to load), Gemma-3-270M's official card, or Olmo 3 section 3.2 in detail - those rows are secondary.

---------------------------------------------------------------------------------------------------

## 5. Concrete recommendation

### 5.1 Primary: "dense-0.5B" (target 480M)

| Item | Value |
|---|---|
| Layers | 30 |
| d_model | 1152 |
| Attention | 9 query heads x 128, **3 KV heads** (GQA 3:1), QK-norm (RMS, per-head), no bias, full causal attention, RoPE theta 1e5 (raise at LC stage) |
| FFN | SwiGLU, intermediate 3072 (2.67x, multiple of 128) |
| Norm | RMSNorm pre-norm (+ optional z-loss 1e-4 on logits) |
| Vocab | 49,152, byte-level BPE, digit splitting, punctuation split, non-fusing newline/indent rules, trained on ~40-50% code |
| Embeddings | tied; no weight decay on embeddings/norms |
| Context | 4096 training (intra-document masking), 16k extension at the end |
| Params | body 425M + embedding 57M = **481M** (tied). Computed: per layer attn 9x128 q: 1152*1152*2 + 1152*384*2 = 3.54M; ffn 3*1152*3072 = 10.62M; ~14.2M/layer x 30 = 425M |
| FLOPs/token | ~2.9 GFLOP (6N, incl. output head) + attention ~0.4 GFLOP at 4k [I] |
| Throughput | [I] ~17-20k tok/s at 66 TFLOPS effective -> 30-36B tokens per 500 GPU-h (up to ~1.3x if FP8 works) |
| Tokens | 40-60B planned (83-125 tok/param); stable phase to ~80%, 20% decay |
| Optimizer | NorMuon/Muon on 2D matrices (update-RMS matched to AdamW per Moonlight so AdamW LRs transfer; the exact 0.2*sqrt(max dim) factor is from my memory of the paper, UNVERIFIED), AdamW (0.9,0.95) for embeddings/norms; wd 0.1 (Muon: cautious WD optional); clip 1.0; z-loss 1e-4 |
| LR | sweep (below); starting points: AdamW matrices 2e-3 (SmolLM2-360M used 3e-3), Muon ~0.02 (IMU-1 0.0235 at its scaling). Warmup 1-2k steps |
| Batch | ~0.5M tokens/update |
| Schedule | WSD, 20% decay (1-sqrt or linear), checkpoint EMA over decay phase |
| Memory | bf16 weights/grads + fp32 master/Adam/Muon state ~12-16 B/param = 6-8 GB; leaves >14 GB for activations; use chunked cross-entropy (49k vocab x 16k tokens x fp32 = 3.2 GB of logits otherwise), FlashAttention-2, torch.compile |

Alternative shape (same params, test in ablation 1): 24 layers d1280 h10x128 kv2 ffn3456 = 476M (more throughput; less depth).

### 5.2 Stretch: "dense-1B" (target 985M)

| Item | Value |
|---|---|
| Layers / d_model | 36 / 1536 |
| Heads | 12 query x 128, 4 KV (GQA 3:1), QK-norm |
| FFN | SwiGLU 4096 |
| Vocab | 49,152 tied (75M) |
| Params | per layer attn 1536*1536*2 + 1536*512*2 = 6.29M, ffn 18.87M -> 25.2M x 36 = 906M + 75.5M = **~982M** |
| FLOPs/token | ~5.9 GFLOP + ~1.4 GFLOP attention at 4k [I]; ~8-9k tok/s -> ~15B tokens per 500 GPU-h (<=20 tok/param, i.e. around Chinchilla) |
| Memory | ~12-16 GB state + activation checkpointing; fits 24 GB with micro-batch ~4-8k tokens; AdamW fp32 states are tight, Muon (one buffer) preferred |
| Same recipe otherwise | Decay-phase mixture shift; consider distillation from teacher logits to compensate for the low tokens/param (outside this survey's scope) |
Alternatives: 28L d1792 h14x128 kv2 ffn4864 = 1026M (shallower, faster); Qwen3-1.7B-style is too wide for our budget.
Verdict [I]: at equal GPU-hours the 0.5B at 60-90 tok/param is the safer bet for code; the 1B only wins if we get >=1000 GPU-h or FP8/MFU gains.

### 5.3 Cheapest ablations (each <=10 GPU-h on one 4090; use a ~120-150M proxy: L12-24, d576-768, 1-2B tokens each, ~3-6 h)

Proxy throughput estimate [I]: ~60-80k tok/s for 125M -> 2B tokens ~ 8 h; use 70M (IMU-1 style, 1.4B tokens) for the very cheapest toggles. Run each with 2 seeds if a delta <2% is claimed (TokEval shows seed noise is large on code benchmarks; use bits-per-byte on held-out code/text rather than pass@1 at this scale).

| # | Question | Run | Decision rule |
|---|---|---|---|
| 1 | Depth vs width per GPU-hour | proxy at equal params (~125M): L12/d768, L20/d608, L30/d512 (hd 64 or 128), same tokens; log val loss AND tokens/s (equal wall-clock comparison too) | Choose deepest config whose loss/wall-clock beats shallower; expect L~24-32 to win (MobileLLM/Falcon) |
| 2 | AdamW vs Muon/NorMuon (+ LR sweep: 3 LRs each) | proxy, 3-4 h each x 6 | Adopt Muon if >=1.15x token-equivalent at the end of decay (compare final, not mid-run, per Wen et al.) |
| 3 | Tokenizer: 32k vs 49k vs 65k; fusing vs non-fusing newline regex; digit/punct splitting | 3 tokenizers on equal-bytes budget (not equal tokens), measure bits-per-byte on code, plus a tiny MBPP-style indentation-failure rate (fraction of generations that parse) at proxy | Pick smallest vocab within 1% bpb of best; reject any tokenizer with parse-failure rate >10% (TokEval) |
| 4 | qk-norm, z-loss, gated attention, value residual | 70M proxy toggles, 1.4B tokens each, ~2 h | Keep if >=0.5% loss gain and no throughput loss >3% |
| 5 | GQA ratio (kv=1/2/3/9 of 9) | proxy | Pick kv giving <=0.3% loss delta vs MHA; param-reallocate to depth |
| 6 | Decay length 10/20/30% and EMA | reuse run 2's stable checkpoint (WSD advantage: one stable run, branch 3 decays) | Choose best final loss; EMA on/off |
| 7 | FP8 (TransformerEngine/torchao) vs bf16 | measure tok/s, loss over 1k steps on 0.5B actual shape, 1 h | Adopt if >=1.2x tokens/s with <0.5% loss gap after 1B tokens |
| 8 | Hybrid 3:1 GDN:attention (flash-linear-attention) vs pure attention | proxy, loss + tok/s at 4k and 16k | Only adopt if training tok/s >= 0.9x and loss <= pure |
| 9 | MTP head (n=2) | skip (published negative at <=0.6B), or one 70M run | n/a |
| 10 | Batch size (0.25M/0.5M/1M tokens) with LR re-tuned | 70M proxy | Largest batch with <1% loss penalty (higher MFU/less accumulation overhead) |

Total proxy budget: ~60-70 GPU-h, i.e. ~10-15% of one 500-h main run.

Source list (all opened this session): arxiv.org/abs/2402.14905, 2507.22448, 2502.02737, 2602.02522, 2509.02046, 2502.16982, 2505.02222, 2505.09388, 2505.06708, 2404.19737, 2506.07900, 2512.13961, 2511.23404, 2503.19786, 2403.08540, 2407.13623, 2402.01035, 2608.18062; huggingface.co/blog/smollm3; HF config.json for Qwen3-0.6B/1.7B, Qwen3.5-0.8B, Qwen2.5-Coder-0.5B, SmolLM2-360M, Llama-3.2-1B (unsloth mirror), Gemma-3-1B (unsloth mirror); cimeister.github.io/blog/code_tokenizer_ablations; jianyuh.github.io/training/2025/11/29/Smol-Train.html (secondary).
