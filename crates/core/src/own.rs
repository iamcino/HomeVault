//! What belongs to the owner of a vault alone. Agents that an item is shared
//! with see that there is something, and cannot open it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{item::Secret, recovery};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    /// Where the item stands. None is no street of the person's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub street: Option<Uuid>,
    /// For when the second step is lost. Each works once.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codes: Vec<Recovery>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<Hidden>,
    /// Chosen by the person, instead of the one of the website.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<Logo>,
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub code: Secret,
    /// When it was used, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
}

/// Something else to hide, under the person's own name for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hidden {
    pub name: String,
    pub value: Secret,
}

/// It is kept with the item, so nobody is asked for it again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Logo {
    /// Where it came from.
    pub link: String,
    /// A small PNG in Base64.
    pub picture: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Street {
    pub id: Uuid,
    pub name: String,
    /// How its houses are built.
    #[serde(default)]
    pub style: u8,
}

impl Recovery {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned().into(),
            used: None,
        }
    }
}

impl Own {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The codes that were not used yet.
    pub fn left(&self) -> usize {
        self.codes.iter().filter(|one| one.used.is_none()).count()
    }

    /// Takes the codes out of a pasted text. Without any that look like codes,
    /// every line is one. Those that were here stay as used as they were.
    pub fn set_codes(&mut self, text: &str, now: u64) {
        let known = std::mem::take(&mut self.codes);
        for found in read_codes(text) {
            let was = known.iter().find(|one| one.code.as_str() == found.code);
            self.codes.push(match was {
                Some(was) => was.clone(),
                None => Recovery {
                    used: found.used.then_some(now),
                    ..Recovery::new(&found.code)
                },
            });
        }
    }

    pub fn codes_text(&self) -> String {
        let codes: Vec<_> = self.codes.iter().map(|one| one.code.as_str()).collect();
        codes.join("\n")
    }
}

/// The codes that [`Own::set_codes`] takes.
pub fn read_codes(text: &str) -> Vec<recovery::Found> {
    let found = recovery::find(text);
    if !found.is_empty() {
        return found;
    }
    let mut lines: Vec<recovery::Found> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if lines.iter().all(|one| one.code != line) {
            lines.push(recovery::Found {
                code: line.into(),
                used: false,
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_paste_keeps_what_was_used() {
        let mut own = Own::default();
        own.set_codes("aaaa-1111\nbbbb-2222", 5);
        own.codes[1].used = Some(7);
        own.set_codes("[x] cccc-3333\nbbbb-2222\naaaa-1111", 9);
        let used: Vec<_> = own.codes.iter().map(|one| one.used).collect();
        assert_eq!(used, [Some(9), Some(7), None]);
        assert_eq!((own.left(), own.codes_text().lines().count()), (1, 3));
        // Words that look like no code are still the person's.
        own.set_codes("blue horse\nred door", 9);
        assert_eq!(own.codes_text(), "blue horse\nred door");
    }
}
