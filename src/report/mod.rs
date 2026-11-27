//! Text reports to stdout (one file per report). Rules: docs/rules/rust/code.md "Layout".

pub mod bench;

use std::path::Path;

use anyhow::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Report {
    /// Quality card per benchmark: is it still worth reading? One row per benchmark, or the full card for one.
    Bench(bench::Args),
}

pub fn run(db: &Path, report: &Report) -> Result<()> {
    match report {
        Report::Bench(a) => bench::run(db, a),
    }
}
