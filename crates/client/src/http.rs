use std::{sync::OnceLock, time::Duration};

use serde::{de::DeserializeOwned, Serialize};
use ureq::{
    http::{Method, Request},
    tls::{RootCerts, TlsConfig},
};

use crate::{Error, Result};

const MAX_ANSWER: u64 = 256 * 1024 * 1024;

/// One server, and the token to use there.
#[derive(Clone)]
pub struct Api {
    server: String,
    token: Option<String>,
}

impl Api {
    pub fn new(server: &str, token: Option<&str>) -> Result<Self> {
        let server = server.trim().trim_end_matches('/');
        if !is_safe(server) {
            return Err(Error::Invalid(
                "the server address must start with https://, or be on this machine".into(),
            ));
        }
        Ok(Self {
            server: server.into(),
            token: token.map(Into::into),
        })
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn get<R: DeserializeOwned>(&self, path: &str) -> Result<R> {
        self.answer(Method::GET, path, Vec::new())
    }

    /// For requests that are answered with a value.
    pub fn call<R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &impl Serialize,
    ) -> Result<R> {
        self.answer(method, path, to_json(body)?)
    }

    /// For requests that are only answered with "done".
    pub fn tell(&self, method: Method, path: &str, body: &impl Serialize) -> Result<()> {
        self.send(method, path, to_json(body)?).map(drop)
    }

    fn answer<R: DeserializeOwned>(&self, method: Method, path: &str, body: Vec<u8>) -> Result<R> {
        let bytes = self.send(method, path, body)?;
        serde_json::from_slice(&bytes).map_err(|_| Error::Answer)
    }

    fn send(&self, method: Method, path: &str, body: Vec<u8>) -> Result<Vec<u8>> {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.server))
            .header("content-type", "application/json");
        if let Some(token) = &self.token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let request = request
            .body(body)
            .map_err(|_| Error::Invalid("the server address is not valid".into()))?;
        let network = |error: ureq::Error| Error::Network(error.to_string());
        let mut response = connections().run(request).map_err(network)?;
        let status = response.status();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_vec()
            .map_err(network)?;
        if status.is_success() {
            return Ok(body);
        }
        let message = match status.as_u16() {
            409 if body.starts_with(b"{") => "the item was changed on another device".into(),
            _ => String::from_utf8_lossy(&body).chars().take(300).collect(),
        };
        Err(Error::Refused {
            status: status.as_u16(),
            message,
        })
    }
}

/// For every request to the outside. Kept for the whole process, so later
/// requests reuse open connections. Follows no redirects and reports an HTTP
/// error status as an answer.
pub fn connections() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // Fails only when a provider is set already, which is just as good.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        ureq::Agent::config_builder()
            // The system's certificates, so a home server with a private
            // authority works once the system trusts it.
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .http_status_as_error(false)
            // The token must not follow a redirect to somewhere else.
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent()
    })
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| Error::Answer)
}

fn is_safe(server: &str) -> bool {
    if let Some(rest) = server.strip_prefix("https://") {
        return !rest.is_empty();
    }
    let Some(rest) = server.strip_prefix("http://") else {
        return false;
    };
    let host = match rest.strip_prefix("[::1]") {
        Some(port) => return port.is_empty() || port.starts_with(':'),
        None => rest.split(':').next().unwrap_or_default(),
    };
    !rest.contains(['/', '@']) && matches!(host, "localhost" | "127.0.0.1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_encrypted_or_local_servers() {
        for ok in [
            "https://vault.example.com",
            "http://127.0.0.1:8770",
            "http://localhost",
            "http://[::1]:8770",
        ] {
            assert!(is_safe(ok), "{ok}");
        }
        for bad in [
            "http://vault.example.com",
            "http://localhost.example.com",
            "http://localhost@example.com",
            "http://localhost:x@example.com",
            "http://[::1].example.com",
            "https://",
            "vault.example.com",
        ] {
            assert!(!is_safe(bad), "{bad}");
        }
    }
}
