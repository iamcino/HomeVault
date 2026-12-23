//! Passkeys that live in the vault. The website gets the public half. What it
//! asks to have signed is signed where the vault is open, so the private half
//! need not go to the browser.
//!
//! See <https://www.w3.org/TR/webauthn-3/>. Text is Base64url, as in its JSON.

use data_encoding::BASE64URL_NOPAD;
use p256::{
    ecdsa::{signature::Signer, Signature, SigningKey},
    pkcs8::EncodePublicKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{item::Secret, seal::random, Error, Result};

/// What an authenticator says about itself: the user was present and verified,
/// and the key is one that is kept in more than one place.
const FLAGS: u8 = 0x01 | 0x04 | 0x08 | 0x10;
const HAS_KEY: u8 = 0x40;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Passkey {
    pub id: String,
    /// The site's domain, without `https://`.
    pub rp_id: String,
    /// How the site calls the account. Means nothing to people.
    pub user_id: String,
    #[serde(default)]
    pub user_name: String,
    key: Secret,
}

/// What a site needs to accept a new passkey.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    pub id: String,
    pub attestation_object: String,
    pub authenticator_data: String,
    /// In SPKI form.
    pub public_key: String,
}

/// Proof that this is the passkey's owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    pub id: String,
    pub user_id: String,
    pub authenticator_data: String,
    pub signature: String,
}

impl Passkey {
    pub fn generate(rp_id: &str, user_id: &str, user_name: &str) -> Result<Self> {
        let key = loop {
            // Nearly every number is a valid key.
            let bytes = Zeroizing::new(random::<32>()?);
            if SigningKey::from_slice(&*bytes).is_ok() {
                break BASE64URL_NOPAD.encode(&*bytes);
            }
        };
        Ok(Self {
            id: BASE64URL_NOPAD.encode(&random::<16>()?),
            rp_id: rp_id.into(),
            user_id: user_id.into(),
            user_name: user_name.into(),
            key: key.into(),
        })
    }

    pub fn register(&self) -> Result<Registration> {
        let key = self.key()?;
        let point = key.verifying_key().to_sec1_point(false);
        let (Some(x), Some(y)) = (point.x(), point.y()) else {
            return Err(Error::Format);
        };
        let id = decode(&self.id)?;
        let id_length = u16::try_from(id.len()).map_err(|_| Error::Format)?;
        // {1: 2 (elliptic curve), 3: -7 (ES256), -1: 1 (P-256), -2: x, -3: y}
        let cose = [
            &[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20],
            x.as_slice(),
            &[0x22, 0x58, 0x20],
            y.as_slice(),
        ]
        .concat();
        let data = [
            self.head(FLAGS | HAS_KEY).as_slice(),
            // No model number: people should not be told apart by their vault.
            &[0; 16],
            &id_length.to_be_bytes(),
            &id,
            &cose,
        ]
        .concat();
        // {"fmt": "none", "attStmt": {}, "authData": data}
        let length = u16::try_from(data.len()).map_err(|_| Error::Format)?;
        let object = [
            b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x59".as_slice(),
            &length.to_be_bytes(),
            &data,
        ]
        .concat();
        let public = key
            .verifying_key()
            .to_public_key_der()
            .map_err(|_| Error::Format)?;
        Ok(Registration {
            id: self.id.clone(),
            attestation_object: BASE64URL_NOPAD.encode(&object),
            authenticator_data: BASE64URL_NOPAD.encode(&data),
            public_key: BASE64URL_NOPAD.encode(public.as_bytes()),
        })
    }

    /// `client_data` is the JSON that names the site and its challenge. Only
    /// sign it after checking that the site is the passkey's own.
    pub fn sign(&self, client_data: &[u8]) -> Result<Signed> {
        self.sign_hash(&Sha256::digest(client_data).into())
    }

    /// For when the system made the client data, and tells only its hash.
    pub fn sign_hash(&self, client_data: &[u8; 32]) -> Result<Signed> {
        let data = self.head(FLAGS);
        let message = [data.as_slice(), client_data].concat();
        let signature: Signature = self.key()?.sign(&message);
        Ok(Signed {
            id: self.id.clone(),
            user_id: self.user_id.clone(),
            authenticator_data: BASE64URL_NOPAD.encode(&data),
            signature: BASE64URL_NOPAD.encode(signature.to_der().as_bytes()),
        })
    }

    /// The counter stays 0, as it does for every passkey that is synced.
    fn head(&self, flags: u8) -> Vec<u8> {
        let site = Sha256::digest(self.rp_id.as_bytes());
        [site.as_slice(), &[flags], &[0; 4]].concat()
    }

    fn key(&self) -> Result<SigningKey> {
        let bytes = Zeroizing::new(decode(self.key.as_str())?);
        SigningKey::from_slice(&bytes).map_err(|_| Error::Format)
    }
}

/// What a page's own script would have been told by the browser. The origin has
/// to come from the browser, never from the page.
pub fn client_data(kind: &str, challenge: &str, origin: &str) -> Result<String> {
    decode(challenge)?;
    let text = |text| serde_json::to_string(text).map_err(|_| Error::Format);
    // In the order that the standard gives.
    Ok(format!(
        r#"{{"type":{},"challenge":{},"origin":{},"crossOrigin":false}}"#,
        text(kind)?,
        text(challenge)?,
        text(origin)?
    ))
}

/// A page may use passkeys of its own domain and of those above it.
pub fn may_use(host: &str, rp_id: &str) -> bool {
    let above = || {
        rp_id.contains('.')
            && host
                .strip_suffix(rp_id)
                .is_some_and(|rest| rest.ends_with('.'))
    };
    !rp_id.is_empty() && (host == rp_id || above())
}

fn decode(text: &str) -> Result<Vec<u8>> {
    BASE64URL_NOPAD
        .decode(text.as_bytes())
        .map_err(|_| Error::Format)
}

#[cfg(test)]
mod tests {
    use p256::{
        ecdsa::{signature::Verifier, VerifyingKey},
        pkcs8::DecodePublicKey,
    };

    use super::*;

    #[test]
    fn a_site_can_check_what_was_signed() {
        let passkey = Passkey::generate("example.com", "dXNlcg", "cino").unwrap();
        let registration = passkey.register().unwrap();
        let public = decode(&registration.public_key).unwrap();
        let public = VerifyingKey::from_public_key_der(&public).unwrap();

        let signed = passkey.sign(b"client data").unwrap();
        assert_eq!(signed.id, registration.id);
        let data = decode(&signed.authenticator_data).unwrap();
        assert_eq!(data[..32], *Sha256::digest(b"example.com"));
        assert_eq!(data[32..], [0x1d, 0, 0, 0, 0]);
        let message = [data.as_slice(), &Sha256::digest(b"client data")].concat();
        let signature = Signature::from_der(&decode(&signed.signature).unwrap()).unwrap();
        public.verify(&message, &signature).unwrap();
        assert!(public.verify(b"other", &signature).is_err());
    }

    #[test]
    fn a_page_uses_only_passkeys_of_its_own_site() {
        assert!(may_use("example.com", "example.com"));
        assert!(may_use("login.example.com", "example.com"));
        for (host, site) in [
            ("example.com", "login.example.com"),
            ("badexample.com", "example.com"),
            ("example.com", "com"),
            ("example.com", ""),
            ("", ""),
        ] {
            assert!(!may_use(host, site), "{host} {site}");
        }
    }

    #[test]
    fn survives_being_saved() {
        let passkey = Passkey::generate("example.com", "dXNlcg", "cino").unwrap();
        let saved = serde_json::to_string(&passkey).unwrap();
        let loaded: Passkey = serde_json::from_str(&saved).unwrap();
        assert!(loaded == passkey);
        assert_eq!(loaded.register(), passkey.register());
    }
}
