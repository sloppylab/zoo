//! `zoo fetch-samples`: lineage fingerprints and sampled weight statistics for every registry model from a few MB of HTTP Range
//! requests per repository, instead of downloading shards. New command, no Python original.
//!
//! Per repository with a stored `#tree`: the header of each `.safetensors` file (one prefix request, one more when the header
//! is longer), then the byte ranges `derive::specs::sample::plan` picks (norm gains whole, embedding rows, slices of up to 16
//! matrices) within `--max-bytes`, adjacent ranges merged. Only the summary is stored, as `<repo>#weights.sample` in
//! `raw_imports` (source `hf_config`); sampled bytes are never stored. Up to 2 pickle checkpoints (`pytorch_model*.bin`,
//! `*.pt`, `*.pth`) get their first 1 MiB scanned by `derive::specs::pickle::scan`, stored under `pickle` (first file) and
//! `pickle_all` (every file).

use std::time::Duration;

use crate::db::{Connection, OptionalExt, params};
use anyhow::{Context, Result};
use clap::Args as ClapArgs;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::derive::specs::{pickle, sample};
use crate::{db, http::Client};

const KEY: &str = "weights.sample";
const MAX_FILES: usize = 128;
const MAX_PICKLES: usize = 2;
const HEADER_PREFIX: u64 = 256 * 1024;
const PICKLE_BYTES: u64 = 1 << 20;

#[derive(ClapArgs)]
pub struct Args {
    /// Only these repositories (`org/name`); default: every repository with a stored file tree.
    #[arg(long = "repo")]
    repos: Vec<String>,
    /// Stop after this many repositories that need at least one request.
    #[arg(long)]
    limit: Option<usize>,
    /// Weight bytes sampled per repository (headers not counted).
    #[arg(long, default_value_t = 4 << 20)]
    max_bytes: usize,
    /// Sample again repositories that already have a stored summary.
    #[arg(long)]
    force: bool,
    /// List what would be requested and how many bytes, without any request.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, PartialEq)]
pub struct Want {
    pub path: String,
    pub size: u64,
}

fn entries(tree: &Value) -> Vec<Want> {
    let mut v: Vec<Want> = tree
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(Want {
                path: f.get("path")?.as_str()?.to_string(),
                size: f.get("size").and_then(Value::as_u64).unwrap_or(0),
            })
        })
        .collect();
    v.sort_by(|a, b| a.path.cmp(&b.path));
    v
}

/// The `.safetensors` files of the tree (at most `MAX_FILES`, by path) and up to two pickle checkpoints.
pub fn plan_files(tree: &Value) -> (Vec<Want>, Vec<Want>) {
    let (mut st, mut pk) = (Vec::new(), Vec::new());
    for w in entries(tree) {
        let name = w.path.rsplit('/').next().unwrap_or(&w.path).to_lowercase();
        if name.ends_with(".safetensors") && w.size >= 16 {
            if st.len() < MAX_FILES {
                st.push(w);
            }
        } else if (name.starts_with("pytorch_model") && name.ends_with(".bin")
            || name.ends_with(".pt")
            || name.ends_with(".pth"))
            && pk.len() < MAX_PICKLES
        {
            pk.push(w);
        }
    }
    (st, pk)
}

fn store(conn: &Connection, src: i64, repo: &str, kind: &str, payload: &Value) -> Result<()> {
    let body = payload.to_string();
    let sha = Sha256::digest(body.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    conn.execute(
        "INSERT INTO raw_imports(source_id,external_id,payload,payload_sha256) values (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
        params![src, format!("{repo}#{kind}"), body, sha],
    )?;
    Ok(())
}

/// Header of one safetensors file; `None` (with a warning) when it is cut, over the cap or not served.
fn read_header(client: &Client, repo: &str, w: &Want, bytes: &mut u64) -> Result<Option<sample::Header>> {
    let url = format!("https://huggingface.co/{repo}/resolve/main/{}", w.path);
    let first = usize::try_from(w.size.min(HEADER_PREFIX)).unwrap_or(0);
    let Some(mut buf) = client.get_prefix(&url, first)? else {
        eprintln!("{repo}: {} listed in the tree but not served (gated?)", w.path);
        return Ok(None);
    };
    *bytes += buf.len() as u64;
    let Some(lenb) = buf.get(..8).and_then(|s| <[u8; 8]>::try_from(s).ok()) else {
        eprintln!("{repo}: {} has no safetensors header", w.path);
        return Ok(None);
    };
    let n = u64::from_le_bytes(lenb);
    if n > sample::MAX_HEADER || 8 + n > w.size {
        eprintln!("{repo}: {} header of {n} bytes skipped (cap or file size)", w.path);
        return Ok(None);
    }
    let need = usize::try_from(8 + n).context("header length")?;
    if buf.len() < need {
        let have = buf.len();
        match client.get_range(&url, have as u64, need - have)? {
            Some(rest) => {
                *bytes += rest.len() as u64;
                buf.extend(rest);
            }
            None => return Ok(None),
        }
    }
    match sample::parse_header(&buf) {
        Ok(h) => Ok(Some(h)),
        Err(e) => {
            eprintln!("{repo}: {} header: {e}", w.path);
            Ok(None)
        }
    }
}

/// Fetches and summarises one repository; `bytes` counts every byte requested.
fn sample_repo(
    client: &Client,
    repo: &str,
    st: &[Want],
    pk: &[Want],
    max_bytes: usize,
    bytes: &mut u64,
) -> Result<Value> {
    let mut files = Vec::new();
    for w in st {
        match read_header(client, repo, w, bytes) {
            Ok(Some(header)) => files.push(sample::FileInfo {
                path: w.path.clone(),
                size: w.size,
                header,
            }),
            Ok(None) => {}
            Err(e) => eprintln!("{repo}: {} header failed: {e:#}", w.path),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let merged = sample::merge(&files);
    let picks: Vec<sample::Pick> = sample::plan(&merged, max_bytes)
        .into_iter()
        .filter(|p| files.get(p.file).is_some_and(|f| p.offset + p.len <= f.size))
        .collect();
    let ranges = sample::merge_ranges(&picks, sample::MERGE_GAP);
    let mut bufs = Vec::new();
    for (f, s, e) in &ranges {
        let url = format!("https://huggingface.co/{repo}/resolve/main/{}", files[*f].path);
        let got = match client.get_range(&url, *s, usize::try_from(e - s).unwrap_or(0)) {
            Ok(Some(b)) => b,
            Ok(None) => Vec::new(),
            Err(err) => {
                eprintln!("{repo}: range of {} failed: {err:#}", files[*f].path);
                Vec::new()
            }
        };
        *bytes += got.len() as u64;
        bufs.push(got);
        std::thread::sleep(Duration::from_millis(250));
    }
    let samples: Vec<sample::Sample> = picks
        .iter()
        .filter_map(|p| sample::sample_from_bytes(&merged, p, sample::slice_for(&ranges, &bufs, p)?))
        .collect();
    let mut out = sample::summary(&files, &samples, *bytes);
    let mut scans = Vec::new();
    for w in pk {
        let url = format!("https://huggingface.co/{repo}/resolve/main/{}", w.path);
        let n = usize::try_from(w.size.min(PICKLE_BYTES)).unwrap_or(0);
        match client.get_prefix(&url, n) {
            Ok(Some(b)) => {
                *bytes += b.len() as u64;
                scans.push(json!({"file": w.path, "size": w.size, "scan": pickle::scan(&b)}));
            }
            Ok(None) => eprintln!("{repo}: {} listed in the tree but not served (gated?)", w.path),
            Err(e) => eprintln!("{repo}: {} failed: {e:#}", w.path),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if let Some(o) = out.as_object_mut() {
        o.insert("bytes_sampled".into(), json!(*bytes));
        if let Some(first) = scans.first().and_then(|s| s.get("scan")) {
            o.insert("pickle".into(), first.clone());
            o.insert("pickle_all".into(), Value::Array(scans));
        }
    }
    Ok(out)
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
    let (mut n_repos, mut n_stored, mut bytes, mut missing_tree) = (0usize, 0usize, 0u64, 0usize);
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
        let (st, pk) = plan_files(&tree);
        if st.is_empty() && pk.is_empty() {
            continue;
        }
        let have: Option<i64> = tx
            .query_row(
                "select id from raw_imports where external_id=?1 limit 1",
                [format!("{repo}#{KEY}")],
                |r| r.get(0),
            )
            .optional()?;
        if have.is_some() && !a.force {
            continue;
        }
        if a.limit.is_some_and(|l| n_repos >= l) {
            break;
        }
        n_repos += 1;
        if a.dry_run {
            let headers: u64 = st.iter().map(|w| w.size.min(HEADER_PREFIX)).sum();
            let pickles: u64 = pk.iter().map(|w| w.size.min(PICKLE_BYTES)).sum();
            let weights = if st.is_empty() { 0 } else { a.max_bytes as u64 };
            let total = headers + weights + pickles;
            bytes += total;
            eprintln!(
                "{repo}: {} safetensors headers (<= {} KB), weights <= {} KB, {} pickle files (<= {} KB), total <= {} KB",
                st.len(),
                headers / 1024,
                weights / 1024,
                pk.len(),
                pickles / 1024,
                total / 1024
            );
            continue;
        }
        let mut got = 0u64;
        match sample_repo(&client, repo, &st, &pk, a.max_bytes, &mut got) {
            Ok(summary) => {
                store(&tx, src, repo, KEY, &summary)?;
                n_stored += 1;
            }
            Err(e) => eprintln!("{repo}: sampling failed: {e:#}"),
        }
        bytes += got;
    }
    tx.commit()?;
    eprintln!(
        "fetch-samples: {n_repos} repos, {n_stored} summaries stored, {} KB{}{}",
        bytes / 1024,
        if a.dry_run {
            " (dry run upper bound, nothing fetched)"
        } else {
            ""
        },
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
    fn picks_safetensors_by_path_and_at_most_two_pickles() {
        let tree = json!([
            {"path": "model-2.safetensors", "size": 100}, {"path": "model-1.safetensors", "size": 100},
            {"path": "pytorch_model-1.bin", "size": 5}, {"path": "pytorch_model-2.bin", "size": 5},
            {"path": "pytorch_model-3.bin", "size": 5}, {"path": "training_args.bin", "size": 5},
            {"path": "tiny.safetensors", "size": 4}
        ]);
        let (st, pk) = plan_files(&tree);
        let names = |v: &[Want]| v.iter().map(|w| w.path.clone()).collect::<Vec<_>>();
        assert_eq!(names(&st), ["model-1.safetensors", "model-2.safetensors"]);
        assert_eq!(names(&pk), ["pytorch_model-1.bin", "pytorch_model-2.bin"]);
    }
}
