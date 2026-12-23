//! What a vault holds, and how one item is encrypted.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{keys::ItemKey, passkey::Passkey, seal, Error, Result};

/// The decrypted content of an item.
///
/// Clients of different versions share one vault, so fields that this version
/// does not know must survive an edit. They are kept in `other`.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    /// Which pages an address stands for, where that is not the usual.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rules: BTreeMap<String, Rule>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// Which pages an address stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// The whole site, with its subdomains.
    #[default]
    Site,
    /// The same host and port.
    Host,
    /// That host, from this path on.
    Path,
    /// This very address.
    Exact,
    /// None: it is only there to remember.
    Never,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Login(Login),
    Card(Card),
    #[default]
    Note,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    pub username: String,
    pub password: Secret,
    /// An `otpauth://` address or a bare Base32 secret.
    pub totp: Secret,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub passkeys: Vec<Passkey>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub holder: String,
    pub number: Secret,
    pub expiry_month: String,
    pub expiry_year: String,
    pub code: Secret,
}

/// Text that is wiped from memory when it is no longer used.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(text)
    }
}

/// Where an encrypted item belongs. All of it is authenticated, so the server
/// cannot swap two items or pass an old revision off as a newer one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub account: Uuid,
    pub item: Uuid,
    pub revision: u64,
}

impl Place {
    fn context(&self) -> Vec<u8> {
        [
            b"item".as_slice(),
            self.account.as_bytes(),
            self.item.as_bytes(),
            &self.revision.to_be_bytes(),
        ]
        .concat()
    }
}

impl Item {
    pub fn rule(&self, url: &str) -> Rule {
        self.rules.get(url).copied().unwrap_or_default()
    }

    pub fn seal(&self, key: &ItemKey, place: Place) -> Result<Vec<u8>> {
        let plain = Zeroizing::new(serde_json::to_vec(self).map_err(|_| Error::Format)?);
        seal::seal(key.as_bytes(), &place.context(), &plain)
    }

    pub fn open(sealed: &[u8], key: &ItemKey, place: Place) -> Result<Self> {
        let plain = seal::open(key.as_bytes(), &place.context(), sealed)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Place {
        Place {
            account: Uuid::from_u128(1),
            item: Uuid::from_u128(2),
            revision: 5,
        }
    }

    fn login() -> Item {
        Item {
            name: "Ngân hàng".into(),
            kind: Kind::Login(Login {
                username: "cino".into(),
                password: Secret("mật khẩu".into()),
                totp: Secret::default(),
                passkeys: Vec::new(),
            }),
            urls: vec!["https://example.com".into()],
            ..Item::default()
        }
    }

    #[test]
    fn opens_every_kind() {
        let key = ItemKey::from_bytes([9; 32]);
        let card = Item {
            kind: Kind::Card(Card::default()),
            ..login()
        };
        let note = Item {
            kind: Kind::Note,
            notes: "x".into(),
            ..Item::default()
        };
        for item in [login(), card, note] {
            let sealed = item.seal(&key, place()).unwrap();
            assert!(Item::open(&sealed, &key, place()).unwrap() == item);
        }
    }

    #[test]
    fn an_item_only_opens_in_its_own_place() {
        let key = ItemKey::from_bytes([9; 32]);
        let sealed = login().seal(&key, place()).unwrap();
        for wrong in [
            Place {
                account: Uuid::from_u128(3),
                ..place()
            },
            Place {
                item: Uuid::from_u128(3),
                ..place()
            },
            Place {
                revision: 6,
                ..place()
            },
        ] {
            assert!(
                Item::open(&sealed, &key, wrong).err() == Some(Error::Decrypt),
                "{wrong:?}"
            );
        }
    }

    #[test]
    fn fields_from_a_newer_version_survive_an_edit() {
        let newer = r#"{"name":"a","kind":"note","colour":"red"}"#;
        let mut item: Item = serde_json::from_str(newer).unwrap();
        item.name = "b".into();
        let saved = serde_json::to_value(&item).unwrap();
        assert_eq!(saved["colour"], "red");
        assert_eq!(saved["name"], "b");
    }
}
