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
        self.get_text_opt(url)?
            .with_context(|| format!("GET {url}: 404 not found"))
    }

    /// Like `get_text`, but a 404 is `Ok(None)` (a normal answer for lookups such as HF paper pages).
    pub fn get_text_opt(&self, url: &str) -> Result<Option<String>> {
        self.fetch(url, |mut r| r.body_mut().read_to_string())
    }

    /// GET `url` as bytes (up to 256 MB), same retry and 404 rules as `get_text_opt`.
    pub fn get_bytes_opt(&self, url: &str) -> Result<Option<Vec<u8>>> {
        self.fetch(url, |mut r| r.body_mut().with_config().limit(256 << 20).read_to_vec())
    }

    /// POST a JSON body and return the response text. Retries 429, 5xx and transport errors like `get_text`; any other
    /// status is an error whose message carries the status code. `timeout` bounds the whole request (LLM calls are slow).
    pub fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &str, timeout: Duration) -> Result<String> {
        let mut attempt = 0;
        loop {
            let mut req = self
                .agent
                .post(url)
                .config()
                .timeout_global(Some(timeout))
                .build()
                .content_type("application/json");
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            match req.send(body).and_then(|mut r| r.body_mut().read_to_string()) {
                Ok(text) => return Ok(text),
                Err(e) if attempt < RETRIES && retryable(&e) => {
                    std::thread::sleep(Duration::from_secs(1 << attempt));
                    attempt += 1;
                }
                Err(e) => return Err(e).with_context(|| format!("POST {url}")),
            }
        }
    }

    fn fetch<T>(
        &self,
        url: &str,
        read: impl Fn(ureq::http::Response<ureq::Body>) -> std::result::Result<T, ureq::Error>,
    ) -> Result<Option<T>> {
        let mut attempt = 0;
        loop {
            let res = self.agent.get(url).call().and_then(&read);
            match res {
                Ok(body) => return Ok(Some(body)),
                Err(ureq::Error::StatusCode(404)) => return Ok(None),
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
