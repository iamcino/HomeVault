//! The owner's side of what agents ask for, shared by `hv` and the app.

use uuid::Uuid;
use vault_client::{Agent, AgentLogin, Decision, Entry, Lasts, Plan, Request, Vault};
use vault_core::code::Code;
use zeroize::Zeroizing;

use crate::{
    device_name,
    home::Home,
    now,
    text::duration,
    wire::{self, Ask},
    Result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Tells the broker what the owner decided.
pub fn answer(
    home: &Home,
    vault: &Vault,
    agent: &Agent,
    id: Uuid,
    request: Request,
    reply: Reply,
) -> Result<()> {
    let plan = match reply {
        Reply::For(_) if request.passkey.is_some() => {
            return Err("a new passkey can only be allowed once".into())
        }
        Reply::For(lasts) => Some(Plan {
            items: request.items.clone(),
            until: match lasts {
                Lasts::Seconds(seconds) => Some(now().saturating_add(seconds)),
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
            [id] => vault.items()?.into_iter().find(|entry| entry.id == id),
            _ => None,
        }
        .ok_or("the item is gone")?;
        vault.add_passkey(&mut entry, passkey)?;
    }
    let sealed = vault.decide(agent, id, Decision { allow, plan })?;
    let decide = Ask::Decide {
        request: id,
        sealed,
    };
    wire::ask(home, decide, || {}).map(|_| ())
}

pub fn unshare(home: &Home, vault: &Vault, entry: &mut Entry, agent: &Agent) -> Result<()> {
    vault.unshare(entry, agent)?;
    // Else an old yes would count again when it is shared again.
    stop(home, agent.account, Some(entry.id))
}

/// Ends what an agent was allowed for longer than once, for one item or all.
pub fn stop(home: &Home, agent: Uuid, item: Option<Uuid>) -> Result<()> {
    wire::ask(home, Ask::StopPlans { agent, item }, || {}).map(|_| ())
}

/// Sets this machine up for an agent. The ticket is what the agent gets.
pub fn set_up_agent(home: &Home, server: &str, code: &Code) -> Result<(String, Zeroizing<String>)> {
    let login = AgentLogin::redeem(server, code, &device_name("hv"))?;
    let ticket = Code::generate()?;
    home.save_agent(&ticket, &login)?;
    Ok((login.name().into(), ticket.to_text()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
