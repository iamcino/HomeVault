//! What the page in the extension asks to show and change the vault. Only the
//! extension's own pages can ask this. For pages of others there is `site`.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;
use vault_api::{Changes, GivenShare, OpenAsk, Use};
use vault_core::{
    code::Code,
    generator,
    item::Kind,
    own::{Hidden, Logo, Own, Street, TRASH_KEEPS},
    strength::Strength,
    totp::Totp,
};

use crate::{
    about, addresses,
    asks::{phones_work, Reply},
    exchange,
    leaks::Known,
    plain, sort, streets,
    tidy::{self, Now, Undo},
    twice, Agent, Draft, Entry, Error, Field, Request, Result, Vault,
};

/// How many items are added before the page hears of it.
const AT_ONCE: usize = 10;
/// Logos are 128 pixels wide at most, so one that is larger is something else.
const LARGEST_LOGO: usize = 96 * 1024;

/// An open vault, and what the page knows of it.
pub struct Opened {
    pub vault: Vault,
    pub entries: Vec<Entry>,
    pub trash: Vec<Entry>,
    pub streets: Vec<Street>,
    pub leaks: Known,
    undo: Undo,
}

impl Opened {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault,
            entries: Vec::new(),
            trash: Vec::new(),
            streets: Vec::new(),
            leaks: Known::default(),
            undo: Undo::default(),
        }
    }

    pub fn read(&mut self, all: &Changes) -> Result<()> {
        let all = self.vault.contents(all)?;
        (self.entries, self.streets) = (all.entries, all.streets);
        self.trash = all.trash;
        Ok(())
    }
}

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
    /// Puts it in the trash.
    Delete {
        id: Uuid,
    },
    Trash,
    Restore {
        id: Uuid,
    },
    DeleteForGood {
        id: Uuid,
    },
    /// One of the passwords from before.
    Old {
        id: Uuid,
        at: usize,
    },
    AddStreet {
        name: String,
        style: u8,
    },
    RenameStreet {
        id: Uuid,
        name: String,
    },
    /// Its items stay, on no street.
    RemoveStreet {
        id: Uuid,
    },
    /// What only the person sees of an item.
    Codes {
        id: Uuid,
    },
    Hidden {
        id: Uuid,
        at: usize,
    },
    Change {
        id: Uuid,
        change: Change,
    },
    /// Items that are there more than once.
    Twice,
    /// Leaves one item of a group. With `names`, for second values of the same
    /// field, it gets what the others have.
    MakeOne {
        group: Vec<Uuid>,
        keep: Uuid,
        names: Option<BTreeMap<String, String>>,
    },
    /// Takes that back.
    TakeBack,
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
    Generate {
        #[serde(default)]
        options: generator::Options,
    },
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
    /// What agents wait for, wherever they run.
    Asks,
    /// The phones that may answer them.
    Phones,
    AddPhone,
    RemovePhone {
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

/// One change of what belongs to the person alone.
#[derive(Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Change {
    Street {
        street: Option<Uuid>,
    },
    /// Finds the codes in what was pasted.
    Codes {
        text: String,
    },
    Used {
        code: String,
        used: bool,
    },
    AddHidden {
        name: String,
        value: String,
    },
    /// One without a value goes away.
    Hidden {
        at: usize,
        value: String,
    },
    Logo {
        logo: Option<Logo>,
    },
}

impl Change {
    fn make(self, own: &mut Own, time: u64) -> Result<()> {
        match self {
            Change::Street { street } => own.street = street,
            Change::Codes { text } => own.set_codes(&text, time),
            Change::Used { code, used } => {
                let one = own.codes.iter_mut().find(|one| one.code.as_str() == code);
                one.ok_or_else(|| no("the item is gone"))?.used = used.then_some(time);
            }
            Change::AddHidden { name, value } => match name.trim() {
                "" => return Err(no("give the hidden field a name")),
                name => own.hidden.push(Hidden {
                    name: name.into(),
                    value: value.into(),
                }),
            },
            Change::Hidden { at, value } if at < own.hidden.len() => match value.is_empty() {
                true => drop(own.hidden.remove(at)),
                false => own.hidden[at].value = value.into(),
            },
            Change::Hidden { .. } => return Err(no("the item is gone")),
            Change::Logo { logo } => {
                if logo
                    .as_ref()
                    .is_some_and(|one| one.picture.len() > LARGEST_LOGO)
                {
                    return Err(no("the file is too large"));
                }
                own.logo = logo;
            }
        }
        Ok(())
    }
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
    pub fn run(self, open: &mut Opened, time: u64) -> Result<Done> {
        let Opened {
            vault,
            entries,
            trash,
            streets: known_streets,
            leaks,
            undo,
        } = open;
        let vault = &*vault;
        let changed = matches!(
            self,
            Call::Save { .. }
                | Call::Delete { .. }
                | Call::Restore { .. }
                | Call::DeleteForGood { .. }
                | Call::Share { .. }
                | Call::Bring { .. }
                | Call::AddStreet { .. }
                | Call::RenameStreet { .. }
                | Call::RemoveStreet { .. }
                | Call::Change { .. }
                | Call::MakeOne { .. }
                | Call::TakeBack
        );
        let answer = match self {
            Call::Items => {
                let mut items: Vec<_> = entries.iter().collect();
                items.sort_by_cached_key(|entry| entry.item.name.to_lowercase());
                let row = |entry| row(entry, leaks);
                let streets = known_streets.iter().map(|street| {
                    json!({ "id": street.id, "name": plain(&street.name), "style": street.style })
                });
                json!({
                    "items": items.into_iter().map(row).collect::<Vec<_>>(),
                    "streets": streets.collect::<Vec<_>>(),
                    "same_password": same_password(entries),
                    "twice": twice::find(entries).into_iter().map(|one| one.ids).collect::<Vec<_>>(),
                })
            }
            Call::Item { id } => item(find(entries, id)?, leaks, time),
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
                vault.trash(find(entries, id)?)?;
                json!({})
            }
            Call::Trash => {
                vault.empty_trash(trash);
                let row = |entry: &Entry| {
                    json!({
                        "id": entry.id,
                        "name": plain(&entry.item.name),
                        "at": entry.item.own.trashed,
                    })
                };
                json!({ "items": trash.iter().map(row).collect::<Vec<_>>(), "keeps": TRASH_KEEPS })
            }
            Call::Restore { id } => {
                let entry = trash.iter_mut().find(|one| one.id == id);
                vault.restore(entry.ok_or_else(|| no("the item is gone"))?)?;
                json!({})
            }
            Call::DeleteForGood { id } => {
                vault.delete(find(trash, id)?)?;
                json!({})
            }
            Call::Old { id, at } => {
                let one = find(entries, id)?.item.own.old.get(at);
                json!({ "value": one.ok_or_else(|| no("the item is gone"))?.password })
            }
            Call::AddStreet { name, style } => {
                let id = Uuid::new_v4();
                let name = street_name(&name)?;
                change_streets(vault, |all| all.push(Street { id, name, style }))?;
                json!({ "id": id })
            }
            Call::RenameStreet { id, name } => {
                let name = street_name(&name)?;
                change_streets(vault, |all| {
                    if let Some(street) = all.iter_mut().find(|one| one.id == id) {
                        street.name = name;
                    }
                })?;
                json!({})
            }
            Call::RemoveStreet { id } => {
                change_streets(vault, |all| all.retain(|one| one.id != id))?;
                json!({})
            }
            Call::Codes { id } => json!({ "codes": find(entries, id)?.item.own.codes }),
            Call::Hidden { id, at } => {
                let one = find(entries, id)?.item.own.hidden.get(at);
                json!({ "value": one.ok_or_else(|| no("the item is gone"))?.value })
            }
            Call::Change { id, change } => {
                let entry = entries.iter_mut().find(|one| one.id == id);
                let entry = entry.ok_or_else(|| no("the item is gone"))?;
                let before = entry.item.own.clone();
                let done = change.make(&mut entry.item.own, time);
                if let Err(error) = done.and_then(|()| vault.update(entry)) {
                    entry.item.own = before;
                    return Err(error);
                }
                json!({})
            }
            Call::Twice => {
                let (shares, agents) = (vault.shares()?, vault.agents()?);
                let copy = |entry: &Entry| copy(entry, &shares, &agents);
                let groups = twice::find(entries).into_iter().map(|group| {
                    let copies = tidy::ranked(&group.ids, entries, &shares, |_| 0);
                    json!({
                        "ids": group.ids,
                        "same": group.same,
                        "copies": copies.into_iter().map(copy).collect::<Vec<_>>(),
                    })
                });
                json!({ "groups": groups.collect::<Vec<_>>(), "undo": !undo.is_empty() })
            }
            Call::MakeOne { group, keep, names } => {
                undo.clear();
                let mut now = Now {
                    vault,
                    entries,
                    shares: &mut vault.shares()?,
                    agents: &vault.agents()?,
                };
                let called = names.map(|names| {
                    move |field: Field| {
                        let name = names.get(field.name());
                        name.map_or(field.name(), String::as_str).to_owned()
                    }
                });
                let called = called.as_ref().map(|one| one as tidy::Called);
                undo.make_one(&mut now, &group, keep, called)?;
                json!({})
            }
            Call::TakeBack => {
                let mut now = Now {
                    vault,
                    entries,
                    shares: &mut vault.shares()?,
                    agents: &vault.agents()?,
                };
                undo.take_back(&mut now, &|entry, agent| vault.unshare(entry, agent))?;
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
            Call::Generate { options } => {
                json!({ "password": *generator::password(&options)? })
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
            Call::Asks => {
                let waiting = waiting(vault)?;
                let wanted = waiting.iter().flat_map(|ask| &ask.request.items);
                let new = |id: &Uuid| entries.iter().all(|entry| entry.id != *id);
                if wanted.into_iter().any(new) {
                    // Shared a moment ago, on another device.
                    *entries = vault.items()?;
                }
                let shown = waiting.iter().map(|ask| shown(ask, entries));
                json!({ "asks": shown.collect::<Vec<_>>() })
            }
            Call::Phones => {
                let work = phones_work(vault.server());
                let phones = match work {
                    true => vault.phones(&vault.agents()?)?,
                    false => Vec::new(),
                };
                let paired = phones.iter().filter(|phone| !phone.name.is_empty());
                let paired = paired.map(|phone| {
                    let seen = phone.last_seen.unwrap_or(phone.created);
                    json!({ "id": phone.id, "name": plain(&phone.name), "last_seen": seen })
                });
                json!({ "work": work, "phones": paired.collect::<Vec<_>>() })
            }
            Call::AddPhone => {
                let link = vault.add_phone(&vault.agents()?)?;
                json!({ "id": link.id, "qr": link.qr()? })
            }
            Call::RemovePhone { id } => {
                vault.remove_phone(id)?;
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

fn street_name(name: &str) -> Result<String> {
    match name.trim() {
        "" => Err(no("give the street a name")),
        name => Ok(name.chars().take(40).collect()),
    }
}

/// Of the streets as they are now, whatever another device did.
fn change_streets(vault: &Vault, change: impl FnOnce(&mut Vec<Street>)) -> Result<()> {
    let mut all = streets::of(vault, &vault.sealed_items()?)?;
    change(&mut all);
    streets::save(vault, all)
}

/// The items that share a password, group by group.
fn same_password(entries: &[Entry]) -> Vec<Vec<Uuid>> {
    let mut same: HashMap<&str, Vec<Uuid>> = HashMap::new();
    for entry in entries {
        if let Some(password) = Field::Password.of(&entry.item) {
            same.entry(password).or_default().push(entry.id);
        }
    }
    let mut same: Vec<_> = same.into_values().filter(|all| all.len() > 1).collect();
    same.sort();
    same
}

/// One item of a group, with what tells it apart from the others.
fn copy(entry: &Entry, shares: &[GivenShare], agents: &[Agent]) -> Value {
    let item = &entry.item;
    let secret = [Field::Password, Field::Number];
    let has = |field: Field| field.of(item).is_some();
    let passkey = matches!(&item.kind, Kind::Login(login) if !login.passkeys.is_empty());
    let more = [
        ("totp", has(Field::Totp)),
        ("passkey", passkey),
        ("codes", !item.own.codes.is_empty()),
        ("hidden", !item.own.hidden.is_empty()),
        ("notes", has(Field::Notes)),
    ];
    let more = more.into_iter().filter(|(_, has)| *has);
    let shares = shares.iter().filter(|share| share.item == entry.id);
    let names = shares.filter_map(|share| agents.iter().find(|one| one.account == share.to));
    json!({
        "id": entry.id,
        "name": plain(&item.name),
        "about": plain(about(item)),
        "sites": plain(&item.urls.join(", ")),
        "secret": secret.into_iter().find(|field| has(*field)),
        "more": more.map(|(name, _)| name).collect::<Vec<_>>(),
        "agents": names.map(|agent| plain(&agent.name)).collect::<Vec<_>>(),
    })
}

/// Answers an agent. Allowing something takes the master password again, so
/// that a program which can press buttons here is not enough. Whoever calls
/// this asks for it. Gives whether an item is different now.
pub fn answer(open: &Opened, id: Uuid, reply: Reply, time: u64) -> Result<bool> {
    let mut waiting = waiting(&open.vault)?.into_iter();
    let ask = waiting.find(|ask| ask.id == id);
    let ask = ask.ok_or_else(|| no("the agent does not wait any more"))?;
    let changed = ask.request.passkey.is_some() && reply != Reply::No;
    let sealed = open.vault.reply(&ask.agent, id, ask.request, reply, time)?;
    open.vault.answer_ask(id, &sealed)?;
    Ok(changed)
}

struct Waiting {
    id: Uuid,
    agent: Agent,
    request: Request,
    expires: i64,
}

fn waiting(vault: &Vault) -> Result<Vec<Waiting>> {
    let Some(server) = vault.elsewhere() else {
        return Ok(Vec::new());
    };
    let asks = server.asks()?;
    if asks.is_empty() {
        return Ok(Vec::new());
    }
    let agents = vault.agents()?;
    let read = |ask: OpenAsk| {
        let agent = agents.iter().find(|one| one.account == ask.agent)?.clone();
        // One that cannot be read is not from this agent.
        let request = vault.read_request(&agent, ask.id, &ask.sealed).ok()?;
        Some(Waiting {
            id: ask.id,
            agent,
            request,
            expires: ask.expires,
        })
    };
    Ok(asks.into_iter().filter_map(read).collect())
}

/// What the page shows of it. The words are the agent's own.
fn shown(ask: &Waiting, entries: &[Entry]) -> Value {
    let request = &ask.request;
    let name = |id: &Uuid| entries.iter().find(|entry| entry.id == *id);
    let names = request.items.iter().filter_map(name);
    json!({
        "id": ask.id,
        "agent": plain(&ask.agent.name),
        "items": names.map(|entry| plain(&entry.item.name)).collect::<Vec<_>>(),
        "purpose": plain(&request.purpose),
        "command": plain(&request.command),
        "change": request.change,
        "passkey": request.passkey.is_some(),
        "plan": request.plan,
        "expires": ask.expires,
    })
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

fn row(entry: &Entry, leaks: &Known) -> Value {
    let password = Field::Password.of(&entry.item);
    let own = &entry.item.own;
    let sort = sort::sort(&entry.item);
    json!({
        "id": entry.id,
        "sort": sort,
        "tone": sort.tone(&entry.id.to_string()),
        "name": plain(&entry.item.name),
        "about": plain(about(&entry.item)),
        "urls": entry.item.urls,
        "street": own.street,
        "logo": own.logo.as_ref().map(|logo| &logo.picture),
        "weak": password.is_some_and(|one| Strength::of(one) == Strength::Weak),
        "leaked": leaks.times(entry),
    })
}

fn item(entry: &Entry, leaks: &Known, time: u64) -> Value {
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
    let own = &entry.item.own;
    let mut answer = row(entry, leaks);
    answer["codes"] = json!({
        "all": own.codes.len(),
        "left": own.left(),
        "used": own.codes.iter().map(|one| one.used.is_some()).collect::<Vec<_>>(),
    });
    answer["hidden"] = own.hidden.iter().map(|one| plain(&one.name)).collect();
    answer["login"] = matches!(entry.item.kind, Kind::Login(_)).into();
    answer["old"] = own.old.iter().map(|one| one.until).collect();
    answer["logo_link"] = json!(own.logo.as_ref().map(|logo| &logo.link));
    answer["fields"] = fields.into();
    answer["addresses"] = json!(addresses(&entry.item));
    answer["passkeys"] = passkeys.into();
    answer["code"] = code.unwrap_or_default();
    answer
}
