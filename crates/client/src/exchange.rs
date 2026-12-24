//! Passwords from other apps and for them. Such files are not encrypted, so
//! nothing here writes one without being asked.

mod json;
mod table;

use std::collections::{BTreeMap, HashSet};

use uuid::Uuid;
use vault_core::{
    item::{Item, Kind, Login},
    own::{Hidden, Own, Street},
    totp::Totp,
};
use zeroize::Zeroizing;

use crate::{streets, Entry, Error, Field, Result, Vault};

/// The hidden field in which recovery codes travel, because other apps have
/// no place for them.
const CODES: &str = "Recovery codes";
const LARGEST: usize = 64 << 20;

/// What was in a file.
#[derive(Default)]
pub struct Found {
    pub items: Vec<Moved>,
    /// Other apps keep passkeys in ways that this version does not read.
    pub passkeys: usize,
}

pub struct Moved {
    pub item: Item,
    /// The folder it was in. Empty without one.
    pub folder: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// The one of Bitwarden, which many apps read. Only passkeys do not fit.
    Json,
    /// The one of Chrome, which browsers read. It has logins and notes.
    Csv,
}

/// Reads a file of any app whose files are known, by what is in it.
pub fn read(file: &[u8]) -> Result<Found> {
    if file.len() > LARGEST {
        return Err(Error::Invalid("the file is too large".into()));
    }
    let text = Zeroizing::new(match file {
        [0xff, 0xfe, rest @ ..] => {
            let pairs = rest.as_chunks::<2>().0.iter();
            let units: Vec<_> = pairs.map(|two| u16::from_le_bytes(*two)).collect();
            String::from_utf16(&units).map_err(|_| unknown())?
        }
        _ => std::str::from_utf8(file).map_err(|_| unknown())?.to_owned(),
    });
    let text = text.trim_start_matches('\u{feff}').trim();
    match text.starts_with('{') {
        true => json::read(text),
        false => table::read(text),
    }
}

/// Gives the file, and how many items did not fit in it.
pub fn write(
    format: Format,
    entries: &[Entry],
    streets: &[Street],
) -> Result<(Zeroizing<Vec<u8>>, usize)> {
    match format {
        Format::Json => json::write(entries, streets),
        Format::Csv => table::write(entries, streets),
    }
}

fn unknown() -> Error {
    Error::Invalid("there are no passwords in this file that can be read".into())
}

/// What makes two items the same for the person.
fn sameness(item: &Item) -> [String; 6] {
    let of = |field: Field| field.of(item).unwrap_or_default().to_owned();
    [
        item.name.trim().to_owned(),
        of(Field::Username) + &of(Field::Number),
        of(Field::Password),
        of(Field::Url).trim_end_matches('/').to_owned(),
        of(Field::Totp),
        of(Field::Notes),
    ]
}

impl Found {
    /// Leaves out what is in the vault already, or twice in the file. Gives
    /// how many that were.
    pub fn leave_known(&mut self, entries: &[Entry]) -> usize {
        let before = self.items.len();
        let mut known: HashSet<_> = entries.iter().map(|entry| sameness(&entry.item)).collect();
        self.items.retain(|one| known.insert(sameness(&one.item)));
        before - self.items.len()
    }

    /// Makes a street for each folder that has none of its name, and puts the
    /// items there.
    pub fn build_streets(&mut self, vault: &Vault, mut all: Vec<Street>) -> Result<()> {
        let known = all.len();
        let mut ids: BTreeMap<String, Uuid> = BTreeMap::new();
        for street in &all {
            ids.entry(street.name.to_lowercase()).or_insert(street.id);
        }
        for one in self.items.iter_mut().filter(|one| !one.folder.is_empty()) {
            let id = ids.entry(one.folder.to_lowercase()).or_insert_with(|| {
                let street = Street {
                    id: Uuid::new_v4(),
                    name: one.folder.clone(),
                    style: (all.len() % 5) as u8,
                };
                all.push(street);
                all[all.len() - 1].id
            });
            one.item.own.street = Some(*id);
        }
        match all.len() > known {
            true => streets::save(vault, all),
            false => Ok(()),
        }
    }
}

/// What every file has in some way, on its way to an item.
#[derive(Default)]
struct Parts {
    name: String,
    folder: String,
    urls: Vec<String>,
    username: String,
    password: String,
    totp: String,
    notes: String,
    /// What has no place of its own. It is kept, but only for the owner.
    others: Vec<(String, String)>,
}

impl Parts {
    /// None when there is nothing in it.
    fn finish(self, kind: Option<Kind>) -> Option<Moved> {
        let mut own = Own::default();
        for (name, value) in self.others {
            let name = short(&name);
            if value.trim().is_empty() {
                continue;
            }
            if name == CODES {
                own.set_codes(&value, 0);
                continue;
            }
            own.hidden.push(Hidden {
                name: if name.is_empty() { "?".into() } else { name },
                value: value.into(),
            });
        }
        let mut totp = self.totp.trim().to_owned();
        if !totp.is_empty() && Totp::parse(&totp).is_err() {
            // Not one that can be used, but still the person's.
            own.hidden.push(Hidden {
                name: "TOTP".into(),
                value: std::mem::take(&mut totp).into(),
            });
        }
        let mut item = Item {
            name: short(&self.name),
            notes: self.notes.trim_end().into(),
            own,
            ..Item::default()
        };
        for url in self.urls {
            let url = url.trim();
            if !url.is_empty() && item.urls.iter().all(|one| one != url) {
                item.urls.push(url.into());
            }
        }
        let is_login = !item.urls.is_empty()
            || [&self.username, &self.password, &totp]
                .iter()
                .any(|one| !one.is_empty());
        item.kind = match kind {
            Some(kind) => kind,
            None if is_login => Kind::Login(Login {
                username: self.username.trim().into(),
                password: self.password.into(),
                totp: totp.into(),
                passkeys: Vec::new(),
            }),
            None => Kind::Note,
        };
        let is_empty = item.kind == Kind::Note && item.notes.is_empty() && item.own.is_empty();
        if is_empty && item.name.is_empty() {
            return None;
        }
        if item.name.is_empty() {
            item.name = item.urls.first().map_or("?".into(), |url| host(url));
        }
        let folder = self.folder.trim().trim_matches('/').to_owned();
        Some(Moved {
            item,
            folder: short(&folder),
        })
    }
}

fn short(name: &str) -> String {
    crate::plain(name).trim().into()
}

/// What people would call a page that has no name.
fn host(url: &str) -> String {
    let parsed = url::Url::parse(url).ok();
    let host = parsed.as_ref().and_then(url::Url::host_str);
    let host = host.map_or_else(|| short(url), str::to_owned);
    host.strip_prefix("www.")
        .map_or(host.clone(), str::to_owned)
}

/// The street of an item, by its name.
fn folder<'a>(item: &Item, streets: &'a [Street]) -> Option<&'a Street> {
    let id = item.own.street?;
    streets.iter().find(|street| street.id == id)
}

/// The recovery codes as one text. A cross stands before those that were used.
fn codes(own: &Own) -> String {
    let lines = own.codes.iter().map(|one| match one.used {
        Some(_) => format!("[x] {}", one.code.as_str()),
        None => one.code.as_str().to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
