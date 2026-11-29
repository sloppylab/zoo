# PLAN_POSTGRES.md: zoo from SQLite to PostgreSQL 17 + pgvector

Status 2026-11-29: Postgres 18 + pgvector 0.8.7 running (port 5433, db `zoo`, schema `live`). Schema in `schema/*.sql`; Python side ported (`py/pgdb.py` shim, all importers/serve/obs/search); build via `build.sh` (build_<ts> + `scripts/pg_swap.sh`) or `scripts/pg_bulk_from_sqlite.sh` (pgloader from registry.db). Rust port in progress elsewhere. Importers are not run end to end on PG yet (network); SQL literals are checked by `scripts/pg_sqlcheck.py`. The text below is the original plan (it said PG 17).

**Rule (owner, 2026-11-30): one database `zoo`, only schemas `live` and `obs`.** `build.sh` fills a transient schema `build` (importers are separate processes, so one transaction cannot span them) and `scripts/pg_swap.sh` swaps it into `live` in ONE transaction that also drops the old schema; a failed build leaves `live` untouched. Tests (`src/dbtest.rs`) use `test_<pid>_<n>` schemas (child processes need to see them, so they cannot sit in a rolled-back transaction) dropped on `Drop`, with a retry per table and a sweep of dead-pid leftovers. The change feed (`change_*`) lives in `live` and is carried over by the swap like `paper_vec`.

## 0. Facts found

- `postgresql@17` 17.11_1 is already installed in Homebrew, and `psql` and `pg_ctl` are on PATH. I did not confirm that pgvector is present. Check with `brew list pgvector`.
- Rust uses `rusqlite 0.43` (bundled). Roughly 33 files touch it, with 15–45 lines per heavy module:
  - `papers/load.rs` 43
  - `derive/specs/write.rs` 27
  - `papers/sources/kaggle.rs` 24
  - `papers/ideas.rs` 23
  - `papers/sources/store.rs` 21
  - `report/specs.rs` 20
  - `sources/openrouter_models.rs` 18
  - `papers/counts.rs` 17
  - `papers/priority.rs` 18
  - About 15 smaller files with 1–12 lines each (`db.rs` has 7).
  - Estimate: about 450 call sites in total.
- Python has about 55 files that use sqlite3 or execute. The heaviest are:
  - `import_meta` 44
  - `apply_bench_identity` 40
  - `load_oss` 35
  - `compare` 31
  - `papers_api` 30
  - `export_catalog` 29
  - `obs` 27
  - `serve.py` is small (4 hits).
  - `scripts/pilot/label_v3.py` has 4.
- FTS5 and MATCH appear in about 25 Python files and about 30 Rust files. Rust counts are mostly `papers/*` and `report/compare.rs` (38 hits, which may include non-FTS matches).
- `build.sh` is 90 lines. It is mostly serial `python3 -I py/import_*.py registry.db ...` calls, so the DB path is passed as argv.
- `data/search_index` is a symlink to `~/backups/loppylab/zoo/search_index`. It holds int8 vectors that `py/search_sem.py` reads with numpy. `data/obs.db` is 636 KB.
- Disk: 33 GB free, 93% used.

## 1. Install and sizes (wifi only)

1. `brew install pgvector`. If `postgresql@17` is already present, this is a small download. Run `brew upgrade` only on wifi.
2. Create the data dir with `initdb -D ~/backups/loppylab/pg17 -E UTF8 --locale=C.UTF-8 --data-checksums`. Start it with `pg_ctl -o "-p 5433"`. Use a unix socket plus localhost only. Add a launchd plist later, once the app works.
3. Expected size of the data dir:
   - Tables and indexes: about 5–7 GB. The SQLite file is 3.5 GB, and Postgres rows plus GIN and HNSW indexes run larger.
   - WAL: capped at about 1 GB by `max_wal_size=1GB`.
   - Peak during load: about 10 GB, which fits in 33 GB.
4. Reduce SSD wear:
   - During bulk load use `synchronous_commit=off`, `wal_level=minimal`, and a large `maintenance_work_mem` (2 GB).
   - Use `COPY`, and build indexes after the load.
   - Run `fsync=on` in normal operation.
   - No full DB copies and no pg_dump of the whole database to local disk. Dump only the schema and small tables.
5. Add `CREATE EXTENSION vector; CREATE EXTENSION pg_trgm;` to the schema bootstrap.

## 2. Schema translation

| SQLite | Postgres |
|---|---|
| INTEGER PRIMARY KEY | `bigint GENERATED ALWAYS AS IDENTITY` |
| TEXT | `text` |
| REAL | `double precision` |
| JSON stored as text | `jsonb` (only where queried) |
| 0/1 flags | `boolean` (or keep `smallint` to limit churn) |
| BLOB | `bytea` |
| `INSERT OR IGNORE` | `ON CONFLICT DO NOTHING` |
| `INSERT OR REPLACE` | `ON CONFLICT ... DO UPDATE` |
| `?` params | `$1` (Rust) or `%s` (psycopg) |
| `GROUP_CONCAT` | `string_agg` |
| `IFNULL` | `COALESCE` |
| `date()` / `strftime` | `to_char` / `::date` |
| `LIMIT -1` | `LIMIT ALL` |

- **FTS5** (`papers_fts`, `chunks_fts`):
  - Use a generated column `tsv tsvector GENERATED ALWAYS AS (to_tsvector('english', title||' '||abstract)) STORED` with a GIN index.
  - Rewrite `MATCH` as `tsv @@ websearch_to_tsquery('english',$1)`.
  - Rewrite `bm25()` as `ts_rank_cd`. Rankings will differ, which is acceptable but should be spot-checked.
  - Add a `pg_trgm` GIN index only on short fields (model and slug names) for fuzzy lookup. Do not put trigram indexes on abstracts or chunks because the size is prohibitive.
  - Estimated index size: papers 1.07M rows, about 1–1.5 GB. Chunks are larger, so measure on a 5% slice first.
- **Vectors:** `embedding halfvec(N)` with an HNSW index (`halfvec_cosine_ops`, `m=16, ef_construction=64`).
  - The current int8 vectors dequantize to float16. Postgres has no int8 vector type, so this costs about 2x over int8 (N=384 gives 768 B/row, about 0.8 GB for 1.07M rows, plus HNSW at about 1.5x).
  - Keep the `data/search_index` files as the source for rebuilds. Load the vectors with `COPY` into a staging table.
  - Phase this late. Keep numpy search until the PG result overlap is at least 95% top-10.
- Foreign keys stay. Indexes are recreated from the existing schema SQL.

## 3. Rust: choose `tokio-postgres` via `postgres` (the sync crate)

- Add the `postgres` crate (the blocking wrapper over tokio-postgres) plus `postgres-types`.
- The code base is synchronous CLI code. `rusqlite` is blocking, so the `postgres` crate keeps the same shape.
- Reasons against sqlx: it is async-only, its compile-time checks need a live DB at build time, and it adds a runtime to a sync CLI.
- Put a thin wrapper in `src/db.rs` that exposes `execute`, `query`, `query_row` and `transaction`, and translates `?` placeholders to `$n`. This minimizes edits across the 33 files.
- Order of work:
  1. `db.rs`
  2. `report/*` (read-only, about 140 lines)
  3. `derive/*` (about 90)
  4. `papers/*` (about 250)
  5. `sources/*`, `hf/*`
- Feature-flag (`--features pg`) while both backends exist during transition, then delete rusqlite.
- Connection comes from `ZOO_DB_URL` and defaults to the unix socket.

## 4. Python: driver without packages

System `python3 -I` has no psycopg. Options, ranked:

1. **Venv for the importers and `serve.py`** (recommended).
   - Install `psycopg[binary]` 3.x into `~/disk/sloppylab/zoo/.venv`, on wifi only. It is about 5 MB.
   - Run `.venv/bin/python -I`.
   - The existing pilot venv at `mop/classifiers/v2/.venv` can also be reused for `scripts/pilot`.
2. Shell out to `psql` with `\copy` and `-c`. This is awkward for the 55 files.
3. Vendor pure-Python `pg8000` (about 200 KB, stdlib-only) under `py/vendor/`. This keeps `-I` and avoids the venv, at the cost of slower bulk load. Use it as a fallback.

Add `py/pgdb.py`, a shim that gives sqlite3-like `connect()`, `execute`, `executemany` (via `COPY` for large inserts) and a `?` to `%s` translation. The 55 files then change mainly their import line, plus dialect fixes (OR IGNORE, MATCH, GROUP_CONCAT). Argv `registry.db` becomes a schema or DB name.

## 5. build.sh rebuild strategy

Build into a new schema and swap, instead of migrations.

1. `CREATE SCHEMA build`. The importers use `search_path=build`.
2. Run the schema, imports and derive steps. Create the GIN, HNSW and trigram indexes at the end.
3. Run `ANALYZE`, then sanity count checks.
4. Swap atomically in one transaction: `ALTER SCHEMA live RENAME TO old_<ts>; ALTER SCHEMA build_<ts> RENAME TO live;`. Then `DROP SCHEMA old_<ts> CASCADE`, keeping one previous schema for rollback.

Readers get an instant switch, and there are no full copies. Migrations are not needed because the DB is derived from `seeds/` and `data/`. Hand-edited data must live in seeds, otherwise it is lost on rebuild (verify this today).

## 6. Test strategy (no DB copies)

- Run each test in a transaction and roll back (`BEGIN; ... ROLLBACK`). Postgres supports transactional DDL, so schema tests also roll back.
- Use small fixtures (about 1k papers, loaded with `COPY`) in a throwaway schema `test_<pid>` that is dropped afterwards.
- Run the parity check `sqlite vs pg` read-only on a sample of about 200 fixed queries, comparing counts and top-k overlap. SQLite is opened read-only.
- Rust tests in `papers/sources/tests.rs` (14 hits) use a rollback transaction per test.

## 7. obs.db

Move it into Postgres as schema `obs` in the same cluster. It is 636 KB and written by `py/obs.py` and `obs_api.py`. This removes a second connection type, and cross-queries become possible. Cut over last and independently. The old file stays as a backup.

## 8. Phases (the app keeps working)

| # | Phase | Effort |
|---|---|---|
| 1 | Install, initdb, pgvector, tuning; verify on wifi | 0.5 d |
| 2 | Schema DDL translated, loaded on a 5% fixture, FTS and HNSW sizing measured | 1–2 d |
| 3 | `pgdb.py` shim + venv; `load_pg` one-way export from SQLite (`COPY` via sqlite3 streaming, no copy of the file) | 2 d |
| 4 | Python importers (55 files) in batches; `build.sh` schema+swap | 4–5 d |
| 5 | Rust port (about 450 sites), behind a feature flag | 4–6 d |
| 6 | `serve.py` and search: FTS then vectors, parity gates | 2–3 d |
| 7 | obs.db move; remove SQLite; docs; launchd | 1 d |

Total: about 15–20 working days. SQLite stays authoritative until phase 6 passes parity, and it is only deleted after one successful full rebuild on PG.

## 9. rawa1 read access

- Do not expose the Mac's Postgres port directly.
- Preferred: an SSH tunnel or WireGuard from rawa1 to the Mac, with a `zoo_ro` role (SELECT only, `pg_hba` restricted to that source).
- Alternative: replicate or restore a read-only copy onto rawa1 later. It is size-sensitive and mobile-data-sensitive, so do it on wifi only.

## 10. Risks

- **Ranking drift:** `ts_rank_cd` does not match bm25. Mitigate with a golden-query set.
- **Dialect leaks:** SQLite's loose typing means text in numeric columns breaks inserts. Mitigate by running type-coercion checks in the loader.
- **HNSW build:** memory and time cost, and `halfvec` is 2x the size of int8. Build with `maintenance_work_mem` of 2 GB or more.
- **Disk:** peak around 10 GB (see section 1). Monitor with `df`.
- **Wear:** bulk-load settings and no repeated full rebuilds. Use fixture builds for iteration.
- **Single-user Mac server:** needs launchd and backups. Back up with `pg_basebackup` only on demand, or dump schemas incrementally.
- **Python without packages:** the venv breaks the "system python only" guarantee. Document this in AGENTS.md. `pg8000` vendoring is the fallback.
