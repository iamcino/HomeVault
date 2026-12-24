//! Phones that may answer agents in the owner's place.

use std::time::{Duration, Instant};

use uuid::Uuid;
use vault_agents::Result;
use vault_api::Phone;
use vault_client::{
    asks::{phones_work, PhoneLink},
    plain, Agent, Vault,
};

use super::{ago, DeviceRow};

/// How often the server is asked while a code is on the screen.
const LOOK_EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Phones {
    /// Whether a phone could reach the server at all.
    work: bool,
    known: Vec<Phone>,
    /// The one whose code is on the screen.
    coming: Option<PhoneLink>,
    looked: Option<Instant>,
}

impl Phones {
    pub fn load(vault: &Vault, agents: &[Agent]) -> Self {
        let mut phones = Self {
            work: phones_work(vault.server()),
            ..Self::default()
        };
        phones.look(vault, agents);
        phones
    }

    /// Only shown in the settings, so nothing waits for it to work.
    pub fn look(&mut self, vault: &Vault, agents: &[Agent]) {
        if self.work {
            self.looked = Some(Instant::now());
            if let Ok(known) = vault.phones(agents) {
                self.known = known;
            }
        }
    }

    pub fn rows(&self) -> Option<Vec<DeviceRow>> {
        let paired = self.known.iter().filter(|phone| !phone.name.is_empty());
        let row = |phone: &Phone| DeviceRow {
            id: phone.id.to_string(),
            name: plain(&phone.name),
            about: ago(phone.last_seen.unwrap_or(phone.created).max(0) as u64),
            current: false,
        };
        self.work.then(|| paired.map(row).collect())
    }

    /// Gives the QR code for the phone.
    pub fn add(&mut self, vault: &Vault, agents: &[Agent]) -> Result<Vec<Vec<bool>>> {
        self.leave(vault);
        let link = vault.add_phone(agents)?;
        let qr = link.qr()?;
        self.coming = Some(link);
        Ok(qr)
    }

    pub fn leave(&mut self, vault: &Vault) {
        if let Some(link) = self.coming.take() {
            // The code runs out by itself when this fails.
            let _ = vault.remove_phone(link.id);
        }
    }

    pub fn remove(&mut self, vault: &Vault, id: Uuid) -> Result<()> {
        vault.remove_phone(id)?;
        self.known.retain(|phone| phone.id != id);
        Ok(())
    }

    /// The name of the phone that just scanned the code.
    pub fn tick(&mut self, vault: &Vault, agents: &[Agent]) -> Option<String> {
        let id = self.coming.as_ref()?.id;
        if self.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return None;
        }
        self.look(vault, agents);
        let phone = self.known.iter().find(|phone| phone.id == id)?;
        let name = (!phone.name.is_empty()).then(|| plain(&phone.name))?;
        self.coming = None;
        Some(name)
    }

    /// The address in the QR code, for tests.
    #[cfg(test)]
    pub fn address(&self) -> Option<&str> {
        self.coming.as_ref().map(|link| link.address.as_str())
    }
}
