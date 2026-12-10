//! The one integration binary. Each file here is a module; tests run the real `zoo` binary on scratch databases.

mod add_api;
mod compare_golden;
mod derive_bench_merge;
mod derive_sample;
mod derive_specs;
mod derive_tokcorpus;
mod eval_pick;
mod import_analysis;
mod init;
mod papers;
mod report_bench;
mod report_data;
mod report_fit;
mod report_static_quality;

#[path = "../../src/db.rs"]
#[allow(dead_code)]
mod db;
#[path = "../../src/dbtest.rs"]
mod dbtest;

use std::process::Command;

pub use dbtest::Scratch;

/// Runs `zoo <args>` against the scratch schema `db` and fails the test with its stderr if it exits non-zero.
pub fn zoo(db: &Scratch, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_zoo"))
        .env("ZOO_DB_URL", &db.url)
        .args(args)
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "zoo {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}
