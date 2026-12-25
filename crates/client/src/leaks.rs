//! Asks Have I Been Pwned about passwords. Only the first five signs of a
//! print go there, without anything about the person, and the answer is always
//! about as long, whatever is in it.

use std::collections::{BTreeMap, BTreeSet};

use http::Request;
use serde::{Deserialize, Serialize};
use vault_core::leaks::Print;

use crate::{transport, Entry, Error, Field, Result};

pub const SERVICE: &str = "https://api.pwnedpasswords.com";

/// How often each of them was seen. They must all begin the same.
pub fn times(service: &str, prints: &[Print]) -> Result<Vec<u64>> {
    let Some(first) = prints.first() else {
        return Ok(Vec::new());
    };
    let request = Request::get(format!("{service}/range/{}", first.shared()));
    // Browsers say who they are by themselves.
    #[cfg(not(target_arch = "wasm32"))]
    let request = request.header("user-agent", "HomeVault");
    let request = request
        .header("add-padding", "true")
        .body(Vec::new())
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let (status, answer) = transport::run(request)?;
    let answer = String::from_utf8(answer).map_err(|_| Error::Answer)?;
    if status != 200 {
        return Err(Error::Answer);
    }
    let times = prints.iter().map(|print| print.times_in(&answer));
    times.collect::<Option<_>>().ok_or(Error::Answer)
}

/// The list grows, so each password is looked at again after a week.
const LASTS: u64 = 7 * 86_400;

/// What is known already. By its print: how often a password was seen, and
/// when that was asked.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Known(BTreeMap<String, (u64, u64)>);

impl Known {
    /// How often the password of an item was seen. None when it is not known
    /// to be there.
    pub fn times(&self, entry: &Entry) -> Option<u64> {
        if self.0.is_empty() {
            return None;
        }
        let print = Print::of(Field::Password.of(&entry.item)?);
        let (times, _) = self.0.get(print.as_str())?;
        Some(*times).filter(|times| *times > 0)
    }

    pub fn is_checked(&self, entry: &Entry) -> bool {
        let password = Field::Password.of(&entry.item);
        password.is_some_and(|one| self.0.contains_key(Print::of(one).as_str()))
    }

    pub fn learn(&mut self, some: Vec<(Print, u64)>, now: u64) {
        let some = some.into_iter();
        self.0
            .extend(some.map(|(print, times)| (print.as_str().into(), (times, now))));
    }

    /// The passwords to ask about now, in order. Forgets those that nobody has
    /// any more.
    pub fn due(&mut self, entries: &[Entry], now: u64) -> BTreeSet<Print> {
        let passwords = entries.iter();
        let passwords = passwords.filter_map(|entry| Field::Password.of(&entry.item));
        let mut prints: BTreeSet<_> = passwords.map(Print::of).collect();
        self.0
            .retain(|known, _| prints.iter().any(|print| print.as_str() == known));
        prints.retain(|print| {
            let known = self.0.get(print.as_str());
            known.is_none_or(|(_, asked)| asked + LASTS < now)
        });
        prints
    }
}
