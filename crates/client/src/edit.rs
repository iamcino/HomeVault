//! What people see and change of an item, the same in every app.

use serde::{Deserialize, Serialize};
use vault_core::{
    item::{Card, Item, Kind, Login, Rule},
    own::Own,
    totp::Totp,
};

use crate::{Entry, Error, Result, Vault};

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
    pub const ALL: [Field; 10] = [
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

    /// Puts another value in the place of the old one. Of the addresses only
    /// the text is taken, a line for each, and their rules stay.
    pub fn set(self, item: &mut Item, value: &str) -> Result<()> {
        let no = |why: &str| Err(Error::Invalid(why.into()));
        let line = value.trim();
        match (self, &mut item.kind) {
            (Field::Url, _) => {
                item.urls.clear();
                for url in value.lines().map(str::trim) {
                    if !url.is_empty() && item.urls.iter().all(|one| one != url) {
                        item.urls.push(url.into());
                    }
                }
                let urls = &item.urls;
                item.rules.retain(|url, _| urls.contains(url));
            }
            (Field::Notes, _) => item.notes = value.trim_end().into(),
            (Field::Username, Kind::Login(login)) => login.username = line.into(),
            (Field::Password, Kind::Login(login)) => login.password = value.to_owned().into(),
            (Field::Totp, Kind::Login(login)) => {
                if !line.is_empty() && Totp::parse(line).is_err() {
                    return no("this is not a one-time code setup");
                }
                login.totp = line.to_owned().into();
            }
            (Field::Holder, Kind::Card(card)) => card.holder = line.into(),
            (Field::Number, Kind::Card(card)) => card.number = line.to_owned().into(),
            (Field::ExpiryMonth, Kind::Card(card)) => card.expiry_month = line.into(),
            (Field::ExpiryYear, Kind::Card(card)) => card.expiry_year = line.into(),
            (Field::Code, Kind::Card(card)) => card.code = line.to_owned().into(),
            _ => return no("the item has no such field"),
        }
        Ok(())
    }

    pub fn filled(item: &Item) -> Vec<Field> {
        Self::ALL
            .into_iter()
            .filter(|field| field.of(item).is_some())
            .collect()
    }
}

/// What the form for an item holds. Without an id it is a new one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub id: String,
    pub login: bool,
    /// What a bank card has.
    pub card: Option<Card>,
    pub name: String,
    pub username: String,
    pub password: String,
    pub totp: String,
    pub addresses: Vec<Address>,
    pub notes: String,
    /// None leaves it as it is, for forms that do not show it.
    pub own: Option<Own>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Address {
    pub url: String,
    #[serde(default)]
    pub rule: Rule,
}

impl Draft {
    pub fn of(entry: &Entry) -> Self {
        let item = &entry.item;
        let mut draft = Self {
            id: entry.id.to_string(),
            name: item.name.clone(),
            addresses: addresses(item),
            notes: item.notes.clone(),
            own: Some(item.own.clone()),
            ..Self::default()
        };
        if let Kind::Login(login) = &item.kind {
            draft.login = true;
            draft.username = login.username.clone();
            draft.password = login.password.as_str().into();
            draft.totp = login.totp.as_str().into();
        }
        if let Kind::Card(card) = &item.kind {
            draft.card = Some(card.clone());
        }
        draft
    }

    /// Changes the item it was made of, or adds a new one. Gives its id.
    pub fn save(self, vault: &Vault, entries: &mut [Entry]) -> Result<uuid::Uuid> {
        let no = |why: &str| Err(Error::Invalid(why.into()));
        if self.name.trim().is_empty() {
            return no("give the item a name");
        }
        let totp = self.totp.trim();
        if self.login && !totp.is_empty() && Totp::parse(totp).is_err() {
            return no("this is not a one-time code setup");
        }
        if self.id.is_empty() {
            let mut item = Item::default();
            if self.login {
                item.kind = Kind::Login(Login::default());
            } else if self.card.is_some() {
                item.kind = Kind::Card(Card::default());
            }
            self.fill(&mut item);
            return Ok(vault.add(item)?.id);
        }
        let known = entries.iter_mut().find(|one| one.id.to_string() == self.id);
        let Some(entry) = known else {
            return no("the item is gone");
        };
        let before = entry.item.clone();
        self.fill(&mut entry.item);
        if let Err(error) = vault.update(entry) {
            entry.item = before;
            return Err(error);
        }
        Ok(entry.id)
    }

    /// Leaves alone what the form does not show.
    fn fill(self, item: &mut Item) {
        let draft = self;
        item.name = draft.name.trim().into();
        item.notes = draft.notes;
        if let Some(own) = draft.own {
            item.own = own;
        }
        item.urls.clear();
        item.rules.clear();
        for Address { url, rule } in draft.addresses {
            let url = url.trim();
            if url.is_empty() || item.urls.iter().any(|one| one == url) {
                continue;
            }
            item.urls.push(url.into());
            if rule != Rule::default() {
                item.rules.insert(url.into(), rule);
            }
        }
        if let Kind::Login(login) = &mut item.kind {
            login.username = draft.username;
            login.password = draft.password.into();
            login.totp = draft.totp.trim().to_owned().into();
        }
        if let (Kind::Card(card), Some(new)) = (&mut item.kind, draft.card) {
            *card = new;
        }
    }
}

pub fn addresses(item: &Item) -> Vec<Address> {
    let urls = item.urls.iter().map(|url| Address {
        url: url.clone(),
        rule: item.rule(url),
    });
    urls.collect()
}

/// What tells an item apart from others, next to its name.
pub fn about(item: &Item) -> &str {
    match &item.kind {
        Kind::Login(login) if !login.username.is_empty() => &login.username,
        Kind::Card(card) => &card.holder,
        _ => item.urls.first().map_or("", String::as_str),
    }
}
