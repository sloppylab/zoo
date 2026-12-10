//! `zoo`: builds `registry.db` and serves the live catalogue. Replaces the Python scripts in `py/` one at a time
//! (docs/PORT_STATUS.md). Rules: docs/rules/rust.md.

mod db;
#[cfg(test)]
mod dbtest;
mod derive;
mod hf;
mod http;
mod import;
mod papers;
mod report;
mod seeds;
mod sources;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Registry database.
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Delete the database and create it empty from sql/schema.sql + sql/schema_ext.sql (first step of build.sh).
    Init,
    /// Register models. Only `--api` (closed models from OpenRouter) is implemented.
    Add {
        /// Register closed / API-only models from OpenRouter (seeds/api_vendors.csv decides which vendors).
        #[arg(long)]
        api: bool,
        /// Read the model list from this file instead of the network; skips the per-model endpoint calls.
        #[arg(long, requires = "api")]
        list: Option<PathBuf>,
    },
    /// Fetch the small files of known HF repos (tokenizer/generation/preprocessor config, chat template, safetensors index).
    FetchFiles(hf::files::Args),
    /// Sample the weights of known HF repos by HTTP Range (safetensors headers, norm gains, slices; a few MB per repo).
    FetchSamples(hf::sample::Args),
    /// Computations over the database.
    Derive {
        #[command(subcommand)]
        cmd: DeriveCmd,
    },
    /// Load measurements made elsewhere (elbowgrease ckpt.py / probe.py output) into the registry.
    Import {
        #[command(subcommand)]
        cmd: import::Cmd,
    },
    /// Papers: library of arXiv/HF metadata, links to models, datasets and benchmarks (docs/PAPERS.md).
    Paper(papers::Args),
    /// Text reports over the database (stdout).
    Report {
        #[command(subcommand)]
        cmd: ReportCmd,
    },
}

#[derive(Subcommand)]
enum DeriveCmd {
    /// CSV of benchmark pairs that look like one benchmark (same normalised name or same scores); read-only, for review.
    BenchMergeCandidates,
    /// Load seeds/spec_fields.csv (the spec catalogue) into param_definitions.
    SpecFields,
    /// Re-classify tensors.component from tensor names (fused experts, vision towers); run before physics.py.
    TensorClasses,
    /// Fill the spec catalogue from stored payloads and tensors, record provenance, select winners (run after physics.py).
    Specs,
}

#[derive(Subcommand)]
enum ReportCmd {
    /// Memory and decode-speed calculator for one model (`--all`: data-coverage summary).
    Fit(report::fit::Args),
    /// Quality card per benchmark: is it still worth reading? One row per benchmark, or the full card for one.
    Bench(report::bench::Args),
    /// Spec sheet of one model (`--model`) or coverage of the spec catalogue over all models (`--coverage`).
    Specs(report::specs::Args),
    /// Head-to-head of two models on benchmarks (docs/rules/compare.md): z-scores, wins, bootstrap CI.
    Compare(report::compare::Args),
    /// Which static model features go with better benchmark results at equal size (correlation, not causation).
    StaticQuality(report::static_quality::Args),
    /// Which pretraining dataset wins on which benchmark, from published ablations.
    Data {
        /// Only this benchmark (spelling-insensitive).
        #[arg(long)]
        bench: Option<String>,
        /// Everything known about datasets whose name or ablation label contains this.
        #[arg(long)]
        dataset: Option<String>,
        /// Compare 2-6 datasets head to head, JSON: dataset ids, or `l:<label>` for an unlinked ablation label (`118,133,l:RefinedWeb`).
        #[arg(long, value_name = "IDS")]
        compare: Option<String>,
        /// Every published ablation setup with its full table, JSON.
        #[arg(long)]
        setups: bool,
        /// Dataset pairs never compared and the comparisons worth running first, JSON.
        #[arg(long)]
        gaps: bool,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Init => db::init(),
        Cmd::Add { api, list } => {
            if !api {
                bail!("only --api is implemented; `zoo add <repo>` is PORT_STATUS row 2");
            }
            sources::openrouter_models::run(list.as_deref())
        }
        Cmd::FetchFiles(args) => hf::files::run(&args),
        Cmd::FetchSamples(args) => hf::sample::run(&args),
        Cmd::Paper(args) => papers::run(args),
        Cmd::Import { cmd } => import::run(cmd),
        Cmd::Derive { cmd } => match cmd {
            DeriveCmd::BenchMergeCandidates => derive::bench_merge::run(),
            DeriveCmd::SpecFields => derive::spec_fields::run(),
            DeriveCmd::TensorClasses => derive::tensor_class::run(),
            DeriveCmd::Specs => derive::specs::run(),
        },
        Cmd::Report { cmd } => match cmd {
            ReportCmd::Fit(args) => report::fit::run(&db::open_ro()?, &args),
            ReportCmd::Specs(args) => report::specs::run(&args),
            ReportCmd::Bench(args) => report::bench::run(&args),
            ReportCmd::Compare(args) => report::compare::run(&args),
            ReportCmd::StaticQuality(args) => report::static_quality::run(&args),
            ReportCmd::Data { compare: Some(ids), .. } => report::data_compare::run(&ids),
            ReportCmd::Data { setups: true, .. } => report::data_setups::run(false),
            ReportCmd::Data { gaps: true, .. } => report::data_setups::run(true),
            ReportCmd::Data {
                bench, dataset, json, ..
            } => report::data::run(bench.as_deref(), dataset.as_deref(), json),
        },
    }
}
