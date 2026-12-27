//! What agents ask for, and the ways an owner can answer: on the computer where
//! the agent runs, on another one with the vault, or on a phone.

use std::time::Duration;

use http::Method;
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::*;
use vault_core::{
    code::{Code, Purpose},
    phone::{Part, PhoneKey},
};

use crate::{
    agent::phone_context, second::passkey_site, Agent, AgentLogin, Api, Decision, Error, Lasts,
    Plan, Request, Result, Stock, Vault, LOCAL,
};

/// `30s`, `15m`, `8h` or `7d`.
pub fn duration(text: &str) -> std::result::Result<Duration, String> {
    let bad = || format!("\"{text}\" is not a time. Use for example 15m, 8h or 7d");
    let unit = text.chars().last().ok_or_else(bad)?;
    let seconds = match unit {
        's' => 1,
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        _ => return Err(bad()),
    };
    let count: u32 = text[..text.len() - 1].parse().map_err(|_| bad())?;
    if count == 0 {
        return Err(bad());
    }
    Ok(Duration::from_secs(u64::from(count) * seconds))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    No,
    Once,
    For(Lasts),
}

impl Reply {
    /// Only a plan can have a plain yes, because it says how long it is for.
    pub fn parse(text: &str, plan: Option<Lasts>) -> std::result::Result<Self, String> {
        Ok(match (text.trim().to_lowercase().as_str(), plan) {
            ("" | "n" | "no", _) | ("0", Some(_)) => Self::No,
            ("0" | "o" | "once", None) => Self::Once,
            ("y" | "yes", Some(asked)) => Self::For(asked),
            ("always", _) => Self::For(Lasts::Always),
            (time, _) => Self::For(Lasts::Seconds(duration(time)?.as_secs())),
        })
    }
}

/// A request in the few words that a phone shows. The names are there because
/// a phone has no vault to look them up in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub agent: String,
    pub items: Vec<Uuid>,
    pub names: Vec<String>,
    pub purpose: String,
    pub command: String,
    pub change: bool,
    pub plan: Option<Lasts>,
    /// Only a computer with the vault can save a passkey.
    pub passkey: bool,
}

/// A phone that is about to be paired.
pub struct PhoneLink {
    pub id: Uuid,
    /// What the QR code holds. It opens the server's page for phones. The code
    /// is behind `#`, so that browsers do not send it.
    pub address: String,
}

impl PhoneLink {
    /// The QR code, row by row. True is dark.
    pub fn qr(&self) -> Result<Vec<Vec<bool>>> {
        qr(&self.address)
    }
}

/// The QR code of a text, row by row. True is dark.
pub fn qr(text: &str) -> Result<Vec<Vec<bool>>> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|_| Error::Answer)?;
    let side = 0..code.size();
    let row = |y| side.clone().map(|x| code.get_module(x, y)).collect();
    Ok(side.clone().map(row).collect())
}

/// Whether phones can answer: they reach only a server, and browsers seal
/// nothing without HTTPS.
pub fn phones_work(server: &str) -> bool {
    server.starts_with("https://") || passkey_site(server).is_some()
}

/// Asks the server what agents wait for, on any computer. It has no keys, so it
/// can do that while the vault is busy.
#[derive(Clone)]
pub struct Elsewhere(Api);

impl Elsewhere {
    pub fn asks(&self) -> Result<Vec<OpenAsk>> {
        self.0.get("/api/asks")
    }

    pub fn stock(&self) -> Result<Stock> {
        Stock::fetch(&self.0)
    }
}

impl Vault {
    /// `None` for a vault that is only on this computer.
    pub fn elsewhere(&self) -> Option<Elsewhere> {
        let api = self.api();
        (!api.server().starts_with(LOCAL)).then(|| Elsewhere(api.clone()))
    }

    pub fn answer_ask(&self, id: Uuid, sealed: &Blob) -> Result<()> {
        self.api()
            .tell(Method::POST, &format!("/api/asks/{id}"), sealed)
    }

    /// Seals the answer for the agent, and saves a new passkey that it asked for.
    pub fn reply(
        &self,
        agent: &Agent,
        id: Uuid,
        request: Request,
        reply: Reply,
        now: u64,
    ) -> Result<Blob> {
        let plan = match reply {
            Reply::For(_) if request.passkey.is_some() => {
                return Err(Error::Invalid(
                    "a new passkey can only be allowed once".into(),
                ))
            }
            Reply::For(lasts) => Some(Plan {
                items: request.items.clone(),
                until: match lasts {
                    Lasts::Seconds(seconds) => Some(now.saturating_add(seconds)),
                    Lasts::Always => None,
                },
                changes: request.change,
                purpose: request.purpose.clone(),
            }),
            _ => None,
        };
        let allow = reply != Reply::No;
        if let (Some(passkey), true) = (request.passkey, allow) {
            let mut entry = match request.items[..] {
                [id] => self.items()?.into_iter().find(|entry| entry.id == id),
                _ => None,
            }
            .ok_or_else(|| Error::Invalid("the item is gone".into()))?;
            self.add_passkey(&mut entry, passkey)?;
        }
        self.decide(agent, id, Decision { allow, plan })
    }

    // --- phones -------------------------------------------------------------

    /// The phones that may answer. Agents that came after them get their keys
    /// now.
    pub fn phones(&self, agents: &[Agent]) -> Result<Vec<Phone>> {
        let phones: Vec<Phone> = self.api().get("/api/phones")?;
        for phone in &phones {
            let missing: Vec<_> = agents
                .iter()
                .filter(|agent| !phone.agents.contains(&agent.account))
                .collect();
            if missing.is_empty() {
                continue;
            }
            let code = self.unseal(&copy_context(phone.id), &phone.owner_copy.0)?;
            let code = std::str::from_utf8(&code).map_err(|_| Error::Answer)?;
            let keys = self.phone_agents(phone.id, &Code::parse(code)?, missing)?;
            let path = format!("/api/phones/{}/agents", phone.id);
            self.api().tell(Method::POST, &path, &keys)?;
        }
        Ok(phones)
    }

    fn phone_agents<'a>(
        &self,
        phone: Uuid,
        code: &Code,
        agents: impl IntoIterator<Item = &'a Agent>,
    ) -> Result<Vec<PhoneAgent>> {
        let one = |agent: &Agent| {
            let key = PhoneKey::new(code, agent.account.as_bytes());
            let context = phone_context(phone, agent.account);
            Ok(PhoneAgent {
                agent: agent.account,
                sealed: self.send(agent, &context, key.as_bytes())?,
            })
        };
        agents.into_iter().map(one).collect()
    }

    /// The code works once and for a quarter of an hour.
    pub fn add_phone(&self, agents: &[Agent]) -> Result<PhoneLink> {
        if !phones_work(self.api().server()) {
            return Err(Error::Invalid(
                "a phone needs a server that it can reach over HTTPS".into(),
            ));
        }
        let (id, code) = (Uuid::new_v4(), Code::generate()?);
        let text = code.to_text();
        let new = NewPhone {
            id,
            proof: Blob(code.proof(Purpose::Phone).to_vec()),
            owner_copy: Blob(self.seal(&copy_context(id), text.as_bytes())?),
            agents: self.phone_agents(id, &code, agents)?,
        };
        self.api().tell(Method::POST, "/api/phones", &new)?;
        Ok(PhoneLink {
            id,
            address: format!("{}/phone#{}", self.api().server(), text.replace('-', "")),
        })
    }

    pub fn remove_phone(&self, id: Uuid) -> Result<()> {
        self.api()
            .tell(Method::DELETE, &format!("/api/phones/{id}"), &())
    }
}

fn copy_context(phone: Uuid) -> String {
    format!("phone {phone}")
}

impl AgentLogin {
    /// Whether there is a server where the owner can answer from elsewhere.
    pub fn has_elsewhere(&self) -> bool {
        !self.server.starts_with(LOCAL) && !self.has_parcel()
    }

    fn api(&self) -> Result<Api> {
        Api::new(&self.server, Some(self.token()))
    }

    /// The phones that the owner lets answer, each with its sealed key.
    pub fn phones(&self) -> Result<Vec<ForPhone>> {
        self.api()?.get("/api/asks/phones")
    }

    /// Puts a request where the owner can answer it from elsewhere.
    pub fn ask_elsewhere(
        &self,
        id: Uuid,
        sealed: Blob,
        question: &Question,
        phones: &[ForPhone],
        wait: u64,
    ) -> Result<()> {
        let plain = serde_json::to_vec(question).map_err(|_| Error::Answer)?;
        let seal = |phone: &ForPhone| {
            // One that the owner did not seal is not the owner's phone.
            let key = self.phone_key(phone).ok()?;
            Some(ForPhone {
                phone: phone.phone,
                sealed: Blob(key.seal(Part::Question, id.as_bytes(), &plain).ok()?),
            })
        };
        let ask = NewAsk {
            id,
            wait,
            sealed,
            phones: phones.iter().filter_map(seal).collect(),
        };
        self.api()?.tell(Method::POST, "/api/asks", &ask)
    }

    pub fn answer_from_elsewhere(&self, id: Uuid) -> Result<Option<AskAnswer>> {
        self.api()?.get(&format!("/api/asks/{id}"))
    }

    pub fn end_ask(&self, id: Uuid) -> Result<()> {
        self.api()?
            .tell(Method::DELETE, &format!("/api/asks/{id}"), &())
    }

    /// Reads what a phone answered. Only that phone can make it.
    pub fn phone_decision(
        &self,
        phone: &ForPhone,
        request: Uuid,
        sealed: &Blob,
    ) -> Result<Decision> {
        let key = self.phone_key(phone)?;
        let plain = key.open(Part::Answer, request.as_bytes(), &sealed.0)?;
        serde_json::from_slice(&plain).map_err(|_| Error::Answer)
    }

    fn phone_key(&self, phone: &ForPhone) -> Result<PhoneKey> {
        let context = phone_context(phone.phone, self.account);
        let key = self.receive(&context, &phone.sealed)?;
        let key: [u8; 32] = key.as_slice().try_into().map_err(|_| Error::Answer)?;
        Ok(PhoneKey::from_bytes(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(duration("15m"), Ok(Duration::from_secs(900)));
        assert_eq!(duration("7d"), Ok(Duration::from_secs(604_800)));
        for bad in ["", "m", "0m", "5", "-1h", "1w", "5é"] {
            assert!(duration(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_clear_yes_allows() {
        let read = |text: &str| Reply::parse(text, None);
        assert_eq!(read(""), Ok(Reply::No));
        assert_eq!(read("no"), Ok(Reply::No));
        assert_eq!(read("Once"), Ok(Reply::Once));
        assert_eq!(read("0"), Ok(Reply::Once));
        assert_eq!(read("30m"), Ok(Reply::For(Lasts::Seconds(1800))));
        assert_eq!(read("always"), Ok(Reply::For(Lasts::Always)));
        assert!(read("yes").is_err());
        assert!(read("alway").is_err());
        let plan = Some(Lasts::Seconds(60));
        let read = |text: &str| Reply::parse(text, plan);
        assert_eq!(read("yes"), Ok(Reply::For(Lasts::Seconds(60))));
        assert_eq!(read(""), Ok(Reply::No));
        assert_eq!(read("0"), Ok(Reply::No));
    }
}
