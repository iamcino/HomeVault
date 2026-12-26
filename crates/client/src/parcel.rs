//! Sending an agent its items as one file, through any folder that both sides
//! can reach, such as the owner's own Google Drive. It works while the owner's
//! computer is off, so it holds only what the agent may use without asking.
//!
//! Whoever keeps the folder sees who it is for, how large it is and when it
//! changed. Only the agent can open it, and only the owner can make one.

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::*;
use vault_core::{
    code::{Code, Purpose},
    item::Place,
};

use crate::{
    agent::{AgentKeys, AgentLogin},
    now, Agent, Entry, Error, Result, Vault,
};

/// Where the login of such an agent says that its server is. The path of the
/// file comes after it.
pub const PARCEL: &str = "parcel:";
/// Then the agent has to fetch the file again. It is also how long an item can
/// outlive being taken back.
const FRESH: u64 = 24 * 60 * 60;
const VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
struct Parcel {
    home_vault_parcel: u8,
    agent: Uuid,
    /// The agent's keys under the setup code, until it had time to fetch them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    setup: Option<Blob>,
    goods: Blob,
}

#[derive(Serialize, Deserialize)]
struct Setup {
    owner: Uuid,
    keys: AgentKeys,
}

#[derive(Serialize, Deserialize)]
struct Goods {
    made: u64,
    items: Vec<SharedItem>,
}

fn context(what: &str, agent: Uuid) -> Vec<u8> {
    let what = format!("home-vault/parcel/{what}/v1");
    [what.as_bytes(), agent.as_bytes()].concat()
}

fn read(text: &str) -> Result<Parcel> {
    let broken = "this file did not arrive whole. Fetch it again as a file";
    let parcel: Parcel =
        serde_json::from_str(text.trim()).map_err(|_| Error::Invalid(broken.into()))?;
    match parcel.home_vault_parcel {
        VERSION => Ok(parcel),
        _ => Err(Error::Invalid("this file needs a newer hv".into())),
    }
}

impl Vault {
    /// A new code for this agent, and its keys under that code for the file.
    pub fn parcel_setup(&self, agent: Uuid) -> Result<(Code, Blob)> {
        let keys = self.keys_of(agent)?;
        let setup = Setup {
            owner: self.account(),
            keys,
        };
        let plain = serde_json::to_vec(&setup).map(zeroize::Zeroizing::new);
        let plain = plain.map_err(|_| Error::Answer)?;
        let code = Code::generate()?;
        let sealed = code.seal(Purpose::AgentSetup, &context("setup", agent), &plain)?;
        Ok((code, Blob(sealed)))
    }

    /// The file for one agent. Items that need a yes from the owner stay here.
    pub fn parcel(
        &self,
        agent: &Agent,
        entries: &[Entry],
        shares: &[GivenShare],
        setup: Option<Blob>,
    ) -> Result<String> {
        let given = in_parcel(agent.account, shares);
        let items = given.filter_map(|share| {
            let entry = entries.iter().find(|entry| entry.id == share.item)?;
            Some(self.wrap(entry, agent, share))
        });
        let goods = Goods {
            made: now(),
            items: items.collect::<Result<_>>()?,
        };
        let plain = serde_json::to_vec(&goods).map_err(|_| Error::Answer)?;
        let goods = self.send(agent, &context("goods", agent.account), &plain)?;
        let parcel = Parcel {
            home_vault_parcel: VERSION,
            agent: agent.account,
            setup,
            goods,
        };
        serde_json::to_string(&parcel).map_err(|_| Error::Answer)
    }

    fn wrap(&self, entry: &Entry, agent: &Agent, share: &GivenShare) -> Result<SharedItem> {
        let place = Place {
            account: self.account(),
            item: entry.id,
            revision: entry.revision(),
        };
        Ok(SharedItem {
            from: self.account(),
            item: entry.id,
            revision: entry.revision(),
            sealed: self.sealed_key(entry, agent)?,
            content: self.sealed_content(entry, place)?,
            usage: share.usage,
            browser: share.browser,
            expires: share.expires,
        })
    }
}

/// What goes into the file of this agent.
pub fn in_parcel(agent: Uuid, shares: &[GivenShare]) -> impl Iterator<Item = &GivenShare> {
    let fits = move |share: &&GivenShare| share.to == agent && share.usage == Use::Auto;
    shares.iter().filter(fits)
}

/// Whose file this is.
pub fn addressee(text: &str) -> Result<Uuid> {
    read(text).map(|parcel| parcel.agent)
}

impl AgentLogin {
    /// Sets this machine up from the file and the code that the owner gave.
    pub fn from_parcel(text: &str, code: &Code) -> Result<Self> {
        let parcel = read(text)?;
        let gone = "the code for this file ran out. Ask the owner for a new one";
        let sealed = parcel.setup.ok_or_else(|| Error::Invalid(gone.into()))?;
        let context = context("setup", parcel.agent);
        let plain = code.open(Purpose::AgentSetup, &context, &sealed.0);
        let plain = plain.map_err(|_| Error::Invalid("this code is not for this file".into()))?;
        let setup: Setup = serde_json::from_slice(&plain).map_err(|_| Error::Answer)?;
        let login = Self::by_parcel(parcel.agent, setup.owner, setup.keys);
        login.unpack(text)?;
        Ok(login)
    }

    pub fn has_parcel(&self) -> bool {
        self.server.starts_with(PARCEL)
    }

    /// How many items are in the file. Fails unless the owner made it for this
    /// agent.
    pub fn check_parcel(&self, text: &str) -> Result<usize> {
        Ok(self.unpack(text)?.items.len())
    }

    fn unpack(&self, text: &str) -> Result<Goods> {
        let parcel = read(text)?;
        if parcel.agent != self.account {
            return Err(Error::Invalid("this file is for another agent".into()));
        }
        let plain = self.receive(&context("goods", self.account), &parcel.goods)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Answer)
    }

    pub(crate) fn shared_by_file(&self, after: Option<u64>) -> Result<SharedItems> {
        let path = self.server.strip_prefix(PARCEL).unwrap_or_default();
        let missing = |_| Error::Invalid("the file from the owner is missing here".into());
        let text = std::fs::read_to_string(path).map_err(missing)?;
        let written = std::fs::metadata(path).and_then(|file| file.modified());
        let age = written.map_err(missing)?.elapsed().unwrap_or_default();
        if age.as_secs() > FRESH {
            let old = "the file from the owner is older than a day here. Fetch it again from \
                       their folder and run: hv receive FILE";
            return Err(Error::Invalid(old.into()));
        }
        let goods = self.unpack(&text)?;
        Ok(SharedItems {
            seq: goods.made,
            items: (after != Some(goods.made)).then_some(goods.items),
        })
    }
}
