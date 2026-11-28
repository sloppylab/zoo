//! The one integration binary. Each file here is a module; tests run the real `zoo` binary on scratch databases.

mod add_api;
mod compare_golden;
mod derive_bench_merge;
mod derive_specs;
mod eval_pick;
mod init;
mod papers;
mod report_bench;
mod report_data;
mod report_fit;

use std::path::Path;
use std::process::Command;

/// Runs `zoo --db <db> <args>` and fails the test with its stderr if it exits non-zero.
pub fn zoo(db: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_zoo"))
        .arg("--db")
        .arg(db)
        .args(args)
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "zoo {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}
