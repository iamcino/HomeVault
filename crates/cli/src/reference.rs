//! `hv://ITEM/FIELD`, the way to name a secret without showing it.

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_core::item::{Item, Kind};

pub const SCHEME: &str = "hv://";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    /// A name or an id.
    pub item: String,
    pub field: Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Username,
    Password,
    Totp,
    Url,
    Notes,
    Holder,
    Number,
    ExpiryMonth,
    ExpiryYear,
    Code,
}

impl Field {
    const ALL: [Field; 10] = [
        Field::Username,
        Field::Password,
        Field::Totp,
        Field::Url,
        Field::Notes,
        Field::Holder,
        Field::Number,
        Field::ExpiryMonth,
        Field::ExpiryYear,
        Field::Code,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Field::Username => "username",
            Field::Password => "password",
            Field::Totp => "totp",
            Field::Url => "url",
            Field::Notes => "notes",
            Field::Holder => "holder",
            Field::Number => "number",
            Field::ExpiryMonth => "expiry_month",
            Field::ExpiryYear => "expiry_year",
            Field::Code => "code",
        }
    }

    /// Whether the value must be hidden in the output of a command.
    pub fn is_secret(self) -> bool {
        matches!(
            self,
            Field::Password | Field::Totp | Field::Notes | Field::Number | Field::Code
        )
    }

    /// The raw value, which for `Totp` is the secret behind the codes.
    pub fn of(self, item: &Item) -> Option<&str> {
        let value = match (self, &item.kind) {
            (Field::Url, _) => item.urls.first()?.as_str(),
            (Field::Notes, _) => &item.notes,
            (Field::Username, Kind::Login(login)) => &login.username,
            (Field::Password, Kind::Login(login)) => login.password.as_str(),
            (Field::Totp, Kind::Login(login)) => login.totp.as_str(),
            (Field::Holder, Kind::Card(card)) => &card.holder,
            (Field::Number, Kind::Card(card)) => card.number.as_str(),
            (Field::ExpiryMonth, Kind::Card(card)) => &card.expiry_month,
            (Field::ExpiryYear, Kind::Card(card)) => &card.expiry_year,
            (Field::Code, Kind::Card(card)) => card.code.as_str(),
            _ => return None,
        };
        (!value.is_empty()).then_some(value)
    }

    pub fn filled(item: &Item) -> Vec<Field> {
        Self::ALL
            .into_iter()
            .filter(|field| field.of(item).is_some())
            .collect()
    }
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
