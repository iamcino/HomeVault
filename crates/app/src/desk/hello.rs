//! Opens the vault with Windows Hello. Windows keeps a key that signs only
//! after a finger, a face or the PIN. What it signs opens the vault's key,
//! which stays on this computer.

use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_client::{Session, Vault};
use vault_core::{
    keys::{VaultKey, WrappingKey},
    seal::random,
};

use super::{Desk, Result};

const FILE: &str = "hello.json";

#[derive(Serialize, Deserialize)]
struct Saved {
    account: Uuid,
    /// The key in Windows signs this. Nobody has to keep it secret.
    challenge: String,
    /// The vault's key.
    sealed: String,
}

impl Desk {
    fn saved_hello(&self) -> Option<Saved> {
        let file = std::fs::read(self.home.path(FILE)).ok()?;
        let saved: Saved = serde_json::from_slice(&file).ok()?;
        (saved.account == self.session.as_ref()?.account).then_some(saved)
    }

    /// Whether the vault can be opened this way now.
    pub(super) fn has_hello(&self) -> bool {
        self.can_hello && self.saved_hello().is_some()
    }

    pub(super) fn set_hello(&mut self, on: bool) -> Result<()> {
        if !on {
            return self.forget_hello();
        }
        let challenge = random::<32>()?;
        let signature = self.computer.hello_sign(true, &challenge)?;
        let with = WrappingKey::from_signature(&signature)?;
        let account = self.session.as_ref().map(|session| session.account);
        let account = account.ok_or("this device is not logged in")?;
        let key = VaultKey::from_bytes(*self.opened()?.vault.key());
        let saved = serde_json::to_vec(&Saved {
            account,
            challenge: BASE64.encode(&challenge),
            sealed: BASE64.encode(&key.wrap(&with, account)?),
        })?;
        std::fs::write(self.home.path(FILE), saved)?;
        Ok(())
    }

    pub(super) fn forget_hello(&self) -> Result<()> {
        match std::fs::remove_file(self.home.path(FILE)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Asks the person, and opens a second look at the vault.
    fn hello_vault(&mut self) -> Result<(Session, Vault)> {
        let saved = self.saved_hello().ok_or("Windows Hello is not set up")?;
        let session = self.session.clone().ok_or("this device is not logged in")?;
        let challenge = BASE64.decode(saved.challenge.as_bytes())?;
        let signature = self.computer.hello_sign(false, &challenge)?;
        let with = WrappingKey::from_signature(&signature)?;
        let sealed = BASE64.decode(saved.sealed.as_bytes())?;
        let key = VaultKey::unwrap(&sealed, &with, saved.account)
            .map_err(|_| "Windows Hello has changed. Use the master password")?;
        let vault = session.unlock_with_key(*key.as_bytes())?;
        Ok((session, vault))
    }

    pub(super) fn unlock_with_hello(&mut self) -> Result<()> {
        let (session, vault) = self.hello_vault()?;
        self.open_with(session, vault)
    }

    /// Instead of the master password, for a single decision.
    pub(super) fn check_hello(&mut self) -> Result<()> {
        self.hello_vault().map(drop)
    }
}
