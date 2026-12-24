//! The logo of a website, or the one at an address that the person typed. What
//! comes from outside is made into a small PNG here, so nothing else of it is
//! kept or shown.

mod page;
mod paint;
mod web;

pub use paint::{pixels, shrink, Pixels};

use url::Url;
use web::Web;

/// The longer side of what is kept.
pub const SIDE: u32 = 128;
/// More than such a picture ever needs.
pub const MAX_KEPT: usize = 128 * 1024;

const MAX_TRIES: usize = 4;

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("this is not a web address")]
    Address,
    #[error("the site cannot be reached")]
    Unreachable,
    #[error("there is no logo that can be shown")]
    Nothing,
}

pub type Result<T> = std::result::Result<T, Error>;

/// A PNG of the picture at this address or, when a page is there, of its logo.
pub fn find(address: &str) -> Result<Vec<u8>> {
    let url = Url::parse(address.trim()).map_err(|_| Error::Address)?;
    if !matches!(url.scheme(), "https" | "http") || !url.has_host() {
        return Err(Error::Address);
    }
    let web = Web::to(&url);
    let (at, body) = web.get(&url)?;
    if let Some(png) = shrink(&body) {
        return Ok(png);
    }
    let links = page::icons(&String::from_utf8_lossy(&body), &at);
    let last = at.join("/favicon.ico").ok();
    let pictures = links.into_iter().take(MAX_TRIES).chain(last);
    let mut pictures = pictures.filter_map(|link| {
        let body = match link.scheme() {
            "data" => page::data(&link)?,
            _ => web.get(&link).ok()?.1,
        };
        shrink(&body)
    });
    pictures.next().ok_or(Error::Nothing)
}

/// Where the logo of a website is looked for: its front page. The rest of the
/// address may say who the person is there.
pub fn front(address: &str) -> Option<String> {
    let mut url = Url::parse(address.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    // A name without a dot says nothing outside of a home network, and there
    // it is fine.
    url.host_str()?;
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_path("/");
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

#[cfg(test)]
mod tests;
