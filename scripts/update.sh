#!/bin/sh
# Refresh the live registry.db in place from every online source (models from OpenRouter, benchmark leaderboards,
# prices, live provider stats), then re-derive openness and benchmark identity. Unlike build.sh it never deletes the DB:
# the catalogue keeps serving while it runs. One failing source is logged and skipped; the rest still update.
# Scheduled daily by scripts/launchd/org.sloppylab.zoo-update.plist (scripts/install-update.sh). Manual: scripts/update.sh
set -u
export ZOO_DB_URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
cd "$(dirname "$0")/.."
mkdir -p logs backups
LOG="logs/update-$(date +%Y%m%d-%H%M).log"
exec >>"$LOG" 2>&1
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

LOCK=logs/.update.lock
mkdir "$LOCK" 2>/dev/null || { echo "another update is running ($LOCK); exit"; exit 0; }
trap 'rmdir "$LOCK"' EXIT

FAILED=""
step() {   # step <name> <command...>: run, time it, keep going on failure
  name=$1; shift
  t0=$(date +%s); echo "== $(date '+%F %T') $name"
  if "$@"; then echo "-- ok $name ($(( $(date +%s) - t0 ))s)"
  else echo "!! FAILED $name (exit $?)"; FAILED="$FAILED $name"; fi
}

echo "zoo update $(date '+%F %T')"
# One rolling safety copy: a bad importer run can be undone with `cp backups/registry-last-update.db registry.db`.
# (no backup copy: the database is Postgres; the previous build schema old_<ts> is the rollback)

# ZOO=<path> uses a prebuilt binary (e.g. from a branch); default: build this checkout.
if [ -z "${ZOO:-}" ]; then
  cargo build -q --release || { echo "!! cargo build failed; abort"; exit 1; }
  ZOO="$(cargo metadata --format-version 1 --no-deps | python3 -Ic 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/zoo"
fi

# 1. Models: closed/API-only models first, so the benchmark importers below can match their labels.
step add-api              "$ZOO" add --api
step openrouter-live      .venv/bin/python -I py/import_openrouter_live.py registry.db
# 2. Benchmark results (each source deletes + re-inserts only its own rows).
step benchmarks           .venv/bin/python -I py/import_benchmarks.py registry.db --full
step aa                   .venv/bin/python -I py/import_aa.py registry.db
step llmstats             .venv/bin/python -I py/import_llmstats.py registry.db
step tbench               .venv/bin/python -I py/import_tbench.py registry.db
step swe                  .venv/bin/python -I py/import_swe.py registry.db
step more                 .venv/bin/python -I py/import_more.py registry.db
step boards               .venv/bin/python -I py/import_boards.py registry.db
step openllm              .venv/bin/python -I py/import_openllm.py registry.db
step helm                 .venv/bin/python -I py/import_helm.py registry.db
# 3. Derived data.
step dates                .venv/bin/python -I py/fill_dates.py registry.db
step closed-openness      sh -c '.venv/bin/python -I py/run_sql.py sql/closed_openness.sql'
step orgs                 sh -c '.venv/bin/python -I py/run_sql.py sql/orgs_apply.sql'              # seeds/org_aliases.csv, seeds/model_orgs.csv
step bench-categories     sh -c '.venv/bin/python -I py/run_sql.py sql/bench_categories_apply.sql'  # seeds/bench_categories.csv
step regrade-oss          .venv/bin/python -I py/regrade_oss.py registry.db
step classify             .venv/bin/python -I py/classify_models.py registry.db
step bench-identity       .venv/bin/python -I py/apply_bench_identity.py registry.db
step dataset-fixes        .venv/bin/python -I py/apply_dataset_fixes.py registry.db   # seeds/datasets_add.csv, seeds/dataset_fixes.csv
step model-fixes          .venv/bin/python -I py/apply_model_fixes.py registry.db      # seeds/model_fixes.csv (sourced param counts, flags)
step ablation-links       .venv/bin/python -I py/apply_ablation_links.py registry.db   # seeds/ablation_dataset_links.csv
# Papers (docs/PAPERS.md): ids from the DB and checked-in files, then METADATA ONLY into library/ (arXiv Atom + HF paper + HF repos:
# small, fine on mobile data; arXiv 3 s and HF 1 s between requests, so --limit bounds one run). Bodies (`paper fetch --bulk`) are
# never fetched here: run that by hand on wifi. Then library/ -> DB.
step paper-migrate        "$ZOO" paper migrate
step paper-discover       "$ZOO" paper discover
# External discovery, metadata only (small): HF daily papers since yesterday, the arXiv AI listing (the API lags ~2 days, so the
# last 4 days are asked again), OpenAlex references/citations of up to 50 linked papers not yet done. Raw responses are cached in
# library/_discovery/, so nothing is fetched twice. Venues (openalex-venues) and hf-cards are run by hand.
step paper-hf-daily       sh -c "\"$ZOO\" paper discover --source hf-daily --since \$(date -u -v-1d +%F)"
step paper-arxiv-new      sh -c "\"$ZOO\" paper discover --source arxiv --since \$(date -u -v-4d +%F)"
# Keyless OpenAlex shares a $0.10/day budget per IP; set OPENALEX_API_KEY to raise it.
step paper-openalex-refs  "$ZOO" paper discover --source openalex-refs --limit 50
step paper-fetch          "$ZOO" paper fetch --limit 300
# OpenAlex citation counts (100 papers per request; papers asked within 7 days are skipped, so a normal run is cheap).
step paper-counts         "$ZOO" paper counts
step paper-load           "$ZOO" paper load
step eval-pick            sh -c '.venv/bin/python -I py/run_sql.py sql/views/v_eval_pick.sql'
step languages            .venv/bin/python -I py/import_languages.py registry.db   # claimed / trained / measured languages; reads seeds/languages.csv, dataset_languages.csv, bench_languages.csv
step bench-merge-candidates sh -c "\"$ZOO\" derive bench-merge-candidates > reports/bench_merge_candidates.csv"   # review report: accept pairs into seeds/bench_merges.csv
step check-evals          .venv/bin/python -I py/check_evals.py registry.db
step fetch-files          "$ZOO" fetch-files --limit 60   # small files only (KBs); tokenizer.json (--big) is run by hand on wifi
step tensor-classes       "$ZOO" derive tensor-classes   # before physics: fused experts, vision towers, scales, duplicate checkpoints
step physics              sh -c '.venv/bin/python -I py/physics.py registry.db > reports/physics_report.txt'   # params_active, param_breakdown, training estimates (decode/fit/cost are on demand: zoo report fit)
step divergence         sh -c '.venv/bin/python -I py/divergence.py registry.db > reports/divergence_report.txt'
step specs                "$ZOO" derive specs            # spec catalogue values, provenance, selection (after physics)
step spec-coverage        sh -c "\"$ZOO\" report specs --coverage > reports/spec_coverage.txt"

sqlite3 registry.db "select 'models: '||count(*)||' (api_only '||sum(access_type='api_only')||')' from models;
                     select 'eval_results: '||count(*)||', models with results: '||count(distinct model_id) from eval_results;"
.venv/bin/python -I py/changes_api.py snapshot live "update $(date +%F)" || echo "changes snapshot failed"   # what-changed feed (#/changes)
if [ -n "$FAILED" ]; then echo "done with failures:$FAILED"; exit 1; fi
echo "done $(date '+%F %T')"
# Keep 30 days of logs.
find logs -name 'update-*.log' -mtime +30 -delete
