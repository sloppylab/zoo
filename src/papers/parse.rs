//! `zoo paper parse`: `v<N>/source.tar.gz` -> `parsed/doc.json`, once per (input sha, parser version).
//! Skips a paper when status.json already records the same input sha and `latex::VERSION`. No DB, no network.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Library, latex, pdf};

#[allow(clippy::print_stdout)]
pub fn run(lib: &Library, ids: &[String], force: bool) -> Result<()> {
    let ids = if ids.is_empty() { lib.ids()? } else { ids.to_vec() };
    let (mut parsed, mut skipped, mut no_source, mut failed) = (0, 0, 0, 0);
    for id in &ids {
        let dir = lib.dir(id);
        let Some(src) = latest_source(&dir) else {
            no_source += 1;
            continue;
        };
        let bytes = std::fs::read(&src).with_context(|| format!("read {}", src.display()))?;
        let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        let mut status = read_status(&dir);
        let done = status.get("parsed").and_then(Value::as_object).is_some_and(|p| {
            p.get("input_sha").and_then(Value::as_str) == Some(sha.as_str())
                && matches!(
                    p.get("version").and_then(Value::as_str),
                    Some(latex::VERSION | pdf::VERSION)
                )
                && (p.get("error").is_some() || dir.join("parsed/doc.json").exists())
        });
        if done && !force {
            skipped += 1;
            continue;
        }
        // No LaTeX source (the e-print is a PDF): fall back to the PDF text layer.
        let result = match latex::parse_eprint(&bytes) {
            Err(e) if format!("{e:#}").contains("is a PDF") => {
                let pdf_path = src.with_file_name("paper.pdf");
                if pdf_path.exists() {
                    pdf::parse_pdf(&pdf_path, &sha)
                } else {
                    Err(e)
                }
            }
            r => r,
        };
        let entry = match result {
            Ok(doc) => {
                let out = dir.join("parsed/doc.json");
                std::fs::create_dir_all(dir.join("parsed"))?;
                std::fs::write(&out, serde_json::to_string_pretty(&doc)? + "\n")
                    .with_context(|| format!("write {}", out.display()))?;
                parsed += 1;
                json!({"input_sha": sha, "version": doc.version, "chunks": doc.chunks.len(), "bib": doc.bib.len()})
            }
            Err(e) => {
                failed += 1;
                println!("{id}: {e:#}");
                json!({"input_sha": sha, "version": latex::VERSION, "error": format!("{e:#}")})
            }
        };
        status.insert("parsed".into(), entry);
        let path = dir.join("status.json");
        std::fs::write(&path, serde_json::to_string_pretty(&status)? + "\n")
            .with_context(|| format!("write {}", path.display()))?;
    }
    println!("parse: {parsed} parsed, {skipped} up to date, {failed} failed, {no_source} without source");
    Ok(())
}

/// `v<N>/source.tar.gz` with the highest N.
fn latest_source(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let n: u32 = e.file_name().to_str()?.strip_prefix('v')?.parse().ok()?;
            let p = e.path().join("source.tar.gz");
            p.exists().then_some((n, p))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

fn read_status(dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(dir.join("status.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
