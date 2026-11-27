//! Reading `seeds/*.csv`: the human decisions. Embedded at build time so the binary works from any cwd.

use anyhow::{Context, Result};
use serde::Deserialize;

/// One row of `seeds/api_vendors.csv`: an OpenRouter vendor prefix whose closed models we register.
#[derive(Debug, Clone, Deserialize)]
pub struct Vendor {
    pub vendor: String,
    pub org_name: String,
    pub website: String,
}

const API_VENDORS: &str = include_str!("../seeds/api_vendors.csv");

pub fn api_vendors() -> Result<Vec<Vendor>> {
    parse_vendors(API_VENDORS)
}

/// CSV with a header row; lines starting with `#` are comments.
pub fn parse_vendors(text: &str) -> Result<Vec<Vendor>> {
    csv::ReaderBuilder::new()
        .comment(Some(b'#'))
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes())
        .deserialize()
        .collect::<std::result::Result<Vec<Vendor>, _>>()
        .context("parse seeds/api_vendors.csv")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_vendors_seed_parses_and_skips_comments() -> Result<()> {
        let v = api_vendors()?;
        assert_eq!(v.len(), 13);
        assert_eq!(v[2].vendor, "anthropic");
        assert_eq!(v[3].org_name, "xAI");
        Ok(())
    }
}
