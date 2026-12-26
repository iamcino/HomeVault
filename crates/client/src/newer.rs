//! Asks GitHub whether there is a newer Home Vault. The question says nothing
//! about the person or the vault, not even which version asks.

use http::Request;
use serde::{Deserialize, Serialize};

use crate::{transport, Error, Result};

pub const SERVICE: &str = "https://api.github.com/repos/iamcino/HomeVault";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    /// GitHub counts it when the file arrives there.
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Newest {
    pub version: String,
    /// None when it has none that can be checked.
    pub setup: Option<Setup>,
}

/// The installer for Windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub name: String,
    id: u64,
    size: u64,
    sha256: String,
}

/// No installer is as large.
const MAX_SETUP: u64 = 200 * 1024 * 1024;

type Version = (u32, u32, u32);

/// The newest version after `current`.
pub fn after(service: &str, current: &str) -> Result<Option<Newest>> {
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

fn newest(releases: &[Release], current: &str) -> Option<Newest> {
    let current = parse(current)?;
    let versions = releases
        .iter()
        // Before 1.0 everything is a preview, and later nobody gets one unasked.
        .filter(|one| !one.draft && (!one.prerelease || current.0 == 0))
        .filter_map(|one| Some((parse(one.tag_name.strip_prefix('v')?)?, one)));
    let newest = versions.max_by_key(|(version, _)| *version);
    let ((a, b, c), release) = newest.filter(|(version, _)| *version > current)?;
    let version = format!("{a}.{b}.{c}");
    let name = format!("HomeVault-Setup-{version}-x64.exe");
    let setup = release.assets.iter().find(|one| one.name == name);
    let setup = setup.filter(|one| one.size <= MAX_SETUP).and_then(|one| {
        let sha256 = one.digest.as_deref()?.strip_prefix("sha256:")?;
        Some(Setup {
            name,
            id: one.id,
            size: one.size,
            sha256: sha256.to_owned(),
        })
    });
    Some(Newest { version, setup })
}

impl Setup {
    pub fn is(&self, file: &[u8]) -> bool {
        use sha2::{Digest, Sha256};
        file.len() as u64 == self.size
            && data_encoding::HEXLOWER.encode(&Sha256::digest(file)) == self.sha256
    }

    /// Gets it. What comes back is what GitHub has under this version.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn fetch(&self, service: &str) -> Result<Vec<u8>> {
        let get = |url: &str| {
            let request = Request::get(url)
                .header("accept", "application/octet-stream")
                .header("user-agent", "HomeVault");
            let request = request.body(());
            let request = request.map_err(|error| Error::Invalid(error.to_string()))?;
            transport::download(request, self.size)
        };
        let mut answer = get(&format!("{service}/releases/assets/{}", self.id))?;
        if answer.0 == 302 && is_store(&answer.1) {
            answer = get(&answer.1)?;
        }
        match answer {
            (200, _, file) if self.is(&file) => Ok(file),
            _ => Err(Error::Answer),
        }
    }
}

/// Where GitHub keeps the files.
#[cfg(not(target_arch = "wasm32"))]
fn is_store(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https" && host.ends_with(".githubusercontent.com")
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
            assets: vec![],
        };
        let releases = [
            release("v0.9.0", false, true),
            release("v0.10.1", false, true),
            release("v3.0.0", true, false),
            release("v2.0.0-beta", false, true),
            release("latest", false, false),
        ];
        let after = |current| newest(&releases, current).map(|one| one.version);
        assert_eq!(after("0.1.0").as_deref(), Some("0.10.1"));
        assert_eq!(after("0.10.1"), None);
        assert_eq!(after("0.11.0"), None);
        let releases = [
            release("v1.2.0", false, false),
            release("v1.3.0", false, true),
        ];
        assert_eq!(
            newest(&releases, "1.0.0").map(|one| one.version).as_deref(),
            Some("1.2.0")
        );
        assert_eq!(newest(&releases, "1.2.0"), None);
        assert_eq!(newest(&[], "0.1.0"), None);
        assert!(is_after("0.10.0", "0.9.9") && !is_after("strange", "0.1.0"));
    }

    #[test]
    fn only_the_whole_installer_of_that_version_counts() {
        let asset = |name: &str, digest: Option<&str>| Asset {
            id: 7,
            name: name.into(),
            size: 3,
            digest: digest.map(str::to_owned),
        };
        let abc = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let setup = |asset| {
            let release = Release {
                tag_name: "v0.2.0".into(),
                draft: false,
                prerelease: true,
                assets: vec![asset],
            };
            newest(&[release], "0.1.0").unwrap().setup
        };
        assert_eq!(setup(asset("HomeVault-Setup-0.2.0-x64.exe", None)), None);
        assert_eq!(
            setup(asset("HomeVault-Setup-0.1.0-x64.exe", Some(abc))),
            None
        );
        let setup = setup(asset("HomeVault-Setup-0.2.0-x64.exe", Some(abc))).unwrap();
        assert!(setup.is(b"abc") && !setup.is(b"abd") && !setup.is(b"abcd"));

        assert!(is_store(
            "https://release-assets.githubusercontent.com/a?b=c"
        ));
        assert!(!is_store("http://release-assets.githubusercontent.com/a"));
        assert!(!is_store("https://githubusercontent.com.example/a"));
    }
}
