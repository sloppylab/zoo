#!/bin/sh
# Add (or refresh) Hugging Face models in registry.db, then recompute everything.
#   ./py/add_model.sh deepseek-ai/DeepSeek-V4-Pro-0813 [another/repo ...]
# Slug = lowercased repo name. Reads configs + safetensors headers only (no weight download).
set -e
cd "$(dirname "$0")/.."; mkdir -p reports logs
[ -f registry.db ] || { echo "registry.db missing: run ./build.sh first"; exit 1; }
[ $# -ge 1 ] || { echo "usage: $0 <hf-repo-id> [...]"; exit 1; }
for repo in "$@"; do
  slug=$(basename "$repo" | tr 'A-Z' 'a-z')
  python3 -I py/import_hf.py registry.db "$repo" --slug "$slug"
  python3 -I py/import_tensors.py registry.db "$repo" "$slug"
done
sqlite3 registry.db < sql/seed_cost_case.sql              # sourced facts that are not in config files
python3 -I py/import_benchmarks.py registry.db           # Epoch, LMArena, HF evals, OpenRouter prices, Epoch training compute
python3 -I py/physics.py registry.db > reports/physics_report.txt
echo "added: $*"
python3 -I py/compare.py | head -20
