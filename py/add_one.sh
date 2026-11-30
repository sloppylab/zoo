#!/bin/sh
# Import one HF repo (config + safetensors headers) unless its tensors are already in Postgres (ZOO_SCHEMA, default live). Used by add_many.sh.
cd "$(dirname "$0")/.."
export PATH=/opt/homebrew/opt/postgresql@18/bin:$PATH
URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"; [ -n "$ZOO_SCHEMA" ] && case "$URL" in *options=*) ;; *) URL="$URL?options=-csearch_path%3D$ZOO_SCHEMA,public";; esac
repo="$1"; slug=$(basename "$repo" | tr 'A-Z' 'a-z'); err="${TMPDIR:-/tmp}/imp_$slug.err"
if [ -n "$(psql "$URL" -Atc "select 1 from tensors t join artifacts a on a.id=t.artifact_id join models m on m.id=a.model_id where m.slug='$slug' limit 1" </dev/null)" ]; then
  echo "SKIP $repo (already imported)"; exit 0; fi
ok=0; for try in 1 2 3 4; do   # HF answers 429 under parallel load: back off and retry
  if .venv/bin/python -I py/import_hf.py registry.db "$repo" --slug "$slug" >/dev/null 2>"$err" </dev/null && .venv/bin/python -I py/import_tensors.py registry.db "$repo" "$slug" >/dev/null 2>>"$err" </dev/null; then ok=1; break; fi
  grep -q "429" "$err" || break; sleep $((try * 20))
done
if [ $ok = 1 ]; then echo "OK   $repo"; else echo "FAIL $repo: $(tail -1 "$err" | cut -c1-140)"; fi
