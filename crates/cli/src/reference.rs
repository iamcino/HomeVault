//! `hv://ITEM/FIELD`, the way to name a secret without showing it.

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
pub use vault_client::Field;

pub const SCHEME: &str = "hv://";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// A name or an id.
    pub item: String,
    pub field: Field,
}

impl FromStr for Reference {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("\"{text}\" is not like hv://ITEM/FIELD");
        let rest = text.strip_prefix(SCHEME).ok_or_else(bad)?;
        let (item, field) = rest.rsplit_once('/').ok_or_else(bad)?;
        let field = Field::ALL
            .into_iter()
            .find(|known| known.name() == field)
            .ok_or_else(|| format!("\"{field}\" is not a field. Known: {}", names(&Field::ALL)))?;
        if item.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            item: item.into(),
            field,
        })
    }
}

pub fn names(fields: &[Field]) -> String {
    let names: Vec<_> = fields.iter().map(|field| field.name()).collect();
    names.join(",")
}

/// Finds the one item that `wanted`, a name or an id, stands for.
pub fn pick<T>(
    wanted: &str,
    items: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> (Uuid, String),
) -> Result<Option<T>, String> {
    let wanted = wanted.strip_prefix(SCHEME).unwrap_or(wanted);
    let id = Uuid::parse_str(wanted).ok();
    let lower = wanted.to_lowercase();
    let mut found: Vec<T> = items
        .into_iter()
        .filter(|item| {
            let (item, name) = key(item);
            id == Some(item) || name.to_lowercase() == lower
        })
        .collect();
    if found.len() > 1 {
        let ids: Vec<_> = found.iter().map(|item| key(item).0.to_string()).collect();
        return Err(format!(
            "several items are named \"{wanted}\". Use an id: {}",
            ids.join(", ")
        ));
    }
    Ok(found.pop())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_references() {
        let ok: Reference = "hv://My shop/admin/password".parse().unwrap();
        assert_eq!(ok.item, "My shop/admin");
        assert_eq!(ok.field, Field::Password);
        for bad in [
            "hv://GitHub",
            "hv:///password",
            "hv://a/seed",
            "GitHub/password",
        ] {
            assert!(bad.parse::<Reference>().is_err(), "{bad}");
        }
    }

    #[test]
    fn picks_one_item_or_says_why_not() {
        let items = [
            (Uuid::from_u128(1), "GitHub"),
            (Uuid::from_u128(2), "Mail"),
            (Uuid::from_u128(3), "mail"),
        ];
        let pick = |wanted: &str| pick(wanted, items, |i| (i.0, i.1.into()));
        assert_eq!(pick("github"), Ok(Some(items[0])));
        assert_eq!(pick(&items[2].0.to_string()), Ok(Some(items[2])));
        assert_eq!(pick("git"), Ok(None));
        assert!(pick("Mail").unwrap_err().contains(&items[1].0.to_string()));
    }
}
