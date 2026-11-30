#!/bin/sh
# Daily refresh of the live Postgres database (schema live): every daily source via py/sources.py (one obs run per source, one failure
# never stops the others; list and cadences in docs/SOURCES.md), then re-derive openness, benchmark identity, specs. Never deletes data:
# the catalogue keeps serving while it runs. Hourly and weekly sources: scripts/sources.sh (scripts/install-sources.sh).
# Scheduled daily 06:15 by scripts/launchd/org.sloppylab.zoo-update.plist. Manual: scripts/update.sh
set -u
# Python (pgdb) reads schema live by default; the Rust binary needs search_path in the DSN.
export ZOO_DB_URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
RZ="postgresql://rumata@localhost:5433/zoo?options=-csearch_path%3Dlive"
cd "$(dirname "$0")/.."
mkdir -p logs backups
LOG="logs/update-$(date +%Y%m%d-%H%M).log"
exec >>"$LOG" 2>&1
export PATH="$HOME/.cargo/bin:/opt/homebrew/opt/postgresql@18/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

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
  ZOO="$(cargo metadata --format-version 1 --no-deps | python3 -Ic 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release/zoo"
  cargo build -q --release || { [ -x "$ZOO" ] && echo "!! cargo build failed; using the existing binary" || { echo "!! cargo build failed; abort"; exit 1; }; }
fi

export ZOO
# 1+2. Every daily source (models, prices, leaderboards, boards, card tables, specs, cutoffs, paper metadata): py/sources.py, one obs run each.
step sources-daily        env OBS_BATCH=daily .venv/bin/python -I py/sources.py run daily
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
step paper-migrate        env ZOO_DB_URL="$RZ" "$ZOO" paper migrate
step paper-discover       env ZOO_DB_URL="$RZ" "$ZOO" paper discover
# hf-daily, arxiv-new (+ vectors, feed) run from scripts/daily_new.sh at 07:30; OpenAlex counts/refs weekly (scripts/sources.sh weekly).
step paper-load           env ZOO_DB_URL="$RZ" "$ZOO" paper load
step eval-pick            sh -c '.venv/bin/python -I py/run_sql.py sql/views/v_eval_pick.sql'
step languages            .venv/bin/python -I py/import_languages.py registry.db   # claimed / trained / measured languages; reads seeds/languages.csv, dataset_languages.csv, bench_languages.csv
step bench-merge-candidates sh -c "ZOO_DB_URL=\"$RZ\" \"$ZOO\" derive bench-merge-candidates > reports/bench_merge_candidates.csv"   # review report: accept pairs into seeds/bench_merges.csv
step check-evals          .venv/bin/python -I py/check_evals.py registry.db
step fetch-files          env ZOO_DB_URL="$RZ" "$ZOO" fetch-files --limit 60   # small files only (KBs); tokenizer.json (--big) is run by hand on wifi
step tensor-classes       env ZOO_DB_URL="$RZ" "$ZOO" derive tensor-classes   # before physics: fused experts, vision towers, scales, duplicate checkpoints
step physics              sh -c '.venv/bin/python -I py/physics.py registry.db > reports/physics_report.txt'   # params_active, param_breakdown, training estimates (decode/fit/cost are on demand: zoo report fit)
step divergence         sh -c '.venv/bin/python -I py/divergence.py registry.db > reports/divergence_report.txt'
step specs                env ZOO_DB_URL="$RZ" "$ZOO" derive specs            # spec catalogue values, provenance, selection (after physics)
step spec-coverage        sh -c "ZOO_DB_URL=\"$RZ\" \"$ZOO\" report specs --coverage > reports/spec_coverage.txt"

psql -X -q -h localhost -p 5433 -d zoo -c "select 'models: '||count(*)||' (api_only '||count(*) filter (where access_type='api_only')||')' from live.models" -c "select 'eval_results: '||count(*)||', models with results: '||count(distinct model_id) from live.eval_results" || true
.venv/bin/python -I py/changes_api.py snapshot live "update $(date +%F)" || echo "changes snapshot failed"   # what-changed feed (#/changes)
if [ -n "$FAILED" ]; then echo "done with failures:$FAILED"; exit 1; fi
echo "done $(date '+%F %T')"
# Keep 30 days of logs.
find logs -name 'update-*.log' -mtime +30 -delete
