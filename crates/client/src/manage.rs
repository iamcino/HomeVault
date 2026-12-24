//! What the page in the extension asks to show and change the vault. Only the
//! extension's own pages can ask this. For pages of others there is `site`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;
use vault_api::{GivenShare, Use};
use vault_core::{code::Code, generator, item::Kind, totp::Totp};

use crate::{
    about, addresses, exchange, plain, streets, Agent, Draft, Entry, Error, Field, Result, Vault,
};

/// How many items are added before the page hears of it.
const AT_ONCE: usize = 10;

#[derive(Deserialize)]
#[serde(tag = "call", rename_all = "snake_case")]
pub enum Call {
    /// Every item, without anything secret.
    Items,
    /// One item. Its secrets are only named.
    Item {
        id: Uuid,
    },
    Value {
        id: Uuid,
        field: Field,
    },
    Draft {
        id: Uuid,
    },
    Save {
        draft: Box<Draft>,
    },
    Delete {
        id: Uuid,
    },
    /// What is in a file of another app that is not here yet.
    Look {
        file: String,
    },
    /// Adds some of that. The page asks again until nothing is left, so that
    /// it can say how far it is.
    Bring {
        file: String,
    },
    /// A strong password.
    Generate,
    /// The agents, and which items they may use.
    Agents,
    Share {
        item: Uuid,
        agent: Uuid,
        how: Sharing,
        browser: bool,
    },
    AddAgent {
        name: String,
    },
    MoveAgent {
        id: Uuid,
    },
    RemoveAgent {
        id: Uuid,
    },
    /// Where the server sends notices and reset codes.
    Mail,
    SetMail {
        email: String,
    },
    ConfirmMail {
        code: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sharing {
    No,
    Ask,
    Auto,
}

impl Sharing {
    pub fn of(given: Option<&GivenShare>) -> Self {
        match given.map(|share| share.usage) {
            None => Self::No,
            Some(Use::Ask) => Self::Ask,
            Some(Use::Auto) => Self::Auto,
        }
    }
}

pub struct Done {
    pub answer: Value,
    /// The items are different now.
    pub changed: bool,
}

impl Call {
    pub fn run(self, vault: &Vault, entries: &mut [Entry], time: u64) -> Result<Done> {
        let changed = matches!(
            self,
            Call::Save { .. } | Call::Delete { .. } | Call::Share { .. } | Call::Bring { .. }
        );
        let answer = match self {
            Call::Items => {
                let mut items: Vec<_> = entries.iter().collect();
                items.sort_by_cached_key(|entry| entry.item.name.to_lowercase());
                json!({ "items": items.into_iter().map(row).collect::<Vec<_>>() })
            }
            Call::Item { id } => item(find(entries, id)?, time),
            Call::Value { id, field } => {
                let entry = find(entries, id)?;
                let value = field
                    .of(&entry.item)
                    .ok_or_else(|| no("this field is empty"))?;
                match field {
                    Field::Totp => json!({ "value": Totp::parse(value)?.code(time).0 }),
                    _ => json!({ "value": value }),
                }
            }
            Call::Draft { id } => {
                let draft = Draft::of(find(entries, id)?);
                serde_json::to_value(draft).map_err(|_| Error::Answer)?
            }
            Call::Save { draft } => json!({ "id": draft.save(vault, entries)? }),
            Call::Delete { id } => {
                vault.delete(find(entries, id)?)?;
                json!({})
            }
            Call::Look { file } => {
                let mut found = exchange::read(file.as_bytes())?;
                let known = found.leave_known(entries);
                json!({ "new": found.items.len(), "known": known, "passkeys": found.passkeys })
            }
            Call::Bring { file } => {
                let mut found = exchange::read(file.as_bytes())?;
                found.leave_known(entries);
                let left = found.items.len().saturating_sub(AT_ONCE);
                found.items.truncate(AT_ONCE);
                let all = streets::of(vault, &vault.sealed_items()?)?;
                found.build_streets(vault, all)?;
                for one in found.items {
                    vault.add(one.item)?;
                }
                json!({ "left": left })
            }
            Call::Generate => {
                json!({ "password": *generator::password(&Default::default())? })
            }
            Call::Agents => {
                let shares = vault.shares()?;
                let agents = vault.agents()?.into_iter().map(|agent| {
                    let shares = shares.iter().filter(|share| share.to == agent.account);
                    let shares = shares.map(|share| {
                        json!({
                            "item": share.item,
                            "how": Sharing::of(Some(share)),
                            "browser": share.browser,
                        })
                    });
                    json!({
                        "id": agent.account,
                        "name": plain(&agent.name),
                        "shares": shares.collect::<Vec<_>>(),
                    })
                });
                json!({ "agents": agents.collect::<Vec<_>>() })
            }
            Call::Share {
                item,
                agent,
                how,
                browser,
            } => {
                let agent = find_agent(vault, agent)?;
                let entry = entries.iter_mut().find(|one| one.id == item);
                let entry = entry.ok_or_else(|| no("the item is gone"))?;
                share(vault, entry, &agent, how, browser)?;
                json!({})
            }
            Call::AddAgent { name } => {
                if name.trim().is_empty() {
                    return Err(no("give the agent a name"));
                }
                setup(vault.add_agent(name.trim())?)
            }
            Call::MoveAgent { id } => setup(vault.move_agent(id)?),
            Call::RemoveAgent { id } => {
                vault.remove_agent(id)?;
                json!({})
            }
            Call::Mail => serde_json::to_value(vault.mail()?).map_err(|_| Error::Answer)?,
            Call::SetMail { email } => {
                vault.set_mail(&email)?;
                json!({})
            }
            Call::ConfirmMail { code } => {
                vault.confirm_mail(&code)?;
                json!({})
            }
        };
        Ok(Done { answer, changed })
    }
}

fn no(why: &str) -> Error {
    Error::Invalid(why.into())
}

/// The code that sets up the machine where the agent runs.
fn setup(code: Code) -> Value {
    json!({ "code": code.to_text().as_str() })
}

fn find(entries: &[Entry], id: Uuid) -> Result<&Entry> {
    let entry = entries.iter().find(|one| one.id == id);
    entry.ok_or_else(|| no("the item is gone"))
}

fn find_agent(vault: &Vault, id: Uuid) -> Result<Agent> {
    let agent = vault.agents()?.into_iter().find(|one| one.account == id);
    agent.ok_or_else(|| no("the agent is gone"))
}

fn share(
    vault: &Vault,
    entry: &mut Entry,
    agent: &Agent,
    how: Sharing,
    browser: bool,
) -> Result<()> {
    let usage = match how {
        Sharing::No => return vault.unshare(entry, agent),
        Sharing::Ask => Use::Ask,
        Sharing::Auto => Use::Auto,
    };
    // A time limit set with `hv share --for` stays.
    let given = vault.shares()?.into_iter();
    let given = given.filter(|share| share.item == entry.id && share.to == agent.account);
    let expires = given.filter_map(|share| share.expires).next();
    vault.share(entry, agent, usage, browser, expires)
}

fn row(entry: &Entry) -> Value {
    json!({
        "id": entry.id,
        "name": plain(&entry.item.name),
        "about": plain(about(&entry.item)),
        "urls": entry.item.urls,
    })
}

fn item(entry: &Entry, time: u64) -> Value {
    let fields = Field::filled(&entry.item).into_iter();
    let apart = |field: &Field| matches!(field, Field::Totp | Field::Url);
    let fields = fields.filter(|field| !apart(field)).map(|field| {
        // Notes are long, and people look at them to read them.
        let secret = field.is_secret() && field != Field::Notes;
        let value = field.of(&entry.item).filter(|_| !secret);
        json!({ "key": field, "secret": secret, "value": value })
    });
    let fields: Vec<_> = fields.collect();
    let passkeys: Vec<_> = match &entry.item.kind {
        Kind::Login(login) => login.passkeys.iter().map(|one| plain(&one.rp_id)).collect(),
        _ => Vec::new(),
    };
    let totp = Field::Totp.of(&entry.item);
    let code = totp.and_then(|totp| Totp::parse(totp).ok()).map(|totp| {
        json!({
            "value": totp.code(time).0,
            "seconds": totp.period() - time % totp.period(),
            "period": totp.period(),
        })
    });
    let mut answer = row(entry);
    answer["fields"] = fields.into();
    answer["addresses"] = json!(addresses(&entry.item));
    answer["passkeys"] = passkeys.into();
    answer["code"] = code.unwrap_or_default();
    answer
}
