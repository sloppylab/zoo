# Literature: data + recipe for SMALL from-scratch code LLMs, and how to evaluate them

Date: 2026-11-26. Method: pages were opened via WebFetch and numbers copied from them. "(M)" = measured in the source; "(I)" = my inference; UNVERIFIED = not confirmed on a page. WebFetch returns model-summarised text, so column mapping in some tables is flagged where ambiguous. Papers published after mid-2025 were mostly NOT read in depth (search snippets only).

## 1. Executive summary

1. **Recommendation (confidence: medium-high).** Train the 0.5B and 1B code models on a code-heavy mix of about 70% code / 20% text / 10% math (the Qwen2.5-Coder ablation winner), with three data tiers: (a) quality-filtered code (Stack-Edu-style educational-score classifier, or SwallowCode-style for Python), (b) teacher-rewritten code and synthetic textbooks generated locally by Qwen3.8-27B, (c) a short annealing phase (last ~10-15% of tokens) at higher quality and FIM rate 0.1-0.5.
2. **Largest measured gain per token:** quality selection and rewriting beat everything else I found. Stack-Edu filtering gave +4.9 to +8.1 MultiPL-E points at 1.7B/200B tokens (M). Teacher rewriting (SGCR then SCOR, Llama-3.3-70B) gave about +12 to +15 HumanEval points over pre-rewrite data and +17.0 over Stack-Edu in 50B-token continual pretraining of an 8B model (M, figures only; 8B, not our scale). phi-1 style filtering gave 12.2 -> 17.7 HumanEval at 350M (M).
3. **Distillation:** with a teacher already in hand (we have Qwen3.8-27B), sequence-level synthetic data (rewrites, textbook text, exercises with execution-verified solutions) is the cheap, proven route. Logit distillation needs the teacher forward pass on every training token (27B forward is ~54 GFLOP/token vs 3 GFLOP/token for a 0.5B student training step, so the teacher dominates cost about 15-20x; I) and a shared tokenizer. Gemma 2 (2B, 500B tokens, 7B teacher) saw +7.4 on a 3-benchmark average (M), but that is Google-scale. On one 4090 I would not do online logit KD for pretraining; consider top-k cached logits only in the anneal (see section 5).
4. **Peer scores to beat (base, HumanEval/MBPP):** Qwen2.5-Coder-0.5B 28.0/52.9; DS-Coder-1.3B 34.8/55.6; Qwen2.5-Coder-1.5B 43.9/69.2; OpenCoder-1.5B 54.3/70.6 (the OpenCoder figure is the strongest 1.5B open-data base and was trained on 2T tokens x 4 epochs + 100B anneal, about 1000x our compute). At 40-80B tokens a realistic target is Qwen2.5-Coder-0.5B-like or SmolLM2-360M-like (HumanEval 10-25%).
5. **Eval:** HumanEval (164 problems) has about +/-3.5 points 95% CI at p=0.3 (binomial, I) and is contaminated in most public corpora. Use EvalPlus HE+/MBPP+ (more tests, same prompts), MultiPL-E, CRUXEval-O, HumanEval-FIM (infilling), plus held-out per-language code loss for intermediate checkpoints. Below about 100M params or fewer than 5B tokens, pass@1 is ~0 and uninformative; use loss-based metrics for proxy ablations.
6. **RL on tests (RLVR/GRPO):** gains at 1.5B are real but modest on the base benchmark (CodeRL+ on Qwen2.5-Coder-1.5B: HumanEval 70.1 -> 75.0, LiveCodeBench 12.5 -> 17.4; M); at 0.5B I found no reliable code result. Treat RL as optional, last step; not before the pretraining recipe is fixed.
7. **Registry cross-check:** registry.db has NO scores for small coder models (OpenCoder, SmolLM2 and Seed-Coder rows exist in `models` but zero rows in `eval_results` for them; no Qwen2.5-Coder/DS-Coder/StarCoder2-3B rows). The only small-model rows are SmolLM3-3B (GPQA 41.7, GSM8K 67.63 base, MMLU-Pro 32.7). So the table in section 4 is from papers, not from the registry. Benchmarks exist in `benchmarks` (humaneval id 557, humaneval_plus 1130, mbpp 586, mbpp_plus 1156, cruxeval 522, bigcodebench 686, humaneval_infilling 558) so these can be loaded later.

## 2. Paper table

| Paper | URL | Date | Key finding (numbers) | Relevance | Verified |
|---|---|---|---|---|---|
| OpenCoder: Open Cookbook for Top-Tier Code LLMs | arxiv.org/abs/2411.04905 | 2024-11 (v3 2025-03) | 1.5B: 2T tokens (4 epochs) + 100B anneal, ctx 4096. RefineCode ~960B tokens (78% GitHub code, 12.5% Stack v2, 5.7% FineWeb, 1.4% CC, ~1% Jupyter). File-level dedup beat repo-level (Python kept 2.4% vs 7.5% of tokens, file-level better on HE/MBPP). Stars>=5 filter hurt. Anneal: 84% original + 12.4B algorithmic + 2.7B synthetic snippets + 0.9B textbooks; removing synthetic/algorithmic = large drop. 1.5B base HE 54.3 / HE+ 49.4 / MBPP 70.6 / MBPP+ 58.7 | Highest: fully open data + recipe + small size | Y (FIM rate not found on page I read) |
| Qwen2.5-Coder Technical Report | arxiv.org/abs/2409.12186 | 2024-09 (v3 2024-11) | 5.5T tokens; mix ablation 100:0:0 vs 85:10:5 vs 70:20:10 code:text:math, 70:20:10 chosen. Context 8k -> 32k (RoPE base 1e4 -> 1e6, ~300B long tokens). Filtering stages raised 1.5B HE/MBPP avg 41.6 -> 46.8; small fastText-scale filters were as good as larger. Synthetic from CodeQwen1.5 with executor validation | Mix + peer scores | Y |
| Seed-Coder | arxiv.org/abs/2506.03524 | 2025-06 | 6T tokens; LLM-as-filter: DeepSeek-V2-Chat scored 222k files 0-10, a 1.3B regression model scores all, bottom ~10% of GitHub files dropped; FIM ratio 0.5 (regular) / 0.1 (continued), SPM slightly better than PSM, character-level split; 8K -> 32K. 8B base HE 77.4 / MBPP 82.0 / CRUXEval-I 52.0 | LLM-scored filter recipe, FIM format | Y (filter ablation figure only, no numbers) |
| SmolLM2 | arxiv.org/abs/2502.02737 | 2025-02 | Stack-Edu: Llama3-70B scores 0-5, 15 per-language StarEncoder classifiers, threshold 3 (Java 2), 125B tokens from 450B. 1.7B anneal ablation (200B code tokens): Python HE 20.7 -> 25.6, C++ 16.7 -> 24.8, JS 18.2 -> 22.4, Java 17.6 -> 22.7. Mix: code 10% -> 20% -> 24% (decay). 1.7B base HE 22.6 | Educational classifier recipe | Y (360M/135M HE not on page) |
| SmolLM3 blog | huggingface.co/blog/smollm3 | 2025-07 | 11.2T tokens; web/code/math: 85/12/3 -> 75/15/10 -> 63/24/13; WSD, peak LR 2e-4; NoPE every 4th layer; 4k -> 32k -> 64k | Stage schedule | Y |
| StarCoder 2 / The Stack v2 | arxiv.org/abs/2402.19173 | 2024-02 | 3B on "smol" subset: 17 languages + docs, ~622B unique tokens, 3.3-4.3T total; FIM: 50% of repos, 50% of chunks; repo files grouped in random order, repo name 50%; 4k window. MinHash 5-gram Jaccard 0.7. Permissive+unlicensed only; opt-out honoured. 3B: HE 31.7, MBPP 60.2 (via Qwen report) | Data + licence + FIM | Y (3B score table via Qwen report) |
| Granite Code Models | arxiv.org/abs/2405.04324 | 2024-05 | 3B/8B: 4T code (phase 1) + 500B (80% code, 20% language); 116 languages; FIM alpha 0.5; permissive only. 3B: HumanEvalSynthesize avg 33.1, MBPP 36.0, MBPP+ 45.1 | Phase-2 language mix | Y |
| Mellum-4B-base (JetBrains) | huggingface.co/JetBrains/Mellum-4b-base ; arxiv.org/abs/2510.05788 (not opened) | 2025-04 | ~4.2T tokens; HumanEval-infilling single-line 66.2 / multi-line 38.5; SAFIM avg 38.1; RepoBench 2k EM 28.2 | FIM/completion eval reference | Partly (search snippets) |
| phi-1: Textbooks Are All You Need | arxiv.org/abs/2306.11644 | 2023-06 | 1.3B / 350M; ~6B filtered + <1B synthetic tokens, ~50B seen; GPT-4-annotated classifier; 350M filtered 17.7 vs unfiltered 12.2 HE; +synthetic 20.1; exercises finetune 29 -> 51 HE | Foundational "quality > quantity" | Y |
| SwallowCode (Rewriting Pre-Training Data Boosts ... Math and Code) | arxiv.org/abs/2505.02881 | 2025-05 (v4 2026-03) | 16.1B Python tokens; pipeline syntax -> pylint(>=7) -> SGCR -> SCOR with Llama-3.3-70B-Instruct; 8B, 50B tokens: SGCR +7-9, SCOR a further +5-6 HE; final +17.0 HE / +16.1 HE+ over Stack-Edu. Data under Llama 3.3 licence | Rewriting is the best per-token lever; local 27B teacher can do it | Y (stage deltas from figures, text gives ranges) |
| Qwen3 Technical Report | arxiv.org/abs/2505.09388 | 2025-05 | 36T tokens; 3 stages (30T general / 5T reasoning-STEM-code / long ctx). Qwen3-0.6B-Base: EvalPlus 36.2, MultiPL-E 24.6, MBPP 36.6, CRUX-O 27.0; 1.7B-Base: 52.7 / 42.7 / 55.4 / 36.4. Strong-to-weak distillation: 8B off-policy 55.0 AIME24; + on-policy distill 74.4 at 1,800 GPU-h vs RL 67.6 at 17,920 GPU-h; LCB v5 42.0 -> 60.3 | Peer scores; on-policy distill is ~10x cheaper than RL | Y |
| Distillation Scaling Laws | arxiv.org/abs/2502.08606 | 2025-02 (ICML 2025) | Distillation beats supervised pretraining only up to a student-size-dependent compute level and only if teacher already exists or serves many students; if the teacher must be trained for one student, supervised is better | Our teacher exists (free), so favourable | Y (abstract only) |
| Gemma 2 | arxiv.org/abs/2408.00118 | 2024-08 | Pretraining KD (token-level teacher distributions): 2B student 500B tokens, 7B teacher: avg of 3 benchmarks 60.3 -> 67.7; val perplexity 200M 23->21, 400M 19->17, 1B 17->15 | Logit KD gain at small scale | Y |
| Minitron (LLM Pruning and Distillation in Practice) | arxiv.org/abs/2408.11796 | 2024-08 | Prune + distil 8B/12B -> 4B/8B; slight teacher finetune on distillation data helps. Token-saving numbers not read | Pruning a big teacher is not applicable to from-scratch | Abstract only |
| Mify-Coder | arxiv.org/abs/2512.23747 | 2025-12 | 2.5B; 4.2T tokens; code:text:math ablation 92.7:4.9:2.4 vs 78:12:10 vs 75.8:12.1:12.1 (HE 18.3/17.7/17.1; CRUXEval-O 12.4/17.5/14.9, 50-200B-token runs); final HE 53.7, MBPP 91.2 (self-run, asterisked) | Ablation shows math/text share helps CRUXEval, not HE | Y |
| CodeRL+ | arxiv.org/abs/2510.18471 | 2025-10 (v2 2026-04) | Qwen2.5-Coder-1.5B (instruct-tuned start): HE 70.1 -> 75.0, LCB 12.5 -> 17.4 | RL at 1.5B | Y (table via summary) |
| Nemotron-CC-Code-v1 | huggingface.co/datasets/nvidia/Nemotron-CC-Code-v1 | 2025 | 427.9B tokens, Lynx render + Phi-4 clean + Qwen3-30B-A3B quality score; NVIDIA Data Access Agreement (gated, training-only) | Not true OSS | Y (no ablation numbers) |
| DeepSeek-Coder-V2 | arxiv.org/abs/2406.11931 | 2024-06 | Lite: 16B total / 2.4B active, +6T tokens on 4.2T checkpoint; 60% code / 10% math / 30% NL; FIM 0.5 PSM; 128K ctx | MoE-code precedent | Y |

## 3. Findings per sub-question

### 3.1 Recent small code models (recipe facts)

| Model | Params | Tokens | Mix / languages | FIM | Context | Notes |
|---|---|---|---|---|---|---|
| Qwen2.5-Coder-0.5B / 1.5B | 0.49B (0.36B non-emb, 24 layers, GQA 14q/2kv, tied emb) / 1.5B | 5.5T (series) | 70/20/10 code/text/math | file-level, tokens `<|fim_*|>`; rate not given | 8k -> 32k | synthetic via executor-validated CodeQwen1.5 output |
| OpenCoder 1.5B | 1.5B | 2T (4 ep) + 100B anneal | RefineCode 960B | rate not read | 4k | open data; the model to copy |
| StarCoder2-3B | 3B | 3.3-4.3T | 17 langs + docs | 0.5 repo x 0.5 chunk | 4k | opt-out, permissive |
| Seed-Coder-8B | 8B | 6T | 89 languages, 1T GitHub + 100B commits + 1.2T code web | 0.5 -> 0.1, SPM | 8k -> 32k | LLM filter |
| Granite-Code 3B | 3B | 4.5T | 116 languages; phase 2 80/20 code/lang | alpha 0.5 | not read | permissive only |
| Mellum-4B | 4B | ~4.2T | Stack, StarCoder, Stack v2, CommitPack, Wikipedia | FIM-focused | not read | completion-focused |
| SmolLM2-1.7B/360M/135M | 1.7B etc. | 11T / 4T (360M) | code 10 -> 24% | not code-first | 2k-8k | see Stack-Edu |
| SmolLM3-3B | 3.1B | 11.2T | code 12/15/24% | - | 4k-64k | NoPE |
| DS-Coder-V2-Lite | 16B/2.4B active | +6T | 60/10/30 | 0.5 PSM | 128k | MoE |
| Yi-Coder-1.5B, CodeGemma-2B, Stable-Code-3B | - | not verified | - | - | - | UNVERIFIED on tokens/mix; I did not find primary pages |

Observations (I): every code-first model uses FIM at 0.5 in the main phase (SPM/PSM both used; Seed-Coder says SPM slightly better) and Seed-Coder drops it to 0.1 later. Code share ranges 60-80% for code-first models and 10-25% for generalists. None of the small models exceed 4-5T tokens; we have ~40-100B, so Chinchilla-style compute efficiency matters more than their recipes' size.

### 3.2 Data

- **Quality classifiers:** two published styles. (a) Stack-Edu / phi-style: a strong LLM annotates 0-5 "educational value" on ~500k samples, a small encoder classifier is trained, threshold 3 (F1>0.7). (b) Seed-Coder: 0-10 scores on 222k files, 1.3B regression head, drop bottom ~10%. Qwen2.5-Coder found fastText-sized filters as good as bigger ones. We can reproduce either with Qwen3.8-27B as annotator (I).
- **Measured gains (M):** Stack-Edu (+4.9 to +8.1 MultiPL-E per language, 1.7B). phi-1 filter (350M: 12.2 -> 17.7 HE). Qwen2.5-Coder 4-stage filter (41.6 -> 46.8 avg HE/MBPP at 1.5B). Pylint >=7 filter: >1 point (SwallowCode). Rewriting: the largest (+12-15 pts HE at 8B; I would expect a smaller absolute effect at 0.5B because HE is near the floor, but relative gains transfer; I).
- **Dedup:** OpenCoder: file-level exact+fuzzy dedup beat repo-level dedup, because repo-level keeps 3x more near-duplicate tokens; also note dedup results are stable over 4 epochs. StarCoder2: MinHash 5-gram Jaccard 0.7.
- **Heuristic stars filter:** hurt (OpenCoder): do not filter by stars.
- **Synthetic textbooks / snippets:** OpenCoder anneal shows removal causes "a large drop" (figure only). phi-1 synthetic textbooks add 17.7 -> 20.1 HE at 350M.
- **Decontamination:** StarCoder2 removes files containing HumanEval/MBPP solutions or docstrings, GSM8K, DS1000. Yale study (arxiv.org/abs/2403.04811, abstract only) says HumanEval/MBPP appear in the Pile/Stack and string matching misses cases. For rewritten data decontamination must run AFTER rewriting, since the teacher may reproduce memorised solutions (I).
- **Datasets (size / licence), true-OSS view:**
  - The Stack v2 / smol: ~775B tokens (full), per-file licences; permissive+unlicensed subset; HF access gated; content must be fetched from Software Heritage S3. Code is OSS-licensed data but dataset distribution is gated (not fully free of terms).
  - Stack-Edu: 125B tokens, ~167M rows, only SWHIDs (blob IDs); fetch took ~6 h on 16 cores; "refer to the-stack-v2 for the data licence". No gating shown.
  - OpenCoder opc-annealing-corpus: 11.6M rows, 26.8 GB, **ODC-By** (open). Subsets: algorithmic_corpus 5.32M, synthetic_code_snippet 3.08M, synthetic_qa ~7.17M. Fits a 40-80B-token run's anneal budget easily. (Also released: RefineCode, opc-sft-stage1/2; I did not open those pages.)
  - SwallowCode: 16.1B Python tokens; Llama 3.3 Community licence + Stack v2 terms (not true OSS because of the Llama licence). SwallowCode-v2 exists (Oct 2025), not read.
  - Nemotron-CC-Code-v1 (427.9B tokens) and Nemotron-Pretraining-Code-v2: NVIDIA Data Access Agreement, gated, training-only. Not true OSS per memory definition.
  - SmolLM-Corpus Python-Edu, CommitPack: not opened here; UNVERIFIED sizes (Python-Edu ~4B tokens, CommitPack ~4TB from memory; I).
- **Which single choice gave the biggest gain?** (M, same-scale caveats) Rewriting > educational/LLM-score filtering > heuristic cleaning > dedup choice. For us the choice is "Stack-Edu-style filtered code, then rewrite the top slice with Qwen3.8-27B". Compute cost of rewriting on the 4090 is the constraint (see 5.3).

### 3.3 Distillation from Qwen3.8-27B

- **Sequence-level (synthetic text):** proven in OpenCoder (annealing synthetic), Qwen2.5-Coder, SwallowCode. Gain is data quality, not teacher logits. Requirement: validate by execution or tests where possible (Qwen2.5-Coder did).
- **Logit/token-level KD in pretraining:** Gemma 2 +7.4 avg and perplexity -2 points at 200M-1B, but 500B tokens with a TPU fleet. Distillation Scaling Laws: beneficial when the teacher already exists and the compute budget is below a threshold scaling with student size; our teacher exists, tokens are small, so the regime is favourable in principle (I; threshold not read). Costs: tokenizer must match (Qwen3.8 vocab ~151k; a 0.5B student with a 151k vocab spends ~0.15B parameters on embeddings), and the forward pass of a 27B model at about 54 GFLOP/token is about 18x the student's own 3 GFLOP/token training cost (I). At 66 TFLOPS effective, teacher forward alone is about 1.2k tokens/s (fp8/int4 ignored), i.e. ~4M tokens/hour: only about 100-200M tokens in 40 GPU-h. That makes full-run online KD infeasible; offline top-k logits on a 0.5-2B-token anneal subset is the plausible compromise (I).
- **Strong-to-weak in Qwen3 (M):** on-policy distillation from a large teacher gave bigger gains than RL at ~10% of the GPU-hours (1,800 vs 17,920) on 8B after off-policy distillation; this is a post-training result for reasoning chat models, not code pretraining.
- **Recommendation:** use the teacher as data generator (rewrite + QA + exercises), not as logit source, for pretraining; optionally top-k KD in the last 1-2B tokens; on-policy distillation or RLVR in post-training.

### 3.4 Code-specific training tricks

- **FIM:** 0.5 rate is standard (StarCoder2, Granite, DS-V2). Seed-Coder reduced to 0.1 in continued pretraining, SPM slightly better than PSM. For a small model FIM costs little on left-to-right metrics (I; not verified in these papers). Qwen reports HumanEval-FIM 77.7 at 0.5B and 83.5 at 1.5B; DS-1.3B 80.7.
- **Repo-level ordering:** StarCoder2 groups files by repo in random order; Qwen2.5-Coder adds a long-context repo stage (32k, ~300B tokens), unaffordable at our budget; use 4-8k throughout, optional short 16k stage (I).
- **Language balance:** SmolLM2 per-language annealing spread evenly across 15 languages. For ours: Python-heavy (Python 35-40%) plus JS/TS, Java, C++, Go, Rust, shell, SQL (I).
- **RLVR/GRPO with unit tests:** CodeRL+ on a 1.5B coder: +4.9 HE and +4.9 LCB (M). A community 1.5B GRPO checkpoint: HumanEval+ 62.7 -> 64.2 (single model card, not reliable). One study found 0.5B models degrade under multi-objective GRPO due to capacity (math tasks; I did not read it). Code-R1 notes false positives in tests confuse RL. For 0.5B treat RL as unproven; prefer rejection-sampling SFT on execution-verified teacher solutions (I).

### 3.5 Evaluation

Noise at our scale (I, from binomial arithmetic): HumanEval n=164, p=0.25 -> s.e. 3.4 points (95% CI +/-6.7 for a single sample; paired comparisons on the same prompts are tighter). MBPP-sanitized n=427 -> s.e. 2.1. EvalPlus HE+ has the same n but stricter tests, which cut inflated scores by 3-8 points (e.g. 54.3 -> 49.4 for OpenCoder-1.5B; 28.0 -> 23.8 for Qwen-0.5B). Mellum/StarCoder-era FIM benchmarks have hundreds to thousands of items and are less noisy.

Ranking for tiny models (my judgement): (1) held-out code loss and canonical-solution NLL (smooth, but only comparable within one tokenizer), (2) HumanEval-FIM single-line (high pass rates, informative from 100M params), (3) MBPP+/HumanEval+ pass@1 and pass@10 with n=20 samples (n>=10 reduces variance), (4) MultiPL-E (several languages, 8-language avg in Qwen's table), (5) CRUXEval-O/I (needs CoT at 0.5B; scores 23-35), (6) BigCodeBench-Complete (hard subset 3-10% at 0.5-1.5B is the floor, only Full is usable), (7) LiveCodeBench (6-17% for 1.5B instruct; floor for base, use only after post-training; contamination-free by date window).

**Contamination flags:** HumanEval/MBPP appear in the Pile and Stack (Yale, arXiv 2403.04811); Qwen2.5-Coder-1.5B-Instruct HumanEval 70.7 vs base 43.9 hints at instruction-data leakage/format effects (I). Mify-Coder scores are self-run (asterisked). CodeRL+ reports 70.1 for the same 1.5B instruct model that Qwen reports as 70.7, so protocols match within noise. Rewritten data (SwallowCode) can reproduce MBPP/HE-style problems (the data card notes DP bias); decontaminate after rewriting. LBPP (161 prompts) is an uncontaminated alternative (arXiv listed in search results, not opened).

## 4. Peer score table (base models unless stated; pass@1 %, greedy)

Source column: Q25C = Qwen2.5-Coder report Tables 5/6/7/8/10/11 (column mapping from summary, treat BCB with care).

| Model | Params | HE | HE+ | MBPP | MBPP+ | BCB Full / Hard | MultiPL-E avg | CRUXEval I-CoT / O-CoT | FIM (HE-FIM avg) | Source |
|---|---|---|---|---|---|---|---|---|---|---|
| Qwen2.5-Coder-0.5B | 0.49B | 28.0 | 23.8 | 52.9 (3-shot 40.4) | 47.1 | 16.1 / 4.7 | 24.7 | 35.2 / 23.0 | 77.7 | Q25C |
| DS-Coder-1.3B-Base | 1.3B | 34.8 | 26.8 | 55.6 | 46.9 | 26.1 / 3.4 | 28.3 | 32.1 / 28.2 | 80.7 | Q25C |
| Qwen2.5-Coder-1.5B | 1.5B | 43.9 | 36.6 | 69.2 | 58.6 | 34.6 / 9.5 | 41.1 | 43.8 / 34.6 | 83.5 | Q25C |
| StarCoder2-3B | 3B | 31.7 | 27.4 | 60.2 | 49.1 | 21.4 / 4.7 | 31.1 | 42.1 / 29.2 | 80.4 | Q25C |
| Qwen2.5-Coder-3B | 3B | 52.4 | 42.7 | 72.2 | 61.4 | 41.1 / 11.5 | 48.0 | 46.5 / 43.8 | 85.7 | Q25C |
| OpenCoder-1.5B-Base | 1.5B | 54.3 | 49.4 | 70.6 | 58.7 | 24.5? / 5.4? (UNVERIFIED mapping) | - | - | - | OpenCoder |
| Qwen3-0.6B-Base | 0.6B | - | - | 36.6 | - | EvalPlus avg 36.2 | 24.6 | O: 27.0 | - | Qwen3 |
| Qwen3-1.7B-Base | 1.7B | - | - | 55.4 | - | EvalPlus avg 52.7 | 42.7 | O: 36.4 | - | Qwen3 |
| SmolLM2-1.7B base | 1.7B | 22.6 | - | - | - | - | - | - | - | SmolLM2 |
| Llama3.2-1B / Qwen2.5-1.5B (general) | 1B/1.5B | 18.9 / 37.2 | - | - | - | - | - | - | - | SmolLM2 |
| Granite-3B-Code base | 3B | HumanEvalSynth avg 33.1 | - | 36.0 | 45.1 | - | - | - | - | Granite |
| Seed-Coder-8B base (ceiling ref) | 8B | 77.4 | 68.3 | 82.0 | 69.0 | - | - | 52.0 / 54.8 | - | Seed-Coder |
| Qwen2.5-Coder-1.5B-Instruct | 1.5B | 70.7 | 66.5 | 69.2 | 59.4 | 32.5 / 6.8 (instruct) | 56.7 | 45.4 / 37.5 | - | Q25C |
| OpenCoder-1.5B-Instruct | 1.5B | 72.5 | 67.7 | 72.7 | 61.9 | 33.3 / 11.5 (instruct); LCB 12.8 | - | - | - | OpenCoder |
| Mellum-4B-base | 4B | - | - | - | - | - | - | - | single-line 66.2, multi 38.5; SAFIM 38.1; RepoBench-2k EM 28.2 | model card |
| phi-1 (1.3B, 50B tokens seen) | 1.3B | 50.6 | - | 55.5 | - | - | - | - | - | phi-1 |
| phi-1-small (350M) | 0.35B | 45 | - | - | - | - | - | - | - | phi-1 |

Notes: SmolLM2-360M/135M code scores not found on the pages read; SmolLM2 HumanEval for small variants is UNVERIFIED. Yi-Coder-1.5B base: only Chat figures seen (HE 69.5, MBPP 65.9, third-party), so no base entry. CodeGemma-2B, Stable-Code-3B: not collected. Cross-source comparisons depend on prompt format, greedy vs sampled, and EvalPlus version (see `eval_results` conditions columns n_shot, prompt_format, harness).

## 5. Open questions / contradictions

- HumanEval gains from rewriting are measured at 8B; whether the +12-15 transfers to 0.5B/60B tokens is open.
- Mify-Coder says higher code share (92.7%) gives higher HumanEval but lower CRUXEval-O (12.4 vs 17.5) at 50-200B tokens: code-only mixes may trade reasoning for syntax memorisation. Qwen ablation reports 70:20:10 best over 100% code and 85:10:5.
- OpenCoder: stars filter hurts and file-level dedup beats repo-level, which contradicts the common "more filtering is better" intuition; filters reduce diversity.
- Repo-level (long context) training: probably helps RepoBench/CrossCodeEval but is costly; Qwen2.5-Coder-0.5B scores 24.6 CrossCodeEval EM vs DS-1.3B 37.9 despite 5.5T tokens, so cross-file skill is not guaranteed at 0.5B.
- RL at 0.5B: no verified source.
- Distillation scaling-law threshold values: not read.

## 6. Recommended settings and proxy ablations

### 6.1 First mix (token budget 40-80B; I)

| Component | 0.5B (~50B tokens) | 1B (~80B tokens) | Source/notes |
|---|---|---|---|
| Code, Stack-Edu-style filtered (Python 35%, JS/TS 15%, Java 10%, C/C++ 15%, Go/Rust/Shell/SQL/other 15%, Markdown/Jupyter 10%) | 55% | 55% | classifier from Qwen3.8-27B 0-5 labels, threshold 3; file-level dedup; no stars filter |
| Teacher-rewritten code + synthetic textbooks/QA (execution-validated where possible) | 10% | 12% | SwallowCode/OpenCoder-anneal style |
| Code-related web text + FineWeb-Edu-like English | 20% | 18% | |
| Math (FineMath / OpenWebMath-like) | 10% | 10% | Qwen 70/20/10 baseline |
| Commits / issues (CommitPack-style) | 5% | 5% | optional; Seed-Coder uses 100B commits |
| FIM rate | 0.5 main (SPM and PSM 50/50), 0.1-0.2 in anneal | same | |
| Context | 4k, then optional 8k last 5% | same | |
| Anneal (last 10-15%) | opc-annealing-corpus + rewritten + top-k teacher logits on ~1-2B tokens (optional) | same | |

### 6.2 Proxy ablation plan (<=10 GPU-h total)

Arithmetic (I): a 60M-parameter dense model at 6ND costs 3.6e17 FLOPs per 1B tokens = about 1.5 h at 66 TFLOPS effective. Plan 6 arms x ~1B tokens = 9 h, with shared data-prep cost paid separately and the teacher-labelling cost excluded (teacher generation is the real cost; budget it separately, estimated at 27B-model throughput of several hundred tokens/s batched, so ~1B rewritten tokens may take >100 GPU-h and has to be sampled; I).

Arms (same tokenizer, same seed, same token count, same LR schedule):
1. Baseline: unfiltered Stack v2-smol/GitHub, no FIM.
2. + educational filter (threshold 3).
3. + file-level dedup vs no dedup (cheap, can be a data-only comparison).
4. FIM 0.5 vs 0.0 (loss on left-to-right and HumanEval-FIM single-line).
5. Mix: 70/20/10 vs 90/5/5 code/text/math.
6. Rewritten vs original on the same Python seed files (100-300M tokens of rewrites at the proxy scale, used for a 200M-token anneal portion).

Metrics (the 60M model scores ~0-3% HumanEval, so use): (a) held-out validation NLL per language on validated + decontaminated files, (b) NLL on canonical solutions of MBPP/HE-sanitised (note contamination), (c) HumanEval-FIM single-line exact match and pass@1, (d) 20-sample pass@10 on MBPP-style at the end only. Use paired bootstrap over problems and 2 seeds for the closest pairs; ignore differences below ~0.02 nats or ~3 points. Caveat: ranking of data recipes at 60M/1B tokens may not transfer to 0.5B/50B, especially for FIM and rewrites (I); re-check the winning two configs at 135M/3B tokens (~10 GPU-h) before committing.

Final ladders: 0.5B at ~79M tokens/h gives ~40B tokens in ~500 h; the budget therefore implies ≤40-50B tokens at 0.5B dense (I, from 6ND at 66 TFLOPS), not the 85B of the earlier plan. MoE with ≤0.5B active is similar FLOPs/token but extra routing overhead; not examined here.
