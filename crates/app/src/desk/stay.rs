//! Keeps the vault open on this computer, also after a restart, until the
//! person locks it. The system closes the vault's key so that only this
//! person's account on this computer can open it. Whoever uses that account can
//! then open the vault, and the window says so before it is turned on.

use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use vault_core::keys::VaultKey;
use zeroize::Zeroizing;

use super::*;

const FILE: &str = "stay.json";
/// Right after the computer started, the network may not be there yet.
const AGAIN: Duration = Duration::from_secs(20);

#[derive(Serialize, Deserialize)]
struct Saved {
    account: Uuid,
    /// The vault's key, closed by the system.
    key: String,
}

impl Desk {
    pub(super) fn stays(&self) -> Option<bool> {
        let can = self.computer.can_keep();
        can.then_some(self.settings.stay)
    }

    pub(super) fn set_stay(&mut self, on: bool, password: &str) -> Result<()> {
        if on {
            let session = self.session.as_ref();
            let session = session.ok_or("this device is not logged in")?;
            // It takes a lock off, so it has to be the owner who asks.
            session.unlock(password)?;
            self.keep_open()?;
        } else {
            self.forget_open()?;
        }
        self.settings.stay = on;
        self.save_settings()
    }

    fn keep_open(&mut self) -> Result<()> {
        let key = Zeroizing::new(*self.opened()?.vault.key());
        let account = self.session.as_ref().map(|session| session.account);
        let saved = serde_json::to_vec(&Saved {
            account: account.ok_or("this device is not logged in")?,
            key: BASE64.encode(&self.computer.keep(&key[..])?),
        })?;
        vault_agents::home::write_private(&self.home.path(FILE), &saved)?;
        Ok(())
    }

    /// After this only the password or Windows Hello opens the vault.
    pub(super) fn forget_open(&self) -> Result<()> {
        match std::fs::remove_file(self.home.path(FILE)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// The person has opened the vault again, so it stays open from here on.
    pub(super) fn stay_again(&mut self) {
        if self.stays() == Some(true) && !self.home.path(FILE).exists() {
            // Then it only asks the next time.
            let _ = self.keep_open();
        }
    }

    /// Opens the vault without a question. Whether it did.
    pub(super) fn open_by_itself(&mut self) -> bool {
        let again = self.woke.is_none_or(|woke| woke.elapsed() > AGAIN);
        if self.open.is_some() || self.stays() != Some(true) || !again {
            return false;
        }
        let Some((session, key)) = self.kept() else {
            return false;
        };
        self.woke = Some(Instant::now());
        let vault = session.unlock_with_key(*key.as_bytes());
        vault.is_ok_and(|vault| self.open_with(session, vault).is_ok())
    }

    fn kept(&mut self) -> Option<(Session, VaultKey)> {
        let file = std::fs::read(self.home.path(FILE)).ok()?;
        let session = self.session.clone()?;
        let saved = serde_json::from_slice(&file).ok();
        let key = saved.and_then(|saved: Saved| {
            let closed = BASE64.decode(saved.key.as_bytes()).ok()?;
            let key = Zeroizing::new(self.computer.kept(&closed).ok()?);
            let key: [u8; 32] = key.as_slice().try_into().ok()?;
            (saved.account == session.account).then(|| VaultKey::from_bytes(key))
        });
        if key.is_none() {
            // Copied from another computer, or broken.
            let _ = self.forget_open();
        }
        Some((session, key?))
    }
}
