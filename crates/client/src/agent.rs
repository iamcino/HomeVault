//! The agent's side: an account made by its owner.

use http::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::*;
use vault_core::{
    code::{Code, Purpose},
    item::{Item, Place},
    keys::VaultKey,
    passkey::Passkey,
    share::{Identity, PublicKey, Share},
};
use zeroize::Zeroizing;

use crate::{Api, Error, Result};

/// Everything secret about an agent. The owner makes it and keeps a copy.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct AgentKeys {
    name: String,
    identity: Blob,
    vault_key: Blob,
    /// So the agent knows its owner without having to trust the server.
    owner_key: PublicKey,
}

impl AgentKeys {
    pub fn generate(name: &str, owner_key: PublicKey) -> Result<Self> {
        Ok(Self {
            name: name.into(),
            identity: Blob(Identity::generate()?.to_bytes().to_vec()),
            vault_key: Blob(VaultKey::generate()?.as_bytes().to_vec()),
            owner_key,
        })
    }

    pub fn identity(&self) -> Result<Identity> {
        let bytes = self.identity.0.as_slice().try_into();
        Ok(Identity::from_bytes(bytes.map_err(|_| Error::Answer)?)?)
    }

    pub fn to_json(&self) -> Result<Zeroizing<Vec<u8>>> {
        serde_json::to_vec(self)
            .map(Zeroizing::new)
            .map_err(|_| Error::Answer)
    }

    pub fn setup(&self, code: &Code, account: Uuid) -> Result<AgentSetup> {
        let keys = code.seal(Purpose::AgentSetup, account.as_bytes(), &self.to_json()?)?;
        Ok(AgentSetup {
            proof: Blob(code.proof(Purpose::AgentSetup).to_vec()),
            keys: Blob(keys),
        })
    }
}

/// An agent that is set up on this machine. Whoever reads this is the agent.
#[derive(Clone, Serialize, Deserialize)]
pub struct AgentLogin {
    pub server: String,
    pub account: Uuid,
    owner: Uuid,
    token: String,
    keys: AgentKeys,
}

/// What an agent asks its owner for. Sealed, so that others on the machine
/// cannot read which items are wanted.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub items: Vec<Uuid>,
    /// The agent's own words. Nobody checked them.
    pub purpose: String,
    pub command: String,
    /// One that the agent made and wants the owner to keep in the item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passkey: Option<Passkey>,
    /// It would change something, not only look.
    #[serde(default)]
    pub change: bool,
    /// It wants to use the items as often as it needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Lasts>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lasts {
    Seconds(u64),
    /// Until the owner stops it.
    Always,
}

/// The owner's answer to a request, sealed for the agent it is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub allow: bool,
    /// What may go on without asking again. Without it, the yes is for once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
}

/// What the owner allowed for longer than once. It says everything itself, so
/// that it can be kept and checked again later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub items: Vec<Uuid>,
    /// Unix time in seconds. Without it, until the owner stops it.
    pub until: Option<u64>,
    /// Whether it also covers changes that an agent elsewhere makes.
    pub changes: bool,
    pub purpose: String,
}

impl Plan {
    /// Whether it still holds at this time.
    pub fn holds(&self, now: u64) -> bool {
        self.until.is_none_or(|until| until > now)
    }
}

pub(crate) fn request_context(request: Uuid, agent: Uuid) -> Vec<u8> {
    [
        b"home-vault/request/v1".as_slice(),
        request.as_bytes(),
        agent.as_bytes(),
    ]
    .concat()
}

pub(crate) fn approval_context(request: Uuid, agent: Uuid) -> Vec<u8> {
    [
        b"home-vault/approval/v1".as_slice(),
        request.as_bytes(),
        agent.as_bytes(),
    ]
    .concat()
}

pub(crate) fn phone_context(phone: Uuid, agent: Uuid) -> Vec<u8> {
    [
        b"home-vault/phone/v1".as_slice(),
        phone.as_bytes(),
        agent.as_bytes(),
    ]
    .concat()
}

impl AgentLogin {
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// Opens what the owner sealed for this agent.
    pub(crate) fn receive(&self, context: &[u8], sealed: &Blob) -> Result<Zeroizing<Vec<u8>>> {
        let identity = self.keys.identity()?;
        Ok(identity.receive(&self.keys.owner_key, context, &sealed.0)?)
    }

    /// Turns a setup code into this machine's login. Works once per code.
    pub fn redeem(server: &str, code: &Code, device_name: &str) -> Result<Self> {
        let api = Api::new(server, None)?;
        let redeem = AgentRedeem {
            proof: Blob(code.proof(Purpose::AgentSetup).to_vec()),
            device_name: device_name.into(),
        };
        let ready: AgentReady = api.call(Method::POST, "/api/agents/setup", &redeem)?;
        let keys = code.open(Purpose::AgentSetup, ready.account.as_bytes(), &ready.keys.0)?;
        Ok(Self {
            server: api.server().into(),
            account: ready.account,
            owner: ready.owner,
            token: ready.token,
            keys: serde_json::from_slice(&keys).map_err(|_| Error::Answer)?,
        })
    }

    /// One without a server: the owner sends it files.
    pub(crate) fn by_parcel(account: Uuid, owner: Uuid, keys: AgentKeys) -> Self {
        Self {
            server: crate::parcel::PARCEL.into(),
            account,
            owner,
            token: String::new(),
            keys,
        }
    }

    pub fn name(&self) -> &str {
        &self.keys.name
    }

    /// What the owner shares now, or `items: None` when nothing changed.
    pub fn shared(&self, after: Option<u64>) -> Result<SharedItems> {
        if self.has_parcel() {
            return self.shared_by_file(after);
        }
        let api = Api::new(&self.server, Some(&self.token))?;
        match after {
            Some(after) => api.get(&format!("/api/shared?after={after}")),
            None => api.get("/api/shared"),
        }
    }

    /// Fails for anything the owner did not share with this agent.
    pub fn open(&self, shared: &SharedItem) -> Result<Item> {
        let share = Share {
            from: self.owner,
            to: self.account,
            item: shared.item,
        };
        let key = self
            .keys
            .identity()?
            .accept(&shared.sealed.0, &self.keys.owner_key, share)?;
        let place = Place {
            account: self.owner,
            item: shared.item,
            revision: shared.revision,
        };
        Ok(Item::open(&shared.content.0, &key, place)?)
    }

    /// Seals a request so that only the owner can read it.
    pub fn ask(&self, id: Uuid, request: &Request) -> Result<Blob> {
        let plain = serde_json::to_vec(request).map_err(|_| Error::Answer)?;
        let context = request_context(id, self.account);
        let sealed = self
            .keys
            .identity()?
            .send(&self.keys.owner_key, &context, &plain)?;
        Ok(Blob(sealed))
    }

    /// Reads the owner's answer to `request`. Nobody else can make one.
    pub fn decision(&self, request: Uuid, sealed: &Blob) -> Result<Decision> {
        let plain = self.receive(&approval_context(request, self.account), sealed)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Answer)
    }
}
