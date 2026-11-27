# Rust: SQL, parity and tests

> Part of [`rust.md`](../rust.md).

## SQL
- `rusqlite` with `bundled`. Open through `db::open` (foreign keys on, busy timeout). Schema comes only from `sql/schema*.sql`
  (embedded in `db.rs`).
- **One transaction per command** (`conn.transaction()`, commit at the end). Python committed once per script; this keeps
  that and makes a failed import leave the DB untouched. Use `prepare_cached` inside loops.
- Keep the Python statement's semantics exactly: `INSERT OR IGNORE` vs `INSERT OR REPLACE` vs `ON CONFLICT DO UPDATE`, and
  `coalesce(old, new)` ("only fill NULLs") vs overwrite. These decide parity, so copy the SQL text when you can.
- Parameters always through `params![]` or named params. Never `format!` a value into SQL (a table name from a constant is fine).
- Lookups like `(select id from sources where name='hf_config')` resolve once per command into a local, not per row.
- Reports that are pure SQL stay in `sql/reports/*.sql`. Rust runs them with the same `-box` layout only if a report needs to.

## Parity
Every port proves it changes nothing. Do it before deleting the Python script:
1. Reference: `cp registry.db` (with `-wal`) to a scratch dir as `py.db`, and a second copy as `rs.db`. If the script needs the
   DB state *before* it ran, build that state with `build.sh` lines up to the script (or `zoo init` + the earlier steps).
2. Run the Python script on `py.db` and `zoo <cmd>` on `rs.db` within minutes of each other, or replay the same
   `.cache/http/` recording on both (`ZOO_HTTP=replay`).
3. `scripts/parity.sh py.db rs.db <every table the script writes>`. A table whose ids depend on insert order gets a
   natural-key query in `sql/parity/<table>.sql`.
4. Zero differences, or each difference explained in the `PORT_STATUS.md` row (live data moved, a timestamp column,
   a Python bug we fix on purpose, which needs the owner's OK).
5. Numbers stored as TEXT or printed into reports: Python `str(x)` / `repr(x)` gives `1.0`, `0.1`, `1e-05`, `1e+16`.
   Rust `{}` gives `1`, `0.1`, `0.00001`, `10000000000000000`. Use one `fmt_py_float` helper for every such place.
   `round(x, n)` in Python is banker's rounding on the binary value, so match it with a test, not by eye.
6. Python `sorted()` on strings is codepoint order, the same as Rust `str::cmp`. Python `.lower()` is Unicode-aware, so use
   `to_lowercase()`, not `to_ascii_lowercase()`.

## Tests
| Code | Primary test |
|---|---|
| pure parser (`parse(body)`) of a source | unit test on a **recorded real response** in `tests/fixtures/<source>/`, expected rows written by hand for 2–3 entries |
| name/slug/license normalisation | table-driven unit test: input, expected, and a case from a real bug |
| DB write of a command | integration test in `tests/it/` on `zoo init` + fixture rows, asserting the rows, not the counts |
| byte-stable JSON, Python float format | unit tests per edge case (non-ASCII, astral char, `1e-05`, `100.0`, `-0.0`) |
| a whole command vs Python | parity (above), not a test; record its result in `PORT_STATUS.md` |
- The test name states the rule: `skips_rows_without_a_model_name`, not `test_parse_2`.
- Fixtures are trimmed real responses (a few KB). Never a whole leaderboard, never anything with a token in it.
- One integration binary: every file in `tests/it/` is a module of `tests/it/main.rs`. Do not add top-level `tests/*.rs`.
- Tests never touch the network or the real `registry.db`. Use `tempfile` dirs and `ZOO_HTTP=replay`.
- Float sums start at `0.0`. Compare floats with an explicit tolerance only where Python itself rounded.
