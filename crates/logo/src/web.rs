//! Gets files for a logo. Nothing about the person goes along: no cookies, no
//! page it came from, no name of this app.

use std::{
    net::{IpAddr, Ipv6Addr, ToSocketAddrs},
    time::{Duration, Instant},
};

use ureq::{
    config::Config,
    http::Uri,
    tls::{RootCerts, TlsConfig},
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
    Agent,
};
use url::{Host, Url};

use crate::{Error, Result};

const MAX_FILE: u64 = 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
/// For all files of one logo.
const LONGEST: Duration = Duration::from_secs(20);

pub struct Web {
    agent: Agent,
    /// It began at an address in the person's own network.
    home: bool,
    /// Then it has taken long enough.
    until: Instant,
    /// It began without encryption, so it may go on without it.
    plain: bool,
}

impl Web {
    /// A site on the internet must not lead this computer to the devices of
    /// its own network. Only an address there that the person has written may.
    pub fn to(first: &Url) -> Self {
        let home = is_home(first);
        // Fails only when a provider is set already, which is just as good.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
        let config = Config::builder()
            .tls_config(tls.build())
            .max_redirects(0)
            .http_status_as_error(false)
            // Many sites turn away what does not look like a browser.
            .user_agent("Mozilla/5.0 (compatible)")
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(12)))
            .build();
        let agent = match home {
            true => Agent::new_with_config(config),
            false => Agent::with_parts(config, DefaultConnector::default(), Outside::default()),
        };
        Self {
            agent,
            until: Instant::now() + LONGEST,
            home,
            plain: first.scheme() == "http",
        }
    }

    /// What is there, and where it was in the end.
    pub fn get(&self, url: &Url) -> Result<(Url, Vec<u8>)> {
        let mut url = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.may_go(&url)?;
            if Instant::now() > self.until {
                return Err(Error::Unreachable);
            }
            let answer = self.agent.get(url.as_str());
            let answer = answer
                .header(
                    "accept",
                    "text/html,image/svg+xml,image/png,image/*;q=0.9,*/*;q=0.5",
                )
                .call();
            let mut answer = answer.map_err(|_| Error::Unreachable)?;
            let status = answer.status().as_u16();
            if (300..400).contains(&status) {
                let to = answer.headers().get("location");
                let to = to.and_then(|to| to.to_str().ok());
                url = to.and_then(|to| url.join(to).ok()).ok_or(Error::Nothing)?;
                continue;
            }
            if status != 200 {
                return Err(Error::Nothing);
            }
            // The links to logos are at the beginning of a page, so one that
            // is longer is only cut off.
            let mut body = Vec::new();
            let read = answer.body_mut().as_reader();
            std::io::Read::read_to_end(&mut std::io::Read::take(read, MAX_FILE), &mut body)
                .map_err(|_| Error::Unreachable)?;
            return Ok((url, body));
        }
        Err(Error::Nothing)
    }

    fn may_go(&self, url: &Url) -> Result<()> {
        let encrypted = match url.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err(Error::Nothing),
        };
        // Behind a proxy no name is looked up here, so an address that is
        // written out is looked at as well.
        let private = match url.host() {
            Some(Host::Ipv4(ip)) => is_private(ip.into()),
            Some(Host::Ipv6(ip)) => is_private(ip.into()),
            Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
            None => true,
        };
        match (encrypted || self.plain) && (self.home || !private) {
            true => Ok(()),
            false => Err(Error::Nothing),
        }
    }
}

fn is_home(url: &Url) -> bool {
    let Some(port) = url.port_or_known_default() else {
        return false;
    };
    let found: Vec<_> = match url.host() {
        Some(Host::Ipv4(ip)) => vec![ip.into()],
        Some(Host::Ipv6(ip)) => vec![ip.into()],
        Some(Host::Domain(name)) => match (name, port).to_socket_addrs() {
            Ok(found) => found.map(|one| one.ip()).collect(),
            Err(_) => return false,
        },
        None => return false,
    };
    found.into_iter().any(is_private)
}

/// Everything that is not on the internet.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || a == 0
                || a >= 240
                // Shared by a provider's customers, and by Tailscale.
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            let inner = ip.to_ipv4_mapped().or_else(|| translated(ip));
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
                || inner.is_some_and(|ip| is_private(ip.into()))
        }
    }
}

/// The older address inside one of NAT64.
fn translated(ip: Ipv6Addr) -> Option<std::net::Ipv4Addr> {
    let [0x64, 0xff9b, 0, 0, 0, 0, a, b] = ip.segments() else {
        return None;
    };
    Some((u32::from(a) << 16 | u32::from(b)).into())
}

/// Finds only what is on the internet. It looks at the very address that is
/// connected to, so a name cannot mean something else a moment later.
#[derive(Debug, Default)]
struct Outside(DefaultResolver);

impl Resolver for Outside {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        // With a proxy this is the proxy.
        if config.proxy().is_none() && found.iter().any(|one| is_private(one.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(found)
    }
}
