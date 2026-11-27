# Rust: builds

> Part of [`rust.md`](../rust.md).

## Builds
- `~/disk/sloppylab/.cargo/config.toml` applies to every crate below it: one shared target dir (`~/disk/sloppylab/.cache/target`),
  `sccache`, deps without debuginfo, release stripped. **Never** set `CARGO_TARGET_DIR`, add `[profile.*]` to `Cargo.toml` or
  create a per-crate `target/`. Those split the cache and cost a cold build.
- Cargo locks the shared target dir, so parallel agents queue rather than corrupt it. Still run one build at a time on purpose:
  the Mac is also the server and the importer box.
- Gate: `make check` (rustfmt check, `clippy --all-targets -D warnings`, `cargo test`). Run it once per batch of edits, before
  every commit. A long fix loop goes to the `compile-fixer` agent.
- Run only the test you touched: `make test T=<name>`. `cargo test` without a filter is for `make check`.
- `cargo build --release` only to measure build time and peak RAM for `PORT_STATUS.md` (`/usr/bin/time -l`).
- Toolchain is pinned in `rust-toolchain.toml` (1.99, same as mop). Edition 2024.
- Disk is tight (~33 GB free): no vendored repos, delete downloaded zips after use, `cargo clean` only with the owner.
- The `ryzen` box is not a build box. Never ssh to it or wake it.

## Dependencies
- Allowed without asking, when the first port needs one: `rusqlite` (bundled), `clap`, `anyhow`, `serde` + `serde_json`
  (`preserve_order`, `float_roundtrip`), `csv`, `ureq` (blocking, rustls), `sha2`, `rayon`, `scraper`, `zip`, `tiny_http`, `tempfile` (dev).
- Anything else: say why in the commit message, and check the crate is maintained and permissively licensed (free OSS only).
- No async runtime. Everything is blocking and threads come from `rayon`. The server is `tiny_http`, bound to 127.0.0.1.
