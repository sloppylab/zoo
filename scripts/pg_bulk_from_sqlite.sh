#!/bin/sh
# Bulk path until the importers run natively on Postgres: registry.db (SQLite, opened read-only by pgloader) -> new schema build_<ts>
# (tables, PK/UNIQUE/identity, FKs, indexes, views, FTS) -> carry paper_vec over from `live` -> atomic swap to `live`.
# usage: scripts/pg_bulk_from_sqlite.sh [registry.db]      env: ZOO_DB_URL (default postgresql://rumata@localhost:5433/zoo)
set -e
cd "$(dirname "$0")/.."
PATH=/opt/homebrew/opt/postgresql@18/bin:$PATH
SRC="$(cd "$(dirname "${1:-registry.db}")" && pwd)/$(basename "${1:-registry.db}")"
URL="${ZOO_DB_URL:-postgresql://rumata@localhost:5433/zoo}"
TS=$(date +%Y%m%d_%H%M%S); NEW="build_$TS"
psql "$URL" -q -v ON_ERROR_STOP=1 -f schema/pg_init.sql 2>&1 | grep -v NOTICE || true
LOAD=$(mktemp); cat > "$LOAD" <<EOF
LOAD DATABASE FROM sqlite://$SRC INTO $URL
WITH include drop, create tables, create no indexes, reset sequences, no foreign keys, batch rows = 20000, prefetch rows = 20000
SET work_mem to '256MB', maintenance_work_mem to '2GB'
CAST type json to text drop typemod,
     type real to float8 drop typemod using float-to-string
EXCLUDING TABLE NAMES LIKE 'papers_fts%', 'chunks_fts%';
EOF
pgloader "$LOAD" > logs/pgloader-$TS.log 2>&1; rm -f "$LOAD"
psql "$URL" -q -v ON_ERROR_STOP=1 -c "CREATE SCHEMA $NEW" -c "DO \$\$ DECLARE t text; BEGIN FOR t IN SELECT tablename FROM pg_tables WHERE schemaname='public' LOOP EXECUTE format('ALTER TABLE public.%I SET SCHEMA $NEW', t); END LOOP; END \$\$"
run() { (echo "SET search_path=$NEW,public; SET maintenance_work_mem='1GB'; SET synchronous_commit=off;"; cat "$1") | psql "$URL" -q -v ON_ERROR_STOP=1 2>&1 | grep -v "^NOTICE" || true; }
run schema/pg_adopt.sql
scripts/pg_swap.sh "$NEW"
