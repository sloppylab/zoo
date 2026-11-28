//! `zoo paper extract`: `parsed/doc.json` -> `extract/<pass>.<ver>.json`, one file per independent pass (ideas, specs,
//! data, evals). Each pass reads only the chunks its role/kind selection names, splits them into requests under a
//! character budget, and is skipped when its file already exists for the same input sha (a hash of exactly what the
//! pass would send) and version. Model: `deepseek-v4.1-flash` via OpenCode Go only. Every item carries an anchor and a
//! verbatim quote, checked mechanically (`verify`). Deterministic rules run first (`rules`). No DB writes: loading the
//! files is `zoo paper load`'s job. Design: docs/PAPERS.md "Extraction passes".

mod batch;
mod pass;
mod rules;
mod verify;

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::latex::{Chunk, Doc};
use super::{Library, normalize_id};
use crate::http;
pub use pass::{ALL as ALL_PASSES, Pass};
use verify::Stats;

const MODEL: &str = "deepseek-v4.1-flash";
const ENDPOINT: &str = "https://opencode.ai/zen/go/v1/chat/completions";
const TIMEOUT: Duration = Duration::from_secs(900);
/// Flash spends most of its output on reasoning (11k of 14k on the pilot), so the cap must leave room for the JSON.
const MAX_TOKENS: u64 = 48000;

/// What a run may do.
#[derive(Clone, Copy, Default)]
pub struct Mode {
    /// Print what each pass would send and stop.
    pub dry_run: bool,
    /// Run the deterministic rules only; the file is marked incomplete so a later LLM run still fills it.
    pub rules_only: bool,
}

fn sha_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn request_body(system: &str, user: &str, json_mode: bool) -> String {
    let mut body = json!({
        "model": MODEL,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "temperature": 0,
        "max_tokens": MAX_TOKENS,
        "stream": false,
    });
    if json_mode {
        body["response_format"] = json!({"type": "json_object"});
    }
    body.to_string()
}

/// The first JSON object in `text`; tolerates a ```json fence and prose around it.
fn parse_reply(text: &str) -> Result<Value> {
    let start = text.find('{').context("no JSON object in the reply")?;
    let v = serde_json::Deserializer::from_str(&text[start..])
        .into_iter::<Value>()
        .next()
        .context("empty reply")?
        .context("reply is not valid JSON")?;
    if !v.is_object() {
        bail!("reply is not a JSON object");
    }
    Ok(v)
}

/// OpenCode Go key: `$OPENCODE_GO_API_KEY`, else `secrets/env` next to the database. Never printed.
fn api_key(db_path: &Path) -> Result<String> {
    if let Ok(k) = std::env::var("OPENCODE_GO_API_KEY")
        && !k.is_empty()
    {
        return Ok(k);
    }
    let file = db_path.parent().unwrap_or(Path::new("")).join("secrets/env");
    let text =
        std::fs::read_to_string(&file).with_context(|| format!("read {} (no OPENCODE_GO_API_KEY)", file.display()))?;
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("OPENCODE_GO_API_KEY="))
        .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
        .find(|v| !v.is_empty())
        .ok_or_else(|| anyhow!("OPENCODE_GO_API_KEY missing in {}", file.display()))
}

/// A random-looking UUID for the `x-opencode-session` header (v4 layout, bits taken from a hash of time, pid, id).
fn session_id(seed: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let h = Sha256::digest(format!("{nanos}{}{seed}", std::process::id()));
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let x: String = b.iter().map(|v| format!("{v:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &x[..8], &x[8..12], &x[12..16], &x[16..20], &x[20..])
}

/// One chat completion: (assistant text, usage object, other top-level metadata).
fn chat(client: &http::Client, key: &str, session: &str, system: &str, user: &str) -> Result<(String, Value, Value)> {
    let auth = format!("Bearer {key}");
    let headers = [("authorization", auth.as_str()), ("x-opencode-session", session)];
    let raw = match client.post_json(ENDPOINT, &headers, &request_body(system, user, true), TIMEOUT) {
        Ok(r) => r,
        // json mode refused by the endpoint: ask again without it and parse the first object.
        Err(e) if format!("{e:#}").contains("400") => {
            client.post_json(ENDPOINT, &headers, &request_body(system, user, false), TIMEOUT)?
        }
        Err(e) => return Err(e),
    };
    let v: Value = serde_json::from_str(&raw).context("response is not JSON")?;
    let content = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .with_context(|| format!("response has no choices[0].message.content (usage {})", v["usage"]))?
        .to_string();
    if content.trim().is_empty() {
        bail!(
            "empty reply, finish_reason {}, usage {}",
            v.pointer("/choices/0/finish_reason").unwrap_or(&Value::Null),
            v["usage"]
        );
    }
    let usage = v.get("usage").cloned().unwrap_or(Value::Null);
    let mut meta = Map::new();
    for k in ["id", "model", "opencode", "allowance"] {
        if let Some(x) = v.get(k) {
            meta.insert(k.into(), x.clone());
        }
    }
    Ok((content, usage, Value::Object(meta)))
}

fn tokens(usage: &Value, key: &str) -> u64 {
    usage.get(key).and_then(Value::as_u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------------------------
// planning

/// What one pass sends for one paper.
struct Plan<'a> {
    selected: usize,
    rules: Vec<Value>,
    covered: usize,
    requests: Vec<Vec<batch::Block<'a>>>,
    /// Prompt line listing the facts the rules already found (specs only), or "".
    known_line: String,
    input_sha: String,
}

fn fmt_value(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

fn plan<'a>(doc: &'a Doc, pass: Pass, known: &HashSet<String>) -> Result<Plan<'a>> {
    if doc
        .chunks
        .iter()
        .any(|c| c.role.is_none() && c.kind != super::latex::ChunkKind::Abstract)
    {
        bail!(
            "doc.json has no section roles (parser {}): run `zoo paper parse`",
            doc.version
        );
    }
    let selected: Vec<&Chunk> = doc.chunks.iter().filter(|c| pass.selects(c)).collect();
    let (mut rules, mut covered) = (Vec::new(), HashSet::new());
    if pass == Pass::Specs {
        let r = rules::specs(&selected, known);
        rules = r.facts;
        covered = r.covered;
    }
    let sent: Vec<&Chunk> = selected
        .iter()
        .copied()
        .filter(|c| !covered.contains(&c.anchor))
        .collect();
    let blocks: Vec<batch::Block> = sent
        .iter()
        .flat_map(|c| batch::blocks_of(c, batch::BUDGET_CHARS))
        .collect();
    let requests = batch::requests(blocks, batch::BUDGET_CHARS);
    let known_line = if rules.is_empty() {
        String::new()
    } else {
        let items: Vec<String> = rules
            .iter()
            .map(|f| {
                format!(
                    "{} {}={}",
                    f["model"].as_str().unwrap_or(""),
                    f["key"].as_str().unwrap_or(""),
                    fmt_value(&f["value"])
                )
            })
            .collect();
        format!(
            "\nAlready extracted by rules (do not repeat these; tables with a hyperparameter layout were removed): {}\n",
            items.join("; ")
        )
    };
    let mut h = format!("{}|{}\n", pass.name(), known_line);
    for r in &requests {
        for b in r {
            h.push_str(&b.text);
            h.push('\n');
        }
    }
    Ok(Plan {
        selected: selected.len(),
        rules,
        covered: covered.len(),
        requests,
        known_line,
        input_sha: sha_hex(&h),
    })
}

fn read_doc(lib: &Library, id: &str) -> Result<Doc> {
    let doc_path = lib.dir(id).join("parsed/doc.json");
    serde_json::from_str(&std::fs::read_to_string(&doc_path).with_context(|| format!("read {}", doc_path.display()))?)
        .with_context(|| format!("parse {}", doc_path.display()))
}

/// `extract/<pass>.<ver>.json` already holds this input (and, unless rules-only, a finished LLM run).
fn already_done(path: &Path, input_sha: &str, need_llm: bool) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|v| {
            v.get("input_sha").and_then(Value::as_str) == Some(input_sha)
                && (!need_llm || v.get("complete").and_then(Value::as_bool) == Some(true))
        })
}

fn unique_chunks<'a>(blocks: &[batch::Block<'a>]) -> Vec<&'a Chunk> {
    let mut v: Vec<&Chunk> = Vec::new();
    for b in blocks {
        if !v.iter().any(|c| c.anchor == b.chunk.anchor) {
            v.push(b.chunk);
        }
    }
    v
}

/// Known spec keys: `param_definitions` of the database, else none (the prompt then lists only the extra keys).
fn param_keys(db_path: &Path) -> Vec<String> {
    let Ok(conn) = crate::db::open_ro(db_path) else {
        return Vec::new();
    };
    let Ok(mut st) = conn.prepare("select key from param_definitions order by section, key") else {
        return Vec::new();
    };
    st.query_map([], |r| r.get::<_, String>(0))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

struct Ctx {
    client: http::Client,
    key: Option<String>,
    keys: Vec<String>,
    known: HashSet<String>,
    mode: Mode,
}

/// Result of one (paper, pass).
enum Outcome {
    Skipped,
    Dry {
        requests: usize,
        chars: usize,
        rules: usize,
        covered: usize,
        selected: usize,
    },
    Done(Box<Value>),
}

fn run_one(ctx: &Ctx, lib: &Library, id: &str, pass: Pass) -> Result<Outcome> {
    let dir = lib.dir(id);
    let doc = read_doc(lib, id)?;
    let ver = pass.version(MODEL);
    let out_path = dir.join("extract").join(format!("{}.{ver}.json", pass.name()));
    let p = plan(&doc, pass, &ctx.known).with_context(|| format!("{id} [{}]", pass.name()))?;
    if ctx.mode.dry_run {
        return Ok(Outcome::Dry {
            requests: p.requests.len(),
            chars: p.requests.iter().flatten().map(|b| b.text.len()).sum(),
            rules: p.rules.len(),
            covered: p.covered,
            selected: p.selected,
        });
    }
    if already_done(&out_path, &p.input_sha, !ctx.mode.rules_only) {
        return Ok(Outcome::Skipped);
    }
    let key = ctx.keys.clone();
    let system = pass.system(&key);
    let title = doc.title.as_deref().unwrap_or(id);
    let mut arrays: Map<String, Value> = pass.arrays().iter().map(|k| ((*k).to_string(), json!([]))).collect();
    let (mut st, mut reqs, mut errors) = (Stats::default(), Vec::new(), Vec::new());
    let (mut tin, mut tout, mut cost) = (0u64, 0u64, 0.0f64);
    if pass == Pass::Specs {
        arrays.insert("facts".into(), Value::Array(p.rules.clone()));
        st.items += p.rules.len();
        st.verified += p.rules.iter().filter(|f| f["verified"] == true).count();
    }
    if !ctx.mode.rules_only {
        let api = ctx.key.as_deref().context("no API key")?;
        let n = p.requests.len();
        for (i, blocks) in p.requests.iter().enumerate() {
            let mut user = batch::user_message(title, i + 1, n, blocks);
            user.push_str(&p.known_line);
            let session = session_id(id);
            match chat(&ctx.client, api, &session, &system, &user) {
                Ok((content, usage, meta)) => {
                    let mut reply = match parse_reply(&content) {
                        Ok(r) => r,
                        Err(e) => {
                            errors.push(format!("request {}: {e:#}", i + 1));
                            continue;
                        }
                    };
                    st.add(verify::verify(&mut reply, pass.arrays(), &unique_chunks(blocks)));
                    for k in pass.arrays() {
                        if let (Some(Value::Array(dst)), Some(Value::Array(src))) = (arrays.get_mut(*k), reply.get(*k))
                        {
                            for item in src {
                                if !is_rule_duplicate(item, &p.rules) {
                                    dst.push(item.clone());
                                }
                            }
                        }
                    }
                    tin += tokens(&usage, "prompt_tokens");
                    tout += tokens(&usage, "completion_tokens");
                    cost += usage
                        .pointer("/opencode/list_cost")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0);
                    reqs.push(json!({
                        "chunks": unique_chunks(blocks).len(),
                        "chars": blocks.iter().map(|b| b.text.len()).sum::<usize>(),
                        "session": session, "usage": usage, "response_meta": meta,
                    }));
                }
                Err(e) => errors.push(format!("request {}: {e:#}", i + 1)),
            }
        }
    }
    let complete = !ctx.mode.rules_only && errors.is_empty();
    let mut out = json!({
        "paper": id,
        "pass": pass.name(),
        "version": ver,
        "model": MODEL,
        "input_sha": p.input_sha,
        "doc_input_sha": doc.input_sha,
        "doc_version": doc.version,
        "complete": complete,
        "run_at_unix": SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        "chunks_selected": p.selected,
        "tables_covered_by_rules": p.covered,
        "requests": reqs,
        "request_count": p.requests.len(),
        "errors": errors,
        "usage": {"prompt_tokens": tin, "completion_tokens": tout, "list_cost": cost},
        "stats": {"items": st.items, "verified": st.verified, "anchor_fixed": st.fixed, "rule_items": p.rules.len()},
    });
    for (k, v) in arrays {
        out[k] = v;
    }
    std::fs::create_dir_all(out_path.parent().unwrap_or(&dir))?;
    std::fs::write(&out_path, serde_json::to_string_pretty(&out)? + "\n")
        .with_context(|| format!("write {}", out_path.display()))?;
    Ok(Outcome::Done(Box::new(out)))
}

/// An LLM spec fact the rules already found (same key and value at the same anchor).
fn is_rule_duplicate(item: &Value, rules: &[Value]) -> bool {
    item.get("key").is_some()
        && rules.iter().any(|r| {
            r["key"] == item["key"]
                && r["anchor"] == item["anchor"]
                && fmt_value(&r["value"]) == fmt_value(&item["value"])
        })
}

#[allow(clippy::print_stdout)]
pub fn run(
    db_path: &Path,
    lib: &Library,
    ids: &[String],
    limit: Option<usize>,
    passes: &[Pass],
    mode: Mode,
) -> Result<()> {
    let ids: Vec<String> = if ids.is_empty() {
        lib.ids()?
            .into_iter()
            .filter(|i| lib.dir(i).join("parsed/doc.json").exists())
            .collect()
    } else {
        ids.iter()
            .map(|i| normalize_id(i).ok_or_else(|| anyhow!("not an arXiv id: {i}")))
            .collect::<Result<_>>()?
    };
    let keys = param_keys(db_path);
    let mut all_keys = keys.clone();
    all_keys.extend(rules::EXTRA_KEYS.iter().map(|s| (*s).to_string()));
    let key = if mode.dry_run || mode.rules_only {
        None
    } else {
        Some(api_key(db_path)?)
    };
    let ctx = Ctx {
        client: http::Client::new(),
        key,
        known: keys.iter().cloned().collect(),
        keys: all_keys,
        mode,
    };
    let (mut done, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    let (mut tin, mut tout, mut cost) = (0u64, 0u64, 0.0f64);
    let (mut dry_req, mut dry_chars) = (0usize, 0usize);
    for id in &ids {
        if limit.is_some_and(|n| done >= n) {
            break;
        }
        for &pass in passes {
            match run_one(&ctx, lib, id, pass) {
                Ok(Outcome::Skipped) => skipped += 1,
                Ok(Outcome::Dry {
                    requests,
                    chars,
                    rules,
                    covered,
                    selected,
                }) => {
                    dry_req += requests;
                    dry_chars += chars;
                    println!(
                        "{id} [{}]: {selected} chunks selected, {requests} requests, {chars} chars (~{} tokens in), {rules} rule facts, {covered} tables covered by rules",
                        pass.name(),
                        chars * 2 / 7
                    );
                }
                Ok(Outcome::Done(o)) => {
                    done += 1;
                    let u = &o["usage"];
                    let (i, ou, c) = (
                        tokens(u, "prompt_tokens"),
                        tokens(u, "completion_tokens"),
                        u["list_cost"].as_f64().unwrap_or(0.0),
                    );
                    tin += i;
                    tout += ou;
                    cost += c;
                    let n: usize = pass.arrays().iter().map(|k| o[*k].as_array().map_or(0, Vec::len)).sum();
                    println!(
                        "{id} [{}]: {n} items ({} from rules); quotes verified {}/{} ({} anchors fixed); {} requests, {} errors; tokens {i} in / {ou} out; list cost ${c:.4}{}",
                        pass.name(),
                        o["stats"]["rule_items"],
                        o["stats"]["verified"],
                        o["stats"]["items"],
                        o["stats"]["anchor_fixed"],
                        o["request_count"],
                        o["errors"].as_array().map_or(0, Vec::len),
                        if o["complete"] == true { "" } else { " (incomplete)" },
                    );
                    for e in o["errors"].as_array().into_iter().flatten() {
                        eprintln!("{id} [{}]: {e}", pass.name());
                    }
                }
                Err(e) => {
                    failed += 1;
                    eprintln!("{id} [{}]: {e:#}", pass.name());
                }
            }
        }
    }
    if mode.dry_run {
        println!(
            "extract (dry run): {dry_req} requests, {dry_chars} chars (~{} tokens in); nothing sent",
            dry_chars * 2 / 7
        );
    } else {
        println!(
            "extract: {done} written, {skipped} up to date, {failed} failed; tokens {tin} in / {tout} out; list cost ${cost:.4}"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::latex::ChunkKind;

    fn chunk(anchor: &str, kind: ChunkKind, section: Option<&str>, role: &str, text: &str) -> Chunk {
        let mut c = Chunk::new(anchor, kind, section.map(Into::into), text.into());
        c.role = Some(role.into());
        c
    }

    fn doc() -> Doc {
        Doc {
            version: "latex-3".into(),
            input_sha: "abc".into(),
            main_tex: "main.tex".into(),
            title: Some("SWE-CoWork".into()),
            abstract_text: None,
            chunks: vec![
                chunk(
                    "abstract",
                    ChunkKind::Abstract,
                    None,
                    "abstract",
                    "We introduce SWE-CoWork, a benchmark.",
                ),
                chunk(
                    "s1p1",
                    ChunkKind::Para,
                    Some("1 Introduction"),
                    "intro",
                    "Agents join a team with a brief handoff.",
                ),
                chunk(
                    "s2p1",
                    ChunkKind::Para,
                    Some("2 Related Work"),
                    "related",
                    "Prior work like SWE-bench is static.",
                ),
                chunk(
                    "T1",
                    ChunkKind::Caption,
                    Some("3 Setup"),
                    "training",
                    "Spearman rho is 0.94 for 11 models.",
                ),
            ],
            bib: vec![],
            cites: vec![],
            urls: vec![],
        }
    }

    const REPLY: &str = r#"Here you go:
```json
{"ideas":[{"slug":"swe-cowork-benchmark","name":"SWE-CoWork","area":"eval","kind":"protocol","role":"proposes",
 "centrality":"core","parent":"","builds_on":[],"anchor":"s1p1","quote":"Agents join a team with a brief  handoff"},
 {"slug":"misplaced","name":"X","area":"eval","kind":"method","role":"uses","centrality":"supporting","parent":"",
 "builds_on":[],"anchor":"s1p1","quote":"Prior work like SWE-bench is static."}],
"findings":[{"slug":"f1","claim":"c","idea_slug":"","effect":"correlates","causal":false,"metric":"rho","value":0.94,
 "unit":"","conditions":{},"provisional":false,"anchor":"T1","quote":"rho is 0.99"}],
"entities":[]}
```
Done."#;

    #[test]
    fn plan_sends_only_the_chunks_of_the_pass_roles_and_hashes_them() -> Result<()> {
        let d = doc();
        let known = HashSet::new();
        let p = plan(&d, Pass::Ideas, &known)?;
        let anchors: Vec<&str> = p.requests.iter().flatten().map(|b| b.chunk.anchor.as_str()).collect();
        assert_eq!(anchors, ["abstract", "s1p1"]);
        assert_eq!(p.selected, 2);
        // the hash covers what is sent and nothing else: other chunks changing does not change it
        let mut d2 = doc();
        d2.chunks[2].text = "Changed related work.".into();
        assert_eq!(plan(&d2, Pass::Ideas, &known)?.input_sha, p.input_sha);
        d2.chunks[1].text = "Changed intro.".into();
        assert_ne!(plan(&d2, Pass::Ideas, &known)?.input_sha, p.input_sha);
        // other passes read other chunks
        let t: Vec<&str> = plan(&d, Pass::Specs, &known)?
            .requests
            .iter()
            .flatten()
            .map(|b| b.chunk.anchor.as_str())
            .collect();
        assert_eq!(t, ["abstract", "s1p1", "T1"]);
        assert!(plan(&d, Pass::Evals, &known)?.requests.is_empty());
        Ok(())
    }

    #[test]
    fn docs_without_roles_ask_for_a_reparse() {
        let mut d = doc();
        d.chunks[1].role = None;
        assert!(plan(&d, Pass::Ideas, &HashSet::new()).is_err());
    }

    #[test]
    fn parses_fenced_json_and_bare_json_and_rejects_prose() -> Result<()> {
        let v = parse_reply(REPLY)?;
        assert_eq!(v["ideas"].as_array().map(Vec::len), Some(2));
        let bare = parse_reply(r#"{"ideas":[],"findings":[],"entities":[]} trailing"#)?;
        assert!(bare["ideas"].is_array());
        assert!(parse_reply("sorry, no").is_err());
        assert!(parse_reply("{broken").is_err());
        Ok(())
    }

    #[test]
    fn verification_accepts_exact_fixes_wrong_anchors_and_rejects_invented_quotes() -> Result<()> {
        let d = doc();
        let all: Vec<&Chunk> = d.chunks.iter().collect();
        let mut v = parse_reply(REPLY)?;
        let st = verify::verify(&mut v, Pass::Ideas.arrays(), &all);
        assert_eq!(
            st,
            Stats {
                items: 3,
                verified: 2,
                fixed: 1
            }
        );
        assert_eq!(v["ideas"][0]["verified"], true);
        assert!(v["ideas"][0].get("anchor_fixed").is_none());
        assert_eq!(v["ideas"][1]["anchor"], "s2p1");
        assert_eq!(v["ideas"][1]["anchor_fixed"], "s1p1");
        assert_eq!(v["findings"][0]["verified"], false);
        let mut b = json!({"ideas":[{"anchor":"[s1p1]","quote":"brief handoff"}]});
        assert_eq!(
            verify::verify(&mut b, &["ideas"], &all),
            Stats {
                items: 1,
                verified: 1,
                fixed: 0
            }
        );
        assert_eq!(b["ideas"][0]["anchor"], "s1p1");
        Ok(())
    }

    #[test]
    fn table_quotes_must_sit_in_one_row() {
        use crate::papers::latex::Table;
        use crate::papers::latex::table::Cell;
        let cell = |t: &str| Cell {
            text: t.into(),
            ..Cell::default()
        };
        let t = Table {
            columns: vec!["M".into(), "S".into()],
            header: vec![vec![cell("Model"), cell("Score")]],
            rows: vec![vec![cell("A"), cell("1.5")], vec![cell("B"), cell("2.5")]],
        };
        let mut c = Chunk::new("T1", ChunkKind::Table, None, format!("Cap.\n{}", t.render()));
        c.caption = Some("Cap.".into());
        c.table = Some(t);
        assert!(verify::chunk_has_quote(&c, "A | 1.5"));
        assert!(verify::chunk_has_quote(&c, "Cap."));
        assert!(!verify::chunk_has_quote(&c, "A | 1.5 B | 2.5"));
        assert!(!verify::chunk_has_quote(&c, "1.5\nB"));
    }

    #[test]
    fn rule_duplicates_are_dropped_from_llm_output() {
        let rules = vec![json!({"key":"training_tokens","anchor":"s1p1","value":36000000000000_i64})];
        assert!(is_rule_duplicate(
            &json!({"key":"training_tokens","anchor":"s1p1","value":36000000000000_i64}),
            &rules
        ));
        assert!(!is_rule_duplicate(
            &json!({"key":"languages","anchor":"s1p1","value":3}),
            &rules
        ));
        assert!(!is_rule_duplicate(&json!({"dataset":"x"}), &rules));
    }

    #[test]
    fn skips_only_when_input_sha_matches_and_the_llm_part_is_complete() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = tmp.path().join("specs.json");
        assert!(!already_done(&p, "abc", true));
        std::fs::write(&p, r#"{"input_sha":"abc","complete":false}"#)?;
        assert!(already_done(&p, "abc", false));
        assert!(!already_done(&p, "abc", true));
        std::fs::write(&p, r#"{"input_sha":"abc","complete":true}"#)?;
        assert!(already_done(&p, "abc", true));
        assert!(!already_done(&p, "other", true));
        Ok(())
    }

    #[test]
    fn session_ids_look_like_uuids_and_differ() {
        let (a, b) = (session_id("x"), session_id("y"));
        assert_eq!(a.len(), 36);
        assert_eq!(a.matches('-').count(), 4);
        assert_eq!(&a[14..15], "4");
        assert_ne!(a, b);
    }

    #[test]
    fn key_comes_from_secrets_env_next_to_the_db_without_quotes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        std::fs::create_dir(tmp.path().join("secrets"))?;
        std::fs::write(
            tmp.path().join("secrets/env"),
            "HF_TOKEN=a\nOPENCODE_GO_API_KEY=\"k123\"\n",
        )?;
        if std::env::var_os("OPENCODE_GO_API_KEY").is_none() {
            assert_eq!(api_key(&tmp.path().join("registry.db"))?, "k123");
        }
        Ok(())
    }
}
