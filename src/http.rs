//! The one HTTP client: blocking `ureq` agent, User-Agent `model-registry-edu`, timeouts, retries with backoff.
//! Assumption: the on-disk response cache and `ZOO_HTTP` modes from docs/rules/rust/code.md land with the first
//! importer that needs replay; `zoo add --api` fetches live every run.

use std::io::Read;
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

    /// Like `get_text_opt`, but 429 and 503 come back as `Reply::Busy` at once so the caller can back off per host.
    /// Other 5xx and transport errors are still retried here.
    pub fn get_text_reply(&self, url: &str) -> Result<Reply<String>> {
        self.attempt(url, |mut r| r.body_mut().read_to_string(), false)
    }

    /// Bytes variant of `get_text_reply` (up to 256 MB).
    pub fn get_bytes_reply(&self, url: &str) -> Result<Reply<Vec<u8>>> {
        self.attempt(
            url,
            |mut r| r.body_mut().with_config().limit(256 << 20).read_to_vec(),
            false,
        )
    }

    /// The first `n` bytes of `url` (HTTP `Range: bytes=0-n-1`); a server that ignores Range is read only up to `n` bytes.
    /// A 404 is `Ok(None)`. Same retries as `get_text_opt`.
    pub fn get_prefix(&self, url: &str, n: usize) -> Result<Option<Vec<u8>>> {
        let range = format!("bytes=0-{}", n.saturating_sub(1));
        let read = |mut r: ureq::http::Response<ureq::Body>| {
            let mut v = Vec::new();
            r.body_mut()
                .as_reader()
                .take(n as u64)
                .read_to_end(&mut v)
                .map_err(ureq::Error::from)?;
            Ok::<_, ureq::Error>(v)
        };
        match self.attempt_with(url, Some(&range), read, true)? {
            Reply::Body(b) => Ok(Some(b)),
            _ => Ok(None),
        }
    }

    /// `len` bytes of `url` from byte `start` (HTTP `Range: bytes=start-(start+len-1)`). A 404 is `Ok(None)`; so is a server
    /// that ignores Range for `start > 0` (it would send the file from byte 0).
    pub fn get_range(&self, url: &str, start: u64, len: usize) -> Result<Option<Vec<u8>>> {
        if len == 0 {
            return Ok(Some(Vec::new()));
        }
        let range = format!("bytes={}-{}", start, start + len as u64 - 1);
        let read = |mut r: ureq::http::Response<ureq::Body>| {
            if r.status().as_u16() != 206 && start != 0 {
                return Ok::<_, ureq::Error>(None);
            }
            let mut v = Vec::new();
            r.body_mut()
                .as_reader()
                .take(len as u64)
                .read_to_end(&mut v)
                .map_err(ureq::Error::from)?;
            Ok(Some(v))
        };
        match self.attempt_with(url, Some(&range), read, true)? {
            Reply::Body(b) => Ok(b),
            _ => Ok(None),
        }
    }

    fn fetch<T>(
        &self,
        url: &str,
        read: impl Fn(ureq::http::Response<ureq::Body>) -> std::result::Result<T, ureq::Error>,
    ) -> Result<Option<T>> {
        match self.attempt(url, read, true)? {
            Reply::Body(b) => Ok(Some(b)),
            _ => Ok(None),
        }
    }

    /// One logical request. Retries transport errors and 5xx (and 429/503 too when `retry_busy`).
    fn attempt<T>(
        &self,
        url: &str,
        read: impl Fn(ureq::http::Response<ureq::Body>) -> std::result::Result<T, ureq::Error>,
        retry_busy: bool,
    ) -> Result<Reply<T>> {
        self.attempt_with(url, None, read, retry_busy)
    }

    fn attempt_with<T>(
        &self,
        url: &str,
        range: Option<&str>,
        read: impl Fn(ureq::http::Response<ureq::Body>) -> std::result::Result<T, ureq::Error>,
        retry_busy: bool,
    ) -> Result<Reply<T>> {
        let mut attempt = 0;
        loop {
            let mut req = self.agent.get(url);
            if let Some(r) = range {
                req = req.header("Range", r);
            }
            let res = req.call().and_then(&read);
            match res {
                Ok(body) => return Ok(Reply::Body(body)),
                Err(ureq::Error::StatusCode(404)) => return Ok(Reply::NotFound),
                Err(ureq::Error::StatusCode(429 | 503)) if !retry_busy => return Ok(Reply::Busy),
                Err(e) if attempt < RETRIES && retryable(&e) => {
                    std::thread::sleep(Duration::from_secs(1 << attempt));
                    attempt += 1;
                }
                Err(e) => return Err(e).with_context(|| format!("GET {url}")),
            }
        }
    }
}

/// Outcome of a request whose rate-limit handling is left to the caller.
pub enum Reply<T> {
    Body(T),
    NotFound,
    /// HTTP 429 or 503.
    Busy,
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
