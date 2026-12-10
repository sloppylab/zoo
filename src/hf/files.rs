//! Fetches the small files of Hugging Face repositories that the registry already knows (`#tree` is stored): tokenizer and
//! generation configs, special tokens, chat template, preprocessor config, the safetensors index. New command, no Python original.
//!
//! Only files the stored tree lists are requested, each at most `MAX_SMALL` bytes (index: 1 MB), so a run costs kilobytes per repo.
//! `--big` adds `tokenizer.json` (megabytes): it is read once and only a summary (type, byte-level, byte fallback, sizes) is stored.
//! Payloads go to `raw_imports` as `<repo>#<file>` (source `hf_config`), exactly like `py/backfill_raw.py` stores them.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::db::{Connection, OptionalExt, params};
use anyhow::{Context, Result};
use clap::Args as ClapArgs;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{db, http::Client};

const MAX_SMALL: i64 = 512 * 1024;
const MAX_INDEX: i64 = 1024 * 1024;
const SMALL: [&str; 10] = [
    "config.json",
    "generation_config.json",
    "tokenizer_config.json",
    "preprocessor_config.json",
    "processor_config.json",
    "special_tokens_map.json",
    "added_tokens.json",
    "chat_template.jinja",
    "chat_template.json",
    "params.json",
];
const INDEX: &str = "model.safetensors.index.json";
const BIG: &str = "tokenizer.json";

#[derive(ClapArgs)]
pub struct Args {
    /// Only these repositories (`org/name`); default: every repository with a stored file tree.
    #[arg(long = "repo")]
    repos: Vec<String>,
    /// Stop after this many repositories that need at least one request.
    #[arg(long)]
    limit: Option<usize>,
    /// Also read tokenizer.json (MBs; wifi). Only a summary is stored.
    #[arg(long)]
    big: bool,
    /// List what would be fetched and how many bytes, without any request.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, PartialEq)]
pub struct Want {
    pub file: &'static str,
    pub size: i64,
}

/// Files of `tree` worth fetching that are not stored yet (`have` = names already in raw_imports).
pub fn plan(tree: &Value, have: &BTreeSet<String>, big: bool) -> Vec<Want> {
    let files: Vec<(&str, i64)> = tree
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some((
                f.get("path")?.as_str()?,
                f.get("size").and_then(Value::as_i64).unwrap_or(0),
            ))
        })
        .collect();
    let mut out = Vec::new();
    for name in SMALL.iter().chain(std::iter::once(&INDEX)).chain(big.then_some(&BIG)) {
        let Some((_, size)) = files.iter().find(|(p, _)| p == name) else {
            continue;
        };
        let limit = if *name == INDEX { MAX_INDEX } else { MAX_SMALL };
        if have.contains(*name) || (*name != BIG && *size > limit) {
            continue;
        }
        out.push(Want {
            file: name,
            size: *size,
        });
    }
    out
}

/// What the registry keeps of tokenizer.json.
pub fn tokenizer_summary(t: &Value) -> Value {
    let model = t.get("model").cloned().unwrap_or(Value::Null);
    let ty = |k: &str| {
        t.pointer(&format!("/{k}/type"))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let pre = t.get("pre_tokenizer").map(Value::to_string).unwrap_or_default();
    let mut summary = json!({
        "model_type": model.get("type"),
        "byte_fallback": model.get("byte_fallback"),
        "vocab_size": model.get("vocab").map(|v| v.as_object().map(|o| o.len()).or_else(|| v.as_array().map(Vec::len))),
        "merges": model.get("merges").and_then(Value::as_array).map(Vec::len),
        "byte_level": pre.contains("ByteLevel"),
        "normalizer": ty("normalizer"),
        "pre_tokenizer": ty("pre_tokenizer"),
        "decoder": ty("decoder"),
        "added_tokens": t.get("added_tokens").and_then(Value::as_array).map(Vec::len),
        "summary_version": 2,
    });
    // pre-tokenizer regex, vocabulary composition, MinHash for lineage, tokens per word (derive/specs/tokstats.rs)
    if let (Some(o), Value::Object(extra)) = (summary.as_object_mut(), crate::derive::specs::tokstats::analyze(t)) {
        o.extend(extra);
    }
    summary
}

fn store(conn: &Connection, src: i64, repo: &str, kind: &str, payload: &Value) -> Result<()> {
    let body = payload.to_string();
    let sha = format!("{:x}", Sha256::digest(body.as_bytes()));
    conn.execute(
        "INSERT INTO raw_imports(source_id,external_id,payload,payload_sha256) values (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
        params![src, format!("{repo}#{kind}"), body, sha],
    )?;
    Ok(())
}

pub fn run(a: &Args) -> Result<()> {
    let conn = db::open()?;
    let src: i64 = conn
        .query_row("select id from sources where name='hf_config'", (), |r| r.get(0))
        .context("source hf_config")?;
    let repos: Vec<String> = if a.repos.is_empty() {
        conn.prepare("select external_id from external_ids where source_id=?1 and external_id not ilike '%#%' order by external_id")?
            .query_map([src], |r| r.get(0))?
            .collect::<crate::db::Result<_>>()?
    } else {
        a.repos.clone()
    };
    let client = Client::new();
    let (mut n_repos, mut n_files, mut bytes, mut missing_tree) = (0usize, 0usize, 0i64, 0usize);
    let tx = conn.transaction()?;
    for repo in &repos {
        let tree: Option<String> = tx
            .query_row(
                "select payload from raw_imports where external_id=?1 order by id desc limit 1",
                [format!("{repo}#tree")],
                |r| r.get(0),
            )
            .optional()?;
        let Some(tree) = tree.and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
            missing_tree += 1;
            continue;
        };
        let have: BTreeSet<String> = {
            let mut st = tx.prepare(
                "select substr(external_id, length(?1)+2) from raw_imports where external_id ilike ?2 escape '\\'",
            )?;
            let pat = format!(
                "{}#%",
                repo.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
            );
            let rows = st.query_map(params![repo, pat], |r| r.get::<_, String>(0))?;
            let mut s: BTreeSet<String> = rows.collect::<crate::db::Result<_>>()?;
            if s.contains("tokenizer.json.summary") {
                s.insert(BIG.to_string());
            }
            s
        };
        let wants = plan(&tree, &have, a.big);
        if wants.is_empty() {
            continue;
        }
        if a.limit.is_some_and(|l| n_repos >= l) {
            break;
        }
        n_repos += 1;
        if a.dry_run {
            let b: i64 = wants.iter().map(|w| w.size).sum();
            eprintln!(
                "{repo}: {} files, {} KB: {}",
                wants.len(),
                b / 1024,
                wants.iter().map(|w| w.file).collect::<Vec<_>>().join(" ")
            );
            n_files += wants.len();
            bytes += b;
            continue;
        }
        for w in wants {
            let url = format!("https://huggingface.co/{repo}/raw/main/{}", w.file);
            match client.get_text_opt(&url) {
                Ok(Some(text)) => {
                    bytes += text.len() as i64;
                    n_files += 1;
                    if w.file == BIG {
                        match serde_json::from_str::<Value>(&text) {
                            Ok(t) => store(&tx, src, repo, "tokenizer.json.summary", &tokenizer_summary(&t))?,
                            Err(e) => eprintln!("{repo}: {} is not JSON ({e})", w.file),
                        }
                    } else if w.file.ends_with(".json") {
                        match serde_json::from_str::<Value>(&text) {
                            Ok(v) => store(&tx, src, repo, w.file, &v)?,
                            Err(e) => eprintln!("{repo}: {} is not JSON ({e})", w.file),
                        }
                    } else {
                        store(&tx, src, repo, w.file, &Value::String(text))?;
                    }
                }
                Ok(None) => eprintln!("{repo}: {} listed in the tree but not served (gated?)", w.file),
                Err(e) => eprintln!("{repo}: {} failed: {e:#}", w.file),
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    tx.commit()?;
    eprintln!(
        "fetch-files: {n_repos} repos, {n_files} files, {} KB{}{}",
        bytes / 1024,
        if a.dry_run { " (dry run, nothing fetched)" } else { "" },
        if missing_tree > 0 {
            format!("; {missing_tree} repos without a stored tree skipped")
        } else {
            String::new()
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_only_listed_small_files_not_yet_stored() {
        let tree = json!([
            {"path": "config.json", "size": 100}, {"path": "tokenizer_config.json", "size": 5000},
            {"path": "tokenizer.json", "size": 9_000_000}, {"path": "model.safetensors.index.json", "size": 2_000_000},
            {"path": "chat_template.jinja", "size": 900}, {"path": "special_tokens_map.json", "size": 70}
        ]);
        let have: BTreeSet<String> = ["config.json".to_string()].into();
        let p = plan(&tree, &have, false);
        let names: Vec<&str> = p.iter().map(|w| w.file).collect();
        assert_eq!(
            names,
            [
                "tokenizer_config.json",
                "special_tokens_map.json",
                "chat_template.jinja"
            ],
            "index over 1 MB and tokenizer.json skipped"
        );
        assert!(plan(&tree, &have, true).iter().any(|w| w.file == "tokenizer.json"));
    }

    #[test]
    fn summary_keeps_type_and_byte_level_not_the_vocabulary() {
        let t = json!({"model": {"type": "BPE", "byte_fallback": false, "vocab": {"a": 0, "b": 1}, "merges": [["a", "b"]]},
                       "pre_tokenizer": {"type": "ByteLevel"}, "added_tokens": [{}, {}]});
        let s = tokenizer_summary(&t);
        assert_eq!(s["model_type"], "BPE");
        assert_eq!(s["byte_level"], true);
        assert_eq!(s["vocab_size"], 2);
        assert_eq!(s["added_tokens"], 2);
        assert!(s.get("vocab").is_none());
    }
}
