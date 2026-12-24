//! Keeps vaults without a server the same on several devices. Each device
//! writes one file of its own into the person's cloud storage, and reads those
//! of the others. So no two devices ever write the same file, and the storage
//! needs no locks. What is in the files opens only with the vault's key.

mod back;
mod cloud;
#[cfg(test)]
mod fake;
mod merge;
mod oauth;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use vault_api::Blob;
use vault_client::Vault;
use vault_core::keys::{self, KdfSettings, VaultKey};
use vault_server::store::{Person, Store};

pub use back::WayBack;
pub use cloud::{Cloud, Drive, Found, Provider, Service};
use merge::{hash, merge, Items, Version};
pub use oauth::SignIn;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the cloud storage cannot be reached: {0}")]
    Network(String),
    #[error("the cloud storage refused it ({0})")]
    Refused(u16),
    #[error("the cloud storage sent an answer this version does not understand")]
    Answer,
    #[error("the sign-in to the cloud storage has ended. Connect it again")]
    SignedOut,
    #[error("the cloud storage is full")]
    Full,
    #[error("Home Vault was not allowed to use the cloud storage")]
    NotAllowed,
    #[error("the sign-in was cancelled")]
    Cancelled,
    #[error("another vault is in this cloud storage already")]
    OtherVault,
    #[error("there is no vault in this cloud storage yet")]
    NoVault,
    #[error("another device has a newer version of Home Vault. Update this one")]
    Newer,
    #[error("the state of syncing cannot be saved: {0}")]
    Here(String),
    #[error("the system random number generator failed")]
    Random,
    #[error(transparent)]
    Vault(#[from] vault_client::Error),
    #[error(transparent)]
    Crypto(#[from] vault_core::Error),
    #[error(transparent)]
    Store(#[from] vault_server::Error),
}

const FORMAT: u32 = 1;
const ENDING: &str = ".homevault-sync";
const CONTEXT: &str = "sync-file/v1";

/// The file of one device. Whoever has it can only guess master passwords, as
/// slowly as with a file of the vault itself.
#[derive(Serialize, Deserialize)]
struct File {
    format: u32,
    account: Uuid,
    /// For a new device, which has nothing but the master password.
    kdf: KdfSettings,
    vault_key: Blob,
    person_at: u64,
    body: Blob,
}

#[derive(Serialize, Deserialize)]
struct Inside {
    person: Person,
    /// When its master password was last changed.
    person_at: u64,
    items: Items,
}

/// What a device remembers between two times. Kept sealed.
#[derive(Clone, Serialize, Deserialize)]
pub struct State {
    pub provider: Provider,
    pub refresh: String,
    device: Uuid,
    items: BTreeMap<Uuid, Known>,
    person: String,
    person_at: u64,
    /// Files of others that were read already, by name.
    read: BTreeMap<String, String>,
    /// What our own file holds.
    sent: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Known {
    seen: BTreeMap<Uuid, u64>,
    at: u64,
    /// None once it is deleted.
    hash: Option<String>,
}

#[derive(Default)]
pub struct Outcome {
    /// Something here is different now.
    pub changed: bool,
    /// The master password was changed on another device.
    pub password: Option<Person>,
}

impl State {
    pub fn new(provider: Provider, refresh: String) -> Self {
        Self {
            provider,
            refresh,
            device: Uuid::new_v4(),
            items: BTreeMap::new(),
            person: String::new(),
            person_at: 0,
            read: BTreeMap::new(),
            sent: String::new(),
        }
    }

    fn file(&self) -> String {
        format!("{}{ENDING}", self.device)
    }

    /// The items here with their versions. What differs from the last time was
    /// changed on this device.
    fn note(&mut self, vault: &Vault, all: &vault_api::Changes, now: u64) -> Result<Items> {
        let here = vault.read_all(all)?;
        let mut here: BTreeMap<_, _> = here.into_iter().map(|one| (one.id, one.item)).collect();
        for id in here.keys() {
            self.items.entry(*id).or_insert_with(|| Known {
                seen: BTreeMap::new(),
                at: 0,
                hash: None,
            });
        }
        let items = self.items.iter_mut().map(|(id, known)| {
            let item = here.remove(id);
            let new = item.as_ref().map(hash);
            if new != known.hash {
                *known.seen.entry(self.device).or_default() += 1;
                known.at = now;
                known.hash = new;
            }
            let version = Version {
                seen: known.seen.clone(),
                at: known.at,
                item,
            };
            (*id, version)
        });
        Ok(items.collect())
    }

    fn keep(&mut self, id: Uuid, version: &Version) {
        let known = Known {
            seen: version.seen.clone(),
            at: version.at,
            hash: version.item.as_ref().map(hash),
        };
        self.items.insert(id, known);
    }
}

/// Brings this device and the others together. `save` is called whenever the
/// state must not be lost.
pub fn run(
    vault: &Vault,
    account: Uuid,
    store: &Store,
    state: &mut State,
    cloud: &mut dyn Cloud,
    now: u64,
    mut save: impl FnMut(&State) -> Result<()>,
) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let files = cloud.list()?;
    let all = vault.sealed_items()?;
    let mine = state.note(vault, &all, now)?;
    let mut merged = mine.clone();

    let mut person = store.person(account)?;
    let known = digest(&person)?;
    if known != state.person {
        // The first time does not count, or a new device would seem to be the
        // one that changed the password last.
        state.person_at = if state.person.is_empty() { 1 } else { now };
        state.person = known;
    }

    let mut read = BTreeMap::new();
    let own = state.file();
    for file in files.iter().filter(|file| file.name.ends_with(ENDING)) {
        if file.name == own {
            continue;
        }
        let before = state.read.get(&file.name);
        if before == Some(&file.tag) && !file.tag.is_empty() {
            read.insert(file.name.clone(), file.tag.clone());
            continue;
        }
        // One that is damaged, or only half there yet, stops nobody. It is
        // read again the next time.
        let Some(found) = open_file(&cloud.get(file)?)? else {
            continue;
        };
        if found.account != account {
            return Err(Error::OtherVault);
        }
        let Ok(inside) = vault.unseal(CONTEXT, &found.body.0) else {
            continue;
        };
        let Ok(inside) = serde_json::from_slice::<Inside>(&inside) else {
            continue;
        };
        if inside.person.account != account {
            continue;
        }
        if inside.person_at > state.person_at && inside.person != person {
            person = inside.person;
            state.person_at = inside.person_at;
            outcome.password = Some(person.clone());
        } else if inside.person == person {
            state.person_at = state.person_at.max(inside.person_at);
        }
        merge(&mut merged, inside.items);
        read.insert(file.name.clone(), file.tag.clone());
    }

    if let Some(person) = &outcome.password {
        store.save_person(person)?;
        state.person = digest(person)?;
    }
    for (id, version) in &mut merged {
        let old = mine.get(id);
        let differs = old.map_or(version.item.is_some(), |old| old.item != version.item);
        if differs {
            match vault.put(*id, version.item.clone(), &all) {
                Ok(()) => outcome.changed = true,
                Err(vault_client::Error::Refused { .. }) => {
                    // It was changed here a moment ago. The next time brings
                    // both together, so the files have to be read again.
                    read.clear();
                    match old {
                        Some(old) => *version = old.clone(),
                        None => continue,
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
        state.keep(*id, version);
    }
    state.read = read;
    save(state)?;

    // Only what is known to be here, like the state.
    merged.retain(|id, _| state.items.contains_key(id));
    let inside = Inside {
        person,
        person_at: state.person_at,
        items: merged,
    };
    let sent = digest(&inside)?;
    let old = files.iter().find(|file| file.name == own);
    if sent != state.sent || old.is_none() {
        let plain = serde_json::to_vec(&inside).map_err(|_| Error::Answer)?;
        let file = File {
            format: FORMAT,
            account,
            kdf: inside.person.kdf.clone(),
            vault_key: inside.person.vault_key.clone(),
            person_at: inside.person_at,
            body: Blob(vault.seal(CONTEXT, &plain)?),
        };
        let bytes = serde_json::to_vec(&file).map_err(|_| Error::Answer)?;
        cloud.put(&own, old, &bytes)?;
        state.sent = sent;
        save(state)?;
    }
    Ok(outcome)
}

/// A vault that is in the storage, for a device that has none yet.
pub struct Remote(Vec<File>);

impl Remote {
    pub fn find(cloud: &mut dyn Cloud) -> Result<Self> {
        let mut found = Vec::new();
        for file in cloud.list()? {
            if file.name.ends_with(ENDING) {
                found.extend(open_file(&cloud.get(&file)?)?);
            }
        }
        // The newest master password counts.
        found.sort_by_key(|file| std::cmp::Reverse(file.person_at));
        match found.first() {
            None => Err(Error::NoVault),
            Some(first) if found.iter().any(|file| file.account != first.account) => {
                Err(Error::OtherVault)
            }
            Some(_) => Ok(Self(found)),
        }
    }

    /// The account to make on this device. The items come with the first
    /// [`run`].
    pub fn open(&self, password: &str) -> Result<Person> {
        const WRONG: Error = Error::Vault(vault_client::Error::WrongPassword);
        let file = self.0.first().ok_or(Error::NoVault)?;
        let (_, wrapping) = keys::derive(password, &file.kdf)?;
        let key =
            VaultKey::unwrap(&file.vault_key.0, &wrapping, file.account).map_err(|_| WRONG)?;
        let inside = key.open(CONTEXT.as_bytes(), &file.body.0)?;
        let inside: Inside = serde_json::from_slice(&inside).map_err(|_| Error::Answer)?;
        match inside.person.account == file.account && inside.person.vault_key == file.vault_key {
            true => Ok(inside.person),
            false => Err(Error::Answer),
        }
    }
}

/// None when it is damaged.
fn open_file(bytes: &[u8]) -> Result<Option<File>> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    match serde_json::from_slice::<Format>(bytes) {
        Ok(Format { format }) if format > FORMAT => Err(Error::Newer),
        _ => Ok(serde_json::from_slice(bytes).ok()),
    }
}

fn digest(value: &impl Serialize) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::Answer)?;
    Ok(data_encoding::HEXLOWER.encode(&Sha256::digest(bytes)))
}
