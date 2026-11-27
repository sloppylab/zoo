# Rust rules

> Load before editing anything under `src/`, `tests/` or `Cargo.toml`. Exemplar: `src/db.rs` (module doc names the Python it
> replaces, `anyhow` with context, embedded SQL, a unit test with a hand-written expectation).

**The contract is the data, not the code.** A port must produce the same `registry.db` rows and the same `/api/*` JSON
bytes as the Python it replaces. Everything behind that is ours to make better: one HTTP client, one cache, one
transaction per importer, parallel fetches, pure parsing functions.

Read the one file your task needs:

| Read | When you are about to | Headings |
|---|---|---|
| [`rust/builds.md`](rust/builds.md) | run any `cargo` or `make`, add a dependency, measure speed | Builds, Dependencies |
| [`rust/code.md`](rust/code.md) | add a module, a subcommand, a type, an HTTP call, the server, a report | Layout, Errors and output, HTTP, Types, Server JSON, Never |
| [`rust/data.md`](rust/data.md) | write SQL, port an importer, check parity, write a test | SQL, Parity, Tests |
