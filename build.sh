#!/bin/sh
# Rebuild the zoo database from scratch in Postgres: transient schema build -> imports -> derive -> swap to `live` atomically (docs/PLAN_POSTGRES.md sec. 5)
# Needs: Postgres on ZOO_DB_URL (default postgresql://rumata@localhost:5433/zoo), zoo/.venv (psycopg). Importers read ZOO_SCHEMA; the registry.db path argument is ignored.
set -e
cd "$(dirname "$0")"
mkdir -p reports logs
# Rust port (docs/PORT_STATUS.md): each ported step is a `$ZOO <cmd>` line; the rest is still Python.
cargo build -q --release
export PATH=/opt/homebrew/opt/postgresql@18/bin:$PATH ZOO_DB_URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
PY=.venv/bin/python
export ZOO_SCHEMA=build   # one scratch schema, rebuilt from zero each run; swapped into `live` at the end (docs/PLAN_POSTGRES.md "One database")
psql "$ZOO_DB_URL" -q -v ON_ERROR_STOP=1 -f schema/pg_init.sql 2>&1 | grep -v NOTICE || true
psql "$ZOO_DB_URL" -q -v ON_ERROR_STOP=1 -c "DROP SCHEMA IF EXISTS $ZOO_SCHEMA CASCADE" -c "CREATE SCHEMA $ZOO_SCHEMA" -c "SET search_path=$ZOO_SCHEMA,public" -f schema/pg.sql
(echo "SET search_path=$ZOO_SCHEMA,public;"; cat sql/seed_registry.sql) | psql "$ZOO_DB_URL" -q -v ON_ERROR_STOP=1   # seed rows the SQLite schema carried (sources, param_definitions, ...): was `zoo init`
export ZOO_DB_URL="$ZOO_DB_URL?options=-csearch_path%3D$ZOO_SCHEMA,public"   # the Rust binary reads the connection (and schema) from here
ZOO="$(cargo metadata --format-version 1 --no-deps | python3 -Ic 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/zoo"
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4.1-Flash --slug deepseek-v4.1-flash
$PY -I py/import_hf.py registry.db Qwen/Qwen3.8-27B --slug qwen3.8-27b
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4.1-Flash deepseek-v4.1-flash
$PY -I py/import_tensors.py registry.db Qwen/Qwen3.8-27B qwen3.8-27b
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4.1-Flash-1017 --slug deepseek-v4.1-flash-1017
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4.1-Flash-1017 deepseek-v4.1-flash-1017
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Pro-0813 --slug deepseek-v4-pro-0813
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Pro-0813 deepseek-v4-pro-0813
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash --slug deepseek-v4-flash
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash deepseek-v4-flash
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash-DSpark --slug deepseek-v4-flash-dspark
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash-DSpark deepseek-v4-flash-dspark
$PY -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash-0731 --slug deepseek-v4-flash-0731
$PY -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash-0731 deepseek-v4-flash-0731
./py/add_many.sh seeds/models/modern.txt 4
./py/add_many.sh seeds/models/small.txt 4          # small models (<=4B): base + instruct of the main families
$PY -I py/backfill_raw.py registry.db
$PY -I py/run_sql.py sql/seed_cost_case.sql
$PY -I py/run_sql.py sql/seed_hardware.sql
$ZOO add --api                # closed/API models from OpenRouter (seeds/api_vendors.csv)
$PY -I py/import_benchmarks.py registry.db
$PY -I py/import_aa.py registry.db
$PY -I py/import_llmstats.py registry.db
$PY -I py/import_tbench.py registry.db
$PY -I py/import_swe.py registry.db
$PY -I py/import_more.py registry.db
$PY -I py/import_boards.py registry.db
$PY -I py/import_openrouter_live.py registry.db
$PY -I py/import_readme.py registry.db
$PY -I py/import_meta.py registry.db
$PY -I py/import_card_tables.py registry.db   # HF README tables of open models (after import_readme: skips models it covered) -> eval_results
$PY -I py/import_evalplus.py registry.db   # EvalPlus leaderboard (needs external_ids hf_config)
./py/add_many.sh seeds/models/true_oss.txt 4
./py/add_many.sh seeds/models/landmarks.txt 1   # landmark models (MoE, big dense) missing from other lists; sequential (HF 429)
./py/add_many.sh seeds/models/compare.txt 4          # models that papers/leaderboards compare against (divergence)
./py/add_many.sh seeds/models/registry_backfill.txt 4   # registry models added by other importers (load_oss, catalogs) that had no config
cat seeds/models/compare.txt seeds/models/landmarks_gated.txt | grep -v '^$' | xargs $PY -I py/add_stub.py registry.db   # gated repos -> stubs (no-op for imported ones)
$PY -I py/run_sql.py -c "insert or ignore into external_ids(model_id,source_id,external_id,url) select id,(select id from sources where name='hf_config'),'LLM360/Amber','https://huggingface.co/LLM360/Amber' from models where slug='amber'"
$PY -I py/fill_dates.py registry.db   # release_date from HF createdAt when unknown (approx), hf_last_modified
$PY -I py/load_oss.py registry.db data/oss_research/olmo.json data/oss_research/apertus.json data/oss_research/smol_marin.json data/oss_research/smollm3_stages.json data/oss_research/instella_pleias_pythia.json data/oss_research/audit_big.json data/oss_research/audit_small.json data/oss_research/w2_a.json data/oss_research/w2_b.json data/oss_research/w2_c.json data/oss_research/w2_d.json data/oss_research/w3_pythia_suite.json
$PY -I py/run_sql.py sql/closed_openness.sql   # closed models: all openness components closed
$PY -I py/run_sql.py sql/orgs_apply.sql        # seeds/org_aliases.csv + seeds/model_orgs.csv
$PY -I py/run_sql.py sql/bench_categories_apply.sql   # seeds/bench_categories.csv
$PY -I py/regrade_oss.py registry.db
$PY -I py/classify_models.py registry.db   # openness_class: proprietary / open_weights_* / open_science / fully_open
$PY -I py/import_catalogs.py registry.db
$PY -I py/import_bench_catalog.py registry.db --hf-limit 30000
$PY -I py/seed_bench_specs.py registry.db
$PY -I py/import_bench_meta.py registry.db
Z=data/catalogs/zips; mkdir -p $Z/lm $Z/oc $Z/helm
[ -d $Z/lm/lm-evaluation-harness-main ] || { curl -sL https://codeload.github.com/EleutherAI/lm-evaluation-harness/zip/refs/heads/main -o $Z/lm.zip && unzip -q -o $Z/lm.zip -d $Z/lm; }
[ -d $Z/oc/opencompass-main ] || { curl -sL https://codeload.github.com/open-compass/opencompass/zip/refs/heads/main -o $Z/oc.zip && unzip -q -o $Z/oc.zip -d $Z/oc; }
[ -d $Z/helm/helm-main ] || { curl -sL https://codeload.github.com/stanford-crfm/helm/zip/refs/heads/main -o $Z/helm.zip && unzip -q -o $Z/helm.zip -d $Z/helm; }
$PY py/import_bench_harness.py registry.db $Z
$PY -I py/import_openllm.py registry.db
$PY -I py/import_helm.py registry.db
$PY -I py/import_papers.py registry.db
$ZOO paper discover   # arXiv ids from the DB and checked-in files (no network)
$ZOO paper load       # library/ + model_papers/dataset_papers -> paper_links (library is filled by update.sh: paper fetch)
$PY -I scripts/load_idea_results.py   # library/**/extract/results.v1.json -> idea_results (numbers per idea; scripts/extract_results.py fills the files, Haiku, no network here)
$PY -I scripts/load_effects.py   # library/**/extract/effects.v1.json -> effects ("does it work?" ledger from ablation tables; scripts/extract_effects.py + consolidate_effects.py fill the files, Haiku, no network here)
$PY -I scripts/load_learn.py   # seeds/learn_cards.jsonl -> learn_cards (reading questions and key ideas for #/learn; scripts/learn_cards.py fills the file, Haiku, no network here)
$PY -I scripts/load_datamethods.py   # data/datamethods (Haiku extraction: py/datamethods_extract.py) + seeds/dm_*.csv -> dm_mix_evidence, dm_methods, dm_ledger, dm_generators, dm_repro
$PY -I py/fill_dataset_meta.py registry.db
$PY -I py/import_dataset_quality.py registry.db   # published data ablations -> dataset_quality_evals
$PY -I py/apply_dataset_fixes.py registry.db   # seeds/datasets_add.csv + seeds/dataset_fixes.csv: missing corpora, renames, merges
$PY -I py/import_dataset_composition.py registry.db   # seeds/dataset_composition.csv (paper table -> components, paper link) + seeds/dataset_relations.csv
[ -d data/data_provenance ] || { mkdir -p ~/backups/loppylab/data-provenance && git clone -q --depth 1 --filter=blob:none --sparse https://github.com/Data-Provenance-Initiative/Data-Provenance-Collection.git ~/backups/loppylab/data-provenance/repo && git -C ~/backups/loppylab/data-provenance/repo sparse-checkout set data_summaries constants && ln -sfn ~/backups/loppylab/data-provenance/repo data/data_provenance; }
$PY -I py/import_data_provenance.py registry.db   # Data Provenance Initiative: licences, lineage, languages, domain hints; writes data/dpi_candidates.csv
$PY -I py/apply_ablation_links.py registry.db   # seeds/ablation_dataset_links.csv -> dataset_id on unlinked ablation rows
$PY -I py/apply_bench_identity.py registry.db   # replaces merge_benchmarks.py: seeds/*.csv, never deletes
$PY -I py/apply_model_fixes.py registry.db   # seeds/model_fixes.csv: sourced parameter counts and flags
$PY -I scripts/load_overlap.py   # contamination / corpus overlap / repetition evidence: library/**/extract/{contam,overlap,repeat}.v1.json + seeds/repeat_evidence.csv -> contam_evidence, corpus_source, corpus_overlap, repeat_evidence (scripts/extract_contam.py, extract_corpus.py, check_contam.py fill the files, Haiku/Sonnet)
# v_eval_pick and the other views: schema/pg_post.sql (applied by pg_swap.sh); import_languages needs v_eval_pick, so create it now:
psql "$ZOO_DB_URL" -q -c "$(sed -n '/CREATE VIEW v_eval_pick/,/;$/p' schema/pg_post.sql | sed 's/;$//')" -c "" 2>&1 | grep -v NOTICE || true   # one row per (model, bench identity, subset, cond): docs/rules/compare.md
$PY -I py/import_hf_datasets.py registry.db   # HF api/tree/size/README per dataset -> library/datasets/, fills NULL fields, components by bytes, relations, papers, domain, data_from/data_to
$PY -I py/extract_dataset_cards.py registry.db   # cached LLM replies (library/datasets/*/extract.json) -> components, pipeline steps, lineage, size_tokens, data_from/data_to; LLM calls only with ZOO_LLM=1
$PY -I py/apply_dataset_fixes.py registry.db   # again: hand-reviewed setfield rows win over the automatic passes above (idempotent)
$PY -I py/datacard_build.py   # dataset nutrition label + true-OSS audit -> dataset_card, dataset_openness (data/datacards/llm.jsonl is filled by py/datacard_extract.py, Haiku, a separate step)
$PY -I py/import_languages.py registry.db   # claimed / trained / measured languages (seeds/languages.csv, dataset_languages.csv, bench_languages.csv); needs datasets fixed + v_eval_pick
$PY -I py/import_model_specs.py apply   # seeds/model_specs.csv: fit/architecture specs of open-weights models from HF config (before physics/derive)
$PY -I py/import_card_datasets.py apply   # seeds/model_dataset_links.csv: HF model-card `datasets:` -> model_datasets (needs datasets imported)
$PY -I py/import_knowledge_cutoff.py apply   # seeds/knowledge_cutoffs.csv -> models.knowledge_cutoff (empty only)
$PY -I py/check_evals.py registry.db
$PY -I py/divergence.py registry.db > reports/divergence_report.txt
$ZOO fetch-files               # tokenizer/generation/preprocessor config, chat template, safetensors index: KBs (tokenizer.json only with --big, on wifi)
$ZOO derive tensor-classes     # fused experts, vision towers, scales, duplicate checkpoints: before physics
$PY -I py/physics.py registry.db > reports/physics_report.txt   # params_active, param_breakdown, training estimates; decode/fit/cost are on demand (zoo report fit)
$ZOO derive specs              # spec catalogue (seeds/spec_fields.csv): derive from files/config/API, provenance, selection rule
$ZOO report specs --coverage > reports/spec_coverage.txt
# (report SQL is sqlite3-CLI only: use `zoo report ...`)
# (report SQL is sqlite3-CLI only: use `zoo report ...`)
$PY -I py/compare.py deepseek-v4.1-flash qwen3.8-27b > reports/compare_report.txt
echo "done: reports/{physics,cost,bench,compare}_report.txt"
python3 -I runs/rollup_runs.py registry.db runs.db   # TODO(port): runs.db stays SQLite (sloppybench), reads the old registry.db until ported
scripts/pg_swap.sh "$ZOO_SCHEMA"
[ -n "$ZOO_NO_SWAP" ] || $PY -I py/changes_api.py snapshot live "$ZOO_SCHEMA"   # what-changed feed: row hashes vs the previous build (skipped with ZOO_NO_SWAP=1: run it after the manual swap)
