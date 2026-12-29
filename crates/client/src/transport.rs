//! How requests get out: over the system's own connections, or, in a browser,
//! through the browser.

#[cfg(not(target_arch = "wasm32"))]
pub use native::{connections, download, run, run_here};
#[cfg(target_arch = "wasm32")]
pub use web::{run, run_here};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::{io::Read, sync::OnceLock, time::Duration};

    use http::Request;
    use ureq::{
        tls::{RootCerts, TlsConfig},
        RequestExt,
    };
    use vault_server::local::Local;

    use crate::{Error, Result};

    const MAX_ANSWER: u64 = 256 * 1024 * 1024;
    const PIECE: u64 = 256 * 1024;

    pub fn run(request: Request<Vec<u8>>) -> Result<(u16, Vec<u8>)> {
        let network = |error: ureq::Error| Error::Network(error.to_string());
        let mut response = connections().run(request).map_err(network)?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(MAX_ANSWER);
        Ok((status, body.read_to_vec().map_err(network)?))
    }

    /// A large file of a known size, with time for a slow connection. The other
    /// text is where the answer sends us instead, if it does. `tell` hears how
    /// much of it is here, in percent.
    pub fn download(
        request: Request<()>,
        size: u64,
        tell: &dyn Fn(u64),
    ) -> Result<(u16, String, Vec<u8>)> {
        let network = |error: ureq::Error| Error::Network(error.to_string());
        let request = request.with_agent(connections()).configure();
        let slow = request.timeout_global(Some(Duration::from_secs(30 * 60)));
        let mut answer = slow.build().run().map_err(network)?;
        let place = answer.headers().get("location");
        let place = place.and_then(|place| place.to_str().ok());
        let (status, place) = (
            answer.status().as_u16(),
            place.unwrap_or_default().to_owned(),
        );
        let mut bytes = Vec::new();
        if status == 200 {
            let whole = answer.body().content_length().unwrap_or(size).max(1);
            let mut body = answer.body_mut().as_reader().take(size + 1);
            loop {
                let read = body.by_ref().take(PIECE).read_to_end(&mut bytes);
                if read.map_err(|error| Error::Network(error.to_string()))? == 0 {
                    break;
                }
                tell((bytes.len() as u64 * 100 / whole).min(100));
            }
        }
        Ok((status, place, bytes))
    }

    /// For a vault on this computer. Nothing leaves this program.
    pub fn run_here(file: &str, request: Request<Vec<u8>>) -> Result<(u16, Vec<u8>)> {
        Local::at(file.as_ref())
            .and_then(|vault| vault.answer(request))
            .map_err(|error| Error::Here(error.to_string()))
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
}

#[cfg(target_arch = "wasm32")]
mod web {
    use http::Request;
    use js_sys::{ArrayBuffer, Uint8Array};
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::{XmlHttpRequest, XmlHttpRequestResponseType};

    use crate::{Error, Result};

    /// Waits for the answer, which browsers allow only in a worker.
    pub fn run(request: Request<Vec<u8>>) -> Result<(u16, Vec<u8>)> {
        send(&request).map_err(|why| {
            let name = js_sys::Reflect::get(&why, &"name".into()).ok();
            let name = name.and_then(|name| name.as_string());
            Error::Network(name.unwrap_or_else(|| "no answer".into()))
        })
    }

    pub fn run_here(_file: &str, _request: Request<Vec<u8>>) -> Result<(u16, Vec<u8>)> {
        Err(Error::Here("not in a browser".into()))
    }

    fn send(request: &Request<Vec<u8>>) -> std::result::Result<(u16, Vec<u8>), JsValue> {
        let xhr = XmlHttpRequest::new()?;
        let url = request.uri().to_string();
        xhr.open_with_async(request.method().as_str(), &url, false)?;
        xhr.set_response_type(XmlHttpRequestResponseType::Arraybuffer);
        xhr.set_timeout(20_000);
        for (name, value) in request.headers() {
            xhr.set_request_header(name.as_str(), value.to_str().unwrap_or_default())?;
        }
        match request.body().is_empty() {
            true => xhr.send()?,
            false => xhr.send_with_opt_u8_array(Some(request.body()))?,
        }
        // The browser follows redirects by itself, and drops the token when
        // one leads to another server.
        let body = xhr.response()?.dyn_into::<ArrayBuffer>();
        let body = body.map(|body| Uint8Array::new(&body).to_vec());
        Ok((xhr.status()?, body.unwrap_or_default()))
    }
}
