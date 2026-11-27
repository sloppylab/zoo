# zoo: the fix-everything plan (written 2026-11-27, evening)

State and how we got here: `~/disk/sloppylab/HANDOFF.md`. This file is **what to do next, in order**, with acceptance
criteria. Each task names its files, its agent tier, and what "done" means. Rules that apply to every task are at the end.

The owner's complaints that this plan answers, verbatim:
1. "Qwen worse than DeepSeek, but on yours it's better": the Compare "Wins" chart ranks Qwen3.8-27B (12 wins) over
   DeepSeek-V4.1-Flash (7). Wrong method, see Phase 1.
2. "where is Engram in specs of DeepSeek" / "silu, noaux_tc… not clickable" / "how did you parse specs; give me a better
   way to get ALL specs and arch features": specs come from two hand-kept whitelists, see Phase 2 and 3.
3. "just numbers do not give me comparison": partly solved (Compare charts, ui-v2). Continue in Phase 3.

---

## Phase 0: land what exists (do first, ~1 h, main session)

| # | Task | Done when |
|---|---|---|
| 0.1 | Check whether the other session committed its Rust `serve` port (`git -C zoo status`: `src/serve/`, `src/main.rs`, `src/db.rs`, `Cargo.*`, `tests/it/` were dirty). Do **not** touch those files until it has. | main is clean or the owner says to take over that work |
| 0.2 | Merge branch `features` (zoo `add --api` + `report fit/bench/data`, 44 tests green) into `main`. Conflicts expected in `src/main.rs`, `src/db.rs` (`open_ro` exists on both sides), `Cargo.toml` (serde_json), `tests/it/main.rs`. Keep every subcommand. | `make check` green on main |
| 0.3 | `build.sh`: add `$ZOO add --api` right before `py/import_benchmarks.py`. | line present |
| 0.4 | Install the daily refresh: `zoo/scripts/install-update.sh` (launchd 06:15, logs `zoo/logs/update-*.log`). First run it by hand once: `zoo/scripts/update.sh` (≈20 min). | launchd job listed (`launchctl list | grep zoo-update`), last log ends `done` |
| 0.5 | Merge `zoo-ui` branch `ui-v2` into zoo `main`. Expected conflict: `py/serve.py` (ui-v2 added static files, `ZOO_DB`, `/api/hardware`); if the Rust serve has replaced it, port those three features into Rust instead. | old UI replaced by v2 at :8765; `scripts/web-check.sh` clean on all views |
| 0.6 | Remove agent worktrees under `zoo/.claude/worktrees/` (keep branches until merged). | `git worktree list` shows only main + zoo-ui |
| 0.7 | Ask the owner before pushing: zoo `main`, `sloppylab.org` (already pushed), branches. | owner said yes/no |

---

## Phase 1: comparisons that are actually right (highest priority)

### Diagnosis (verified with SQL on 2026-11-27)
Qwen3.8-27B vs DeepSeek-V4.1-Flash, same source, same benchmark:
- **Several values per model per benchmark per source.** Epoch has 4 ARC-AGI rows per model (reasoning efforts /
  checkpoints / variants), 4 SciCode rows, 5 CritPt rows. The UI pairs values with mismatched conditions or drops the
  benchmark as "not comparable", so most benchmarks where DeepSeek leads fall out: ARC-AGI-2 72.9 vs 42.4,
  ProofBench 54 vs 16, HLE 63.9 vs 30.8, DeepSWE 74.2 vs 42.2, APEX-Agents (Qwen leads), SimpleBench 66.7 vs 60.2.
- **Subsets count as separate benchmarks.** `llamaindex/ParseBench` chart / table / layout = 3 "wins" for a document
  parsing task where a VL model shines.
- **Duplicate benchmark identities.** SWE-bench Verified lives under 3 names (`SWE-bench/SWE-bench_Verified`,
  `swe bench verified`, `SWE-bench Verified`); GPQA under 4 (`GPQA`, `GPQA diamond`, `GPQA Diamond`, `GPQA-Diamond`).
  Closed models' SWE results sit under the names the leaderboard page does not show.
- **Unweighted count** of everything, tier C (self-reported) mixed in, no notion of benchmark family or category balance.

### Tasks
| # | Task | Tier | Files | Done when |
|---|---|---|---|---|
| 1.1 | **Benchmark identity.** Generate merge candidates automatically: normalised name (lowercase, strip punctuation/`-`/`_`, org prefix like `SWE-bench/`), plus score agreement on shared models (ρ ≥ 0.9, median abs diff ≤ 2 pts). Output a review CSV; owner/main session accepts → `seeds/bench_merges.csv`, applied by `py/apply_bench_identity.py` (already in build + update). | Sonnet | new `zoo derive bench-merge-candidates` (Rust) or a SQL report; `seeds/bench_merges.csv` | GPQA = 1 identity (+ "GPQA (main)" kept separate only if truly different), SWE-bench Verified = 1; `zoo report bench` shows no "rho 0.98 with itself" twins |
| 1.2 | **Condition key + one value per condition.** Define `cond = (reasoning_effort, checkpoint, variant, harness, n_shot, cot, tools)`; normalise effort labels (`high`, `xhigh`, `max`, `thinking`, `default`). A SQL view `v_eval_pick` returns one row per (model, benchmark identity, subset, cond) with a documented pick rule: independent_run > leaderboard > human_preference > self_reported; then trust tier A > B > C; then latest eval_date. | Sonnet | `sql/views/v_eval_pick.sql` (+ build/update step), parity note | every (model, bench, subset, cond) unique; ARC-AGI shows 4 efforts, not 4 anonymous numbers |
| 1.3 | **Model-level comparison policy** (one function, used by API, UI and reports): for two models on one benchmark pick the *best matching condition pair*: same effort if both have it; else each model's **default/max** effort, flagged. Subsets roll up to the parent (mean of subsets present for both) for wins; subset detail stays in the drill-down. | Opus designs, Sonnet implements | `zoo report compare A B …` (Rust, port row 35 `py/compare.py`) + `/api/compare` | rule written in `docs/rules/compare.md`; unit tests |
| 1.4 | **Scoring the head-to-head.** Replace raw win count with: (a) per benchmark family weight 1 (subsets share it); (b) category-balanced aggregate (each category weight 1); (c) per-benchmark normalisation = z-score among all models with a result, so a 1-point lead on a saturated benchmark ≠ 1 point on a hard one; (d) default excludes tier C (toggle "include self-reported"); (e) show margin and CI, not only win/loss; (f) "comparable n" visible. | Sonnet | Rust compare module + UI Compare "Wins" section | golden test passes (below) |
| 1.5 | **Golden tests** that encode reality: qwen3.8-27b vs deepseek-v4.1-flash → DeepSeek ahead overall and on reasoning/agentic/math; ParseBench is one family; GPQA-diamond values for gpt-6.2-astra resolve to one identity. Plus 5 more pairs the owner checks by eye (closed vs open, small vs small). | Sonnet | `tests/it/compare_golden.rs` with a fixture DB slice | `make check` green |
| 1.6 | UI: Compare "Wins" → "Head-to-head" with the policy toggles (effort matching, include self-reported, per-family vs per-subset), a stacked bar per category, and each dot strip showing the condition (effort) on hover; ParseBench-style subsets collapsed under the family. | Sonnet | `web/js/views/compare.js` | owner looks at qwen vs deepseek and agrees |

---

## Phase 2: get ALL specs and architecture features (no whitelists)

### How it works today (the problem)
1. `py/import_hf.py` fetches `config.json`, stores raw JSON in `raw_imports`, but writes to `model_params` **only keys
   mapped in `param_definitions.hf_keys` (93 definitions)**; everything else stays buried; `vision_config` is skipped.
2. Tensor headers (3M rows) are only used for param counting through hand-written regexes (`classify()` in
   `py/import_tensors.py`), which already caused the fused-experts bug.
3. The UI has a *second* hand list (`web/js/facets.js`, `compare.js`). A feature shows only if it is in both. Engram
   passed list 1 (someone mapped `lookup_*`) and missed list 2. Nothing tells us when a new key appears.

### Tasks (Rust-first, each a `zoo derive …` step in build.sh and update.sh)
| # | Task | Tier | Done when |
|---|---|---|---|
| 2.1 | **Lossless config store.** New table `model_config_kv(model_id, file, path, value_type, value_text, value_num, value_json)` (schema change → owner OK). Flatten every key of `config.json` incl. `text_config`, `vision_config`, `audio_config`, `quantization_config`, nested dicts as dotted paths; plus `generation_config.json`, `tokenizer_config.json` (chat template presence, special tokens, tokenizer class), `preprocessor_config.json`. **Backfill offline from the 1,572 raw configs already in `raw_imports`**; fetch the extra files for repos missing them. `model_params` stays as the curated canonical layer, derived from kv via `param_definitions`. | Sonnet | every key of every stored config queryable; count of distinct paths reported |
| 2.2 | **Module tree from tensors.** From tensor names + shapes + dtypes build `model_modules(model_id, layer, module_path, kind, shape, dtype, params)` with numbers collapsed (`layers.{i}.mlp.experts.{e}.…`). Cluster layers by module signature → layer types per model (e.g. "attn+MoE", "DeltaNet+MoE", "attn+Engram+MoE"). Replaces the regex `classify()` with signature rules from seeds. | Sonnet | deepseek-v4.1-flash shows Engram at layers 1 and 14 and MTP layers from tensors alone; nemotron hybrids get their Mamba layers (today stored as all-attention) |
| 2.3 | **Model code.** For `trust_remote_code` repos fetch `modeling_*.py` / `configuration_*.py`; for standard `model_type` map to the transformers class. Extract class names, `nn.Module` subclasses, constructor flags. Store in `model_code_facts`. | Sonnet (+ Haiku for fetch) | class list per model; e.g. `Engram*`, `MLA*`, `DeltaNet*`, `Mamba*` detected |
| 2.4 | **Feature ontology.** `seeds/arch_features.csv`: `feature, group, description, config_path_regex, tensor_module_regex, code_class_regex, value_extractor`. ~60 rows to start: attention kinds (MHA, GQA, MQA, MLA, sliding, chunked, sparse/top-k, linear/DeltaNet, Mamba/SSM, KV compression, KV sharing across layers, output gate, QK-norm), MoE (routed, shared, top-k, router scoring, load balancing/noaux_tc, expert granularity), memory (Engram/n-gram lookup), positions (RoPE, partial, M-RoPE, YaRN, NoPE layers, ALiBi), MTP, norms, activations, tied embeddings, multimodal towers, precision formats (fp8, fp4, int4 packed). `zoo derive arch` writes `model_features(model_id, feature, value, evidence_config, evidence_tensor, evidence_code, confidence)`; confirmed when ≥2 methods agree, conflict flagged. | Opus writes the first ontology, Sonnet the detector | Engram is one row; `f.feat=engram` lists hy4-flash + deepseek-v4.1-flash(-1017) from evidence, not from a UI list |
| 2.5 | **"New things" report** in `update.sh`: config paths, module signatures and code classes not matched by any ontology row, grouped by model (e.g. "new: `lookup_*` in deepseek-v4.1-flash"). | Haiku | daily log section + a `#/new` page later |
| 2.6 | **Known misclassifications to fix** (each a test): deepseek-v4.1-flash paradigm `encoder_decoder` (is decoder-only), "sliding window 0K", RoPE theta 10.0K; nemotron-3-super/ultra stored as all-attention (Mamba hybrid; `params_active` 0 for ultra); hy4 and deepseek-v3 have no safetensors artifact row (MoE active params wrong: hy4 773.7B active); ornith-1.0-35b `params_total` 0; kimi-k3 tensors not re-imported (HF 429), value plausible. | Sonnet | each listed model correct in `zoo report fit` and Compare |
| 2.7 | Later: model cards / tech reports → claimed features with citation, via OpenCode Go (cheap DeepSeek), cross-checked against 2.1–2.3. | DeepSeek flash | claims table with url per claim |

---

## Phase 3: UI renders from data, everything clickable, more graphics

| # | Task | Done when |
|---|---|---|
| 3.1 | Specs rendered from `model_features` + `model_config_kv` grouped by the ontology; no hand list can hide a key; unmapped keys appear under "Other configuration" (already ≥1-model rule in Compare). | adding a feature row in the CSV makes it appear on every page with no JS change |
| 3.2 | **Every value clickable everywhere.** Known gap: the model page raw "Architecture parameters" table is NOT linked (agent claimed otherwise; `model.js` has no `f.p.` links). Add a click-test script to `scripts/web-check.sh` (load pages, collect value cells, open each link, assert non-empty list containing the source model) and run it in CI-like fashion before every UI commit. | click-test green on Compare (3 sets), model page (all tabs), dataset page, bench page |
| 3.3 | Pages for the new reports: benchmark quality card on `#/bench/<name>` + a sortable "usefulness/verdict" column on `#/benches`; `#/data` (dataset ranking, win-rate matrix heatmap, per-benchmark winners, dataset profile); GPU fit page switched to the `report fit` KV math (MLA, sliding, hybrid, DeepSeek-V4 compressed). Serve them from the Rust server as `/api/report/{fit,bench,data}` (JSON already implemented). | three views live, web-check clean |
| 3.4 | Architecture diff view: two models' layer stacks drawn side by side (block per layer, coloured by layer type, Engram/MTP marked), parameter-budget stacked bars, and a "what changed" list from `model_features`. | qwen3.6 vs qwen3.8 and deepseek v4 vs v4.1 read at a glance |
| 3.4b | **Decode-speed table drops big models.** Compare "Decode speed per GPU" matches `derived_metrics` rows by the exact scenario string (`1x B200 · ctx 128K · batch 1`); DeepSeek-V4.1-Flash (763B) only has `4x B200`/`8x H100` scenarios (993 rows exist), so it shows "—" everywhere. Match on (GPU type, ctx, batch), show the device count in the cell ("4× B200 · N tok/s/GPU"), add a "min GPUs to fit" row, and show total tok/s too. Same check for the GPU fit page. | DeepSeek row filled for every GPU type it fits on |
| 3.5 | Trends: feature adoption over time (share of new models per month with MLA / MoE / linear hybrid / Engram / fp8), from `model_features` + release dates. | one chart page |

---

## Phase 4: data coverage and quality

| # | Task | Tier |
|---|---|---|
| 4.1 | Openness audits: 72 models still "not fully checked" (closed ones now auto-closed). **Costly research pass: ask the owner first.** Cheapest: OpenCode Go DeepSeek with the existing audit brief. | DeepSeek / Sonnet |
| 4.2 | Missing params on open models (amber, bloom, bloomz…): HF safetensors metadata or tensor headers. | Haiku |
| 4.3 | Expose `model_languages`, `model_tasks`, tokenizer name/type in the API and Specs. | Sonnet |
| 4.4 | `dataset_quality_evals` cleanup (found by `report data`): 633 rows without `dataset_id`; id 154 lumps Dolma v1/1.6++/1.7; id 49 lumps 7 FineWeb2 labels; 203 rows no `train_tokens`; fractions vs percents; "lower is better" rows; SIQA/Social IQa, WinoGrande/Winogrande names; post-training rows (Tulu 3, SmolLM2 SFT) mixed with pretraining; DataDecide dominates (575 rows, 24 near-identical variants) → weight per paper. | Sonnet |
| 4.5 | **No published ablation covers Dolma 3 or SmolLM-Corpus** (the data-conveyor targets). Search papers/blogs once more; otherwise this is the first own ablation the lab must run (owner decision: "no own bench runs" is about evals, check whether data ablations are allowed). | owner |
| 4.6 | Benchmark ↔ dataset links (45 today) so contamination flags work; benchmark categories for the 39 left (aggregates). | Haiku |
| 4.7 | `models.variant` mostly NULL (base/instruct/think): derive from slug/card; reports need it. | Haiku |
| 4.8 | Label matching report: each importer prints skipped labels; collect into `reports/unmatched_labels.txt` in update.sh so missing models are visible. | Haiku |

---

## Phase 5: publish the zoo

- Owner decision needed: AGENTS.md says "the catalogue is a live app reading the DB, never a static snapshot"; the
  older plan said static export to `sloppylab.org/zoo`. Option that satisfies both: run the read-only Rust server as a
  container on rawa1 next to `sloppylab-web` (same pattern: `sloppylab/sloppylab.org/deploy/`), DB synced nightly
  after `update.sh` (rsync of a `.backup` copy), **no `/api/ingest` and no write endpoints exposed**.
- Landing page "05 Zoo" link then points to `https://sloppylab.org/zoo`.

## Phase 6: Rust port continues (docs/PORT_STATUS.md)
Importers next (rows 7–15), so `update.sh` stops depending on Python; new code from Phases 1–2 is Rust from the start.

---

## Rules for every task
- Agents: Haiku for lookups/mechanical, Sonnet for implementation, Opus (main session) for design and review. Each
  agent: one narrow task, its own files, its own git worktree for Rust, tests + `make check`.
- Agents **never write `registry.db`**: they test on `sqlite3 registry.db ".backup <tmp>"` copies. The main session
  applies to the live DB via the same scripts `update.sh` runs, after a `.backup` into `backups/`.
- Every data fix is a script or a seed (`seeds/*.csv`) wired into `build.sh` and `scripts/update.sh`, never a hand edit.
- UI changes: `scripts/web-check.sh` clean + screenshots read before commit; the click-test (3.2) once it exists.
- Commits: no AI attribution. **Ask before any push.** Never touch the `ryzen` box.
- Report numbers from real runs only; when an agent's claim matters, verify it (the "everything clickable" claim was
  wrong once).
