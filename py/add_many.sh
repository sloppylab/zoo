#!/bin/sh
# Import every repo in a file (one per line), N in parallel; failures logged and skipped; then benchmarks + physics once.
#   ./py/add_many.sh seeds/models/modern.txt [parallel=4]
cd "$(dirname "$0")/.."; mkdir -p reports logs
grep -v '^$' "$1" | xargs -P "${2:-4}" -I{} sh ./py/add_one.sh {}
.venv/bin/python -I py/run_sql.py sql/seed_cost_case.sql
.venv/bin/python -I py/import_benchmarks.py registry.db
.venv/bin/python -I py/physics.py registry.db > reports/physics_report.txt
echo "ALL DONE"
