//! LLM backend of the extraction passes: Claude Haiku through the Claude Code CLI on the subscription login
//! (`claude -p --model haiku --output-format json`). The API key variables are removed from the child's environment,
//! so the paid API is never used. A `Gate` lets 4 requests run at once, ramps 4, 8, 16 after a clean streak and pauses
//! everything (back to 4) when the CLI reports a rate limit.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use serde_json::Value;

pub const MODEL: &str = "haiku";
const TIMEOUT: Duration = Duration::from_secs(900);
const START: usize = 4;
const MAX: usize = 16;
/// Clean requests in a row before the gate adds a worker.
const RAMP_EVERY: u32 = 12;

pub struct Reply {
    pub text: String,
    pub usage: Value,
    pub cost: f64,
}

pub enum ChatErr {
    RateLimit(String),
    Other(anyhow::Error),
}

pub fn is_rate_limit(msg: &str) -> bool {
    let m = msg.to_lowercase();
    [
        "rate limit",
        "rate_limit",
        "hit your limit",
        "usage limit",
        "limit reached",
        "429",
        "overloaded",
        "529",
    ]
    .iter()
    .any(|k| m.contains(k))
}

/// One request. The child gets the system prompt appended and the user text on stdin; its working directory is the
/// temp dir so no project instructions leak into the prompt.
pub fn chat(system: &str, user: &str) -> std::result::Result<Reply, ChatErr> {
    let other = |e: anyhow::Error| ChatErr::Other(e);
    let mut cmd = Command::new("claude");
    cmd.args([
        "-p",
        "--model",
        MODEL,
        "--output-format",
        "json",
        "--no-session-persistence",
        "--append-system-prompt",
        system,
    ])
    .current_dir(std::env::temp_dir())
    .env_remove("ANTHROPIC_API_KEY")
    .env_remove("ANTHROPIC_AUTH_TOKEN")
    .env_remove("ANTHROPIC_BASE_URL")
    .env("CLAUDE_CODE_MAX_OUTPUT_TOKENS", "60000")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().context("spawn claude").map_err(other)?;
    let pid = child.id();
    let mut stdin = child.stdin.take().context("claude stdin").map_err(other)?;
    let input = user.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = match rx.recv_timeout(TIMEOUT) {
        Ok(r) => r.context("wait for claude").map_err(other)?,
        Err(_) => {
            let _ = Command::new("kill").arg(pid.to_string()).status();
            return Err(other(anyhow!("claude timed out after {}s", TIMEOUT.as_secs())));
        }
    };
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let parsed: std::result::Result<Value, _> = serde_json::from_str(&stdout);
    let Ok(j) = parsed else {
        let msg = format!("claude: {} {}", stderr.trim(), stdout.trim());
        let msg: String = msg.chars().take(300).collect();
        return Err(if is_rate_limit(&msg) {
            ChatErr::RateLimit(msg)
        } else {
            other(anyhow!(msg))
        });
    };
    let result = j.get("result").and_then(Value::as_str).unwrap_or("").to_string();
    if j.get("is_error").and_then(Value::as_bool) == Some(true) || !out.status.success() {
        let msg: String = format!("claude error: {result} {}", stderr.trim())
            .chars()
            .take(300)
            .collect();
        return Err(if is_rate_limit(&msg) {
            ChatErr::RateLimit(msg)
        } else {
            other(anyhow!(msg))
        });
    }
    if result.trim().is_empty() {
        return Err(other(anyhow!("empty reply, usage {}", j["usage"])));
    }
    let u = &j["usage"];
    let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let usage = serde_json::json!({
        "prompt_tokens": n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens"),
        "completion_tokens": n("output_tokens"),
    });
    Ok(Reply {
        text: result,
        usage,
        cost: j.get("total_cost_usd").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

impl State {
    fn close_segment(&mut self) {
        let secs = self.seg_start.elapsed().as_secs_f64();
        if self.seg_reqs > 0 {
            self.segs.push((self.limit, self.seg_reqs, secs));
        }
        self.seg_start = Instant::now();
        self.seg_reqs = 0;
    }
}

struct State {
    active: usize,
    limit: usize,
    streak: u32,
    pause_until: Option<Instant>,
    hits: u32,
    seg_start: Instant,
    seg_reqs: u32,
    /// Finished segments: (workers, requests, seconds).
    segs: Vec<(usize, u32, f64)>,
}

/// Concurrency gate shared by the worker threads.
pub struct Gate {
    m: Mutex<State>,
    cv: Condvar,
}

impl Gate {
    pub fn new() -> Self {
        Gate {
            m: Mutex::new(State {
                active: 0,
                limit: START,
                streak: 0,
                pause_until: None,
                hits: 0,
                seg_start: Instant::now(),
                seg_reqs: 0,
                segs: Vec::new(),
            }),
            cv: Condvar::new(),
        }
    }

    /// Blocks until a slot is free and no pause is running.
    pub fn acquire(&self) {
        let Ok(mut s) = self.m.lock() else { return };
        loop {
            let now = Instant::now();
            match s.pause_until {
                Some(t) if t > now => {
                    let wait = t - now;
                    s = match self.cv.wait_timeout(s, wait) {
                        Ok((g, _)) => g,
                        Err(_) => return,
                    };
                    continue;
                }
                _ => {}
            }
            if s.active < s.limit {
                s.active += 1;
                return;
            }
            s = match self.cv.wait(s) {
                Ok(g) => g,
                Err(_) => return,
            };
        }
    }

    pub fn release(&self) {
        if let Ok(mut s) = self.m.lock() {
            s.active = s.active.saturating_sub(1);
            self.cv.notify_all();
        }
    }

    /// A request finished without a rate limit: after a clean streak, one more worker.
    pub fn ok(&self) {
        if let Ok(mut s) = self.m.lock() {
            s.streak += 1;
            s.seg_reqs += 1;
            if s.streak >= RAMP_EVERY && s.limit < MAX {
                s.close_segment();
                s.limit = (s.limit * 2).min(MAX);
                s.streak = 0;
                self.cv.notify_all();
            }
        }
    }

    /// The CLI reported a rate limit: back to 4 workers and a pause of 60 s, doubling per hit up to 15 min.
    pub fn rate_limited(&self) -> Duration {
        let Ok(mut s) = self.m.lock() else {
            return Duration::from_secs(60);
        };
        s.hits += 1;
        s.close_segment();
        s.limit = START;
        s.streak = 0;
        let d = Duration::from_secs((60u64 << (s.hits - 1).min(4)).min(900));
        let until = Instant::now() + d;
        if s.pause_until.is_none_or(|t| t < until) {
            s.pause_until = Some(until);
        }
        self.cv.notify_all();
        d
    }

    /// Throughput per concurrency level so far: [{workers, requests, seconds, req_per_min}], merged by level.
    pub fn throughput(&self) -> Value {
        let Ok(mut s) = self.m.lock() else { return Value::Null };
        s.close_segment();
        let mut by: std::collections::BTreeMap<usize, (u32, f64)> = std::collections::BTreeMap::new();
        for &(w, r, secs) in &s.segs {
            let e = by.entry(w).or_default();
            e.0 += r;
            e.1 += secs;
        }
        Value::Array(
            by.into_iter()
                .map(|(w, (r, secs))| {
                    serde_json::json!({"workers": w, "requests": r, "seconds": (secs * 10.0).round() / 10.0,
                        "req_per_min": if secs > 0.0 { (f64::from(r) * 600.0 / secs).round() / 10.0 } else { 0.0 }})
                })
                .collect(),
        )
    }

    pub fn rate_limit_hits(&self) -> u32 {
        self.m.lock().map_or(0, |s| s.hits)
    }

    #[cfg(test)]
    pub fn limit(&self) -> usize {
        self.m.lock().map_or(START, |s| s.limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_messages_are_recognised() {
        assert!(is_rate_limit("API Error: 429 rate_limit_error"));
        assert!(is_rate_limit("You've hit your limit"));
        assert!(!is_rate_limit("reply is not valid JSON"));
    }

    #[test]
    fn gate_ramps_after_a_clean_streak_and_falls_back_on_a_rate_limit() {
        let g = Gate::new();
        assert_eq!(g.limit(), 4);
        for _ in 0..RAMP_EVERY {
            g.ok();
        }
        assert_eq!(g.limit(), 8);
        for _ in 0..RAMP_EVERY {
            g.ok();
        }
        assert_eq!(g.limit(), 16);
        assert_eq!(g.throughput().as_array().map(Vec::len), Some(2));
        let d = g.rate_limited();
        assert_eq!(d, Duration::from_secs(60));
        assert_eq!(g.limit(), 4);
        assert_eq!(g.rate_limited(), Duration::from_secs(120));
    }
}
