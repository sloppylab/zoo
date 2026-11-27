# Rust: code

> Part of [`rust.md`](../rust.md).

## Layout
One crate, one binary. Grow this tree; do not invent a second one.
```
src/main.rs            clap CLI: one Cmd variant per subcommand, each a one-line call into a module
src/db.rs              open / init registry.db (shared pragmas)
src/http.rs            the only HTTP client + on-disk response cache
src/seeds.rs           reading seeds/*.csv and seeds/models/*.txt
src/hf/                Hugging Face: config (import_hf), tensors (import_tensors), stub, dates, dataset_meta, backfill
src/sources/<name>.rs  one benchmark/catalogue importer each (import_aa.py -> sources/aa.rs)
src/derive/<name>.rs   computations over the DB: meta, classify, oss (load_oss + regrade_oss), bench_identity, bench_specs, check
src/report/<name>.rs   text reports to stdout: divergence, compare, physics, benchtable, evolution, valuerank, memctx
src/serve/             live catalogue: mod.rs (tiny_http), catalog.rs (= export_catalog.py), ingest.rs
```
- **File = the script it replaces.** The module doc's first line says what it does, the second `Replaces py/<script>.py.`
  Name a file after its job without the `import_` prefix.
- A module needs a sub-directory only when it has more than one file. A file over ~600 lines splits by job, not by type.
- Shared logic (name normalisation, slug rules, license mapping) goes into one module the first time two modules need it.
  Never copy it.
- Keep the parsing pure: `fn parse(body: &str) -> Result<Vec<Row>>` with no DB or network, and keep `fn write(tx, &[Row])`
  separate. The pure part is what tests and parity exercise.

## Errors and output
- `anyhow::Result` everywhere. `?` with `.with_context(|| format!("<what> {key}"))` naming the URL, file or slug.
- One bad remote row never aborts an importer. Skip it, count it, and print `skipped N: <reason>` to stderr at the end.
  A source that is down or changed shape fails that source loudly, with its URL, and does not touch its rows.
- No `unwrap`/`expect` outside tests (clippy warns, the gate denies). A provably infallible case gets `expect("<why>")` under a
  local `#[allow(clippy::expect_used)]`.
- **stdout is data** (reports, JSON dumps; `build.sh` redirects it into `reports/`). Progress, counts and warnings go to
  stderr (`eprintln!`). Only `src/report/*` prints to stdout, under `#[allow(clippy::print_stdout)]` on that function.
- An importer's last stderr line keeps the Python wording (`aa: 312 results, 41 models`) so logs stay comparable.

## HTTP
- Only through `http.rs`: one `ureq` agent, User-Agent `model-registry-edu` (same as Python), timeouts, 3 retries with backoff
  on 429 and 5xx, and an on-disk cache in `.cache/http/` keyed by sha256 of method+URL+Range.
- `ZOO_HTTP=record` (default) fetches and stores, `replay` serves only from the cache and fails on a miss (parity, tests),
  `refresh` ignores the cache. Parity runs both sides on one recorded set.
- HF safetensors headers use `Range` requests, as `import_tensors.py` does. Never download weights.
- Fan out with `rayon` (`par_iter` over repos/URLs, bounded like `add_many.sh`: 16, 8 or 6 jobs). Fetch in parallel, write
  from one thread.
- Tokens come from `secrets/env` (`HF_TOKEN`) through one function. Never log a token or put it in the cache key.

## Types
- A row is a struct with named fields, never a tuple of more than 3.
- Categorical columns (openness class, tier, origin class, category) are Rust enums with `as_str()` returning the exact DB
  text. That text is the contract, not the variant name.
- `Option<T>` for nullable columns. Do not use `""` or `0` as "unknown" unless Python stored exactly that.
- Dates stay the TEXT Python wrote (`YYYY-MM-DD`). Keep the string unless you are computing with it.
- Numbers: see `data.md` "Parity", because Python's `str(float)` and Rust's `{}` disagree.

## Server JSON
- `/api/catalog`, `/api/datasets`, `/api/divergence`, `/api/external` must be **byte-identical** to `py/serve.py` on the same DB.
  Python wrote `json.dumps(..., separators=(",", ":"))`, so:
  - key order = Python dict insertion order: build with `serde_json::Map` (`preserve_order`) or structs in that field order;
  - `ensure_ascii` was on: non-ASCII is escaped as `\uXXXX` (surrogate pairs above U+FFFF), so write a small formatter;
  - floats print as Python `repr` (`1e-05`, `1e+16`, `0.1`, `100.0`), not ryu (`1e-5`, `1e16`, `100`);
  - `NaN`/`Infinity` were emitted as bare `NaN`/`Infinity` if they ever occur: match them, do not "fix" them.
  Put this in one `serve/json.rs` with tests for each case, and diff every endpoint (`cmp`) against the Python server.
- `web/index.html` is embedded with `include_str!` and served unchanged. Bind 127.0.0.1 only.
- `POST /api/ingest` and the `data/oss_research/` watcher behave as in Python (load + regrade, then the cache invalidates on
  DB mtime).

## Never
- `unsafe`, an async runtime, a second HTTP client, a per-crate target dir.
- Writing to `seeds/` from code (humans own it), deleting rows that came from seeds, or hand-editing `registry.db`.
- Changing `sql/schema*.sql` during the port (parity target). Schema ideas go to `docs/PORT_STATUS.md` "Later".
- Paid APIs, the ryzen box, pushing to GitHub without the owner.
- Reformatting files you did not change.
