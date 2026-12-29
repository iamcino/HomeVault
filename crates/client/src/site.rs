//! What browser extensions ask of an open vault, whether it is open in the app
//! on the same computer or in the extension itself.
//!
//! The extension tells the address of the page as the browser knows it, and
//! every answer is only for items of that site.

use data_encoding::BASE64URL_NOPAD;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::{Host, Url};
use uuid::Uuid;
use vault_core::{
    generator,
    item::{Card, Item, Kind, Login, Rule},
    passkey::{client_data, may_use, Passkey, Registration},
    totp::Totp,
};
use zeroize::Zeroizing;

use crate::{plain, Entry, Error, Result, Vault};

#[derive(Deserialize)]
#[serde(tag = "call", rename_all = "snake_case")]
pub enum Call {
    Hello {
        browser: String,
    },
    /// The items for a page, without anything secret.
    Logins {
        url: Url,
    },
    Fill {
        url: Url,
        id: Uuid,
    },
    /// Bank cards belong to no site, so they are offered wherever a page asks
    /// for one. Says only what people know them by.
    Cards {
        url: Url,
    },
    FillCard {
        url: Url,
        id: Uuid,
    },
    /// Copies through the app, which clears it again after a while.
    Copy {
        url: Url,
        id: Uuid,
        field: Field,
    },
    Generate {
        #[serde(default)]
        options: generator::Options,
    },
    Save {
        url: Url,
        /// The item to change. Without it, a new one.
        id: Option<Uuid>,
        username: String,
        password: String,
    },
    /// The setup of one-time codes, as a page shows it in a QR code.
    SaveCode {
        url: Url,
        /// The item to change. Without it, a new one.
        id: Option<Uuid>,
        username: String,
        totp: String,
    },
    Passkeys {
        url: Url,
        rp_id: String,
        /// Those that the site would take. When empty, any for the site.
        #[serde(default)]
        allow: Vec<String>,
    },
    NewPasskey {
        url: Url,
        rp_id: String,
        rp_name: String,
        user_id: String,
        user_name: String,
        challenge: String,
        exclude: Vec<String>,
        /// Where to keep it. Without it, in a new item.
        id: Option<Uuid>,
    },
    SignPasskey {
        url: Url,
        rp_id: String,
        challenge: String,
        id: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Password,
    Code,
}

/// What came of a call.
pub struct Done {
    pub answer: Value,
    /// The vault has something new.
    pub changed: bool,
    /// Someone is there, so the vault should not lock itself now.
    pub in_use: bool,
    /// Belongs into the clipboard.
    pub copy: Option<String>,
}

impl Call {
    pub fn run(self, vault: &Vault, entries: &mut [Entry], time: u64) -> Result<Done> {
        let (mut changed, mut copy) = (false, None);
        let in_use = !matches!(
            self,
            Call::Hello { .. } | Call::Logins { .. } | Call::Cards { .. } | Call::Passkeys { .. }
        );
        let answer = match self {
            Call::Hello { .. } => json!({}),
            Call::Logins { url } => {
                let found = logins(entries, &url);
                let items = found.iter().map(|(entry, login)| {
                    json!({
                        "id": entry.id,
                        "name": plain(&entry.item.name),
                        "username": plain(&login.username),
                        "password": !login.password.as_str().is_empty(),
                        "totp": !login.totp.as_str().is_empty(),
                    })
                });
                json!({ "items": items.collect::<Vec<_>>() })
            }
            Call::Fill { url, id } => {
                let login = login_for(entries, &url, id)?;
                let code = Totp::parse(login.totp.as_str()).ok().map(|totp| {
                    json!({
                        "value": totp.code(time).0,
                        "seconds": totp.period() - time % totp.period(),
                    })
                });
                json!({
                    "username": login.username,
                    "password": login.password.as_str(),
                    "code": code,
                })
            }
            Call::Cards { url } => {
                let found = entries.iter().filter_map(|entry| {
                    let card = card(&entry.item).filter(|_| is_safe(&url))?;
                    let number = digits(card);
                    let last = &number[number.len().saturating_sub(4)..];
                    (!last.is_empty()).then(|| {
                        json!({
                            "id": entry.id,
                            "name": plain(&entry.item.name),
                            "last": last,
                        })
                    })
                });
                json!({ "items": found.collect::<Vec<_>>() })
            }
            Call::FillCard { url, id } => {
                if !is_safe(&url) {
                    return Err(no("this page is not safe for a bank card"));
                }
                let entry = entries.iter().find(|one| one.id == id);
                let entry = entry.ok_or_else(|| no("the item is gone"))?;
                let card = card(&entry.item).ok_or_else(|| no("the item is not a card"))?;
                json!({
                    "number": *digits(card),
                    "holder": card.holder,
                    "month": card.expiry_month,
                    "year": card.expiry_year,
                    "code": card.code.as_str(),
                })
            }
            Call::Copy { url, id, field } => {
                let login = login_for(entries, &url, id)?;
                copy = Some(match field {
                    Field::Password => login.password.as_str().into(),
                    Field::Code => Totp::parse(login.totp.as_str())?.code(time).0,
                });
                json!({})
            }
            Call::Generate { options } => {
                json!({ "password": *generator::password(&options)? })
            }
            Call::Save {
                url,
                id,
                username,
                password,
            } => {
                changed = true;
                let id = match id {
                    Some(id) => {
                        let entry = entries.iter_mut().find(|one| one.id == id);
                        let entry = entry.ok_or_else(|| no("the item is gone"))?;
                        nearness(&entry.item, &url)
                            .ok_or_else(|| no("this item belongs to another site"))?;
                        change(vault, entry, |login| login.password = password.into())?;
                        id
                    }
                    None => {
                        let login = Login {
                            username,
                            password: password.into(),
                            ..Login::default()
                        };
                        vault.add(new_item(&url, "", login)?)?.id
                    }
                };
                json!({ "id": id })
            }
            Call::SaveCode {
                url,
                id,
                username,
                totp,
            } => {
                Totp::parse(&totp).map_err(|_| no("this is not a one-time code setup"))?;
                changed = true;
                let id = match id {
                    Some(id) => {
                        login_for(entries, &url, id)?;
                        let entry = entries.iter_mut().find(|one| one.id == id);
                        let entry = entry.ok_or_else(|| no("the item is gone"))?;
                        change(vault, entry, |login| login.totp = totp.into())?;
                        id
                    }
                    None => {
                        let login = Login {
                            username,
                            totp: totp.into(),
                            ..Login::default()
                        };
                        vault.add(new_item(&url, "", login)?)?.id
                    }
                };
                json!({ "id": id })
            }
            Call::Passkeys { url, rp_id, allow } => {
                check(&url, &rp_id)?;
                let items = passkeys(entries, &rp_id, &allow).map(|(entry, one)| {
                    json!({
                        "id": one.id,
                        "item": plain(&entry.item.name),
                        "username": plain(&one.user_name),
                    })
                });
                json!({ "items": items.collect::<Vec<_>>() })
            }
            Call::NewPasskey {
                url,
                rp_id,
                rp_name,
                user_id,
                user_name,
                challenge,
                exclude,
                id,
            } => {
                check(&url, &rp_id)?;
                let data = client_data("webauthn.create", &challenge, &origin(&url))?;
                let site = NewPasskey {
                    url: url.clone(),
                    rp_id,
                    rp_name,
                    user_id,
                    user_name,
                    exclude,
                };
                let mut answer = value(site.make(vault, entries, id)?)?;
                answer["client_data"] = BASE64URL_NOPAD.encode(data.as_bytes()).into();
                changed = true;
                answer
            }
            Call::SignPasskey {
                url,
                rp_id,
                challenge,
                id,
            } => {
                check(&url, &rp_id)?;
                let data = client_data("webauthn.get", &challenge, &origin(&url))?;
                let found = passkeys(entries, &rp_id, &[]).find(|(_, one)| one.id == id);
                let (_, passkey) = found.ok_or_else(|| no("the item is gone"))?;
                let signed = passkey.sign(data.as_bytes())?;
                let mut answer = value(signed)?;
                answer["client_data"] = BASE64URL_NOPAD.encode(data.as_bytes()).into();
                answer
            }
        };
        Ok(Done {
            answer,
            changed,
            in_use,
            copy,
        })
    }
}

/// The passkeys of a site, only those in `allow` unless it is empty.
pub fn passkeys<'a>(
    entries: &'a [Entry],
    rp_id: &'a str,
    allow: &'a [String],
) -> impl Iterator<Item = (&'a Entry, &'a Passkey)> {
    let all = entries.iter().flat_map(|entry| {
        let login = login(&entry.item);
        let passkeys = login.map_or(&[][..], |login| &login.passkeys);
        passkeys.iter().map(move |one| (entry, one))
    });
    all.filter(move |(_, one)| one.rp_id == rp_id)
        .filter(move |(_, one)| allow.is_empty() || allow.contains(&one.id))
}

/// What a site says about the account that a new passkey is for.
pub struct NewPasskey {
    /// Where the account is.
    pub url: Url,
    pub rp_id: String,
    pub rp_name: String,
    pub user_id: String,
    pub user_name: String,
    /// The account has these already.
    pub exclude: Vec<String>,
}

impl NewPasskey {
    /// Keeps it in the item `id`, or in a new one.
    pub fn make(
        self,
        vault: &Vault,
        entries: &mut [Entry],
        id: Option<Uuid>,
    ) -> Result<Registration> {
        let Self {
            url,
            rp_id,
            rp_name,
            user_id,
            user_name,
            exclude,
        } = self;
        if passkeys(entries, &rp_id, &[]).any(|(_, one)| exclude.contains(&one.id)) {
            return Err(no("the vault has a passkey for this account already"));
        }
        let passkey = Passkey::generate(&rp_id, &user_id, &user_name)?;
        let made = passkey.register()?;
        match id {
            Some(id) => {
                let entry = entries.iter_mut().find(|one| one.id == id);
                let entry = entry.ok_or_else(|| no("the item is gone"))?;
                nearness(&entry.item, &url)
                    .ok_or_else(|| no("this item belongs to another site"))?;
                change(vault, entry, |login| {
                    // A site has one passkey for an account at a time.
                    login
                        .passkeys
                        .retain(|one| one.rp_id != rp_id || one.user_id != user_id);
                    login.passkeys.push(passkey);
                })?;
            }
            None => {
                let login = Login {
                    username: user_name,
                    passkeys: vec![passkey],
                    ..Login::default()
                };
                vault.add(new_item(&url, &rp_name, login)?)?;
            }
        }
        Ok(made)
    }
}

/// The logins of a site, the nearest first.
pub fn logins<'a>(entries: &'a [Entry], url: &Url) -> Vec<(&'a Entry, &'a Login)> {
    let near = |entry: &'a Entry| Some((nearness(&entry.item, url)?, entry, login(&entry.item)?));
    let mut found: Vec<_> = entries.iter().filter_map(near).collect();
    found.sort_by_key(|(near, ..)| *near);
    found
        .into_iter()
        .map(|(_, entry, login)| (entry, login))
        .collect()
}

fn no(why: &str) -> Error {
    Error::Invalid(why.into())
}

fn value(of: impl Serialize) -> Result<Value> {
    serde_json::to_value(of).map_err(|_| Error::Answer)
}

fn login_for<'a>(entries: &'a [Entry], url: &Url, id: Uuid) -> Result<&'a Login> {
    let entry = entries.iter().find(|one| one.id == id);
    let entry = entry.ok_or_else(|| no("the item is gone"))?;
    nearness(&entry.item, url).ok_or_else(|| no("this item belongs to another site"))?;
    login(&entry.item).ok_or_else(|| no("the item is not a login"))
}

fn card(item: &Item) -> Option<&Card> {
    match &item.kind {
        Kind::Card(card) => Some(card),
        _ => None,
    }
}

/// Websites do not agree on the spaces in it.
fn digits(card: &Card) -> Zeroizing<String> {
    let number = card.number.as_str().chars();
    Zeroizing::new(number.filter(char::is_ascii_digit).collect())
}

/// Nobody on the way can read or change such a page.
fn is_safe(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https" || host == "localhost" || host.ends_with(".localhost")
}

/// Leaves the item as it was when saving fails.
fn change(vault: &Vault, entry: &mut Entry, edit: impl FnOnce(&mut Login)) -> Result<()> {
    let before = entry.item.clone();
    let Kind::Login(login) = &mut entry.item.kind else {
        return Err(no("the item is not a login"));
    };
    edit(login);
    let saved = vault.update(entry);
    if saved.is_err() {
        entry.item = before;
    }
    saved
}

fn new_item(url: &Url, name: &str, login: Login) -> Result<Item> {
    let host = url
        .host_str()
        .ok_or_else(|| no("the page has no address"))?;
    let name = match name.trim() {
        "" => host.strip_prefix("www.").unwrap_or(host),
        name => name,
    };
    Ok(Item {
        name: name.into(),
        kind: Kind::Login(login),
        urls: vec![origin(url)],
        ..Item::default()
    })
}

pub fn login(item: &Item) -> Option<&Login> {
    match &item.kind {
        Kind::Login(login) => Some(login),
        _ => None,
    }
}

fn origin(url: &Url) -> String {
    url.origin().ascii_serialization()
}

/// Browsers offer passkeys only to pages that nobody on the way can change.
fn check(url: &Url, rp_id: &str) -> Result<()> {
    let host = url.host_str().unwrap_or_default();
    match is_safe(url) && may_use(host, rp_id) {
        true => Ok(()),
        false => Err(no("the page asks for a passkey of another site")),
    }
}

/// How well an item fits a page: 0 when it was saved for that very place, 1 for
/// the same host, 2 for another part of the same site. `None` when it is for
/// another site.
fn nearness(item: &Item, page: &Url) -> Option<u8> {
    let near = item.urls.iter().filter_map(|saved| {
        let rule = item.rule(saved);
        let saved = match saved.contains("://") {
            true => Url::parse(saved),
            false => Url::parse(&format!("{}://{saved}", page.scheme())),
        };
        fits(&saved.ok()?, rule, page)
    });
    near.min()
}

fn fits(saved: &Url, rule: Rule, page: &Url) -> Option<u8> {
    if !matches!(page.scheme(), "http" | "https") {
        return None;
    }
    // Others on the network can pose as a page without encryption.
    if saved.scheme() == "https" && page.scheme() == "http" {
        return None;
    }
    let same_host = saved.host_str()? == page.host_str()?;
    let same_port = saved.port_or_known_default() == page.port_or_known_default();
    match rule {
        Rule::Never => None,
        Rule::Host => (same_host && same_port).then_some(1),
        Rule::Path => {
            // Not /photos2 for /photos.
            let below = page.path().strip_prefix(saved.path().trim_end_matches('/'));
            let below = below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            (same_host && same_port && below).then_some(0)
        }
        Rule::Exact => {
            let same = saved.path() == page.path() && saved.query() == page.query();
            (same_host && same_port && same).then_some(0)
        }
        Rule::Site if same_host => {
            // Without a domain, each port is a program of its own.
            let whole = match page.host()? {
                Host::Domain(name) => name.contains('.'),
                _ => false,
            };
            (whole || same_port).then_some(1)
        }
        Rule::Site => {
            let site = |url: &Url| {
                let host = url.domain()?;
                // Such as example.co.uk. Without a known ending there is no
                // telling where a site ends.
                let site = psl::domain(host.as_bytes())?;
                let known = site.suffix().is_known();
                known.then(|| site.as_bytes().to_vec())
            };
            (site(saved)? == site(page)?).then_some(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_offered_only_to_its_own_site() {
        let near = |saved: &str, page: &str| {
            let item = Item {
                urls: vec![saved.into()],
                ..Item::default()
            };
            nearness(&item, &Url::parse(page).unwrap())
        };
        assert_eq!(
            near("https://github.com", "https://github.com/login"),
            Some(1)
        );
        assert_eq!(near("github.com", "https://github.com/login"), Some(1));
        assert_eq!(
            near("https://example.co.uk", "https://id.example.co.uk"),
            Some(2)
        );
        assert_eq!(
            near("http://192.168.1.5:8080", "http://192.168.1.5:8080/x"),
            Some(1)
        );
        for (saved, page) in [
            ("https://github.com", "http://github.com"),
            ("https://github.com", "https://github.com.evil.example"),
            ("https://a.co.uk", "https://b.co.uk"),
            ("https://a.github.io", "https://b.github.io"),
            ("http://192.168.1.5:8080", "http://192.168.1.5:9090"),
            ("http://nas:80", "http://nas:81"),
            ("https://a.lan", "https://b.lan"),
            ("https://github.com", "file:///github.com"),
        ] {
            assert_eq!(near(saved, page), None, "{saved} {page}");
        }
    }

    #[test]
    fn an_address_can_stand_for_less_than_its_site() {
        let fits = |saved: &str, rule, page: &str| {
            let item = Item {
                urls: vec![saved.into()],
                rules: [(saved.into(), rule)].into(),
                ..Item::default()
            };
            nearness(&item, &Url::parse(page).unwrap()).is_some()
        };
        for (saved, rule, yes, no) in [
            (
                "https://a.example.com",
                Rule::Host,
                &["https://a.example.com/x"][..],
                &["https://example.com", "https://a.example.com:8443"][..],
            ),
            (
                "nas.lan/photos",
                Rule::Path,
                &["http://nas.lan/photos", "http://nas.lan/photos/1?x=y"],
                &[
                    "http://nas.lan/photos2",
                    "http://nas.lan/",
                    "http://nas.lan/photos/../admin",
                    "http://nas.lan:81/photos",
                ],
            ),
            (
                "https://example.com/login?team=a",
                Rule::Exact,
                &["https://example.com/login?team=a#top"],
                &[
                    "https://example.com/login",
                    "https://example.com/login/?team=a",
                    "http://example.com/login?team=a",
                ],
            ),
            (
                "https://example.com",
                Rule::Never,
                &[],
                &["https://example.com/"],
            ),
        ] {
            for page in yes {
                assert!(fits(saved, rule, page), "{saved} {page}");
            }
            for page in no {
                assert!(!fits(saved, rule, page), "{saved} {page}");
            }
        }
    }
}
