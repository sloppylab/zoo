# Literature survey brief — which architecture + recipe for our small code LLMs

## Decision we are informing
The owner wants to train **from scratch, on ONE RTX 4090 (24 GB, ~165 bf16 TFLOPS peak, ~66 effective at 40% MFU, Ada: FP8 tensor cores yes, FA2 yes, no NVLink)**, with free OSS software only:
- **one dense model and one MoE model**, both **small** (target total params ~0.3–1.5B; MoE active params ≤ ~0.5B), **code-first**, trained in **weeks, not months** (budget ≈ 300–800 GPU-hours each at most; see ../elbowgrease/LLM_PLAN.md section 2 for the earlier 0.6B/85B-token plan).
- Goal: **improve coding skill**; evaluate against existing small coders and general small LMs (registry.db has their results).
- Architecture is undecided: we need the *most compute-efficient* choices (quality per FLOP **and** per GPU-hour on a single consumer GPU, memory-fit included).

Current date: 2026-11-26. Prefer papers/tech reports/blog posts from **2024-2026** (prioritise 2025-2026); older only if foundational. Open models of the Qwen3.x / Gemma / SmolLM3 / OLMo 3 / DeepSeek-V4 / MiniCPM generation are fair game — find what they actually published.

## Rules
- Use WebSearch / the web-fetch agent / arXiv + GitHub + HF pages. **VERIFY every arXiv id, title, and number by opening the page** (earlier agents cited ids "from memory" and some were wrong). If you cannot verify, mark `UNVERIFIED` and do not rely on it.
- Distinguish **measured in paper** vs **your inference**. Give concrete numbers (params, tokens, FLOPs, loss/benchmark deltas, speedups, MFU) whenever the source has them.
- Always say what happens **at our scale** (≤1.5B total params, ≤~100B tokens, one 24 GB GPU). Many results only hold at 7B+; flag that.
- Write your result as ONE markdown file at the path given in your task. Structure: (1) 10-line executive summary with a **clear recommendation + confidence**, (2) table of papers (title | arXiv/URL | date | key finding with numbers | relevance to us | verified Y/N), (3) detailed findings per sub-question, (4) contradictions/open questions, (5) concrete recommended settings (a config we could try first) and what ablation would settle each uncertainty cheaply (≤10 GPU-h).
- Do not edit any other file. Do not call paid APIs. Keep the file under ~500 lines.
