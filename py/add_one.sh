#!/bin/sh
# Import one HF repo (config + safetensors headers) unless its tensors are already in registry.db. Used by add_many.sh.
cd "$(dirname "$0")/.."
repo="$1"; slug=$(basename "$repo" | tr 'A-Z' 'a-z'); err="${TMPDIR:-/tmp}/imp_$slug.err"
if [ -n "$(sqlite3 registry.db "select 1 from tensors t join artifacts a on a.id=t.artifact_id join models m on m.id=a.model_id where m.slug='$slug' limit 1")" ]; then
  echo "SKIP $repo (already imported)"; exit 0; fi
if .venv/bin/python -I py/import_hf.py registry.db "$repo" --slug "$slug" >/dev/null 2>"$err" && python3 -I import_tensors.py registry.db "$repo" "$slug" >/dev/null 2>>"$err"; then
  echo "OK   $repo"; else echo "FAIL $repo: $(tail -1 "$err" | cut -c1-140)"; fi
