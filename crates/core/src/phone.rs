//! What a phone and one agent say to each other: the agent's question, and the
//! owner's answer. The server between them passes sealed text on.
//!
//! A phone gets no part of the vault. It holds a [`Code`], and from that comes
//! one key for each agent, which the owner also gives to that agent. So a phone
//! can say yes or no, and nothing else. The cipher is AES-GCM and the layout
//! `nonce (12) | ciphertext and tag`, because browsers have it built in.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    code::{Code, Purpose},
    seal::random,
    Error, Result,
};

const NONCE_LEN: usize = 12;

#[derive(Clone, Copy)]
pub enum Part {
    Question,
    Answer,
}

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct PhoneKey([u8; 32]);

impl PhoneKey {
    pub fn new(code: &Code, agent: &[u8; 16]) -> Self {
        Self(code.derive(Purpose::Phone, &[b"agent".as_slice(), agent].concat()))
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn seal(&self, part: Part, request: &[u8; 16], plain: &[u8]) -> Result<Vec<u8>> {
        let nonce: [u8; NONCE_LEN] = random()?;
        let aad = &bind(part, request);
        let body = Aes256Gcm::new(&self.0.into())
            .encrypt(&Nonce::from(nonce), Payload { msg: plain, aad })
            .map_err(|_| Error::Format)?;
        Ok([nonce.as_slice(), &body].concat())
    }

    pub fn open(
        &self,
        part: Part,
        request: &[u8; 16],
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        let (nonce, msg) = sealed
            .split_first_chunk::<NONCE_LEN>()
            .ok_or(Error::Format)?;
        let aad = &bind(part, request);
        Aes256Gcm::new(&self.0.into())
            .decrypt(&Nonce::from(*nonce), Payload { msg, aad })
            .map(Zeroizing::new)
            .map_err(|_| Error::Decrypt)
    }
}

fn bind(part: Part, request: &[u8; 16]) -> Vec<u8> {
    let part = match part {
        Part::Question => b"question".as_slice(),
        Part::Answer => b"answer",
    };
    [part, request].concat()
}

#[cfg(test)]
mod tests {
    use data_encoding::HEXLOWER;

    use super::*;

    #[test]
    fn an_answer_counts_for_one_request_of_one_agent() {
        let code = Code::generate().unwrap();
        let key = PhoneKey::new(&code, &[1; 16]);
        let sealed = key.seal(Part::Answer, &[7; 16], b"yes").unwrap();
        assert_eq!(&*key.open(Part::Answer, &[7; 16], &sealed).unwrap(), b"yes");
        assert!(key.open(Part::Answer, &[8; 16], &sealed).is_err());
        assert!(key.open(Part::Question, &[7; 16], &sealed).is_err());
        assert!(key.open(Part::Answer, &[7; 16], b"short").is_err());
        let other = PhoneKey::new(&code, &[2; 16]);
        assert!(other.open(Part::Answer, &[7; 16], &sealed).is_err());
    }

    /// The test of the phone's page uses the same values.
    #[test]
    fn the_phone_derives_the_same_key() {
        let code = Code::parse("ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567").unwrap();
        let key = PhoneKey::new(&code, &[1; 16]);
        assert_eq!(
            HEXLOWER.encode(key.as_bytes()),
            "20bb8ca237da87ad5524f718db7fb1c80aebd308568dcb6574da824fc4fc8d21"
        );
        assert_eq!(
            HEXLOWER.encode(&code.proof(Purpose::Phone)),
            "13aac391da252fad5e7abc19c5afdb5a3dac07afca1188407b428ed0638d023a"
        );
    }
}
