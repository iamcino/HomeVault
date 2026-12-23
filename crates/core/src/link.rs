//! What a browser and the app on the same computer say to each other. Between
//! them are a program that the browser starts and a socket, and other programs
//! can reach both. So every message is sealed with keys from a [`Code`] that a
//! person copied from the app into the browser.
//!
//! The cipher is AES-GCM, because browsers have it built in. A message is
//! `nonce (12) | ciphertext and tag`. It is bound to its number, its direction
//! and to random bytes that the app chose for the connection, so it cannot be
//! repeated later or elsewhere.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use data_encoding::HEXLOWER;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    code::{Code, Purpose},
    seal::random,
    Error, Result,
};

const NONCE_LEN: usize = 12;

/// The random bytes of one connection.
pub type Greeting = [u8; 16];

pub fn greeting() -> Result<Greeting> {
    random()
}

#[derive(Clone, Copy)]
pub enum To {
    App,
    Browser,
}

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct Link {
    to_app: [u8; 32],
    to_browser: [u8; 32],
}

impl Link {
    pub fn new(code: &Code) -> Self {
        Self {
            to_app: code.derive(Purpose::Browser, b"to app"),
            to_browser: code.derive(Purpose::Browser, b"to browser"),
        }
    }

    /// Tells browsers apart. Says nothing about the keys.
    pub fn id(code: &Code) -> String {
        HEXLOWER.encode(&code.derive(Purpose::Browser, b"id")[..8])
    }

    pub fn seal(&self, to: To, greeting: &Greeting, number: u64, plain: &[u8]) -> Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = random()?;
        let body = self
            .cipher(to)
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: &bind(greeting, number),
                },
            )
            .map_err(|_| Error::Format)?;
        Ok([nonce.as_slice(), &body].concat())
    }

    pub fn open(
        &self,
        to: To,
        greeting: &Greeting,
        number: u64,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        let (nonce, body) = sealed
            .split_first_chunk::<NONCE_LEN>()
            .ok_or(Error::Format)?;
        self.cipher(to)
            .decrypt(
                &Nonce::from(*nonce),
                Payload {
                    msg: body,
                    aad: &bind(greeting, number),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::Decrypt)
    }

    fn cipher(&self, to: To) -> Aes256Gcm {
        let key = match to {
            To::App => self.to_app,
            To::Browser => self.to_browser,
        };
        Aes256Gcm::new(&key.into())
    }
}

fn bind(greeting: &Greeting, number: u64) -> [u8; 24] {
    let mut bytes = [0; 24];
    bytes[..16].copy_from_slice(greeting);
    bytes[16..].copy_from_slice(&number.to_be_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_counts_only_once_and_only_where_it_was_sent() {
        let link = Link::new(&Code::generate().unwrap());
        let (here, elsewhere) = (greeting().unwrap(), greeting().unwrap());
        let sealed = link.seal(To::App, &here, 1, b"hello").unwrap();
        assert_eq!(&*link.open(To::App, &here, 1, &sealed).unwrap(), b"hello");
        assert!(link.open(To::App, &here, 2, &sealed).is_err());
        assert!(link.open(To::Browser, &here, 1, &sealed).is_err());
        assert!(link.open(To::App, &elsewhere, 1, &sealed).is_err());
        let other = Link::new(&Code::generate().unwrap());
        assert!(other.open(To::App, &here, 1, &sealed).is_err());
        assert!(link.open(To::App, &here, 1, b"short").is_err());
    }

    /// The extension's own test uses the same values.
    #[test]
    fn the_extension_derives_the_same_keys() {
        let code = Code::parse("ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567").unwrap();
        let link = Link::new(&code);
        assert_eq!(Link::id(&code), "abcf56b2209a5e9f");
        assert_eq!(
            HEXLOWER.encode(&link.to_app),
            "70062182c3a94ffbe62fdc7e5fe3b5ce93c6a764d8a9840195153a90d612728f"
        );
        assert_eq!(
            HEXLOWER.encode(&link.to_browser),
            "aeb416ad0063536c2637c17b6bc966cd756324af101dce6eea2c383a4a2644bd"
        );
    }
}
