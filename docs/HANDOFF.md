# HANDOFF — open model registry (`/Users/rumata/disk/sloppylab/zoo`), 2026-11-27

Read `README.md` for the project, `REGISTRY.md` for how to run + the file index. This file = current state, decisions, known gaps, next steps. **Next big task: Rust rewrite — see `docs/RUST_PORT.md`.**
Older session notes (audit method, benchmark infra P0, BENCH_* docs): `backups/HANDOFF-2026-11-27-before-rewrite.md`.

## Run
`.venv/bin/python -I py/serve.py 8766` (Postgres `zoo`, schema `live`; needs Postgres up: see AGENTS.md Commands; reads the DB live, page polls every 5 s; dies on reboot). Until the owner switches, 8766 may still run the SQLite-era tree.
Views: **Models** (type chips, release-date filter + sort, tabs per model), **Datasets** (`#ds<id>`), **Coverage**, **Benchmark divergence** (`#div`), **What "true OSS" means**.
Deep links: `#m<id>` or `#m<id>:bench|data|pipe|open|train|ov`. APIs: `/api/catalog`, `/api/datasets`, `/api/divergence`, `/api/external`, `POST /api/ingest`.

## Owner decisions (do not re-litigate)
- **No own benchmark runs for now** (too expensive). Pull published results from many sources and show where they disagree.
- True OSS = weights + data + code + recipe all open; open weights alone is not open (DeepSeek, Qwen = open weights).
- Catalogue must be **dynamic** (live app), never a static snapshot.
- Human decisions (benchmark merges, fixes) live in **`seeds/*.csv`**, never only in `registry.db` (`build.sh` deletes it).

## State (numbers from registry.db, 2026-11-27)
| Area | Now |
|---|---|
| Models | 219. Types: fully_open 31 · open_science 74 · open_weights_permissive 72 · open_weights_restricted 36 · unknown license 2 · proprietary 4 |
| Benchmark results | 11.4k clean rows (dups/mirrors flagged), 159 models; **25 of 31 fully open models have results** (was 2) |
| Result sources | Epoch, AA, LMArena, Vals, Scale SEAL, MathArena, SWE/TB leaderboards, LiveBench, HF evalResults, model-card READMEs, llm-stats, **Open LLM Leaderboard v1+v2, HELM, 13 tech-report table sets** |
| Benchmarks | 10.7k rows: curated 1,476 · candidate 271 · longtail 8,616 (hidden by default) · not_benchmark 428 · merged 97 |
| Divergence | 593 (model, benchmark) items with ≥2 sources; ~1/3 are one number copied everywhere |
| Datasets | 404; contents for 114 (was 32), pipelines for 101 (was 25), HF metadata for 353 |
| Dataset quality | 1,311 published ablation rows (80 dataset labels, 24 matched to registry datasets) |

### Model types (`py/classify_models.py` → `models.openness_class`, `openness_reason`, `gated`, `license_kind`, `license_tag`)
proprietary (API only) · open_weights_noncommercial · open_weights_restricted (Llama/Gemma/Qwen-license/OpenRAIL/NVIDIA) · open_weights_permissive (OSI) · open_science (weights + pretrain data + code, not all) · fully_open (true OSS, `v_model_openness.true_oss=1`).
Flags: gated, audited. **Unaudited models fall into open_weights_* by default** — the comparison models added today (olmo-7b, olmo-1.7-7b, pythia-6.9b/1.4b, amberchat, olmo-3-*-think, olmoe-0924, neo_7b_sft …) are probably fully open but need an audit.

### Benchmark pipeline (all wired into `build.sh`, in this order after the older importers)
`py/import_openllm.py` → `py/import_helm.py` → `py/import_papers.py` (`data/research/paper_tables/*.json`, FORMAT.md) → `py/fill_dataset_meta.py` → `py/import_dataset_quality.py` →
`py/apply_bench_identity.py` (seeds: `bench_merges.csv`, `run_method_fixes.csv`, `source_protocols.csv`; merges set `merged_into`, never delete; flags `dup_of`, `mirror_of`, `qa_flag` junk/same_source_conflict; `protocol_key`; `catalog_tier`) →
`py/check_evals.py` (exit 1 on hard errors; all pass now) → `py/divergence.py` (tables `eval_divergence`, `source_bias`, `benchmark_agreement`; `reports/divergence_report.txt`).

### Divergence findings (2026-11-27)
Independent items: median spread ~4 pts, p90 ~19. Vendor claims run high: llm-stats +10, closed-vendor model cards +3. Fully-open papers: own models ≈ others (+0.2), competitor columns not sandbagged (+2.9).
Strict harnesses lower: Vals −13, Open LLM Leaderboard v2 −7, HELM −3. Spreads >40 = identity problems (Program Bench, FrontierSWE, MathArena Apex), not real disagreement.

### Datasets
Contents/pipelines: `data/oss_research/ds_contents_pretrain.json`, `ds_contents_posttrain.json` (loaded by `py/load_oss.py`). Quality: `data/research/dataset_quality/*.json` (DCLM, FineWeb, DataDecide, Nemotron-CC, FineWeb2(-HQ), Common Pile, SmolLM2, MegaMath, Tulu 3).
Datasets view shows: all card fields, quality (rank within each controlled comparison), share bar + source table, part-of, models trained on it (type, stage, tokens, weight, epochs), pipeline, structure, columns, papers, tags.

### Freshness
`py/fill_dates.py`: release_date from HF createdAt when unknown (marked `~`, provenance in `field_provenance` method `hf_created_at`), `models.hf_last_modified`. 4 models still undated (cerebras-gpt-13b, btlm-3b-8k-base, modded-nanogpt, crystalcoder).

## Known gaps (be honest)
1. `build.sh` **not run end-to-end** since many additions; every step was run individually on the live DB. Back up first; backups in `backups/`.
2. Benchmarks: 6 fully open models without results (CLIP, OLMoASR — not LLM benchmarks; nanochat-d32, olmo-hybrid-7b, 2× open-sci-ref). 1.5k rows with unknown harness. Divergence `cause` is a heuristic; prompt format (MC vs cloze) for paper rows is only in `notes`. 428 result-bearing benchmarks have no card. ~1.9k paper rows unmatched (SFT/DPO checkpoints, Gaperon, K2 V2, Seed 36B, Qwen3-VL-8B …).
3. Gated models (Llama, Gemma) are **stubs** (`py/add_stub.py`): no config/tensors; needs HF_TOKEN.
4. Dataset quality only where a paper printed a controlled ablation (plots skipped, e.g. FineWeb's own comparisons). 99 datasets have no `kind`. Nemotron per-repo shares are one release-wide table.
5. Agent-researched data (contents, pipelines, paper tables, quality) is **not independently re-verified**; each item carries URLs/notes. Agents flagged a few memory-based facts (Open LLM Leaderboard v2 n_shot, FineWeb2-HQ repo id, Amber metric variants).
6. Pre-existing: `api_prices` FK to missing table; `/api/catalog` ~5.7 MB (fine locally).

## Next steps (suggested order)
1. Audit the newly added comparison models from fully-open families (olmo-7b, pythia-6.9b, amberchat, olmo-3-*-think, olmoe-0924 …) with the wave-2 audit prompt (`data/oss_research/WAVE2.md`) → they move to fully_open/open_science.
2. Own **dataset quality scores** (CPU, free): sample ~1k docs per training dataset via datasets-server, score with the conveyor classifiers (`../mop/classifiers`, `../mop/crates/embtag`: edu / AI-generated / boilerplate) → a "measured quality" column next to published ablations.
3. Run `build.sh` end-to-end once; fix breaks; compare counts with the table above.
4. Benchmark cards for the 428 result-bearing benchmarks; per-benchmark "real-world usefulness" rating (user mentioned "estimate real useful tasks" — clarify what they meant first).
5. Contents/pipelines for the remaining ~85 used datasets without contents; fix the 99 datasets with no kind.
6. Ask the user for the true-OSS model names they remember ("dozens"); second discovery sweep.

## Related, outside this repo
`../mop` (data pipeline, Rust): labelling run `slice_raw_all` stopped at its cost cap (ledger $5.80, 9,735 docs ok). Classifiers v2 were trained on a partial label set — retrain with `classifiers/v2/run_all.sh`. Plan: `../mop/DS_SCALE_PLAN.md`.
