//! From the master password to the key that opens the vault.
//!
//! ```text
//! password + salt --Argon2id--> root --HKDF--> login key   (sent to the server)
//!                                   \--HKDF--> wrapping key (stays on the device)
//! vault key: random, sealed with the wrapping key
//! item key:  random, one per item, sealed with the vault key
//! ```
//!
//! Items have keys of their own so that one item can be shared, with a person
//! or an agent, without giving away the vault key. See [`crate::share`].

use argon2::{Algorithm, Argon2, Params, Version};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    seal::{self, random},
    Error, Result,
};

/// Stored on the server in the clear, because a new device needs it to log in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfSettings {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
    pub salt: [u8; 16],
}

impl KdfSettings {
    /// Weaker settings are refused, so a hostile server cannot ask for a cheap
    /// login key and then guess the password from it.
    const MIN_MEMORY_KIB: u32 = 64 * 1024;
    const MIN_PASSES: u32 = 3;
    /// Larger settings are refused, so it cannot exhaust the device either.
    const MAX_MEMORY_KIB: u32 = 1024 * 1024;
    const MAX_PASSES: u32 = 20;
    const MAX_LANES: u32 = 16;

    pub fn generate() -> Result<Self> {
        Ok(Self {
            memory_kib: Self::MIN_MEMORY_KIB,
            passes: Self::MIN_PASSES,
            lanes: 4,
            salt: random()?,
        })
    }

    fn check(&self) -> Result<()> {
        let ok = (Self::MIN_MEMORY_KIB..=Self::MAX_MEMORY_KIB).contains(&self.memory_kib)
            && (Self::MIN_PASSES..=Self::MAX_PASSES).contains(&self.passes)
            && (1..=Self::MAX_LANES).contains(&self.lanes);
        ok.then_some(()).ok_or(Error::KdfSettings)
    }
}

/// Proves the master password to the server. The server must hash it again
/// before storing it, because whoever holds it can log in.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct LoginKey([u8; 32]);

impl LoginKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Seals the vault key. It never leaves the device.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct WrappingKey([u8; 32]);

/// Seals the item keys and the identity of one account.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct VaultKey([u8; 32]);

/// Derives both keys. Slow on purpose: call it off the UI thread.
pub fn derive(password: &str, settings: &KdfSettings) -> Result<(LoginKey, WrappingKey)> {
    settings.check()?;
    let params = Params::new(
        settings.memory_kib,
        settings.passes,
        settings.lanes,
        Some(32),
    )
    .map_err(|_| Error::KdfSettings)?;
    let mut root = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), &settings.salt, &mut *root)
        .map_err(|_| Error::KdfSettings)?;

    let expand = |info: &[u8]| {
        let mut key = [0u8; 32];
        Hkdf::<Sha256>::new(None, &*root)
            .expand(info, &mut key)
            .map(|()| key)
            .map_err(|_| Error::KdfSettings)
    };
    Ok((
        LoginKey(expand(b"home-vault/login/v1")?),
        WrappingKey(expand(b"home-vault/wrap/v1")?),
    ))
}

impl WrappingKey {
    /// For a device that can sign but not keep a secret for others, such as
    /// Windows Hello. The same signature gives the same key.
    pub fn from_signature(signature: &[u8]) -> Result<Self> {
        Self::from_secret(signature, b"home-vault/device/v1")
    }

    /// For the secret that a passkey gives for our salt (the `prf` extension of
    /// WebAuthn). Only this passkey gives it, after it checked the person.
    pub fn from_passkey(secret: &[u8; 32]) -> Result<Self> {
        Self::from_secret(secret, b"home-vault/passkey/v1")
    }

    fn from_secret(secret: &[u8], info: &[u8]) -> Result<Self> {
        let mut key = [0u8; 32];
        Hkdf::<Sha256>::new(None, secret)
            .expand(info, &mut key)
            .map_err(|_| Error::KdfSettings)?;
        Ok(Self(key))
    }
}

impl VaultKey {
    pub fn generate() -> Result<Self> {
        random().map(Self)
    }

    /// For a key that the operating system kept, when the person chose to stay
    /// unlocked on this device.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// For small things the account keeps besides items. `context` says what the
    /// value is and where it belongs.
    pub fn seal(&self, context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        seal::seal(&self.0, &own_context(context), plain)
    }

    pub fn open(&self, context: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        seal::open(&self.0, &own_context(context), sealed)
    }

    /// Changing the master password only needs a new wrap: items stay as they are.
    pub fn wrap(&self, with: &WrappingKey, account: Uuid) -> Result<Vec<u8>> {
        seal::seal(&with.0, &context(account), &self.0)
    }

    pub fn unwrap(wrapped: &[u8], with: &WrappingKey, account: Uuid) -> Result<Self> {
        let plain = seal::open(&with.0, &context(account), wrapped)?;
        plain
            .as_slice()
            .try_into()
            .map(Self)
            .map_err(|_| Error::Format)
    }
}

/// Encrypts the content of one item. Whoever holds it can read and change that
/// item and nothing else.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct ItemKey([u8; 32]);

impl ItemKey {
    /// Make a new one, and seal the item again, whenever someone loses access.
    pub fn generate() -> Result<Self> {
        random().map(Self)
    }

    pub(crate) fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub(crate) fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn wrap(&self, with: &VaultKey, account: Uuid, item: Uuid) -> Result<Vec<u8>> {
        seal::seal(&with.0, &item_key_context(account, item), &self.0)
    }

    pub fn unwrap(wrapped: &[u8], with: &VaultKey, account: Uuid, item: Uuid) -> Result<Self> {
        let plain = seal::open(&with.0, &item_key_context(account, item), wrapped)?;
        plain
            .as_slice()
            .try_into()
            .map(Self)
            .map_err(|_| Error::Format)
    }
}

fn own_context(context: &[u8]) -> Vec<u8> {
    [b"own:".as_slice(), context].concat()
}

fn item_key_context(account: Uuid, item: Uuid) -> Vec<u8> {
    [b"item-key".as_slice(), account.as_bytes(), item.as_bytes()].concat()
}

fn context(account: Uuid) -> Vec<u8> {
    [b"vault-key".as_slice(), account.as_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> KdfSettings {
        KdfSettings {
            memory_kib: 64 * 1024,
            passes: 3,
            lanes: 4,
            salt: [1; 16],
        }
    }

    #[test]
    fn same_password_gives_the_same_keys_and_the_two_keys_differ() {
        let (login, wrap) = derive("correct horse", &settings()).unwrap();
        let (login2, wrap2) = derive("correct horse", &settings()).unwrap();
        assert_eq!(login.0, login2.0);
        assert_eq!(wrap.0, wrap2.0);
        assert_ne!(login.0, wrap.0);
    }

    #[test]
    fn password_and_salt_both_matter() {
        let (login, _) = derive("correct horse", &settings()).unwrap();
        let (other, _) = derive("correct horsf", &settings()).unwrap();
        assert_ne!(login.0, other.0);
        let (other, _) = derive(
            "correct horse",
            &KdfSettings {
                salt: [2; 16],
                ..settings()
            },
        )
        .unwrap();
        assert_ne!(login.0, other.0);
    }

    #[test]
    fn settings_a_server_could_abuse_are_refused() {
        for bad in [
            KdfSettings {
                memory_kib: 1024,
                ..settings()
            },
            KdfSettings {
                memory_kib: u32::MAX,
                ..settings()
            },
            KdfSettings {
                passes: 1,
                ..settings()
            },
            KdfSettings {
                passes: 1000,
                ..settings()
            },
            KdfSettings {
                lanes: 0,
                ..settings()
            },
        ] {
            assert_eq!(derive("x", &bad).err(), Some(Error::KdfSettings), "{bad:?}");
        }
    }

    #[test]
    fn vault_key_survives_a_password_change() {
        let account = Uuid::new_v4();
        let vault = VaultKey::generate().unwrap();
        let (old, new) = (WrappingKey([3; 32]), WrappingKey([4; 32]));
        let wrapped = vault.wrap(&old, account).unwrap();
        let opened = VaultKey::unwrap(&wrapped, &old, account).unwrap();
        let again = VaultKey::unwrap(&opened.wrap(&new, account).unwrap(), &new, account).unwrap();
        assert_eq!(vault.0, again.0);
    }

    #[test]
    fn wrapped_key_needs_the_right_password_and_account() {
        let account = Uuid::new_v4();
        let wrapped = VaultKey::generate()
            .unwrap()
            .wrap(&WrappingKey([3; 32]), account)
            .unwrap();
        assert!(VaultKey::unwrap(&wrapped, &WrappingKey([4; 32]), account).is_err());
        assert!(VaultKey::unwrap(&wrapped, &WrappingKey([3; 32]), Uuid::new_v4()).is_err());
    }

    #[test]
    fn an_item_key_only_opens_for_its_own_vault_account_and_item() {
        let (account, item) = (Uuid::new_v4(), Uuid::new_v4());
        let vault = VaultKey::generate().unwrap();
        let key = ItemKey::generate().unwrap();
        let wrapped = key.wrap(&vault, account, item).unwrap();
        let opened = ItemKey::unwrap(&wrapped, &vault, account, item).unwrap();
        assert_eq!(opened.0, key.0);

        let other = Uuid::new_v4();
        assert!(ItemKey::unwrap(&wrapped, &vault, other, item).is_err());
        assert!(ItemKey::unwrap(&wrapped, &vault, account, other).is_err());
        let stranger = VaultKey::generate().unwrap();
        assert!(ItemKey::unwrap(&wrapped, &stranger, account, item).is_err());
    }

    /// RFC 5869, appendix A.1.
    #[test]
    fn hkdf_matches_the_rfc_vector() {
        let salt: Vec<u8> = (0x00..=0x0c).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        let mut out = [0; 42];
        Hkdf::<Sha256>::new(Some(&salt), &[0x0b; 22])
            .expand(&info, &mut out)
            .unwrap();
        assert_eq!(
            data_encoding::HEXLOWER.encode(&out),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
    }

    /// RFC 9106, section 5.3.
    #[test]
    fn argon2id_matches_the_rfc_vector() {
        let params = argon2::ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .output_len(32)
            .data(argon2::AssociatedData::new(&[4; 12]).unwrap())
            .build()
            .unwrap();
        let mut out = [0; 32];
        Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[1; 32], &[2; 16], &mut out)
            .unwrap();
        assert_eq!(
            data_encoding::HEXLOWER.encode(&out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }
}
