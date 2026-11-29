# Rust: builds

> Part of [`rust.md`](../rust.md).

## Builds
- `~/disk/sloppylab/.cargo/config.toml` applies to every crate below it: one shared target dir (`~/disk/sloppylab/.cache/target`,
  a symlink into `~/backups/loppylab/_build-cache`), `sccache` (capped at 1 GiB), and in every profile no debuginfo, no
  incremental cache, stripped symbols. **Never** set `CARGO_TARGET_DIR` (not even per agent), add `[profile.*]` to `Cargo.toml`
  or create a per-crate `target/`. Those split the cache, cost a cold build and write the SSD again.
- **Release only.** `make check` / `make test` build with `--release`, so `target/debug/` should not exist. Every
  dependency is compiled once (target dir ~220 MB).
- **No disk wear:** never `cargo clean` or wipe the target dir to save space (owner rule); a rebuild rewrites it all.
- Cargo locks the shared target dir, so parallel agents queue rather than corrupt it. Still run one build at a time on purpose:
  the Mac is also the server and the importer box.
- Debugging a crash: `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none cargo test --release <name>`
  for that one run.
- Gate: `make check` (rustfmt check, `clippy --release --all-targets -D warnings`, `cargo test --release`). Run it once per batch of edits, before
  every commit. A long fix loop goes to the `compile-fixer` agent.
- Run only the test you touched: `make test T=<name>`. `cargo test` without a filter is for `make check`.
- Toolchain is pinned in `rust-toolchain.toml` (1.99, same as mop). Edition 2024.
- Big files (downloads, datasets, venvs) go under `~/backups/loppylab/<repo>/<path>`, symlinked back; never inside the repo.
- The `ryzen` box is not a build box. Never ssh to it or wake it.

## Dependencies
- Allowed without asking, when the first port needs one: `rusqlite` (bundled), `clap`, `anyhow`, `serde` + `serde_json`
  (`preserve_order`, `float_roundtrip`), `csv`, `ureq` (blocking, rustls), `sha2`, `rayon`, `scraper`, `zip`, `tiny_http`, `tempfile` (dev).
- Anything else: say why in the commit message, and check the crate is maintained and permissively licensed (free OSS only).
- No async runtime. Everything is blocking and threads come from `rayon`. The server is `tiny_http`, bound to 127.0.0.1.
