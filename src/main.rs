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
    /// Text reports over the database (stdout).
    Report {
        #[command(subcommand)]
        cmd: ReportCmd,
    },
}

#[derive(Subcommand)]
enum ReportCmd {
    /// Memory and decode-speed calculator for one model (`--all`: data-coverage summary).
    Fit(report::fit::Args),
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Init => db::init(&cli.db),
        Cmd::Report { cmd } => match cmd {
            ReportCmd::Fit(args) => report::fit::run(&db::open_ro(&cli.db)?, &args),
        },
    }
}
