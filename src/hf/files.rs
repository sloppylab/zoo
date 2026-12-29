//! Fetches the small files of Hugging Face repositories that the registry already knows (`#tree` is stored): tokenizer and
//! generation configs, special tokens, chat template, preprocessor config, the safetensors index. New command, no Python original.
//!
//! Only files the stored tree lists are requested, each at most `MAX_SMALL` bytes (index: 1 MB), so a run costs kilobytes per repo.
//! `--big` adds `tokenizer.json` (megabytes): it is read once and only a summary (type, byte-level, byte fallback, sizes) is stored.
//! GGUF repositories: for the tree's `.gguf` files (one per quant type, at most `MAX_GGUF` per repo) the first 1 MiB is read
//! with an HTTP Range request (grown to 16 MiB while the header is cut), parsed by `derive::specs::gguf` and stored as
//! `<repo>#gguf.summary` (the preferred file's summary plus a `files` list). Kilobytes per repo, so no `--big`.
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
const SMALL: [&str; 12] = [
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
    "all_results.json",
    "adapter_config.json",
];
/// Training log of the HF Trainer: can be megabytes, so it has its own limit and only a thinned copy is stored (`thin_trainer`).
const TRAINER: &str = "trainer_state.json";
const MAX_TRAINER: i64 = 4 * 1024 * 1024;
const TRAINER_LOG_POINTS: usize = 200;
/// Stored as `all_results.json` when the repository has no such file.
const TRAIN_RESULTS: &str = "train_results.json";
/// The first of these the tree lists is stored as `<repo>#LICENSE` (a JSON string).
const LICENSES: [&str; 3] = ["LICENSE", "LICENSE.md", "LICENSE.txt"];
const LICENSE_KEY: &str = "LICENSE";
const INDEX: &str = "model.safetensors.index.json";
const BIG: &str = "tokenizer.json";
const GGUF_KEY: &str = "gguf.summary";
const MAX_GGUF: usize = 3;
const GGUF_START: usize = 1 << 20;
const GGUF_CAP: usize = 16 << 20;
/// Quant types read first, in this order; the first one found is the file whose summary is the repo's top level.
const GGUF_PREFERRED: [&str; 5] = ["Q4_K_M", "Q8_0", "BF16", "F16", "Q4_0"];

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
    let listed = |name: &str, limit: i64| files.iter().find(|(p, s)| *p == name && *s <= limit).map(|(_, s)| *s);
    if !have.contains(TRAINER)
        && let Some(size) = listed(TRAINER, MAX_TRAINER)
    {
        out.push(Want { file: TRAINER, size });
    }
    if !have.contains("all_results.json")
        && !files.iter().any(|(p, _)| *p == "all_results.json")
        && let Some(size) = listed(TRAIN_RESULTS, MAX_SMALL)
    {
        out.push(Want {
            file: TRAIN_RESULTS,
            size,
        });
    }
    if !have.contains(LICENSE_KEY)
        && let Some((file, size)) = LICENSES.iter().find_map(|l| Some((*l, listed(l, MAX_SMALL)?)))
    {
        out.push(Want { file, size });
    }
    out
}

/// `trainer_state.json` without its bulk: the scalars and at most `TRAINER_LOG_POINTS` evenly spaced `log_history` entries
/// (first and last kept), with the original count in `log_history_len`.
pub fn thin_trainer(mut v: Value) -> Value {
    let Some(o) = v.as_object_mut() else { return v };
    let Some(Value::Array(log)) = o.remove("log_history") else {
        return v;
    };
    let n = log.len();
    let kept: Vec<Value> = if n <= TRAINER_LOG_POINTS {
        log
    } else {
        let last = TRAINER_LOG_POINTS - 1;
        let mut picks: Vec<usize> = (0..TRAINER_LOG_POINTS).map(|i| i * (n - 1) / last).collect();
        picks.dedup();
        let mut log: Vec<Option<Value>> = log.into_iter().map(Some).collect();
        picks.into_iter().filter_map(|i| log[i].take()).collect()
    };
    o.insert("log_history_len".into(), json!(n));
    o.insert("log_history".into(), Value::Array(kept));
    v
}

#[derive(Debug, PartialEq)]
pub struct GgufWant {
    pub path: String,
    pub size: i64,
    pub quant: String,
}

/// Quant label from a GGUF file name (`Qwen3-4B-Q4_K_M.gguf` -> `Q4_K_M`, `x-UD-IQ2_XXS.gguf` -> `IQ2_XXS`, `m-bf16.gguf` -> `BF16`).
pub fn quant_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let up = name.strip_suffix(".gguf").unwrap_or(name).to_uppercase();
    let b = up.as_bytes();
    for i in 0..b.len() {
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let rest = &up[i..];
        let quant_like = rest.starts_with("BF16")
            || rest.starts_with("F16")
            || rest.starts_with("F32")
            || rest.starts_with("MXFP4")
            || ((rest.starts_with('Q') || rest.starts_with("IQ"))
                && rest
                    .trim_start_matches(['I', 'Q'])
                    .starts_with(|c: char| c.is_ascii_digit()));
        if quant_like {
            return rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
        }
    }
    "unknown".to_string()
}

/// One representative `.gguf` file per quant type (the smallest, first shard only, no `mmproj`), preferred types first and
/// then by size, at most `MAX_GGUF`. Empty when a summary is already stored (`have` holds `gguf.summary`).
pub fn gguf_plan(tree: &Value, have: &BTreeSet<String>) -> Vec<GgufWant> {
    if have.contains(GGUF_KEY) {
        return Vec::new();
    }
    let mut best: Vec<GgufWant> = Vec::new();
    for f in tree.as_array().into_iter().flatten() {
        let (Some(path), size) = (
            f.get("path").and_then(Value::as_str),
            f.get("size").and_then(Value::as_i64).unwrap_or(0),
        ) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        if !name.to_lowercase().ends_with(".gguf") || name.to_lowercase().contains("mmproj") {
            continue;
        }
        if name.rfind("-of-").is_some_and(|i| !name[..i].ends_with("00001")) {
            continue; // later shards carry tensors only
        }
        let quant = quant_of(path);
        match best.iter_mut().find(|w| w.quant == quant) {
            Some(w) if size < w.size => {
                w.path = path.to_string();
                w.size = size;
            }
            Some(_) => {}
            None => best.push(GgufWant {
                path: path.to_string(),
                size,
                quant,
            }),
        }
    }
    let rank = |q: &str| {
        GGUF_PREFERRED
            .iter()
            .position(|p| *p == q)
            .unwrap_or(GGUF_PREFERRED.len())
    };
    best.sort_by(|a, b| (rank(&a.quant), a.size, &a.path).cmp(&(rank(&b.quant), b.size, &b.path)));
    best.truncate(MAX_GGUF);
    best
}

/// Reads a GGUF header through `fetch(n)` (the first `n` bytes of the file): starts at `start` bytes and quadruples up to
/// `cap` while the metadata or the tensor infos are cut. Returns the parsed summary; a cut tensor list at the cap is kept
/// (`complete: false`), cut metadata at the cap is an error.
pub fn read_header(
    mut fetch: impl FnMut(usize) -> Result<Option<Vec<u8>>>,
    start: usize,
    cap: usize,
) -> Result<Option<Value>> {
    use crate::derive::specs::gguf;
    let mut n = start.min(cap);
    loop {
        let Some(bytes) = fetch(n)? else {
            return Ok(None);
        };
        let whole_file = bytes.len() < n;
        let parsed = gguf::parse(&bytes);
        match parsed {
            Ok(h) if h.complete || whole_file || n >= cap => return Ok(Some(gguf::summarize(&h))),
            Err(e) if whole_file || n >= cap => anyhow::bail!("{e} (read {} bytes)", bytes.len()),
            _ => n = (n * 4).min(cap),
        }
    }
}

/// The `#gguf.summary` payload: the first (preferred) file's summary, plus every read file under `files`.
pub fn gguf_payload(items: &[(GgufWant, Value)]) -> Option<Value> {
    let mut top = items.first()?.1.clone();
    let files: Vec<Value> = items
        .iter()
        .map(|(w, s)| json!({"file": w.path, "quant": w.quant, "size": w.size, "summary": s}))
        .collect();
    top.as_object_mut()?.insert("files".into(), Value::Array(files));
    Some(top)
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
    let (mut n_repos, mut n_files, mut bytes, mut missing_tree, mut n_gguf) = (0usize, 0usize, 0i64, 0usize, 0usize);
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
        let gwants = gguf_plan(&tree, &have);
        if wants.is_empty() && gwants.is_empty() {
            continue;
        }
        if a.limit.is_some_and(|l| n_repos >= l) {
            break;
        }
        n_repos += 1;
        if a.dry_run {
            let b: i64 = wants.iter().map(|w| w.size).sum::<i64>()
                + gwants.iter().map(|w| w.size.clamp(0, GGUF_START as i64)).sum::<i64>();
            let names = wants
                .iter()
                .map(|w| w.file.to_string())
                .chain(gwants.iter().map(|w| format!("gguf:{}", w.quant)))
                .collect::<Vec<_>>();
            eprintln!("{repo}: {} files, {} KB: {}", names.len(), b / 1024, names.join(" "));
            n_files += names.len();
            n_gguf += gwants.len();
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
                        let kind = if w.file == TRAIN_RESULTS {
                            "all_results.json"
                        } else {
                            w.file
                        };
                        match serde_json::from_str::<Value>(&text) {
                            Ok(v) if w.file == TRAINER => store(&tx, src, repo, kind, &thin_trainer(v))?,
                            Ok(v) => store(&tx, src, repo, kind, &v)?,
                            Err(e) => eprintln!("{repo}: {} is not JSON ({e})", w.file),
                        }
                    } else if LICENSES.contains(&w.file) {
                        store(&tx, src, repo, LICENSE_KEY, &Value::String(text))?;
                    } else {
                        store(&tx, src, repo, w.file, &Value::String(text))?;
                    }
                }
                Ok(None) => eprintln!("{repo}: {} listed in the tree but not served (gated?)", w.file),
                Err(e) => eprintln!("{repo}: {} failed: {e:#}", w.file),
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let mut read = Vec::new();
        for w in gwants {
            let url = format!("https://huggingface.co/{repo}/resolve/main/{}", w.path);
            let mut got = 0usize;
            let res = read_header(
                |n| {
                    let b = client.get_prefix(&url, n)?;
                    got += b.as_ref().map_or(0, Vec::len);
                    Ok(b)
                },
                GGUF_START,
                GGUF_CAP,
            );
            bytes += got as i64;
            match res {
                Ok(Some(s)) => {
                    n_files += 1;
                    n_gguf += 1;
                    read.push((w, s));
                }
                Ok(None) => eprintln!("{repo}: {} listed in the tree but not served (gated?)", w.path),
                Err(e) => eprintln!("{repo}: {} header failed: {e:#}", w.path),
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        if let Some(p) = gguf_payload(&read) {
            store(&tx, src, repo, GGUF_KEY, &p)?;
        }
    }
    tx.commit()?;
    eprintln!(
        "fetch-files: {n_repos} repos, {n_files} files ({n_gguf} GGUF headers), {} KB{}{}",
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

    const TINY: &[u8] = include_bytes!("../../tests/fixtures/gguf/tiny.gguf");

    #[test]
    fn quant_labels_from_file_names() {
        assert_eq!(quant_of("Qwen3-4B-Q4_K_M.gguf"), "Q4_K_M");
        assert_eq!(quant_of("a/b/model-UD-IQ2_XXS.gguf"), "IQ2_XXS");
        assert_eq!(quant_of("m-bf16.gguf"), "BF16");
        assert_eq!(quant_of("m-Q8_0-00001-of-00003.gguf"), "Q8_0");
        assert_eq!(quant_of("qwen.gguf"), "unknown");
    }

    #[test]
    fn gguf_plan_picks_one_first_shard_per_quant_preferred_first_and_capped() {
        let tree = json!([
            {"path": "m-Q2_K.gguf", "size": 10}, {"path": "m-Q4_K_M.gguf", "size": 40},
            {"path": "sub/m-Q4_K_M.gguf", "size": 30}, {"path": "m-Q8_0-00001-of-00002.gguf", "size": 50},
            {"path": "m-Q8_0-00002-of-00002.gguf", "size": 49}, {"path": "mmproj-F16.gguf", "size": 1},
            {"path": "m-F16.gguf", "size": 90}, {"path": "config.json", "size": 5}
        ]);
        let p = gguf_plan(&tree, &BTreeSet::new());
        let got: Vec<(&str, &str)> = p.iter().map(|w| (w.quant.as_str(), w.path.as_str())).collect();
        assert_eq!(
            got,
            [
                ("Q4_K_M", "sub/m-Q4_K_M.gguf"),
                ("Q8_0", "m-Q8_0-00001-of-00002.gguf"),
                ("F16", "m-F16.gguf")
            ]
        );
        assert!(gguf_plan(&tree, &["gguf.summary".to_string()].into()).is_empty());
        assert!(gguf_plan(&json!([{"path": "config.json", "size": 1}]), &BTreeSet::new()).is_empty());
    }

    #[test]
    fn header_read_grows_until_the_metadata_fits() {
        let mut asked = Vec::new();
        let s = read_header(
            |n| {
                asked.push(n);
                Ok(Some(TINY[..n.min(TINY.len())].to_vec()))
            },
            50,
            4096,
        )
        .unwrap_or_default()
        .unwrap_or_default();
        assert_eq!(asked, [50, 200, 800]);
        assert_eq!(s["architecture"], "llama");
        assert_eq!(s["tensor_types"], json!({"Q4_K": 1, "Q6_K": 1}));
        assert_eq!(s["complete"], true);
        // cut metadata at the cap is an error; a missing file is None
        assert!(read_header(|n| Ok(Some(TINY[..n.min(40)].to_vec())), 50, 50).is_err());
        assert_eq!(read_header(|_| Ok(None), 50, 50).unwrap_or(Some(json!(0))), None);
    }

    #[test]
    fn payload_has_top_level_summary_and_file_list() {
        let w = |p: &str, q: &str| GgufWant {
            path: p.into(),
            size: 7,
            quant: q.into(),
        };
        let items = vec![
            (w("a-Q4_K_M.gguf", "Q4_K_M"), json!({"architecture": "llama"})),
            (w("b-Q8_0.gguf", "Q8_0"), json!({"architecture": "llama"})),
        ];
        let p = gguf_payload(&items).unwrap_or_default();
        assert_eq!(p["architecture"], "llama");
        assert_eq!(p["files"][1]["quant"], "Q8_0");
        assert!(gguf_payload(&[]).is_none());
    }
}
