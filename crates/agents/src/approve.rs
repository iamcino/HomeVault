//! The owner's side of what agents ask for, shared by `hv` and the app.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use uuid::Uuid;
pub use vault_client::asks::Reply;
use vault_client::{Agent, AgentLogin, Entry, Error::Refused, Request, Vault};
use vault_core::code::Code;
use zeroize::Zeroizing;

use crate::{
    device_name,
    home::Home,
    now,
    wire::{self, Answer, Ask, Waiting},
    Result,
};

/// How often the server is asked while someone looks.
const SERVER_EVERY: Duration = Duration::from_secs(4);

/// Tells the broker what the owner decided.
pub fn answer(
    home: &Home,
    vault: &Vault,
    agent: &Agent,
    id: Uuid,
    request: Request,
    reply: Reply,
) -> Result<()> {
    let sealed = vault.reply(agent, id, request, reply, now())?;
    let decide = Ask::Decide {
        request: id,
        sealed: sealed.clone(),
    };
    match wire::ask_running(home, decide) {
        Ok(Some(_)) => return Ok(()),
        // The agent runs on another computer.
        Err(why) if why.to_string() == wire::NOT_WAITING => {}
        Ok(None) => {}
        Err(why) => return Err(why),
    }
    match vault.elsewhere() {
        Some(_) => vault.answer_ask(id, &sealed).map_err(|why| match why {
            Refused { status: 404, .. } => wire::NOT_WAITING.into(),
            other => other.into(),
        }),
        None => Err(wire::NOT_WAITING.into()),
    }
}

/// Finds what agents wait for, on this computer and, through the server, on
/// others.
#[derive(Default)]
pub struct Look {
    elsewhere: Vec<Waiting>,
    answered: Vec<Uuid>,
    asked: Option<Instant>,
    /// The server answers in its own time, and nothing waits for it.
    coming: Option<Receiver<Vec<Waiting>>>,
}

impl Look {
    pub fn waiting(&mut self, home: &Home, vault: &Vault) -> Result<Vec<Waiting>> {
        self.ask_server(vault);
        let mut waiting = match wire::ask_running(home, Ask::Waiting)? {
            Some(Answer::Waiting(waiting)) => waiting,
            _ => Vec::new(),
        };
        for one in &self.elsewhere {
            if self.answered.contains(&one.request) {
                continue;
            }
            if waiting.iter().all(|known| known.request != one.request) {
                waiting.push(one.clone());
            }
        }
        Ok(waiting)
    }

    /// What the server told before the answer still has this request in it.
    pub fn answered(&mut self, request: Uuid) {
        self.answered.push(request);
    }

    /// Whether the server has answered at all.
    pub fn knows(&self) -> bool {
        self.asked.is_some() && self.coming.is_none()
    }

    fn ask_server(&mut self, vault: &Vault) {
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Ok(found) => self.elsewhere = found,
                Err(TryRecvError::Empty) => return,
                // It could not be reached. What is known may be old.
                Err(TryRecvError::Disconnected) => self.elsewhere.clear(),
            }
            self.coming = None;
        }
        if self.asked.is_some_and(|at| at.elapsed() < SERVER_EVERY) {
            return;
        }
        self.asked = Some(Instant::now());
        let Some(elsewhere) = vault.elsewhere() else {
            return;
        };
        let (send, coming) = mpsc::channel();
        self.coming = Some(coming);
        thread::spawn(move || {
            if let Ok(asks) = elsewhere.asks() {
                let waiting = asks.into_iter().map(|one| Waiting {
                    request: one.id,
                    agent: one.agent,
                    sealed: one.sealed,
                });
                // Nobody looks any more when this fails.
                let _ = send.send(waiting.collect());
            }
        });
    }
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
    keep_agent(home, &AgentLogin::redeem(server, code, &device_name("hv"))?)
}

/// The same from a file in the owner's folder, without a server.
pub fn set_up_from_file(
    home: &Home,
    text: &str,
    code: &Code,
) -> Result<(String, Zeroizing<String>)> {
    let login = AgentLogin::from_parcel(text, code)?;
    home.save_parcel(login.account, text)?;
    keep_agent(home, &login)
}

fn keep_agent(home: &Home, login: &AgentLogin) -> Result<(String, Zeroizing<String>)> {
    let ticket = Code::generate()?;
    home.save_agent(&ticket, login)?;
    Ok((login.name().into(), ticket.to_text()))
}
