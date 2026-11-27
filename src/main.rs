//! `zoo`: builds `registry.db` and serves the live catalogue. Replaces the Python scripts in `py/` one at a time
//! (docs/PORT_STATUS.md). Rules: docs/rules/rust.md.

mod db;
mod report;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Registry database.
    #[arg(long, global = true, default_value = "registry.db")]
    db: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Delete the database and create it empty from sql/schema.sql + sql/schema_ext.sql (first step of build.sh).
    Init,
    /// Text reports on the registry (read-only).
    Report {
        #[command(subcommand)]
        what: ReportCmd,
    },
}

#[derive(Subcommand)]
enum ReportCmd {
    /// Which pretraining dataset wins on which benchmark, from published ablations.
    Data {
        /// Only this benchmark (spelling-insensitive).
        #[arg(long)]
        bench: Option<String>,
        /// Everything known about datasets whose name or ablation label contains this.
        #[arg(long)]
        dataset: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Init => db::init(&cli.db),
        Cmd::Report {
            what: ReportCmd::Data { bench, dataset, json },
        } => report::data::run(&cli.db, bench.as_deref(), dataset.as_deref(), json),
    }
}
