//! The owner's side: an account opened with a master password.

use std::cmp::Reverse;

use http::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::*;
use vault_core::{
    code::{Code, Purpose},
    item::{Item, Kind, Place, Secret},
    keys::{self, ItemKey, KdfSettings, VaultKey},
    own::Street,
    passkey::Passkey,
    share::{Identity, PublicKey, Share},
};
use zeroize::Zeroizing;

use crate::{
    agent::{approval_context, request_context, AgentKeys},
    second::{HalfLogin, LoginStep},
    streets, Api, Decision, Error, Request, Result,
};

/// A device that is logged in. It holds the token, but the vault stays closed
/// without the master password.
#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub server: String,
    pub name: String,
    pub account: Uuid,
    token: String,
    kdf: KdfSettings,
    vault_key: Blob,
    identity: Blob,
}

/// An open vault.
pub struct Vault {
    api: Api,
    account: Uuid,
    key: VaultKey,
    identity: Identity,
}

/// One item, with what is needed to change or share it.
pub struct Entry {
    pub id: Uuid,
    pub item: Item,
    revision: u64,
    key: ItemKey,
    /// What the vault has, to know what is different here.
    saved: Item,
}

/// All that the server keeps for one person, as it keeps it. A device can hold
/// on to it for when the server is out of reach.
#[derive(Default, Serialize, Deserialize)]
pub struct Stock {
    pub items: Changes,
    members: Vec<Member>,
    pub shares: Vec<GivenShare>,
}

impl Stock {
    pub(crate) fn fetch(api: &Api) -> Result<Self> {
        Ok(Self {
            items: api.get("/api/items")?,
            members: api.get("/api/members")?,
            shares: api.get("/api/shares")?,
        })
    }
}

/// All that is in a vault.
#[derive(Default)]
pub struct Contents {
    pub entries: Vec<Entry>,
    /// What the person deleted, which can still be had back.
    pub trash: Vec<Entry>,
    pub streets: Vec<Street>,
}

fn password(item: &Item) -> Secret {
    match &item.kind {
        Kind::Login(login) => login.password.clone(),
        _ => Secret::default(),
    }
}

fn keep_old(item: &mut Item, before: &Item) {
    let new = password(item);
    let own = &mut item.own;
    own.keep_old(&password(before), new.as_str(), crate::now());
}

#[derive(Clone)]
pub struct Agent {
    pub account: Uuid,
    pub name: String,
    pub public_key: PublicKey,
}

/// What the server keeps for logging in, and the vault key under the password.
fn close(vault: &VaultKey, account: Uuid, password: &str) -> Result<Password> {
    let kdf = KdfSettings::generate()?;
    let (login_key, wrapping) = keys::derive(password, &kdf)?;
    Ok(Password {
        kdf,
        login_key: Blob(login_key.as_bytes().to_vec()),
        vault_key: Blob(vault.wrap(&wrapping, account)?),
    })
}

fn recovery(vault: &VaultKey, account: Uuid, code: &Code) -> Result<Recovery> {
    let sealed = code.seal(Purpose::Recovery, account.as_bytes(), vault.as_bytes())?;
    Ok(Recovery {
        proof: Blob(code.proof(Purpose::Recovery).to_vec()),
        vault_key: Blob(sealed),
    })
}

impl Entry {
    #[cfg(test)]
    pub(crate) fn new(item: Item, key: ItemKey) -> Self {
        Self {
            id: Uuid::new_v4(),
            saved: item.clone(),
            item,
            revision: 0,
            key,
        }
    }

    /// Goes up with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

impl Session {
    /// Gives back the recovery code too. It is shown once and stored nowhere.
    pub fn register(
        server: &str,
        invite: &str,
        name: &str,
        password: &str,
        device_name: &str,
    ) -> Result<(Self, Code)> {
        let api = Api::new(server, None)?;
        let account = Uuid::new_v4();
        let vault = VaultKey::generate()?;
        let identity = Identity::generate()?;
        let code = Code::generate()?;
        let password = close(&vault, account, password)?;
        let new = Register {
            invite: invite.into(),
            account,
            name: name.into(),
            device_name: device_name.into(),
            recovery: recovery(&vault, account, &code)?,
            public_key: identity.public(),
            identity: Blob(identity.wrap(&vault, account)?),
            password,
        };
        let Token { token } = api.call(Method::POST, "/api/register", &new)?;
        let session = Self {
            server: api.server().into(),
            name: name.trim().into(),
            account,
            token,
            kdf: new.password.kdf,
            vault_key: new.password.vault_key,
            identity: new.identity,
        };
        Ok((session, code))
    }

    pub fn login(server: &str, name: &str, password: &str, device_name: &str) -> Result<LoginStep> {
        let api = Api::new(server, None)?;
        let start = LoginStart { name: name.into() };
        let kdf: KdfSettings = api.call(Method::POST, "/api/login/start", &start)?;
        let (login_key, _) = keys::derive(password, &kdf)?;
        let login = Login {
            name: name.into(),
            login_key: Blob(login_key.as_bytes().to_vec()),
            device_name: device_name.into(),
        };
        Ok(match api.call(Method::POST, "/api/login", &login)? {
            LoginAnswer::Done(done) => {
                LoginStep::Done(Self::logged_in(api.server(), name, kdf, done))
            }
            LoginAnswer::More(step) => LoginStep::More(HalfLogin {
                step,
                server: api.server().into(),
                name: name.into(),
                kdf,
            }),
        })
    }

    pub(crate) fn logged_in(server: &str, name: &str, kdf: KdfSettings, done: LoggedIn) -> Self {
        Self {
            server: server.into(),
            name: name.trim().into(),
            account: done.account,
            token: done.token,
            kdf,
            vault_key: done.vault_key,
            identity: done.identity,
        }
    }

    pub(crate) fn kdf(&self) -> &KdfSettings {
        &self.kdf
    }

    /// Has a reset code mailed to the person, if the account has an address.
    /// The server does not say whether it does.
    pub fn ask_reset(server: &str, name_or_email: &str) -> Result<()> {
        let start = ResetStart {
            name_or_email: name_or_email.into(),
        };
        Api::new(server, None)?.tell(Method::POST, "/api/reset/start", &start)
    }

    /// Sets a new master password. Takes the recovery code, and the reset code
    /// from the mail or from whoever runs the server. Gives a new recovery code,
    /// because the old one stops working. It has to be shown even when logging
    /// in with the new password failed.
    pub fn recover(
        server: &str,
        reset_code: &str,
        code: &Code,
        password: &str,
        device_name: &str,
    ) -> Result<(Result<LoginStep>, Code)> {
        let api = Api::new(server, None)?;
        let open = ResetOpen {
            mail_code: reset_code.into(),
            recovery_proof: Blob(code.proof(Purpose::Recovery).to_vec()),
        };
        let found = api.call(Method::POST, "/api/reset/open", &open);
        let found: ResetVault = found.map_err(|error: Error| match error.is_logged_out() {
            true => Error::WrongCode,
            false => error,
        })?;
        let account = found.account;
        let key = code.open(Purpose::Recovery, account.as_bytes(), &found.vault_key.0)?;
        let key: [u8; 32] = key.as_slice().try_into().map_err(|_| Error::Answer)?;
        let vault = VaultKey::from_bytes(key);
        let new = Code::generate()?;
        let finish = ResetFinish {
            open,
            password: close(&vault, account, password)?,
            recovery: recovery(&vault, account, &new)?,
        };
        api.tell(Method::POST, "/api/reset/finish", &finish)?;
        Ok((Self::login(server, &found.name, password, device_name), new))
    }

    pub fn unlock(&self, password: &str) -> Result<Vault> {
        let (_, wrapping) = keys::derive(password, &self.kdf)?;
        let key = VaultKey::unwrap(&self.vault_key.0, &wrapping, self.account)
            .map_err(|_| Error::WrongPassword)?;
        self.open(key)
    }

    /// With what [`Vault::key`] gave.
    pub fn unlock_with_key(&self, key: [u8; 32]) -> Result<Vault> {
        self.open(VaultKey::from_bytes(key))
    }

    fn open(&self, key: VaultKey) -> Result<Vault> {
        Ok(Vault {
            api: self.api()?,
            account: self.account,
            identity: Identity::unwrap(&self.identity.0, &key, self.account)?,
            key,
        })
    }

    /// After the master password was changed on another device.
    pub fn set_password(&mut self, kdf: KdfSettings, vault_key: Blob) {
        self.kdf = kdf;
        self.vault_key = vault_key;
    }

    /// The other devices are logged out. The vault keeps its key, so nothing
    /// in it changes.
    pub fn change_password(&mut self, old: &str, new: &str) -> Result<()> {
        let (login_key, wrapping) = keys::derive(old, &self.kdf)?;
        let vault = VaultKey::unwrap(&self.vault_key.0, &wrapping, self.account)
            .map_err(|_| Error::WrongPassword)?;
        let change = ChangePassword {
            old_login_key: Blob(login_key.as_bytes().to_vec()),
            new: close(&vault, self.account, new)?,
        };
        self.api()?.tell(Method::PUT, "/api/password", &change)?;
        self.set_password(change.new.kdf, change.new.vault_key);
        Ok(())
    }

    /// Where the account is logged in.
    pub fn devices(&self) -> Result<Vec<Device>> {
        self.api()?.get("/api/devices")
    }

    /// This device logs out by itself after a day without use.
    pub fn make_brief(&self) -> Result<()> {
        self.api()?.tell(Method::POST, "/api/devices/brief", &())
    }

    pub fn remove_device(&self, device: Uuid) -> Result<()> {
        let path = format!("/api/devices/{device}");
        self.api()?.tell(Method::DELETE, &path, &())
    }

    /// Logs this device out on the server.
    pub fn logout(&self) -> Result<()> {
        for device in self.devices()?.iter().filter(|device| device.current) {
            self.remove_device(device.id)?;
        }
        Ok(())
    }

    /// Needs no password, so it is quick when something looks wrong.
    pub fn stop_agents(&self) -> Result<()> {
        self.api()?.tell(Method::POST, "/api/agents/stop", &())
    }

    pub(crate) fn api(&self) -> Result<Api> {
        Api::new(&self.server, Some(&self.token))
    }
}

impl Vault {
    /// An open vault to keep for later, instead of the master password.
    pub fn key(&self) -> &[u8; 32] {
        self.key.as_bytes()
    }

    /// Where the server sends notices and reset codes.
    pub fn mail(&self) -> Result<MailSettings> {
        self.api.get("/api/email")
    }

    /// Has a code sent to the new address. Nothing changes before it is given
    /// to [`Vault::confirm_mail`].
    pub fn set_mail(&self, email: &str) -> Result<()> {
        let email = email.trim().into();
        self.api.tell(Method::POST, "/api/email", &Email { email })
    }

    pub fn confirm_mail(&self, code: &str) -> Result<()> {
        let mail_code = code.trim().into();
        let code = MailCode { mail_code };
        self.api.tell(Method::POST, "/api/email/confirm", &code)
    }

    pub fn items(&self) -> Result<Vec<Entry>> {
        self.read(&self.sealed_items()?)
    }

    /// The items as the server has them, which nobody can read without the
    /// key. A device can keep them for when the server is out of reach.
    pub fn sealed_items(&self) -> Result<Changes> {
        self.api.get("/api/items")
    }

    /// The person's items, without what is only kept like one.
    pub fn read(&self, all: &Changes) -> Result<Vec<Entry>> {
        Ok(self.contents(all)?.entries)
    }

    pub fn contents(&self, all: &Changes) -> Result<Contents> {
        let mut found = Contents::default();
        let mut lists = Vec::new();
        for entry in self.read_all(all)? {
            match (&entry.item.kind, entry.item.own.trashed) {
                (Kind::Streets(_), _) => lists.push(entry),
                (_, Some(_)) => found.trash.push(entry),
                (_, None) => found.entries.push(entry),
            }
        }
        found.streets = streets::join(lists);
        // The last one that was deleted comes first.
        found
            .trash
            .sort_by_key(|entry| Reverse(entry.item.own.trashed));
        Ok(found)
    }

    /// For a copy of the vault, which must have everything.
    pub fn read_all(&self, all: &Changes) -> Result<Vec<Entry>> {
        all.items
            .iter()
            .filter(|stored| !stored.deleted)
            .map(|stored| self.open(stored))
            .collect()
    }

    fn open(&self, stored: &StoredItem) -> Result<Entry> {
        let key = ItemKey::unwrap(&stored.key.0, &self.key, self.account, stored.id)?;
        let place = self.place(stored.id, stored.revision);
        let item = Item::open_own(&stored.content.0, &key, place, &self.key)?;
        Ok(Entry {
            id: stored.id,
            saved: item.clone(),
            item,
            revision: stored.revision,
            key,
        })
    }

    pub fn add(&self, item: Item) -> Result<Entry> {
        let mut entry = Entry {
            id: Uuid::new_v4(),
            saved: item.clone(),
            item,
            revision: 0,
            key: ItemKey::generate()?,
        };
        self.save(&mut entry, None)?;
        Ok(entry)
    }

    /// Makes one item what it is on another device. `all` is what is here.
    pub fn put(&self, id: Uuid, item: Option<Item>, all: &Changes) -> Result<()> {
        let here = all.items.iter().find(|stored| stored.id == id);
        match (item, here) {
            (Some(item), Some(stored)) if !stored.deleted => {
                let mut entry = self.open(stored)?;
                entry.item = item;
                self.save(&mut entry, None)
            }
            (Some(item), stored) => {
                let mut entry = Entry {
                    id,
                    saved: item.clone(),
                    item,
                    revision: stored.map_or(0, |stored| stored.revision),
                    key: ItemKey::generate()?,
                };
                self.save(&mut entry, None)
            }
            (None, Some(stored)) if !stored.deleted => self.delete(&self.open(stored)?),
            (None, _) => Ok(()),
        }
    }

    /// Saves a changed item, and keeps the password that it had. What another
    /// device changed meanwhile stays, unless it is the same thing.
    pub fn update(&self, entry: &mut Entry) -> Result<()> {
        keep_old(&mut entry.item, &entry.saved);
        match self.save(entry, None) {
            Err(Error::Refused { status: 409, .. }) => {}
            done => return done,
        }
        let all = self.sealed_items()?;
        let stored = all.items.iter().find(|one| one.id == entry.id);
        let stored = stored.filter(|one| !one.deleted);
        let stored = stored.ok_or_else(|| Error::Invalid("the item is gone".into()))?;
        let mut newest = self.open(stored)?;
        newest.item = Item::merged(&entry.saved, &entry.item, &newest.item)?;
        keep_old(&mut newest.item, &newest.saved);
        self.save(&mut newest, None)?;
        *entry = newest;
        Ok(())
    }

    /// Puts an item in the trash, and takes it back from every agent.
    pub fn trash(&self, entry: &Entry) -> Result<()> {
        let mut gone = Entry {
            id: entry.id,
            item: entry.item.clone(),
            revision: entry.revision,
            key: ItemKey::generate()?,
            saved: Item::default(),
        };
        gone.item.own.trashed = Some(crate::now());
        self.save(&mut gone, Some(Vec::new()))
    }

    /// Takes an item out of the trash.
    pub fn restore(&self, entry: &mut Entry) -> Result<()> {
        let trashed = entry.item.own.trashed.take();
        let done = self.save(entry, None);
        if done.is_err() {
            entry.item.own.trashed = trashed;
        }
        done
    }

    /// Deletes what was in the trash for long enough. What another device does
    /// at the same moment is no trouble.
    pub fn empty_trash(&self, trash: &mut Vec<Entry>) {
        let now = crate::now();
        trash.retain(|entry| !entry.item.own.is_over(now) || self.delete(entry).is_err());
    }

    /// For good. [`Self::trash`] is what a person expects first.
    pub fn delete(&self, entry: &Entry) -> Result<()> {
        let path = format!("/api/items/{}?base={}", entry.id, entry.revision);
        self.api.tell(Method::DELETE, &path, &())
    }

    fn save(&self, entry: &mut Entry, shares: Option<Vec<ShareKey>>) -> Result<()> {
        let place = self.place(entry.id, entry.revision + 1);
        let put = PutItem {
            base: entry.revision,
            key: Blob(entry.key.wrap(&self.key, self.account, entry.id)?),
            content: Blob(entry.item.seal(&entry.key, place, &self.key)?),
            shares,
        };
        let path = format!("/api/items/{}", entry.id);
        let saved: Saved = self.api.call(Method::PUT, &path, &put)?;
        entry.revision = saved.revision;
        entry.saved = entry.item.clone();
        Ok(())
    }

    fn place(&self, item: Uuid, revision: u64) -> Place {
        Place {
            account: self.account,
            item,
            revision,
        }
    }

    /// Keeps a passkey in an item that has a login. Whoever the item is shared
    /// with can use it too.
    pub fn add_passkey(&self, entry: &mut Entry, passkey: Passkey) -> Result<()> {
        let Kind::Login(login) = &mut entry.item.kind else {
            return Err(Error::Invalid("the item is not a login".into()));
        };
        login.passkeys.push(passkey);
        self.save(entry, None)
    }

    /// For what this device keeps besides the vault. Only the open vault can
    /// read it. `context` says what it is.
    pub fn seal(&self, context: &str, plain: &[u8]) -> Result<Vec<u8>> {
        Ok(self.key.seal(context.as_bytes(), plain)?)
    }

    pub fn unseal(&self, context: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Ok(self.key.open(context.as_bytes(), sealed)?)
    }

    // --- agents -----------------------------------------------------------

    /// This owner's agents. Their public keys come out of what the owner
    /// sealed, not from what the server claims.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        self.agents_among(&self.api.get::<Vec<Member>>("/api/members")?)
    }

    /// The same, of what was fetched before.
    pub fn agents_in(&self, stock: &Stock) -> Result<Vec<Agent>> {
        self.agents_among(&stock.members)
    }

    pub fn stock(&self) -> Result<Stock> {
        Stock::fetch(&self.api)
    }

    fn agents_among(&self, members: &[Member]) -> Result<Vec<Agent>> {
        members
            .iter()
            .filter(|member| member.owner == Some(self.account))
            .map(|member| {
                let keys = self.agent_keys(member)?;
                Ok(Agent {
                    account: member.account,
                    name: member.name.clone(),
                    public_key: keys.identity()?.public(),
                })
            })
            .collect()
    }

    fn agent_keys(&self, member: &Member) -> Result<AgentKeys> {
        let copy = member.owner_copy.as_ref().ok_or(Error::Answer)?;
        let plain = self
            .key
            .open(&owner_copy_context(member.account), &copy.0)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Answer)
    }

    /// Makes an account for an agent. The code sets up one machine.
    pub fn add_agent(&self, name: &str) -> Result<Code> {
        let account = Uuid::new_v4();
        let keys = AgentKeys::generate(name.trim(), self.identity.public())?;
        let code = Code::generate()?;
        let new = NewAgent {
            account,
            name: name.into(),
            public_key: keys.identity()?.public(),
            owner_copy: Blob(
                self.key
                    .seal(&owner_copy_context(account), &keys.to_json()?)?,
            ),
            setup: keys.setup(&code, account)?,
        };
        self.api.tell(Method::POST, "/api/agents", &new)?;
        Ok(code)
    }

    /// A new code for an agent that exists. Its old machine stops working.
    pub fn move_agent(&self, agent: Uuid) -> Result<Code> {
        let code = Code::generate()?;
        let setup = self.keys_of(agent)?.setup(&code, agent)?;
        let path = format!("/api/agents/{agent}/setup");
        self.api.tell(Method::POST, &path, &setup)?;
        Ok(code)
    }

    pub fn remove_agent(&self, agent: Uuid) -> Result<()> {
        self.api
            .tell(Method::DELETE, &format!("/api/agents/{agent}"), &())
    }

    pub fn shares(&self) -> Result<Vec<GivenShare>> {
        self.api.get("/api/shares")
    }

    pub fn share(
        &self,
        entry: &Entry,
        agent: &Agent,
        usage: Use,
        browser: bool,
        expires: Option<i64>,
    ) -> Result<()> {
        let new = NewShare {
            item: entry.id,
            to: agent.account,
            sealed: self.sealed_key(entry, agent)?,
            usage,
            browser,
            expires,
        };
        self.api.tell(Method::PUT, "/api/shares", &new)
    }

    /// Also gives the item a new key, so what the agent still holds does not
    /// open later versions.
    pub fn unshare(&self, entry: &mut Entry, agent: &Agent) -> Result<()> {
        let agents = self.agents()?;
        let staying: Vec<GivenShare> = self
            .shares()?
            .into_iter()
            .filter(|share| share.item == entry.id && share.to != agent.account)
            .collect();
        entry.key = ItemKey::generate()?;
        let keep = staying
            .iter()
            .map(|share| {
                let to = agents
                    .iter()
                    .find(|agent| agent.account == share.to)
                    .ok_or_else(|| {
                        Error::Invalid("the item is shared with someone this version cannot".into())
                    })?;
                Ok(ShareKey {
                    to: to.account,
                    sealed: self.sealed_key(entry, to)?,
                })
            })
            .collect::<Result<_>>()?;
        self.save(entry, Some(keep))
    }

    /// Fails unless this agent made the request.
    pub fn read_request(&self, agent: &Agent, id: Uuid, sealed: &Blob) -> Result<Request> {
        let context = request_context(id, agent.account);
        let plain = self
            .identity
            .receive(&agent.public_key, &context, &sealed.0)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Answer)
    }

    pub(crate) fn account(&self) -> Uuid {
        self.account
    }

    pub(crate) fn keys_of(&self, agent: Uuid) -> Result<AgentKeys> {
        let members: Vec<Member> = self.api.get("/api/members")?;
        let member = members.iter().find(|member| member.account == agent);
        let member = member.ok_or_else(|| Error::Invalid("there is no such agent".into()))?;
        self.agent_keys(member)
    }

    pub(crate) fn sealed_content(&self, entry: &Entry, place: Place) -> Result<Blob> {
        Ok(Blob(entry.item.seal(&entry.key, place, &self.key)?))
    }

    pub fn server(&self) -> &str {
        self.api.server()
    }

    pub(crate) fn api(&self) -> &Api {
        &self.api
    }

    /// Seals something that only this agent can read and only the owner makes.
    pub(crate) fn send(&self, agent: &Agent, context: &[u8], plain: &[u8]) -> Result<Blob> {
        Ok(Blob(self.identity.send(
            &agent.public_key,
            context,
            plain,
        )?))
    }

    pub fn decide(&self, agent: &Agent, request: Uuid, decision: Decision) -> Result<Blob> {
        let plain = serde_json::to_vec(&decision).map_err(|_| Error::Answer)?;
        self.send(agent, &approval_context(request, agent.account), &plain)
    }

    pub(crate) fn sealed_key(&self, entry: &Entry, agent: &Agent) -> Result<Blob> {
        let share = Share {
            from: self.account,
            to: agent.account,
            item: entry.id,
        };
        let sealed = self.identity.share(&entry.key, &agent.public_key, share)?;
        Ok(Blob(sealed))
    }
}

fn owner_copy_context(agent: Uuid) -> Vec<u8> {
    [b"agent-keys".as_slice(), agent.as_bytes()].concat()
}
