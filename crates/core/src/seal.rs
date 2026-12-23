//! Authenticated encryption used for everything the app stores.
//!
//! Layout: `version (1) | nonce (24) | ciphertext and tag`.

use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use zeroize::Zeroizing;

use crate::{Error, Result};

const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

/// Encrypts `plain`. `context` is not stored, but opening needs the same bytes,
/// so a sealed value cannot be moved to a place it was not made for.
pub(crate) fn seal(key: &[u8; 32], context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = random()?;
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    let body = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: &bind(context),
            },
        )
        .map_err(|_| Error::Format)?;

    let mut out = Vec::with_capacity(1 + NONCE_LEN + body.len());
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(out)
}

pub(crate) fn open(key: &[u8; 32], context: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < 1 + NONCE_LEN + TAG_LEN || sealed[0] != VERSION {
        return Err(Error::Format);
    }
    let (nonce, body) = sealed[1..].split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| Error::Format)?;
    XChaCha20Poly1305::new(&(*key).into())
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: body,
                aad: &bind(context),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| Error::Decrypt)
}

/// The version byte is authenticated along with the context.
fn bind(context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(1 + context.len());
    aad.push(VERSION);
    aad.extend_from_slice(context);
    aad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_what_it_sealed() {
        let sealed = seal(&[7; 32], b"here", b"secret").unwrap();
        assert_eq!(&*open(&[7; 32], b"here", &sealed).unwrap(), b"secret");
    }

    #[test]
    fn every_changed_byte_is_refused() {
        let sealed = seal(&[7; 32], b"here", b"secret").unwrap();
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(open(&[7; 32], b"here", &bad).is_err(), "byte {i}");
        }
    }

    #[test]
    fn every_shortened_value_is_refused() {
        let sealed = seal(&[7; 32], b"here", b"secret").unwrap();
        for len in 0..sealed.len() {
            assert!(
                open(&[7; 32], b"here", &sealed[..len]).is_err(),
                "length {len}"
            );
        }
    }

    #[test]
    fn another_key_or_context_is_refused() {
        let sealed = seal(&[7; 32], b"here", b"secret").unwrap();
        assert_eq!(open(&[8; 32], b"here", &sealed), Err(Error::Decrypt));
        assert_eq!(open(&[7; 32], b"there", &sealed), Err(Error::Decrypt));
    }

    #[test]
    fn sealing_twice_gives_different_bytes() {
        let a = seal(&[7; 32], b"", b"secret").unwrap();
        assert_ne!(a, seal(&[7; 32], b"", b"secret").unwrap());
    }

    /// draft-irtf-cfrg-xchacha-03, appendix A.3.1.
    #[test]
    fn matches_the_xchacha_test_vector() {
        let hex = |s: &str| data_encoding::HEXLOWER.decode(s.as_bytes()).unwrap();
        let key: [u8; 32] = hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
            .try_into()
            .unwrap();
        let nonce: [u8; 24] = hex("404142434445464748494a4b4c4d4e4f5051525354555657")
            .try_into()
            .unwrap();
        let plain = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let out = XChaCha20Poly1305::new(&key.into())
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: &hex("50515253c0c1c2c3c4c5c6c7"),
                },
            )
            .unwrap();
        assert_eq!(out[..16], hex("bd6d179d3e83d43b9576579493c0e939")[..]);
        assert_eq!(
            out[out.len() - 16..],
            hex("c0875924c1c7987947deafd8780acf49")[..]
        );
    }
}
