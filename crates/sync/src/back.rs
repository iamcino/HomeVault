//! How the person's own browser comes back to the app: to a port that is open
//! on this computer only meanwhile.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use data_encoding::BASE64URL_NOPAD;
use url::Url;

use crate::{Error, Result};

/// How long people have to come back.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

pub struct WayBack {
    listener: TcpListener,
    port: u16,
    state: String,
}

impl WayBack {
    pub fn open() -> Result<Self> {
        let failed = |_| Error::Network("no port is free on this computer".into());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        Ok(Self {
            port: listener.local_addr().map_err(failed)?.port(),
            listener,
            state: random()?,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The page has to give this back.
    pub fn state(&self) -> &str {
        &self.state
    }

    /// Gives the `code` that the browser brings. `done` is what the browser
    /// shows at the end.
    pub fn wait(&self, stop: &AtomicBool, done: &str) -> Result<String> {
        let until = Instant::now() + PATIENCE;
        loop {
            if stop.load(Ordering::Relaxed) || Instant::now() > until {
                return Err(Error::Cancelled);
            }
            match self.listener.accept() {
                // Browsers also ask for an icon and the like.
                Ok((stream, _)) => match self.answer(stream, done) {
                    Some(code) => return code,
                    None => continue,
                },
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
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
        let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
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

pub(crate) fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(BASE64URL_NOPAD.encode(&bytes))
}
