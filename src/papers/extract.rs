//! `zoo paper extract`: `parsed/doc.json` -> `extract/ideas.<ver>.json`, one LLM request per paper, run once per
//! (doc input sha, version). Model: `deepseek-v4.1-flash` via OpenCode Go only. Every item carries an anchor and a
//! verbatim quote, checked mechanically against the chunk text (`latex::verify_quote`). No DB: loading the file is
//! `zoo paper load`'s job. Design: docs/PAPERS.md phase 2.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::latex::{self, Chunk, ChunkKind, Doc};
use super::{Library, normalize_id};
use crate::http;

const MODEL: &str = "deepseek-v4.1-flash";
const ENDPOINT: &str = "https://opencode.ai/zen/go/v1/chat/completions";
const TIMEOUT: Duration = Duration::from_secs(900);
/// Flash spends most of its output on reasoning (11k of 14k on the pilot), so the cap must leave room for the JSON.
const MAX_TOKENS: u64 = 48000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub enum Scope {
    /// Abstract and section 1 (introduction) only.
    Abstract,
    /// Every chunk.
    Full,
}

impl Scope {
    fn as_str(self) -> &'static str {
        match self {
            Scope::Abstract => "abstract",
            Scope::Full => "full",
        }
    }
}

const SYSTEM: &str = r#"You extract reusable research ideas, measured findings and named entities from one scientific paper. The paper is given as lines "[anchor] text". Answer with ONE JSON object and nothing else:

{"ideas":[{"slug","name","area","kind","role","centrality","parent","builds_on":[{"name","arxiv_id"}],"anchor","quote"}],
 "findings":[{"slug","claim","idea_slug","effect","causal","metric","value","unit","conditions":{},"provisional","anchor","quote"}],
 "entities":[{"name","kind","role","anchor","quote"}]}

Fields:
- ideas.slug: lowercase-kebab, stable and specific (swe-cowork-benchmark, digital-employee-simulator). ideas.name: how the paper names it.
- ideas.area: arch | data | training | inference | eval | agents | alignment | theory.
- ideas.kind: method | design | metric | protocol | framing.
- ideas.role: proposes (the paper introduces it) | uses (it relies on someone else's) | improves (a better version of an existing one) | refutes (the paper argues it is wrong).
- ideas.centrality: core (the paper is about it) | supporting | background.
- ideas.parent: free text, the broader family the idea belongs to (for example "user simulators"), or "" if none.
- ideas.builds_on: prior work it extends or contrasts with: name, and arxiv_id if the paper gives or you are sure of one (else omit it).
- findings: one measured, checkable result. effect: improves | hurts | none | correlates (relative to idea_slug, "" if no idea). causal: true only for a controlled comparison, false for correlations. metric, value (number), unit, conditions (object: models, settings, n). provisional: true if the paper marks the number as provisional or preliminary.
- entities: models, datasets, benchmarks and code repos the paper names. kind: model | dataset | benchmark | code_repo. role: evaluates (a model under test) | uses_as_judge | uses_as_simulator | baseline | introduces | trains_on.
- anchor: the bracketed anchor of the line the evidence is in. quote: a verbatim excerpt of at most 30 words copied exactly from that line (same characters, no ellipsis, no paraphrase).

Rules:
- An idea is a NAMED THING another paper could reuse or compare against (a method, benchmark design, metric, protocol, framing). A topic, a field, a result or a generic technique name is not an idea. Prefer few strong ideas (3 to 10) over many weak ones; most should be role proposes.
- Findings state numbers or relations the text measured; copy numbers exactly as written. Do not invent values.
- List every model, dataset and benchmark the paper names with a role, including each model under evaluation, the simulator and the judge.
- Use only information present in the given lines. Output valid JSON only."#;

const USER_HEAD: &str = "Paper:";

/// Version tag of the output file: model plus a short sha of everything that shapes the request except the paper.
pub fn version(model: &str, scope: Scope) -> String {
    let h = Sha256::digest(format!("{SYSTEM}\n{USER_HEAD}\n{}", scope.as_str()));
    let short: String = h.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{model}.{}.{short}", scope.as_str())
}

/// Chunks the scope asks for: the abstract and section 1 for `Abstract`, all for `Full`.
fn select_chunks(doc: &Doc, scope: Scope) -> Vec<&Chunk> {
    doc.chunks
        .iter()
        .filter(|c| match scope {
            Scope::Full => true,
            Scope::Abstract => {
                c.kind == ChunkKind::Abstract
                    || c.section
                        .as_deref()
                        .and_then(|s| s.split(|ch: char| ch == '.' || ch.is_whitespace()).next())
                        == Some("1")
            }
        })
        .collect()
}

fn build_user(title: &str, chunks: &[&Chunk]) -> String {
    let mut s = format!("{USER_HEAD} {title}\n\n");
    let mut section: Option<&str> = None;
    for c in chunks {
        if c.section.as_deref() != section {
            section = c.section.as_deref();
            if let Some(sec) = section {
                s.push_str(&format!("\n## {sec}\n"));
            }
        }
        s.push_str(&format!("[{}] {}\n", c.anchor, c.text.replace('\n', " ")));
    }
    s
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

#[derive(Default, Debug, PartialEq)]
struct Stats {
    items: usize,
    verified: usize,
    fixed: usize,
}

/// Checks every idea, finding and entity: quote in the chunk of its anchor, else in any sent chunk (the anchor is then
/// corrected and the original kept as `anchor_fixed`). Sets `verified` on each item.
fn verify(reply: &mut Value, chunks: &[&Chunk]) -> Stats {
    let mut st = Stats::default();
    for key in ["ideas", "findings", "entities"] {
        let Some(items) = reply.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for it in items {
            let Some(obj) = it.as_object_mut() else { continue };
            st.items += 1;
            // The prompt shows anchors as "[s1p1]"; models sometimes echo the brackets.
            let anchor = obj
                .get("anchor")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .trim_matches(['[', ']'])
                .to_string();
            obj.insert("anchor".into(), json!(anchor));
            let quote = obj.get("quote").and_then(Value::as_str).unwrap_or("").to_string();
            let at_anchor = chunks
                .iter()
                .find(|c| c.anchor == anchor)
                .is_some_and(|c| latex::verify_quote(&c.text, &quote));
            let ok = if at_anchor {
                true
            } else if let Some(c) = chunks.iter().find(|c| latex::verify_quote(&c.text, &quote)) {
                obj.insert("anchor_fixed".into(), json!(anchor));
                obj.insert("anchor".into(), json!(c.anchor));
                st.fixed += 1;
                true
            } else {
                false
            };
            obj.insert("verified".into(), json!(ok));
            st.verified += usize::from(ok);
        }
    }
    st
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

/// Assembles the output file from a model reply.
#[allow(clippy::too_many_arguments)] // plain data assembly
fn build_output(
    doc: &Doc,
    id: &str,
    scope: Scope,
    ver: &str,
    sent: &[&Chunk],
    reply: Value,
    usage: Value,
    meta: Value,
    session: &str,
) -> (Value, Stats) {
    let mut reply = reply;
    let st = verify(&mut reply, sent);
    let pick = |k: &str| reply.get(k).cloned().unwrap_or_else(|| json!([]));
    let out = json!({
        "paper": id,
        "version": ver,
        "model": MODEL,
        "scope": scope.as_str(),
        "input_sha": doc.input_sha,
        "doc_version": doc.version,
        "run_at_unix": SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        "session": session,
        "chunks_sent": sent.len(),
        "usage": usage,
        "response_meta": meta,
        "stats": {"items": st.items, "verified": st.verified, "anchor_fixed": st.fixed},
        "ideas": pick("ideas"),
        "findings": pick("findings"),
        "entities": pick("entities"),
    });
    (out, st)
}

fn already_done(path: &Path, input_sha: &str) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|v| v.get("input_sha").and_then(Value::as_str) == Some(input_sha))
}

fn extract_one(client: &http::Client, key: &str, lib: &Library, id: &str, scope: Scope) -> Result<Option<Value>> {
    let dir = lib.dir(id);
    let doc_path = dir.join("parsed/doc.json");
    let doc: Doc = serde_json::from_str(
        &std::fs::read_to_string(&doc_path).with_context(|| format!("read {}", doc_path.display()))?,
    )
    .with_context(|| format!("parse {}", doc_path.display()))?;
    let ver = version(MODEL, scope);
    let out_path = dir.join("extract").join(format!("ideas.{ver}.json"));
    if already_done(&out_path, &doc.input_sha) {
        return Ok(None);
    }
    let chunks = select_chunks(&doc, scope);
    if chunks.is_empty() {
        bail!("no chunks for scope {}", scope.as_str());
    }
    let user = build_user(doc.title.as_deref().unwrap_or(id), &chunks);
    let session = session_id(id);
    let (content, usage, meta) = chat(client, key, &session, SYSTEM, &user).with_context(|| format!("extract {id}"))?;
    let reply = parse_reply(&content).with_context(|| {
        format!(
            "extract {id}: reply starts {:?}",
            content.chars().take(120).collect::<String>()
        )
    })?;
    let (out, _) = build_output(&doc, id, scope, &ver, &chunks, reply, usage, meta, &session);
    std::fs::create_dir_all(out_path.parent().unwrap_or(&dir))?;
    std::fs::write(&out_path, serde_json::to_string_pretty(&out)? + "\n")
        .with_context(|| format!("write {}", out_path.display()))?;
    Ok(Some(out))
}

#[allow(clippy::print_stdout)]
pub fn run(db_path: &Path, lib: &Library, ids: &[String], limit: Option<usize>, scope: Scope) -> Result<()> {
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
    let key = api_key(db_path)?;
    let client = http::Client::new();
    let (mut done, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    let (mut tin, mut tout, mut cost) = (0u64, 0u64, 0.0f64);
    for id in &ids {
        if limit.is_some_and(|n| done >= n) {
            break;
        }
        match extract_one(&client, &key, lib, id, scope) {
            Ok(None) => skipped += 1,
            Ok(Some(o)) => {
                done += 1;
                let u = &o["usage"];
                let c = u.pointer("/opencode/list_cost").and_then(Value::as_f64).unwrap_or(0.0);
                let (i, ou) = (tokens(u, "prompt_tokens"), tokens(u, "completion_tokens"));
                tin += i;
                tout += ou;
                cost += c;
                println!(
                    "{id} [{}]: {} ideas, {} findings, {} entities; quotes verified {}/{} ({} anchors fixed); tokens {i} in / {ou} out; list cost ${c:.4}",
                    scope.as_str(),
                    o["ideas"].as_array().map_or(0, Vec::len),
                    o["findings"].as_array().map_or(0, Vec::len),
                    o["entities"].as_array().map_or(0, Vec::len),
                    o["stats"]["verified"],
                    o["stats"]["items"],
                    o["stats"]["anchor_fixed"],
                );
                if let Some(m) = o["response_meta"]
                    .as_object()
                    .filter(|m| m.contains_key("opencode") || m.contains_key("allowance"))
                {
                    println!("  allowance/meta: {}", Value::Object(m.clone()));
                }
                if let Some(extra) = u.get("opencode") {
                    println!("  usage.opencode: {extra}");
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("{id}: {e:#}");
            }
        }
    }
    println!(
        "extract: {done} extracted, {skipped} up to date, {failed} failed; tokens {tin} in / {tout} out; list cost ${cost:.4}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(anchor: &str, kind: ChunkKind, section: Option<&str>, text: &str) -> Chunk {
        Chunk {
            anchor: anchor.into(),
            kind,
            section: section.map(Into::into),
            text: text.into(),
        }
    }

    fn doc() -> Doc {
        Doc {
            version: "latex-1".into(),
            input_sha: "abc".into(),
            main_tex: "main.tex".into(),
            title: Some("SWE-CoWork".into()),
            abstract_text: None,
            chunks: vec![
                chunk(
                    "abstract",
                    ChunkKind::Abstract,
                    None,
                    "We introduce SWE-CoWork, a benchmark.",
                ),
                chunk(
                    "s1p1",
                    ChunkKind::Para,
                    Some("1 Introduction"),
                    "Agents join a team with a brief handoff.",
                ),
                chunk(
                    "s2p1",
                    ChunkKind::Para,
                    Some("2 Related Work"),
                    "Prior work like SWE-bench is static.",
                ),
                chunk("s10p1", ChunkKind::Para, Some("10 Limits"), "Ten is not one."),
                chunk(
                    "T1",
                    ChunkKind::Caption,
                    Some("3 Setup"),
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
    fn abstract_scope_takes_abstract_and_section_one_only() {
        let d = doc();
        let a: Vec<_> = select_chunks(&d, Scope::Abstract)
            .iter()
            .map(|c| c.anchor.as_str())
            .collect();
        assert_eq!(a, ["abstract", "s1p1"]);
        assert_eq!(select_chunks(&d, Scope::Full).len(), 5);
    }

    #[test]
    fn prompt_lists_chunks_as_anchor_lines_under_section_headings() {
        let d = doc();
        let u = build_user("SWE-CoWork", &select_chunks(&d, Scope::Abstract));
        assert_eq!(
            u,
            "Paper: SWE-CoWork\n\n[abstract] We introduce SWE-CoWork, a benchmark.\n\n## 1 Introduction\n[s1p1] Agents join a team with a brief handoff.\n"
        );
        assert!(SYSTEM.contains("verbatim"));
    }

    #[test]
    fn version_names_model_scope_and_a_prompt_hash() {
        let (a, f) = (version(MODEL, Scope::Abstract), version(MODEL, Scope::Full));
        assert!(a.starts_with("deepseek-v4.1-flash.abstract."));
        assert!(f.starts_with("deepseek-v4.1-flash.full."));
        assert_ne!(a.rsplit('.').next(), f.rsplit('.').next());
        assert_eq!(a, version(MODEL, Scope::Abstract));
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
        let all = select_chunks(&d, Scope::Full);
        let mut v = parse_reply(REPLY)?;
        let st = verify(&mut v, &all);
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
        assert_eq!(v["ideas"][1]["verified"], true);
        assert_eq!(v["ideas"][1]["anchor"], "s2p1");
        assert_eq!(v["ideas"][1]["anchor_fixed"], "s1p1");
        assert_eq!(v["findings"][0]["verified"], false);
        let mut b = json!({"ideas":[{"anchor":"[s1p1]","quote":"brief handoff"}]});
        assert_eq!(
            verify(&mut b, &all),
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
    fn output_records_usage_input_sha_and_stats() -> Result<()> {
        let d = doc();
        let all = select_chunks(&d, Scope::Full);
        let usage = json!({"prompt_tokens": 100, "completion_tokens": 20, "opencode": {"list_cost": 0.0012}});
        let (out, _) = build_output(
            &d,
            "2611.20218",
            Scope::Full,
            "v",
            &all,
            parse_reply(REPLY)?,
            usage,
            json!({}),
            "sess",
        );
        assert_eq!(out["input_sha"], "abc");
        assert_eq!(out["usage"]["opencode"]["list_cost"], 0.0012);
        assert_eq!(out["stats"]["verified"], 2);
        assert_eq!(out["entities"], json!([]));
        Ok(())
    }

    #[test]
    fn skips_only_when_the_file_has_the_same_input_sha() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = tmp.path().join("ideas.json");
        assert!(!already_done(&p, "abc"));
        std::fs::write(&p, r#"{"input_sha":"abc"}"#)?;
        assert!(already_done(&p, "abc"));
        assert!(!already_done(&p, "other"));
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
