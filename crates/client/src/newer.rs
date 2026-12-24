//! Asks GitHub whether there is a newer Home Vault. The question says nothing
//! about the person or the vault, not even which version asks.

use http::Request;
use serde::Deserialize;

use crate::{transport, Error, Result};

pub const SERVICE: &str = "https://api.github.com/repos/iamcino/HomeVault";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

type Version = (u32, u32, u32);

/// The newest version after `current`, such as `0.2.0`.
pub fn after(service: &str, current: &str) -> Result<Option<String>> {
    let request = Request::get(format!("{service}/releases?per_page=20"))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "HomeVault")
        .body(Vec::new())
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let (status, answer) = transport::run(request)?;
    if status != 200 {
        return Err(Error::Answer);
    }
    let releases: Vec<Release> = serde_json::from_slice(&answer).map_err(|_| Error::Answer)?;
    Ok(newest(&releases, current))
}

/// Where people read about a version and get it.
pub fn page(version: &str) -> String {
    format!("https://github.com/iamcino/HomeVault/releases/tag/v{version}")
}

pub fn is_after(version: &str, current: &str) -> bool {
    parse(version) > parse(current)
}

fn newest(releases: &[Release], current: &str) -> Option<String> {
    let current = parse(current)?;
    let versions = releases
        .iter()
        // Before 1.0 everything is a preview, and later nobody gets one unasked.
        .filter(|one| !one.draft && (!one.prerelease || current.0 == 0))
        .filter_map(|one| parse(one.tag_name.strip_prefix('v')?));
    let newest = versions.max().filter(|newest| *newest > current)?;
    Some(format!("{}.{}.{}", newest.0, newest.1, newest.2))
}

fn parse(version: &str) -> Option<Version> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_version_counts() {
        let release = |tag: &str, draft, prerelease| Release {
            tag_name: tag.into(),
            draft,
            prerelease,
        };
        let releases = [
            release("v0.9.0", false, true),
            release("v0.10.1", false, true),
            release("v3.0.0", true, false),
            release("v2.0.0-beta", false, true),
            release("latest", false, false),
        ];
        let after = |current| newest(&releases, current);
        assert_eq!(after("0.1.0").as_deref(), Some("0.10.1"));
        assert_eq!(after("0.10.1"), None);
        assert_eq!(after("0.11.0"), None);
        let releases = [
            release("v1.2.0", false, false),
            release("v1.3.0", false, true),
        ];
        assert_eq!(newest(&releases, "1.0.0").as_deref(), Some("1.2.0"));
        assert_eq!(newest(&releases, "1.2.0"), None);
        assert_eq!(newest(&[], "0.1.0"), None);
        assert!(is_after("0.10.0", "0.9.9") && !is_after("strange", "0.1.0"));
    }
}
