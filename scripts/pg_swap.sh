#!/bin/sh
# (ZOO_NO_SWAP=1 stops before the rename.) Finish a build schema and publish it: scripts/pg_swap.sh build_<ts>
# Seeds (identity sequences), FKs (violators stay NOT VALID), carries paper_vec* over from `live` (vectors are expensive), indexes, views,
# FTS, ANALYZE, sanity count, then one transaction: live -> old_<ts>, build -> live, DROP old_<ts>.
set -e
cd "$(dirname "$0")/.."
PATH=/opt/homebrew/opt/postgresql@18/bin:$PATH
URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"; NEW="$1"; TS=$(date +%Y%m%d_%H%M%S)
[ -n "$NEW" ] || { echo "usage: $0 <build schema>"; exit 2; }
run() { (echo "SET search_path=$NEW,public; SET maintenance_work_mem='1GB'; SET synchronous_commit=off;"; cat "$1") | psql "$URL" -q -v ON_ERROR_STOP=1 2>&1 | grep -v "^NOTICE\|^psql:.*NOTICE" || true; }
run schema/pg_seq.sql >/dev/null; run schema/pg_fk.sql
HAVE=$(psql "$URL" -Atc "select count(*) from pg_tables where schemaname='live' and tablename='paper_vec'")
if [ "$HAVE" = 1 ]; then psql "$URL" -q -v ON_ERROR_STOP=1 -c "DROP TABLE IF EXISTS $NEW.paper_vec, $NEW.paper_vec_loaded" -c "ALTER TABLE live.paper_vec SET SCHEMA $NEW" -c "ALTER TABLE live.paper_vec_loaded SET SCHEMA $NEW"; fi
# change feed (py/changes_api.py) is history across rebuilds: carry it over too
for T in change_snap change_state change_log; do
  if [ "$(psql "$URL" -Atc "select count(*) from pg_tables where schemaname='live' and tablename='$T'")" = 1 ]; then psql "$URL" -q -v ON_ERROR_STOP=1 -c "DROP TABLE IF EXISTS $NEW.$T CASCADE" -c "ALTER TABLE live.$T SET SCHEMA $NEW"; fi
done
run schema/pg_post.sql
psql "$URL" -q -v ON_ERROR_STOP=1 -c "SET search_path=$NEW,public" -c "ANALYZE"
echo "tables in $NEW: $(psql "$URL" -Atc "select count(*) from pg_tables where schemaname='$NEW'")"
[ -z "$ZOO_NO_SWAP" ] || { echo "ZOO_NO_SWAP set: $NEW finished, not swapped"; exit 0; }   # check counts first, then: scripts/pg_swap.sh again is not needed, run the two ALTER SCHEMA below by hand
psql "$URL" -q -v ON_ERROR_STOP=1 -1 -c "ALTER SCHEMA live RENAME TO old_$TS" -c "ALTER SCHEMA $NEW RENAME TO live" -c "DROP SCHEMA old_$TS CASCADE"
echo "swapped: $NEW -> live (the previous schema is dropped in the same transaction: the database keeps only live and obs)"
