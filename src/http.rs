//! The one HTTP client: blocking `ureq` agent, User-Agent `model-registry-edu`, timeouts, retries with backoff.
//! Assumption: the on-disk response cache and `ZOO_HTTP` modes from docs/rules/rust/code.md land with the first
//! importer that needs replay; `zoo add --api` fetches live every run.

use std::time::Duration;

use anyhow::{Context, Result};

const RETRIES: u32 = 3;

/// Cheap to clone; share one across threads.
#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
}

impl Client {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .user_agent("model-registry-edu")
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self { agent }
    }

    /// GET `url` as text. Retries 429, 5xx and transport errors up to 3 times (1 s, 2 s, 4 s); other 4xx fail at once.
    pub fn get_text(&self, url: &str) -> Result<String> {
        let mut attempt = 0;
        loop {
            let res = self
                .agent
                .get(url)
                .call()
                .and_then(|mut r| r.body_mut().read_to_string());
            match res {
                Ok(body) => return Ok(body),
                Err(e) if attempt < RETRIES && retryable(&e) => {
                    std::thread::sleep(Duration::from_secs(1 << attempt));
                    attempt += 1;
                }
                Err(e) => return Err(e).with_context(|| format!("GET {url}")),
            }
        }
    }
}

fn retryable(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::StatusCode(c) => *c == 429 || *c >= 500,
        ureq::Error::Io(_) | ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            true
        }
        _ => false,
    }
}
