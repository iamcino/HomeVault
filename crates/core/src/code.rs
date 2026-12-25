//! Codes that people copy by hand: the recovery code, and the one-time code
//! that sets up an agent or a browser.
//!
//! A code is 160 random bits, so unlike a password it cannot be guessed and
//! needs no slow derivation. HKDF turns it into a proof for the server and a
//! key that stays with whoever holds the code.

use data_encoding::BASE32_NOPAD;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    seal::{self, random},
    Error, Result,
};

const LEN: usize = 20;

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Code([u8; LEN]);

/// What a code is for. A code made for one purpose is useless for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Opens the vault key when the master password is lost.
    Recovery,
    /// Gives an agent's machine its keys, once.
    AgentSetup,
    /// Tells the agents on one machine apart, and seals each one's keys there.
    AgentTicket,
    /// Lets a browser and the app on the same computer talk in private.
    Browser,
    /// Lets a phone answer what agents ask.
    Phone,
}

impl Purpose {
    fn label(self) -> &'static [u8] {
        match self {
            Purpose::Recovery => b"home-vault/recovery/v1",
            Purpose::AgentSetup => b"home-vault/agent-setup/v1",
            Purpose::AgentTicket => b"home-vault/agent-ticket/v1",
            Purpose::Browser => b"home-vault/browser/v1",
            Purpose::Phone => b"home-vault/phone/v1",
        }
    }
}

impl Code {
    pub fn generate() -> Result<Self> {
        random().map(Self)
    }

    /// Eight groups of four: `ABCD-EFGH-…`.
    pub fn to_text(&self) -> Zeroizing<String> {
        let text = Zeroizing::new(BASE32_NOPAD.encode(&self.0));
        let mut out = Zeroizing::new(String::with_capacity(text.len() + 7));
        for (i, letter) in text.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                out.push('-');
            }
            out.push(letter);
        }
        out
    }

    /// Accepts any case, spaces and dashes, and the digits people confuse with
    /// letters: 0, 1 and 8 are never part of a code.
    pub fn parse(text: &str) -> Result<Self> {
        let clean: Zeroizing<String> = Zeroizing::new(
            text.chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .map(|c| match c.to_ascii_uppercase() {
                    '0' => 'O',
                    '1' => 'I',
                    '8' => 'B',
                    other => other,
                })
                .collect(),
        );
        let bytes = Zeroizing::new(
            BASE32_NOPAD
                .decode(clean.as_bytes())
                .map_err(|_| Error::Format)?,
        );
        bytes
            .as_slice()
            .try_into()
            .map(Self)
            .map_err(|_| Error::Format)
    }

    /// Shows the server that the caller has the code, without revealing it.
    pub fn proof(&self, purpose: Purpose) -> [u8; 32] {
        self.derive(purpose, b"proof")
    }

    pub fn seal(&self, purpose: Purpose, context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let key = Zeroizing::new(self.derive(purpose, b"key"));
        seal::seal(&key, context, plain)
    }

    pub fn open(
        &self,
        purpose: Purpose,
        context: &[u8],
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        let key = Zeroizing::new(self.derive(purpose, b"key"));
        seal::open(&key, context, sealed)
    }

    pub(crate) fn derive(&self, purpose: Purpose, part: &[u8]) -> [u8; 32] {
        let mut out = [0; 32];
        Hkdf::<Sha256>::new(Some(purpose.label()), &self.0)
            .expand(part, &mut out)
            .expect("32 bytes is a valid length");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_being_copied_by_hand() {
        let code = Code([0x5a; LEN]);
        let text = code.to_text();
        assert_eq!(text.len(), 39);
        let sloppy = text.to_lowercase().replace('-', " ").replace('i', "1");
        assert!(Code::parse(&sloppy).unwrap().0 == code.0);
        assert!(Code::parse(&text[..38]).is_err());
        assert!(Code::parse("").is_err());
    }

    #[test]
    fn the_proof_does_not_open_anything_and_purposes_are_separate() {
        let code = Code::generate().unwrap();
        let sealed = code.seal(Purpose::Recovery, b"a", b"vault key").unwrap();
        assert_eq!(
            &**code.open(Purpose::Recovery, b"a", &sealed).unwrap(),
            b"vault key"
        );
        assert!(code.open(Purpose::AgentSetup, b"a", &sealed).is_err());
        assert!(code.open(Purpose::Recovery, b"b", &sealed).is_err());
        let proof = code.proof(Purpose::Recovery);
        assert!(seal::open(&proof, b"a", &sealed).is_err());
        assert_ne!(proof, code.proof(Purpose::AgentSetup));
    }
}
