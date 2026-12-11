# zoo — agent guide

Sloppy Lab's registry of every model, dataset and benchmark: HF configs and safetensors headers, licenses, a true-openness
grade, hardware, prices, and benchmark results from many published sources with where they disagree. Output: the Postgres database `zoo`, schema `live`
(**one database `zoo`, only schemas `live` and `obs`**: `build.sh` rebuilds into a transient schema `build` and swaps it into `live` in one transaction, dropping the old one; tests use transient `test_<pid>_<n>` schemas that are always dropped; never leave other schemas behind; plan and status: [`docs/PLAN_POSTGRES.md`](docs/PLAN_POSTGRES.md)) and the live catalogue (`py/serve.py` + `web/index.html`, http://127.0.0.1:8765).

**Now: port from Python to one Rust binary `zoo`.** Brief: [`docs/RUST_PORT.md`](docs/RUST_PORT.md). Progress:
[`docs/PORT_STATUS.md`](docs/PORT_STATUS.md). Data state: [`docs/HANDOFF.md`](docs/HANDOFF.md). File index: [`docs/REGISTRY.md`](docs/REGISTRY.md).

## Layout
| Path | What |
|---|---|
| `src/` | Rust crate `zoo` (one binary). Module per concern, file per ported script: [`docs/rules/rust/code.md`](docs/rules/rust/code.md) |
| `tests/it/` | integration tests (one binary); `tests/fixtures/<source>/` recorded responses |
| `py/` | legacy Python, deleted script by script as ports reach parity |
| `schema/` | Postgres schema: `pg.sql` (tables), `pg_fk.sql`, `pg_post.sql` (indexes, views, FTS, vectors), `pg_init.sql`; generated from the old SQLite schema by `scripts/gen_pg_schema.py` |
| `sql/` | (SQLite-era) `schema*.sql`, `seed_*.sql`, `reports/*.sql`, `parity/*.sql` |
| `seeds/` | **human decisions** (`*.csv`, `models/*.txt`): the only place they live, since `build` deletes the DB |
| `data/` | checked-in inputs: `catalogs/`, `oss_research/` (auto-loaded by the server), `research/` |
| `web/index.html` | the catalogue page (kept as is; Rust embeds it) |
| `runs/` | inspect_ai eval harness; stays Python (belongs to sloppybench), out of the port |
| `reports/`, `logs/`, `backups/`, `secrets/` | generated or private; gitignored |

## Rules: read before you touch
| Touching | Read |
|---|---|
| anything under `src/`, `tests/`, `Cargo.toml` | [`docs/rules/rust.md`](docs/rules/rust.md) |
| a Python script you are porting | its row in `docs/PORT_STATUS.md`, then `docs/rules/rust/data.md` "Parity" |
| `seeds/`, `sql/schema*.sql` | `docs/RUST_PORT.md` "Owner decisions"; schema changes need the owner |

## Owner decisions (do not re-litigate)
- No own benchmark runs: pull published results, show where sources disagree.
- True OSS = weights + data + code + recipe all open. Open weights alone is not open.
- The catalogue is a live app reading the DB, never a static snapshot.
- Free OSS only. LLM calls (if any) via OpenCode Go (`secrets/env`, header `x-opencode-session`), never a paid API.
- Never wake or use the `ryzen` box. Everything runs on this Mac (M-series, CPU, ~33 GB free disk).
- The SQLite `registry.db` is gone (everything is in Postgres); `backups/` (2.1 GB) is kept.

## Findings log
Every measurement and decision goes into [`docs/FINDINGS.md`](docs/FINDINGS.md) (one line: date, finding, number, file/commit), including which model is used for which pipeline stage and why. Nothing measured may live only in a chat or an agent report.

## Commands
- Postgres 18 (port 5433, db `zoo`, user rumata, trust auth): `pg_ctl -D ~/backups/loppylab/pg18 -l ~/backups/loppylab/pg18/server.log start` (binaries in `/opt/homebrew/opt/postgresql@18/bin`). `ZOO_DB_URL` overrides the DSN, `ZOO_SCHEMA` the schema (default `live`).
- Python needs `zoo/.venv` (psycopg; the venv lives in `~/backups/loppylab/zoo/.venv`): `.venv/bin/python -I py/serve.py 8766`. `py/pgdb.py` is the Postgres shim (sqlite3-style API) all Python uses. `scripts/pg_sqlcheck.py` PREPAREs every SQL literal,
- Vectors: `scripts/search_embed.py run priority` (mop's venv; resumable; loads each chunk via `scripts/pg_load_vectors.py <model>`). Models: `py/search_models.py`. Query expansion: `py/search_expand.py` (Claude subscription CLI, never the API key).
- `make check`: the gate (rustfmt, clippy `-D warnings`, tests). Run it before every commit and before saying "done".
- `make test T=<name>`: run only the test you wrote or changed. Report the real output.
- `make build`: full rebuild (network, slow). Do not run it unless the task is the build itself.
- Builds share one target dir and sccache via `~/disk/sloppylab/.cargo/config.toml`: [`docs/rules/rust/builds.md`](docs/rules/rust/builds.md).

## Delegation (save tokens)
The main session plans, reviews diffs and commits. Mechanical work goes to the same three agents, defined once in
`.claude/agents/` (Claude Code) and pointed to from `.opencode/agent/` (opencode):
- `porter`: ports **one** Python script to a Rust module end to end, with a parity check. Give it the script name and its
  `PORT_STATUS.md` row. Several porters may run at once only on scripts whose modules and tables do not overlap.
  The caller then adds the `main.rs` subcommand, the `build.sh` line and the `PORT_STATUS.md` row, so porters never edit the same file.
- `compile-fixer`: runs `make check` and fixes errors in the direction of the diff.
- `scout`: read-only "where is X" lookups. Use it instead of reading files yourself.

| Tier | Claude Code | OpenCode Go (DeepSeek), flat subscription |
|---|---|---|
| cheap: locate, mechanical edits | Haiku | `opencode-go/deepseek-v4.1-flash` |
| default: port a script, fix builds | Sonnet | `opencode-go/deepseek-v4.1-flash` |
| strong: design, hard parity differences, reviews | Opus (main session) | `opencode-go/deepseek-v4-pro` |

- **Prefer OpenCode Go for bulk porting**, because it is a flat subscription. From Claude Code, run `scripts/oc.sh <agent> [--pro] "<prompt>"` in the
  background and read only its printed report (the transcript is in `logs/oc-*.log`). Stay under the Go caps of $12 per 5 h and $30 per week.
- Pilot first: one script through one agent, read the result, and only then scale out.
- Review every agent's diff before committing (`git diff`). DeepSeek output gets the same review as Sonnet's.
- Design questions, parity differences that need judgment, and schema changes stay with the main session.

## Git
Repo `sloppylab/zoo` (public, Apache-2.0), branch `main`. Local commits are fine. **No AI attribution in commits or PRs**: no `Co-Authored-By` for any model or tool, no "Generated with ..." lines, no prefixes. **Ask the owner before any push.** Files
contain local paths and hostnames; never commit `secrets/`, the DB or logs. One commit per ported script: code, test,
`build.sh` line, `PORT_STATUS.md` row and the `git rm` of the Python file go together.

## Source precedence
When sources disagree, the newest owner comment wins, then a recorded decision, then the issue body, then docs, then older agent comments. Report the conflict in the issue or PR instead of silently choosing.
