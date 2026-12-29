//! Asks GitHub whether there is a newer Home Vault. The question says nothing
//! about the person or the vault, not even which version asks.

use std::{fmt, thread::sleep, time::Duration};

use http::Request;
use serde::{Deserialize, Serialize};

use crate::{transport, Error, Result};

/// Where versions come from.
#[derive(Clone, Debug)]
pub struct Source {
    /// The pages that people see. GitHub does not count who asks there.
    pub web: String,
    /// Answers only 60 questions an hour for everyone behind one address, so
    /// it is asked when the other way fails.
    pub api: String,
}

impl Source {
    pub fn github() -> Self {
        Self {
            web: "https://github.com/iamcino/HomeVault".into(),
            api: "https://api.github.com/repos/iamcino/HomeVault".into(),
        }
    }
}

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
    name: String,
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
    version: String,
    sha256: String,
}

/// Why an installer did not come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No connection, or one that broke.
    Network(String),
    Status(u16),
    /// Not the file that was published.
    Damaged,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(why) => write!(f, "network: {why}"),
            Self::Status(status) => write!(f, "http {status}"),
            Self::Damaged => f.write_str("the file is not the one that was published"),
        }
    }
}

/// No installer is as large.
const MAX_SETUP: u64 = 200 * 1024 * 1024;
const MAX_LIST: u64 = 4 * 1024 * 1024;
const SUMS: &str = "SHA256SUMS";
/// Before the second and the third try.
const PAUSES: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];

type Version = (u32, u32, u32);

/// The newest version after `current`, once its files can be fetched.
pub fn after(source: &Source, current: &str) -> Result<Option<Newest>> {
    from_tags(source, current).or_else(|_| from_api(source, current))
}

/// Publishing a version makes its tag, so a draft has none.
fn from_tags(source: &Source, current: &str) -> Result<Option<Newest>> {
    let refs = format!("{}.git/info/refs?service=git-upload-pack", source.web);
    let refs = get(&refs, MAX_LIST, &|_| ()).map_err(|_| Error::Answer)?;
    let version = match newest_tag(&String::from_utf8_lossy(&refs)) {
        Some(version) => version,
        None => return Err(Error::Answer),
    };
    if !is_after(&version, current) {
        return Ok(None);
    }
    let sums = format!("{}/releases/download/v{version}/{SUMS}", source.web);
    let sums = get(&sums, MAX_LIST, &|_| ()).map_err(|_| Error::Answer)?;
    let setup = Setup::of(&version, |name| {
        let sums = String::from_utf8_lossy(&sums).into_owned();
        let mut lines = sums.lines().filter_map(|line| line.split_once("  "));
        lines
            .find(|(_, file)| *file == name)
            .map(|one| one.0.into())
    });
    Ok(Some(Newest { version, setup }))
}

fn newest_tag(refs: &str) -> Option<String> {
    let tags = refs
        .lines()
        .filter_map(|line| line.split_once(" refs/tags/v"));
    let (a, b, c) = tags.filter_map(|(_, tag)| parse(tag)).max()?;
    Some(format!("{a}.{b}.{c}"))
}

fn from_api(source: &Source, current: &str) -> Result<Option<Newest>> {
    let url = format!("{}/releases?per_page=20", source.api);
    let answer = get(&url, MAX_LIST, &|_| ());
    let answer = answer.map_err(|why| match why {
        Trouble::Network(why) => Error::Network(why),
        _ => Error::Answer,
    })?;
    let releases: Vec<Release> = serde_json::from_slice(&answer).map_err(|_| Error::Answer)?;
    Ok(newest(&releases, current))
}

/// Gets a file, also when GitHub sends us to where it keeps its files.
fn get(url: &str, most: u64, tell: &dyn Fn(u64)) -> std::result::Result<Vec<u8>, Trouble> {
    let ask = |url: &str| {
        let request = Request::get(url).header("user-agent", "HomeVault");
        let request = request.body(());
        let request = request.map_err(|error| Trouble::Network(error.to_string()))?;
        let answer = transport::download(request, most, tell);
        answer.map_err(|error| Trouble::Network(error.to_string()))
    };
    let mut answer = ask(url)?;
    if answer.0 == 302 && is_store(&answer.1) {
        answer = ask(&answer.1)?;
    }
    match answer {
        (200, _, file) if file.len() as u64 <= most => Ok(file),
        (200, ..) => Err(Trouble::Damaged),
        (status, ..) => Err(Trouble::Status(status)),
    }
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
    let setup = Setup::of(&version, |name| {
        let asset = release.assets.iter().find(|one| one.name == name)?;
        Some(asset.digest.as_deref()?.strip_prefix("sha256:")?.into())
    });
    Some(Newest { version, setup })
}

impl Setup {
    fn of(version: &str, sum: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let name = format!("HomeVault-Setup-{version}-x64.exe");
        let sha256 = sum(&name)?;
        Some(Self {
            name,
            version: version.into(),
            sha256,
        })
    }

    pub fn is(&self, file: &[u8]) -> bool {
        use sha2::{Digest, Sha256};
        data_encoding::HEXLOWER.encode(&Sha256::digest(file)) == self.sha256
    }

    /// Gets it. A connection that breaks or a damaged file has three tries.
    /// `tell` hears how much is here, in percent.
    pub fn fetch(
        &self,
        source: &Source,
        tell: &dyn Fn(u64),
    ) -> std::result::Result<Vec<u8>, Trouble> {
        let mut pauses = PAUSES.iter();
        loop {
            let why = match self.fetch_once(source, tell) {
                Ok(file) => return Ok(file),
                Err(why) => why,
            };
            match pauses.next() {
                Some(pause) => sleep(*pause),
                None => return Err(why),
            }
        }
    }

    fn fetch_once(
        &self,
        source: &Source,
        tell: &dyn Fn(u64),
    ) -> std::result::Result<Vec<u8>, Trouble> {
        let (web, version, name) = (&source.web, &self.version, &self.name);
        let file = get(
            &format!("{web}/releases/download/v{version}/{name}"),
            MAX_SETUP,
            tell,
        )?;
        if self.is(&file) {
            Ok(file)
        } else {
            Err(Trouble::Damaged)
        }
    }
}

/// Where GitHub keeps the files.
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
    fn a_tag_is_a_version_that_is_out() {
        let refs = "001e# service=git-upload-pack\n0000015512ab HEAD\0multi_ack\n\
            003e12ab refs/heads/v9.0.0\n003e12ab refs/tags/v0.9.0\n\
            003f12ab refs/tags/v0.10.1\n004212ab refs/tags/v0.10.1^{}\n\
            004312ab refs/tags/v2.0.0-beta\n003e12ab refs/tags/nightly\n0000";
        assert_eq!(newest_tag(refs).as_deref(), Some("0.10.1"));
        assert_eq!(newest_tag("0000"), None);
    }

    #[test]
    fn only_the_whole_installer_of_that_version_counts() {
        let asset = |name: &str, digest: Option<&str>| Asset {
            name: name.into(),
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
