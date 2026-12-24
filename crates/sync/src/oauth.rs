//! Signing in with Google or Microsoft, in the person's own browser.

use std::sync::atomic::AtomicBool;

use data_encoding::BASE64URL_NOPAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::http::Request;
use url::{form_urlencoded, Url};

use crate::{
    back::{random, WayBack},
    cloud::{read_json, send, Service},
    Error, Provider, Result,
};

#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub expires_in: u64,
    pub refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    service: Service,
    way: WayBack,
    back: String,
    verifier: String,
}

impl SignIn {
    pub fn start(service: Service) -> Result<Self> {
        let way = WayBack::open()?;
        let port = way.port();
        // Microsoft lets the port vary only under this name, Google advises
        // the number.
        let back = match service.provider {
            Provider::Google => format!("http://127.0.0.1:{port}"),
            Provider::OneDrive => format!("http://localhost:{port}"),
        };
        Ok(Self {
            service,
            way,
            back,
            verifier: random()?,
        })
    }

    /// The page to open in the browser.
    pub fn page(&self) -> Result<String> {
        let mut page = Url::parse(&self.service.sign_in).map_err(|_| Error::Answer)?;
        let challenge = Sha256::digest(self.verifier.as_bytes());
        page.query_pairs_mut()
            .append_pair("client_id", &self.service.client)
            .append_pair("redirect_uri", &self.back)
            .append_pair("response_type", "code")
            .append_pair("scope", self.service.provider.scope())
            .append_pair("state", self.way.state())
            .append_pair("code_challenge", &BASE64URL_NOPAD.encode(&challenge))
            .append_pair("code_challenge_method", "S256");
        if self.service.provider == Provider::Google {
            // Else a second sign-in gets nothing that lasts.
            page.query_pairs_mut()
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        }
        Ok(page.into())
    }

    /// Gives what lets this device in from now on. `done` is what the browser
    /// shows at the end.
    pub fn wait(self, stop: &AtomicBool, done: &str) -> Result<String> {
        let code = self.way.wait(stop, done)?;
        let tokens = ask(
            &self.service,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &self.back),
                ("code_verifier", &self.verifier),
            ],
        )?;
        // Google lets people leave the permission out and still go on.
        if self.service.provider == Provider::Google
            && !tokens.scope.contains(self.service.provider.scope())
        {
            return Err(Error::NotAllowed);
        }
        tokens.refresh_token.ok_or(Error::Answer)
    }
}

pub(crate) fn refresh(service: &Service, token: &str) -> Result<Tokens> {
    let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", token)];
    if service.provider == Provider::OneDrive {
        form.push(("scope", service.provider.scope()));
    }
    ask(service, &form)
}

fn ask(service: &Service, form: &[(&str, &str)]) -> Result<Tokens> {
    let mut body = form_urlencoded::Serializer::new(String::new());
    body.extend_pairs(form);
    body.append_pair("client_id", &service.client);
    if let Some(secret) = &service.secret {
        body.append_pair("client_secret", secret);
    }
    let body = body.finish();
    let request = Request::post(&service.token)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.as_bytes())
        .map_err(|_| Error::Answer)?;
    read_json(&mut send(request)?)
}
