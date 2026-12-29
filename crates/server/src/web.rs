//! The vault in a browser, for people who have nothing installed. The pages are
//! those of the extension, see `extension/web`. The vault is opened in the
//! browser, so the server learns no more than from any other device.

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderName, StatusCode},
    response::{IntoResponse, Redirect, Response},
};

use crate::{http::App, Error};

/// A part of the pages. The program carries them, see `build.rs`.
pub struct File {
    pub name: &'static str,
    /// It is packed with gzip, which every browser takes.
    pub zipped: bool,
    /// Changes when the file does.
    pub print: &'static str,
    pub body: &'static [u8],
}

/// The pages run only what is part of this server, and talk to nobody else but
/// the list of stolen passwords, which people have to turn on first.
const RULES: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self'; img-src 'self' data: blob:; font-src 'self'; \
    connect-src 'self' https://api.pwnedpasswords.com; worker-src 'self'; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// What stands at the address of the server.
pub async fn start(State(app): State<Arc<App>>) -> Response {
    match app.web {
        [] => note(StatusCode::OK, include_str!("start.html")),
        _ => Redirect::to("/web/").into_response(),
    }
}

/// For a browser that came without HTTPS.
pub fn not_secure() -> Response {
    note(StatusCode::FORBIDDEN, include_str!("insecure.html"))
}

/// A page with words only.
fn note(status: StatusCode, page: &'static str) -> Response {
    let rules = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; \
                 form-action 'none'; frame-ancestors 'none'";
    (status, headers("text/html; charset=utf-8", rules), page).into_response()
}

fn headers(kind: &'static str, rules: &'static str) -> [(HeaderName, &'static str); 5] {
    [
        (header::CONTENT_TYPE, kind),
        (header::CONTENT_SECURITY_POLICY, rules),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Kept, but only used after asking whether it is still the same.
        (header::CACHE_CONTROL, "no-cache"),
    ]
}

pub async fn index(app: State<Arc<App>>, sent: HeaderMap) -> Response {
    file(app, Path("index.html".into()), sent).await
}

pub async fn file(
    State(app): State<Arc<App>>,
    Path(name): Path<String>,
    sent: HeaderMap,
) -> Response {
    let Some(file) = app.web.iter().find(|file| file.name == name) else {
        return Error::NotFound.into_response();
    };
    let kind = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    };
    let print = [(header::ETAG, file.print)];
    let known = sent.get(header::IF_NONE_MATCH);
    // A proxy that packs by itself marks it as weak.
    if known.is_some_and(|known| known.to_str().is_ok_and(|known| known.contains(file.print))) {
        return (StatusCode::NOT_MODIFIED, print, headers(kind, RULES)).into_response();
    }
    let mut answer = (print, headers(kind, RULES), file.body).into_response();
    if file.zipped {
        let packed = header::HeaderValue::from_static("gzip");
        answer
            .headers_mut()
            .insert(header::CONTENT_ENCODING, packed);
    }
    answer
}
