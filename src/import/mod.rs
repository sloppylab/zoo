//! Loaders for measurements made outside the registry (docs/FINDINGS.md): one module per kind of file.

pub mod analysis;

use anyhow::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Cmd {
    /// Load elbowgrease scripts/ckpt.py (inspect, stats, lineage, compress) and scripts/probe.py output for one model.
    Analysis(analysis::Args),
}

pub fn run(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Analysis(args) => analysis::run(&args),
    }
}
