#!/bin/sh
# Import every repo in a file (one per line), N in parallel; failures logged and skipped; then benchmarks + physics once.
#   ./py/add_many.sh seeds/models/modern.txt [parallel=4]
cd "$(dirname "$0")/.."; mkdir -p reports logs
grep -v '^$' "$1" | xargs -P "${2:-4}" -I{} sh ./py/add_one.sh {}
sqlite3 registry.db < sql/seed_cost_case.sql
python3 -I py/import_benchmarks.py registry.db
python3 -I py/physics.py registry.db > reports/physics_report.txt
echo "ALL DONE"
