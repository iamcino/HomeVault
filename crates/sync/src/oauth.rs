//! Signing in with Google or Microsoft: in the person's own browser, which
//! comes back to a port that is open on this computer only meanwhile.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use data_encoding::BASE64URL_NOPAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::http::Request;
use url::{form_urlencoded, Url};

use crate::{
    cloud::{read_json, send, Service},
    Error, Provider, Result,
};

/// How long people have to sign in.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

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
    listener: TcpListener,
    back: String,
    state: String,
    verifier: String,
}

impl SignIn {
    pub fn start(service: Service) -> Result<Self> {
        let failed = |_| Error::Network("no port is free on this computer".into());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        // Microsoft lets the port vary only under this name, Google advises
        // the number.
        let back = match service.provider {
            Provider::Google => format!("http://127.0.0.1:{port}"),
            Provider::OneDrive => format!("http://localhost:{port}"),
        };
        Ok(Self {
            service,
            listener,
            back,
            state: random()?,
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
            .append_pair("state", &self.state)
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
        let until = Instant::now() + PATIENCE;
        let code = loop {
            if stop.load(Ordering::Relaxed) || Instant::now() > until {
                return Err(Error::Cancelled);
            }
            match self.listener.accept() {
                // Browsers also ask for an icon and the like.
                Ok((stream, _)) => match self.answer(stream, done) {
                    Some(code) => break code?,
                    None => continue,
                },
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        };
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

    fn answer(&self, stream: TcpStream, done: &str) -> Option<Result<String>> {
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut reader = BufReader::new(stream.take(16 * 1024));
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        // All of it is read, or some browsers show an error instead.
        let mut rest = String::new();
        while reader.read_line(&mut rest).ok()? > 2 {
            rest.clear();
        }
        let path = line.strip_prefix("GET ")?.split(' ').next()?;
        let url = Url::parse(&self.back).ok()?.join(path).ok()?;
        let find = |name: &str| {
            let mut pairs = url.query_pairs();
            pairs
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        // Another page in the browser could call this port too.
        let ours = find("state").as_deref() == Some(&self.state);
        let result = match (ours, find("code")) {
            (false, _) => None,
            (true, Some(code)) => Some(Ok(code)),
            (true, None) => Some(Err(Error::NotAllowed)),
        };
        let page = match &result {
            None => String::new(),
            Some(_) => format!(
                "<!doctype html><meta charset=utf-8><title>Home Vault</title>\
                 <body style=\"font:18px system-ui;text-align:center;margin-top:20vh\">{done}"
            ),
        };
        let status = if ours { "200 OK" } else { "404 Not Found" };
        let mut stream = reader.into_inner().into_inner();
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{page}",
            page.len()
        );
        result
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

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(BASE64URL_NOPAD.encode(&bytes))
}
