# Plan: v0 pretraining data recipe (written 2026-11-29)

Goal (owner, mop/DS_SCALE_PLAN.md): beat OLMo 3 (Dolma 3) and SmolLM3 data at equal proxy budget, fully open (weights,
license, data, code). Proxy arena: DataDecide-style small models (150M picks the 1B winner ~80% of the time); the 4090 fits
a 1B proxy on 20-30B tokens in 2-4 days (do not wake ryzen without the owner).
v0 recipe = a mix (sources, shares, sizes, licences, data dates) + filter/dedup settings, every number traceable to a
source in zoo. It is a starting point for proxies, not a claim that it wins.

## Step 1. Fill the gaps (before writing the recipe)
State checked 2026-11-29 over the 138 pretrain/midtrain datasets in registry.db:

| Gap | Fix | Cost |
|---|---|---|
| SmolLM3 mix not recorded (only `smollm3-configs` tokenizer row 136, mid-train row 140, SmolLM-Corpus 273) | dataset rows per stage with components and shares from the HF smollm3 configs yaml + blog; seed CSV + importer (pattern: `py/import_dataset_composition.py`, `seeds/dataset_composition.csv`) | free |
| Ideas graph has nearly no data-curation papers (only FineWeb 2406.17557 labelled) | `scripts/pilot/v3_batch.sh` on: DCLM 2406.11794, DataDecide 2504.11393, Nemotron-CC 2412.02595, SmolLM2 2502.02737, SmolLM3 (report id: look up), OLMo 3 / Dolma 3 (look up), FineWeb2 (look up), MegaMath 2504.02807, FineMath (in SmolLM2), Common Pile 2506.05209. Check ids in registry before running; fetch + parse with `zoo paper fetch --bulk` / `parse` | ~$2 |
| Wrong fields from the automatic passes today: domain "math" on RefinedWeb 264, The Pile 192, RedPajama 265, OSCAR 408, Dolma v1.7 154, OLC 399; Tulu 2 SFT mixture 396 has kind pretrain | review the top ~30 candidates by hand against their cards; fixes into `seeds/dataset_fixes.csv` (applied by `py/apply_dataset_fixes.py`) | free |
| Licences missing: Nemotron-CC 142 (and v2 173/174/176 "other"), Stack-Edu 135, Proof-Pile-2 143, SlimPajama 259, RedPajama 265, Common Pile 270, open-web-math 51 | same review; record the licence text source | free |
| Data dates for 22 of 138 | same review; `data_from/data_to/data_dates_how` | free |
| Quality evals are comparable only within one paper (1,311 rows, 10 papers, different proxy sizes) | recipe uses within-paper rankings only; cross-paper = "untested" | - |

## Step 2. Write the v0 recipe (`mop/RECIPE_V0.md`)
1. Targets: Dolma 3 Mix (6T, 7B) id 196 and SmolLM3 stage mixes (step 1), side by side: sources, shares, licences.
2. Candidate pool per slice (web, code, math, other): best open dataset by within-paper evidence (DataDecide, DCLM,
   FineWeb, Nemotron-CC, SmolLM2 tables), with licence and data date; drop non-open licences.
3. Filters and dedup: settings from `pipeline_steps` (764 rows) + claims from step-1 labelling; contested ones
   (example: global vs per-snapshot dedup, FineWeb vs DeepSeek LLM) become proxy experiments, not choices.
4. Proxy experiment list: contested claims ranked by how much they would change the mix; first one already proposed in
   HANDOFF: Dolma 3 vs SmolLM-Corpus (+ DCLM, FineWeb-Edu) in the DataDecide 152M / 14.7B setup.

## Step 3 (owner decisions, not started)
- Top-50 paper labelling with cheaper matching, ~$8-10 (weekly cap $30).
- SWE-CoWork requirement-tracking experiment: `docs/experiments/swe-cowork-reqtrack.md` (~$20 telemetry, ~$200 pilot);
  recommendation was to park it.
- Schema change from the arXiv importer (`papers_fts`, `papers_doi_lower`): approve or revert (commit 509d113).
