//! What the owner uses. Every command that opens the vault asks for the master
//! password, so an agent on the same machine cannot use them.

use std::{collections::HashMap, time::Duration};

use clap::{Args, Subcommand};
use uuid::Uuid;
use vault_api::Use;
use vault_client::{Agent, AgentLogin, Decision, Entry, Lasts, Plan, Session, Vault};
use vault_core::{
    code::Code,
    generator,
    item::{Item, Kind, Login as LoginItem},
    totp,
};

use crate::{
    home::{Home, SavedPlan},
    now,
    prompt::{duration, plain, Prompt},
    reference::{names, pick, Field, Reference},
    wire::{self, Answer, Ask, Waiting},
    Result, TICKET,
};

pub struct Owner {
    pub home: Home,
    pub prompt: Prompt,
}

#[derive(Args)]
pub struct Register {
    /// Such as https://vault.example.com
    #[arg(long)]
    server: String,
    #[arg(long)]
    name: String,
    /// The invite code from the server. It may start with a dash
    #[arg(long, allow_hyphen_values = true)]
    invite: String,
}

#[derive(Args)]
pub struct Login {
    #[arg(long)]
    server: String,
    #[arg(long)]
    name: String,
}

#[derive(Args)]
pub struct Add {
    name: String,
    #[arg(long, default_value = "")]
    username: String,
    #[arg(long)]
    url: Vec<String>,
    /// Make a random password instead of asking for one
    #[arg(long)]
    generate: bool,
    /// Also ask for the one-time code setup, an otpauth:// address or a key
    #[arg(long)]
    totp: bool,
}

#[derive(Args)]
pub struct Share {
    item: String,
    agent: String,
    /// Let the agent use it without asking each time
    #[arg(long)]
    auto: bool,
    /// Also let a program on the agent's machine have the password, to log in
    /// with a browser there. The agent could then read it
    #[arg(long)]
    browser: bool,
    /// Take it back by itself after a while, such as 8h or 7d
    #[arg(long = "for", value_name = "TIME", value_parser = duration)]
    lasts: Option<Duration>,
}

#[derive(Args)]
pub struct Approve {
    /// Stay open and ask as requests come in
    #[arg(long)]
    watch: bool,
}

#[derive(Args)]
pub struct Plans {
    /// Let this agent ask again
    #[arg(long, value_name = "AGENT")]
    stop: Option<String>,
    /// Only for this item
    #[arg(long, value_name = "ITEM", requires = "stop")]
    item: Option<String>,
}

#[derive(Subcommand)]
pub enum AgentCommand {
    /// Make an account for an agent and set it up on this machine
    Add {
        name: String,
        /// Print a setup code for another machine instead
        #[arg(long)]
        elsewhere: bool,
    },
    /// Set up an existing agent again. Where it was before, it stops working
    Move {
        name: String,
        #[arg(long)]
        elsewhere: bool,
    },
    /// Set up this machine with a code from `hv agent add --elsewhere`
    Join {
        #[arg(long)]
        server: String,
    },
    /// List agents and what they may use
    List,
    /// Delete an agent's account
    Remove { name: String },
    /// Log all agents out at once, without the master password
    Stop,
}

impl Owner {
    pub fn register(&mut self, args: Register) -> Result<()> {
        let password = self.prompt.new_password()?;
        let (session, code) = Session::register(
            &args.server,
            &args.invite,
            &args.name,
            &password,
            &device_name(),
        )?;
        self.home.save_session(&session)?;
        println!("Account {} is ready.", session.name);
        println!("Write this recovery code down. It is shown only now, and it is the only");
        println!("way back in if you forget the master password:\n");
        println!("  {}", *code.to_text());
        Ok(())
    }

    pub fn login(&mut self, args: Login) -> Result<()> {
        let password = self.prompt.secret("Master password")?;
        let session = Session::login(&args.server, &args.name, &password, &device_name())?;
        self.home.save_session(&session)?;
        println!("Logged in as {}.", session.name);
        Ok(())
    }

    pub fn logout(&mut self) -> Result<()> {
        let session = self.home.session()?;
        let told = session.logout();
        self.home.forget_session()?;
        if let Err(error) = told {
            return Err(format!(
                "logged out here, but the server did not hear it ({error}). \
                 Remove this device from another one"
            )
            .into());
        }
        println!("Logged out.");
        Ok(())
    }

    pub fn add(&mut self, args: Add) -> Result<()> {
        let vault = self.vault()?;
        let password = match args.generate {
            true => generator::password(&Default::default())?,
            false => self.prompt.secret("Password for the item")?,
        };
        let code = match args.totp {
            true => self.prompt.secret("One-time code setup")?,
            false => Default::default(),
        };
        if args.totp {
            totp::Totp::parse(&code).map_err(|_| "this is not a one-time code setup")?;
        }
        let entry = vault.add(Item {
            name: args.name,
            kind: Kind::Login(LoginItem {
                username: args.username,
                password: password.to_string().into(),
                totp: code.to_string().into(),
                passkeys: Vec::new(),
            }),
            urls: args.url,
            ..Default::default()
        })?;
        println!("Added {}  {}", plain(&entry.item.name), entry.id);
        Ok(())
    }

    pub fn list(&mut self, query: &str) -> Result<()> {
        let query = query.to_lowercase();
        let mut items = self.vault()?.items()?;
        items.retain(|entry| entry.item.name.to_lowercase().contains(&query));
        items.sort_by_cached_key(|entry| entry.item.name.to_lowercase());
        for entry in items {
            println!(
                "{}  {}  [{}]",
                entry.id,
                plain(&entry.item.name),
                names(&Field::filled(&entry.item))
            );
        }
        Ok(())
    }

    pub fn get(&mut self, reference: &str) -> Result<()> {
        let reference: Reference = reference.parse()?;
        let entry = find_item(&self.vault()?, &reference.item)?;
        let value = reference
            .field
            .of(&entry.item)
            .ok_or_else(|| format!("the item has no {}", reference.field.name()))?;
        match reference.field {
            Field::Totp => println!("{}", totp::Totp::parse(value)?.code(now()).0),
            _ => println!("{value}"),
        }
        Ok(())
    }

    pub fn remove(&mut self, item: &str) -> Result<()> {
        let vault = self.vault()?;
        let entry = find_item(&vault, item)?;
        vault.delete(&entry)?;
        println!("Deleted {}.", plain(&entry.item.name));
        Ok(())
    }

    // --- agents -----------------------------------------------------------

    pub fn agent(&mut self, command: AgentCommand) -> Result<()> {
        match command {
            AgentCommand::Add { name, elsewhere } => {
                let session = self.home.session()?;
                let code = self.vault()?.add_agent(&name)?;
                self.set_up(&session.server, &code, elsewhere)
            }
            AgentCommand::Move { name, elsewhere } => {
                let session = self.home.session()?;
                let vault = self.vault()?;
                let code = vault.move_agent(find_agent(&vault, &name)?.account)?;
                self.set_up(&session.server, &code, elsewhere)
            }
            AgentCommand::Join { server } => {
                let code = self.prompt.secret("Setup code")?;
                let code = Code::parse(&code).map_err(|_| "this is not a setup code")?;
                self.set_up(&server, &code, false)
            }
            AgentCommand::List => self.list_agents(),
            AgentCommand::Remove { name } => {
                let vault = self.vault()?;
                let agent = find_agent(&vault, &name)?;
                vault.remove_agent(agent.account)?;
                println!("Removed {}.", plain(&agent.name));
                Ok(())
            }
            AgentCommand::Stop => {
                self.home.session()?.stop_agents()?;
                println!("All agents are logged out. Use `hv agent move NAME` to let one back in.");
                Ok(())
            }
        }
    }

    fn set_up(&self, server: &str, code: &Code, elsewhere: bool) -> Result<()> {
        if elsewhere {
            println!("On the other machine, within one hour, run");
            println!("  hv agent join --server {server}");
            println!("and enter this code, which works once:");
            println!("  {}", *code.to_text());
            return Ok(());
        }
        let login = AgentLogin::redeem(server, code, &device_name())?;
        let ticket = Code::generate()?;
        self.home.save_agent(&ticket, &login)?;
        println!("{} is set up on this machine.", plain(login.name()));
        println!("Set this variable for the agent, and for nothing else:\n");
        println!("  {TICKET}={}", *ticket.to_text());
        println!("\nSo that agents know how to use it, run once: hv guide --install");
        Ok(())
    }

    fn list_agents(&mut self) -> Result<()> {
        let vault = self.vault()?;
        let items: HashMap<_, _> = vault
            .items()?
            .into_iter()
            .map(|entry| (entry.id, entry.item.name))
            .collect();
        let shares = vault.shares()?;
        for agent in vault.agents()? {
            println!("{}", plain(&agent.name));
            for share in shares.iter().filter(|share| share.to == agent.account) {
                let name = items.get(&share.item).map_or("?", String::as_str);
                let how = match share.usage {
                    Use::Auto => "without asking",
                    Use::Ask => "asks first",
                };
                let browser = match share.browser {
                    true => ", also in its browser",
                    false => "",
                };
                println!("  {}  {how}{browser}", plain(name));
            }
        }
        Ok(())
    }

    pub fn share(&mut self, args: Share) -> Result<()> {
        let vault = self.vault()?;
        let entry = find_item(&vault, &args.item)?;
        let agent = find_agent(&vault, &args.agent)?;
        let (usage, how) = match args.auto {
            true => (Use::Auto, "without asking"),
            false => (Use::Ask, "after you approve"),
        };
        let expires = args.lasts.map(|lasts| (now() + lasts.as_secs()) as i64);
        vault.share(&entry, &agent, usage, args.browser, expires)?;
        println!(
            "{} can use {} {how}.",
            plain(&agent.name),
            plain(&entry.item.name)
        );
        if args.browser {
            println!("Its browser gets the password, so do this only for accounts you can spare.");
        }
        Ok(())
    }

    pub fn unshare(&mut self, item: &str, agent: &str) -> Result<()> {
        let vault = self.vault()?;
        let mut entry = find_item(&vault, item)?;
        let agent = find_agent(&vault, agent)?;
        vault.unshare(&mut entry, &agent)?;
        // Else an old yes would count again when it is shared again.
        let stop = Ask::StopPlans {
            agent: agent.account,
            item: Some(entry.id),
        };
        wire::ask(&self.home, stop, || {})?;
        println!(
            "{} can no longer use {}. It may have seen the password, so change it if in doubt.",
            plain(&agent.name),
            plain(&entry.item.name)
        );
        Ok(())
    }

    pub fn approve(&mut self, args: Approve) -> Result<()> {
        let vault = self.vault()?;
        let agents = vault.agents()?;
        let items: HashMap<_, _> = vault
            .items()?
            .into_iter()
            .map(|entry| (entry.id, describe(&entry.item)))
            .collect();
        if args.watch {
            eprintln!("Waiting for requests. Press Ctrl+C to stop.");
        }
        loop {
            let waiting = match wire::ask_running(&self.home, Ask::Waiting)? {
                Some(Answer::Waiting(waiting)) => waiting,
                _ => Vec::new(),
            };
            if waiting.is_empty() && !args.watch {
                println!("No agent is waiting.");
                return Ok(());
            }
            for one in &waiting {
                self.answer(&vault, &agents, &items, one)?;
            }
            if !args.watch {
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    fn answer(
        &self,
        vault: &Vault,
        agents: &[Agent],
        items: &HashMap<Uuid, String>,
        one: &Waiting,
    ) -> Result<()> {
        let Some(agent) = agents.iter().find(|agent| agent.account == one.agent) else {
            return Ok(());
        };
        let request = vault.read_request(agent, one.request, &one.sealed)?;
        let wants = match &request.passkey {
            Some(_) => "save a new passkey in",
            None if request.plan.is_some() => "use as often as it needs",
            None => "use",
        };
        eprintln!("\n{} wants to {wants}", plain(&agent.name));
        for id in &request.items {
            match items.get(id) {
                Some(item) => eprintln!("  {item}"),
                None => eprintln!("  {id}"),
            }
        }
        if let Some(passkey) = &request.passkey {
            let (site, user) = (plain(&passkey.rp_id), plain(&passkey.user_name));
            eprintln!("  for {site}, account {user}");
        }
        match request.plan {
            Some(asked) => eprintln!(
                "  {}, to look and to log in. Changes through the gateway still ask",
                lasting(asked)
            ),
            None => eprintln!("  runs: {}", plain(&request.command)),
        }
        if !request.purpose.is_empty() {
            eprintln!("  says: {}", plain(&request.purpose));
        }
        if request.change {
            eprintln!("  This changes something. A time or always covers every change with it");
        }
        let label = match (&request.passkey, request.plan) {
            (Some(_), _) => "Allow? no or once",
            (None, Some(_)) => "Allow? no, yes, another time such as 2d, or always",
            (None, None) => "Allow? no, once, a time such as 30m or 7d, or always",
        };
        let answer = loop {
            match reply(&self.prompt.line(label)?, request.plan) {
                Ok(Reply::For(_)) if request.passkey.is_some() => eprintln!("no or once"),
                Ok(answer) => break answer,
                Err(why) => eprintln!("{why}"),
            }
        };
        let plan = match answer {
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
        let decision = Decision {
            allow: answer != Reply::No,
            plan,
        };
        if let (Some(passkey), true) = (request.passkey, decision.allow) {
            let mut entry = match request.items[..] {
                [id] => vault.items()?.into_iter().find(|entry| entry.id == id),
                _ => None,
            }
            .ok_or("the item is gone")?;
            vault.add_passkey(&mut entry, passkey)?;
        }
        let allowed = decision.allow;
        let sealed = vault.decide(agent, one.request, decision)?;
        let decide = Ask::Decide {
            request: one.request,
            sealed,
        };
        match wire::ask(&self.home, decide, || {}) {
            Ok(_) if allowed => println!("Allowed."),
            Ok(_) => println!("Refused."),
            Err(error) => println!("Too late: {error}."),
        }
        Ok(())
    }

    pub fn plans(&mut self, args: Plans) -> Result<()> {
        let vault = self.vault()?;
        if let Some(name) = args.stop {
            let agent = find_agent(&vault, &name)?;
            let stop = Ask::StopPlans {
                agent: agent.account,
                item: match &args.item {
                    Some(item) => Some(find_item(&vault, item)?.id),
                    None => None,
                },
            };
            wire::ask(&self.home, stop, || {})?;
            println!("{} asks again.", plain(&agent.name));
            return Ok(());
        }
        let items: HashMap<_, _> = vault
            .items()?
            .into_iter()
            .map(|entry| (entry.id, entry.item.name))
            .collect();
        let mut none = true;
        for agent in vault.agents()? {
            for SavedPlan { plan, .. } in self.home.plans(agent.account) {
                if !plan.holds(now()) {
                    continue;
                }
                none = false;
                let lasts = plan.until.map_or(Lasts::Always, |until| {
                    Lasts::Seconds(until.saturating_sub(now()))
                });
                let covers = match plan.changes {
                    true => "also changes",
                    false => "to look and to log in",
                };
                println!("{}, {}, {covers}", plain(&agent.name), lasting(lasts));
                println!("  says: {}", plain(&plan.purpose));
                for item in &plan.items {
                    let name = items.get(item).map_or("(deleted)", String::as_str);
                    println!("  {}", plain(name));
                }
            }
        }
        if none {
            println!("Nothing is allowed for longer than once on this machine.");
        }
        Ok(())
    }

    pub fn log(&mut self) -> Result<()> {
        let items: HashMap<_, _> = self
            .vault()?
            .items()?
            .into_iter()
            .map(|entry| (entry.id, entry.item.name))
            .collect();
        let uses = self.home.uses();
        for one in uses.iter().rev().take(50) {
            println!(
                "{}  {}  {}/{}  {}",
                ago(now().saturating_sub(one.at)),
                plain(&one.agent),
                plain(items.get(&one.item).map_or("(deleted)", String::as_str)),
                plain(&one.field),
                plain(&one.command)
            );
            if !one.purpose.is_empty() {
                println!("    says: {}", plain(&one.purpose));
            }
        }
        Ok(())
    }

    fn vault(&self) -> Result<Vault> {
        let session = self.home.session()?;
        let password = self.prompt.secret("Master password")?;
        Ok(session.unlock(&password)?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    No,
    Once,
    For(Lasts),
}

/// Only a plan can have a plain yes, because it says how long it is for.
fn reply(text: &str, plan: Option<Lasts>) -> std::result::Result<Reply, String> {
    Ok(match (text.trim().to_lowercase().as_str(), plan) {
        ("" | "n" | "no", _) | ("0", Some(_)) => Reply::No,
        ("0" | "o" | "once", None) => Reply::Once,
        ("y" | "yes", Some(asked)) => Reply::For(asked),
        ("always", _) => Reply::For(Lasts::Always),
        (time, _) => Reply::For(Lasts::Seconds(duration(time)?.as_secs())),
    })
}

fn lasting(lasts: Lasts) -> String {
    let Lasts::Seconds(seconds) = lasts else {
        return "until you stop it".into();
    };
    match seconds / 3600 {
        0 => format!("for {} minutes", seconds.div_ceil(60)),
        hours @ 1..48 => format!("for {hours} hours"),
        hours => format!("for {} days", hours / 24),
    }
}

/// Two accounts on one site often share a name, so show what sets them apart.
fn describe(item: &Item) -> String {
    let account = Field::Username.of(item);
    let site = Field::Url.of(item);
    let parts: Vec<_> = [Some(item.name.as_str()), account, site]
        .into_iter()
        .flatten()
        .map(plain)
        .collect();
    parts.join("  ")
}

fn find_item(vault: &Vault, wanted: &str) -> Result<Entry> {
    pick(wanted, vault.items()?, |entry| {
        (entry.id, entry.item.name.clone())
    })?
    .ok_or_else(|| format!("no item is named \"{wanted}\"").into())
}

fn find_agent(vault: &Vault, wanted: &str) -> Result<Agent> {
    pick(wanted, vault.agents()?, |agent| {
        (agent.account, agent.name.clone())
    })?
    .ok_or_else(|| format!("no agent is named \"{wanted}\"").into())
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s ago"),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86400 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

/// Shown in the owner's list of devices.
fn device_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .unwrap_or_default();
    match name.trim() {
        "" => "hv".into(),
        name => format!("hv on {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_allows() {
        let read = |text: &str| reply(text, None);
        assert_eq!(read(""), Ok(Reply::No));
        assert_eq!(read("no"), Ok(Reply::No));
        assert_eq!(read("Once"), Ok(Reply::Once));
        assert_eq!(read("0"), Ok(Reply::Once));
        assert_eq!(read("30m"), Ok(Reply::For(Lasts::Seconds(1800))));
        assert_eq!(read("always"), Ok(Reply::For(Lasts::Always)));
        assert!(read("yes").is_err());
        assert!(read("alway").is_err());
        let plan = Some(Lasts::Seconds(60));
        assert_eq!(reply("yes", plan), Ok(Reply::For(Lasts::Seconds(60))));
        assert_eq!(reply("", plan), Ok(Reply::No));
        assert_eq!(reply("0", plan), Ok(Reply::No));
    }
}
