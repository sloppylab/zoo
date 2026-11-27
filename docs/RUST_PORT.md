# RUST_PORT — rewrite zoo in Rust (brief for a clean session, 2026-11-27)

Self-contained. Read this, then `docs/HANDOFF.md` (current data state) and `docs/REGISTRY.md` (file index).

## Goal
Replace the Python registry tooling (41 scripts, ~5.7k lines, driven by `build.sh`) with **one Rust binary `zoo`**,
producing the **same `registry.db`** (same `sql/schema.sql` + `sql/schema_ext.sql`, same rows) and the **same live catalogue**
(`py/serve.py` + `web/index.html`, same JSON APIs). Python stays only where it is the harness itself (`runs/`, see Out of scope).

## What zoo is
The lab's catalogue of every model, dataset and benchmark in the world: HF configs + safetensors headers, licenses,
true-openness grading, hardware, prices, benchmark results from many published sources and their divergence.
GitHub: `sloppylab/zoo` (Apache-2.0). Lab context: `~/disk/sloppylab/README.md`, `.github/profile/README.md`.

## Owner decisions (do not re-litigate)
- No own benchmark runs for now; pull published results, show where sources disagree.
- True OSS = weights + data + code + recipe all open; open weights alone is not open.
- Catalogue is a **live app** reading the DB, never a static snapshot.
- Human decisions live in `seeds/*.csv` (never only in `registry.db`; `build` deletes the DB).
- Free OSS only. LLM calls (if any) via OpenCode Go (key in `secrets/env`, header `x-opencode-session`), not paid APIs.
- Never wake / use the `ryzen` box. Everything runs on this Mac (M-series, CPU).
- Do not hand-edit `registry.db`; it is rebuilt. Backups in `backups/` (2.1 GB, keep).

## Build environment (already set up)
- `~/disk/sloppylab/.cargo/config.toml` applies to every crate below it: shared `target-dir = .cache/target`,
  `rustc-wrapper = sccache` (5 GiB cap), deps without debuginfo, release stripped. Do NOT add a per-crate target dir.
- Disk: ~33 GB free on this Mac. Keep it that way (no vendored copies of big repos, delete zips after use).
- Rust 1.99 stable. Sibling Rust code to copy patterns from: `../mop/crates/{warc2dolma,tokshard,embtag}`.
- `uv` for any remaining Python; venv `runs/.venv` (Python 3.14, uv-managed, lock with hashes in `runs/requirements.lock`).
- Live server currently: `python3 -I py/serve.py 8765` (port 8765). Stop it before switching to the Rust server.

## Scope
**In** (everything `build.sh` runs + server + reports):
| Area | Python today |
|---|---|
| core | `sql/schema.sql`, `sql/schema_ext.sql`, `build.sh`, `py/add_many.sh`/`add_one.sh`/`add_model.sh` |
| HF | `py/import_hf.py`, `py/import_tensors.py` (HTTP Range headers), `py/backfill_raw.py`, `py/add_stub.py`, `py/fill_dates.py`, `py/fill_dataset_meta.py` |
| derivations | `py/import_meta.py`, `py/classify_models.py`, `py/load_oss.py`, `py/regrade_oss.py`, `py/apply_bench_identity.py` (seeds/*.csv), `py/seed_bench_specs.py`, `py/check_evals.py` |
| benchmark sources | `py/import_benchmarks.py`, `py/import_aa.py`, `py/import_llmstats.py`, `py/import_tbench.py`, `py/import_swe.py`, `py/import_more.py`, `py/import_boards.py`, `py/import_openrouter_live.py`, `py/import_readme.py`, `py/import_openllm.py`, `py/import_helm.py`, `py/import_papers.py`, `py/import_dataset_quality.py`, `py/import_catalogs.py`, `py/import_bench_catalog.py`, `py/import_bench_meta.py`, `import_bench_harness.py` |
| server | `py/serve.py` (stdlib, 69 lines), `py/export_catalog.py`, `web/index.html` (keep as is, embed with `include_str!`) |
| reports | `py/divergence.py`, `py/compare.py` (530 lines), `py/physics.py`, `py/benchtable.py`, `py/evolution.py`, `py/valuerank.py`, `py/memctx.py`, `sql/reports/*.sql` |

**Out**: `runs/` (inspect_ai eval harness — belongs to `sloppybench`, stays Python); `py/merge_benchmarks.py` (superseded by
`py/apply_bench_identity.py`); `py/add_anthropic.py` only if trivial. `py/import_bench_harness.py` currently runs under `runs/.venv`
(parses harness repos' YAML) — port it, but it is the last one.

## Shape (decided 2026-11-27)
Layout, modules, CLI and dependencies: `docs/rules/rust/code.md` "Layout" and `docs/rules/rust/builds.md` "Dependencies".
CLI grows one subcommand per port: `zoo init` (done) · `zoo add <repo>...` (parallel, replaces add_many) · `zoo import <source>|all` ·
`zoo derive <step>` · `zoo check` · `zoo serve [--port 8765]` · `zoo report <name> ...`. `build` order = `build.sh` order.

## Method: strangler + parity
1. **Reference DB first**: copy current `registry.db` → `backups/registry-<date>-pre-rust.db`; this is the parity target.
2. Port **one script at a time**, in `build.sh` order; replace its line in `build.sh` with `zoo <cmd>` so the build keeps
   working mixed Python/Rust the whole time.
3. **Parity check per step**: run Python and Rust versions on copies of the same DB; compare with `sqldiff` (ships with
   sqlite) per affected table. Empty diff, or every difference explained (live-data drift, timestamps).
   Network sources drift: use the HTTP cache — record once, replay both implementations against the same responses
   (Python side: simplest is to run both within minutes and diff; or point Python at the Rust cache dir via a tiny proxy).
4. Delete each Python script only after its parity is green. Keep a `PORT_STATUS.md` table: script → zoo cmd → parity.
5. Quick wins first: `serve` + `export_catalog` (same JSON from `/api/*`; diff responses), then `import_hf`/`import_tensors`/`add`
   (parallelism), then derivations (pure SQL-ish), then the big HTML/JSON leaderboard importers, then reports.

## Acceptance
- `zoo build` from scratch produces a DB whose `sqldiff` vs a same-day Python build is empty modulo documented drift.
- `zoo serve` returns byte-identical JSON for `/api/catalog`, `/api/datasets`, `/api/divergence`, `/api/external` on the same DB;
  `POST /api/ingest` + `data/oss_research/` auto-load still work; page polls fine.
- `zoo check` exits 1 on the same hard errors as `py/check_evals.py`.
- Build time and peak RAM reported vs Python in `PORT_STATUS.md`.
- No Python left in `zoo/` except `runs/`. `README.md`/`docs/REGISTRY.md`/`docs/HANDOFF.md` updated.

## Git
Repo `sloppylab/zoo`, branch `main`. Local commits OK; **ask the owner before pushing** (repo is public; files contain local
paths/hostnames). `.gitignore` already excludes registry.db, runs.db, backups/, secrets/, logs, venvs.
