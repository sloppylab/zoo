#!/bin/sh
# Rebuild registry.db from scratch: schema -> HF import -> tensor headers -> sourced facts -> physics -> report
set -e
cd "$(dirname "$0")"
mkdir -p reports logs
# Rust port (docs/PORT_STATUS.md): each ported step is a `$ZOO <cmd>` line; the rest is still Python.
cargo build -q --release
ZOO="$(cargo metadata --format-version 1 --no-deps | python3 -Ic 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/zoo"
$ZOO init
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4.1-Flash --slug deepseek-v4.1-flash
python3 -I py/import_hf.py registry.db Qwen/Qwen3.8-27B --slug qwen3.8-27b
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4.1-Flash deepseek-v4.1-flash
python3 -I py/import_tensors.py registry.db Qwen/Qwen3.8-27B qwen3.8-27b
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4.1-Flash-1017 --slug deepseek-v4.1-flash-1017
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4.1-Flash-1017 deepseek-v4.1-flash-1017
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Pro-0813 --slug deepseek-v4-pro-0813
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Pro-0813 deepseek-v4-pro-0813
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash --slug deepseek-v4-flash
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash deepseek-v4-flash
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash-DSpark --slug deepseek-v4-flash-dspark
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash-DSpark deepseek-v4-flash-dspark
python3 -I py/import_hf.py registry.db deepseek-ai/DeepSeek-V4-Flash-0731 --slug deepseek-v4-flash-0731
python3 -I py/import_tensors.py registry.db deepseek-ai/DeepSeek-V4-Flash-0731 deepseek-v4-flash-0731
./py/add_many.sh seeds/models/modern.txt 16
./py/add_many.sh seeds/models/small.txt 8          # small models (<=4B): base + instruct of the main families
python3 -I py/backfill_raw.py registry.db
sqlite3 registry.db < sql/seed_cost_case.sql
sqlite3 registry.db < sql/seed_hardware.sql
$ZOO --db registry.db add --api                # closed/API models from OpenRouter (seeds/api_vendors.csv)
python3 -I py/import_benchmarks.py registry.db
python3 -I py/import_aa.py registry.db
python3 -I py/import_llmstats.py registry.db
python3 -I py/import_tbench.py registry.db
python3 -I py/import_swe.py registry.db
python3 -I py/import_more.py registry.db
python3 -I py/import_boards.py registry.db
python3 -I py/import_openrouter_live.py registry.db
python3 -I py/import_readme.py registry.db
python3 -I py/import_meta.py registry.db
./py/add_many.sh seeds/models/true_oss.txt 8
./py/add_many.sh seeds/models/compare.txt 6          # models that papers/leaderboards compare against (divergence)
./py/add_many.sh seeds/models/registry_backfill.txt 6   # registry models added by other importers (load_oss, catalogs) that had no config
grep -v '^$' seeds/models/compare.txt | xargs python3 -I py/add_stub.py registry.db   # gated repos -> stubs (no-op for imported ones)
sqlite3 registry.db "insert or ignore into external_ids(model_id,source_id,external_id,url) select id,(select id from sources where name='hf_config'),'LLM360/Amber','https://huggingface.co/LLM360/Amber' from models where slug='amber'"
python3 -I py/fill_dates.py registry.db   # release_date from HF createdAt when unknown (approx), hf_last_modified
python3 -I py/load_oss.py registry.db data/oss_research/olmo.json data/oss_research/apertus.json data/oss_research/smol_marin.json data/oss_research/smollm3_stages.json data/oss_research/instella_pleias_pythia.json data/oss_research/audit_big.json data/oss_research/audit_small.json data/oss_research/w2_a.json data/oss_research/w2_b.json data/oss_research/w2_c.json data/oss_research/w2_d.json
sqlite3 registry.db < sql/closed_openness.sql   # closed models: all openness components closed
sqlite3 registry.db < sql/orgs_apply.sql        # seeds/org_aliases.csv + seeds/model_orgs.csv
sqlite3 registry.db < sql/bench_categories_apply.sql   # seeds/bench_categories.csv
python3 -I py/regrade_oss.py registry.db
python3 -I py/classify_models.py registry.db   # openness_class: proprietary / open_weights_* / open_science / fully_open
python3 -I py/import_catalogs.py registry.db
python3 -I py/import_bench_catalog.py registry.db --hf-limit 30000
python3 -I py/seed_bench_specs.py registry.db
python3 -I py/import_bench_meta.py registry.db
Z=data/catalogs/zips; mkdir -p $Z/lm $Z/oc $Z/helm
[ -d $Z/lm/lm-evaluation-harness-main ] || { curl -sL https://codeload.github.com/EleutherAI/lm-evaluation-harness/zip/refs/heads/main -o $Z/lm.zip && unzip -q -o $Z/lm.zip -d $Z/lm; }
[ -d $Z/oc/opencompass-main ] || { curl -sL https://codeload.github.com/open-compass/opencompass/zip/refs/heads/main -o $Z/oc.zip && unzip -q -o $Z/oc.zip -d $Z/oc; }
[ -d $Z/helm/helm-main ] || { curl -sL https://codeload.github.com/stanford-crfm/helm/zip/refs/heads/main -o $Z/helm.zip && unzip -q -o $Z/helm.zip -d $Z/helm; }
runs/.venv/bin/python py/import_bench_harness.py registry.db $Z
python3 -I py/import_openllm.py registry.db
python3 -I py/import_helm.py registry.db
python3 -I py/import_papers.py registry.db
$ZOO --db registry.db paper discover   # arXiv ids from the DB and checked-in files (no network)
$ZOO --db registry.db paper load       # library/ + model_papers/dataset_papers -> paper_links (library is filled by update.sh: paper fetch)
python3 -I py/fill_dataset_meta.py registry.db
python3 -I py/import_dataset_quality.py registry.db   # published data ablations -> dataset_quality_evals
python3 -I py/apply_dataset_fixes.py registry.db   # seeds/datasets_add.csv + seeds/dataset_fixes.csv: missing corpora, renames, merges
python3 -I py/import_dataset_composition.py registry.db   # seeds/dataset_composition.csv (paper table -> components, paper link) + seeds/dataset_relations.csv
[ -d data/data_provenance ] || { mkdir -p ~/backups/loppylab/data-provenance && git clone -q --depth 1 --filter=blob:none --sparse https://github.com/Data-Provenance-Initiative/Data-Provenance-Collection.git ~/backups/loppylab/data-provenance/repo && git -C ~/backups/loppylab/data-provenance/repo sparse-checkout set data_summaries constants && ln -sfn ~/backups/loppylab/data-provenance/repo data/data_provenance; }
python3 -I py/import_data_provenance.py registry.db   # Data Provenance Initiative: licences, lineage, languages, domain hints; writes data/dpi_candidates.csv
python3 -I py/apply_ablation_links.py registry.db   # seeds/ablation_dataset_links.csv -> dataset_id on unlinked ablation rows
python3 -I py/apply_bench_identity.py registry.db   # replaces merge_benchmarks.py: seeds/*.csv, never deletes
sqlite3 registry.db < sql/views/v_eval_pick.sql   # one row per (model, bench identity, subset, cond): docs/rules/compare.md
python3 -I py/import_hf_datasets.py registry.db   # HF api/tree/size/README per dataset -> library/datasets/, fills NULL fields, components by bytes, relations, papers, domain, data_from/data_to
python3 -I py/extract_dataset_cards.py registry.db   # cached LLM replies (library/datasets/*/extract.json) -> components, pipeline steps, lineage, size_tokens, data_from/data_to; LLM calls only with ZOO_LLM=1
python3 -I py/apply_dataset_fixes.py registry.db   # again: hand-reviewed setfield rows win over the automatic passes above (idempotent)
python3 -I py/import_languages.py registry.db   # claimed / trained / measured languages (seeds/languages.csv, dataset_languages.csv, bench_languages.csv); needs datasets fixed + v_eval_pick
python3 -I py/check_evals.py registry.db
python3 -I py/divergence.py registry.db > reports/divergence_report.txt
$ZOO --db registry.db fetch-files               # tokenizer/generation/preprocessor config, chat template, safetensors index: KBs (tokenizer.json only with --big, on wifi)
$ZOO --db registry.db derive tensor-classes     # fused experts, vision towers, scales, duplicate checkpoints: before physics
python3 -I py/physics.py registry.db > reports/physics_report.txt   # params_active, param_breakdown, training estimates; decode/fit/cost are on demand (zoo report fit)
$ZOO --db registry.db derive specs              # spec catalogue (seeds/spec_fields.csv): derive from files/config/API, provenance, selection rule
$ZOO --db registry.db report specs --coverage > reports/spec_coverage.txt
sqlite3 -box registry.db < sql/reports/cost_report.sql > reports/cost_report.txt
sqlite3 -box registry.db < sql/reports/bench_report.sql > reports/bench_report.txt
python3 -I py/compare.py deepseek-v4.1-flash qwen3.8-27b > reports/compare_report.txt
echo "done: reports/{physics,cost,bench,compare}_report.txt"
python3 -I runs/rollup_runs.py registry.db runs.db
