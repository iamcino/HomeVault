//! What the command line tool and the apps share: talking to the server, and
//! opening vaults with the keys that never leave the device.

mod agent;
mod http;
mod person;

pub use agent::{AgentLogin, Decision, Lasts, Plan, Request};
pub use http::{connections, Api};
pub use person::{Agent, Entry, Session, Vault};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    /// The server took the request and said no.
    #[error("{message}")]
    Refused { status: u16, message: String },
    #[error("the server cannot be reached: {0}")]
    Network(String),
    #[error("the server sent an answer this version does not understand")]
    Answer,
    #[error(transparent)]
    Crypto(#[from] vault_core::Error),
}

impl Error {
    pub fn is_logged_out(&self) -> bool {
        matches!(self, Error::Refused { status: 401, .. })
    }
}
