//! What the command line tool and the apps share: talking to the server, and
//! opening vaults with the keys that never leave the device.

mod agent;
pub mod asks;
mod edit;
pub mod exchange;
mod http;
pub mod leaks;
pub mod manage;
#[cfg(not(target_arch = "wasm32"))]
pub mod newer;
pub mod parcel;
mod person;
pub mod second;
pub mod site;
pub mod sort;
pub mod streets;
pub mod tidy;
mod transport;
pub mod twice;

pub use agent::{AgentLogin, Decision, Lasts, Plan, Request};
pub use edit::{about, addresses, Address, Draft, Field};
pub use http::{Api, LOCAL};
pub use person::{Agent, Contents, Entry, Session, Stock, Vault};
#[cfg(not(target_arch = "wasm32"))]
pub use transport::connections;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("the master password is wrong")]
    WrongPassword,
    #[error("the reset code or the recovery code is wrong")]
    WrongCode,
    /// The server took the request and said no.
    #[error("{message}")]
    Refused { status: u16, message: String },
    #[error("the server cannot be reached: {0}")]
    Network(String),
    #[error("the vault on this computer cannot be opened: {0}")]
    Here(String),
    #[error("the server sent an answer this version does not understand")]
    Answer,
    #[error(transparent)]
    Crypto(#[from] vault_core::Error),
}

/// In seconds since 1970.
fn now() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return (js_sys::Date::now() / 1000.0) as u64;
    #[cfg(not(target_arch = "wasm32"))]
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |since| since.as_secs())
}

impl Error {
    pub fn is_logged_out(&self) -> bool {
        matches!(self, Error::Refused { status: 401, .. })
    }
}

/// Makes text from elsewhere safe to show: it stays on one line and cannot
/// move the cursor, hide something or change the reading direction.
pub fn plain(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    text.chars()
        .map(|c| if hidden(c) { ' ' } else { c })
        .take(200)
        .collect()
}
