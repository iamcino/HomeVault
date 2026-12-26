//! What the owner uses. Every command that opens the vault asks for the master
//! password, so an agent on the same machine cannot use them.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use clap::{
    builder::{PossibleValue, PossibleValuesParser, TypedValueParser},
    Args, Subcommand,
};
use uuid::Uuid;
use vault_api::{Proof, Use};
use vault_client::{
    exchange::{self, Format},
    second::LoginStep,
    streets, Agent, Entry, Lasts, Session, Vault,
};
use vault_core::{
    code::Code,
    generator,
    item::{Item, Kind, Login as LoginItem},
    totp,
};
use zeroize::Zeroizing;

use vault_agents::{
    approve::{self, Reply},
    connect::{self, App, Folders},
    device_name, here,
    home::{shown, write_private, Home, SavedPlan},
    now,
    reference::{names, pick, Field, Reference},
    text::{duration, plain},
    wire::Waiting,
    Result, TICKET,
};

use crate::prompt::Prompt;

/// The AIs by the names that their agents get.
fn known_app() -> impl TypedValueParser<Value = App> {
    let names = App::ALL.map(|app| PossibleValue::new(app.id()).help(app.title()));
    PossibleValuesParser::new(names).try_map(|id| App::parse(&id).ok_or("there is no such app"))
}

pub struct Owner {
    pub home: Home,
    pub prompt: Prompt,
}

#[derive(Args)]
pub struct Register {
    /// Keep the vault on this computer, without a server
    #[arg(long, conflicts_with_all = ["server", "name", "invite"])]
    here: bool,
    /// Such as https://vault.example.com
    #[arg(long, required_unless_present = "here", default_value = "")]
    server: String,
    #[arg(long, required_unless_present = "here", default_value = "")]
    name: String,
    /// The invite code from the server. It may start with a dash
    #[arg(
        long,
        allow_hyphen_values = true,
        required_unless_present = "here",
        default_value = ""
    )]
    invite: String,
}

#[derive(Args)]
pub struct Login {
    /// Open the vault that is on this computer
    #[arg(long, conflicts_with_all = ["server", "name"])]
    here: bool,
    #[arg(long, required_unless_present = "here", default_value = "")]
    server: String,
    #[arg(long, required_unless_present = "here", default_value = "")]
    name: String,
}

#[derive(Args)]
pub struct Recover {
    /// For an account on a server. Without it, the vault on this computer
    #[arg(long)]
    server: Option<String>,
    /// Have the server mail a reset code to this account first. Without mail,
    /// whoever runs the server makes one with `vault-server reset NAME`
    #[arg(long, requires = "server")]
    name: Option<String>,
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
pub enum PhoneCommand {
    /// Show a code that the phone's camera reads
    Add,
    /// List the phones that can answer
    List,
    /// A phone that is removed answers no more, and what it allowed ends
    Remove { name: String },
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
    /// Give an AI on this machine an account, and write it into its settings
    Connect {
        #[arg(value_parser = known_app())]
        app: App,
    },
    /// Delete that account, and what was written
    Disconnect {
        #[arg(value_parser = known_app())]
        app: App,
    },
    /// Set up an existing agent again. Where it was before, it stops working
    Move {
        name: String,
        #[arg(long)]
        elsewhere: bool,
    },
    /// Set up this machine with a code from the owner
    Join {
        #[arg(long)]
        server: Option<String>,
        /// Without a server: the file that the owner's app put into their folder
        #[arg(long, conflicts_with = "server", required_unless_present = "server")]
        file: Option<PathBuf>,
    },
    /// List agents and what they may use
    List,
    /// Delete an agent's account
    Remove { name: String },
    /// Log all agents out at once, without the master password
    Stop,
}

fn show_recovery(code: &Code) {
    println!("Write this recovery code down. It is shown only now, and it is the only");
    println!("way back in if you forget the master password:\n");
    println!("  {}", *code.to_text());
}

fn show_ticket(name: &str, ticket: &str) {
    println!("{} is set up on this machine.", plain(name));
    println!("Set this variable for the agent, and for nothing else:\n");
    println!("  {TICKET}={ticket}");
    println!("\nSo that agents know how to use it, run once: hv guide --install");
}

impl Owner {
    pub fn register(&mut self, args: Register) -> Result<()> {
        let password = self.prompt.new_password()?;
        let (session, code) = match args.here {
            true => here::create(&self.home, &password)?,
            false => Session::register(
                &args.server,
                &args.invite,
                &args.name,
                &password,
                &device_name("hv"),
            )?,
        };
        self.home.save_session(&session)?;
        println!("Account {} is ready.", session.name);
        show_recovery(&code);
        Ok(())
    }

    pub fn recover(&mut self, args: Recover) -> Result<()> {
        let Some(server) = args.server else {
            let code = self.prompt.secret("Recovery code")?;
            let password = self.prompt.new_password()?;
            let (session, code) = here::recover(&self.home, &code, &password)?;
            println!("The master password is changed.");
            show_recovery(&code);
            return self.home.save_session(&session);
        };
        if let Some(name) = args.name {
            Session::ask_reset(&server, &name)?;
            println!("If the account has a mail address, a reset code is on its way there.");
        }
        let reset = self.prompt.secret("Reset code")?;
        let code = self.prompt.secret("Recovery code")?;
        let code = Code::parse(&code).map_err(|_| "the recovery code is wrong")?;
        let password = self.prompt.new_password()?;
        let (session, code) =
            Session::recover(&server, &reset, &code, &password, &device_name("hv"))?;
        println!("The master password is changed.");
        show_recovery(&code);
        let session = self.second_step(session?)?;
        self.home.save_session(&session)
    }

    pub fn backup(&mut self, to: &Path) -> Result<()> {
        here::backup(&self.home, to)?;
        println!("Saved {}.", to.display());
        println!("It opens only with your master password.");
        Ok(())
    }

    pub fn restore(&mut self, from: &Path) -> Result<()> {
        let kept = here::restore(&self.home, from)?;
        println!("The vault is back. Open it with: hv login --here");
        if let Some(kept) = kept {
            println!("The one that was here before is in {}.", shown(&kept));
        }
        Ok(())
    }

    pub fn import(&mut self, from: &Path) -> Result<()> {
        let mut found = exchange::read(&std::fs::read(from).map(Zeroizing::new)?)?;
        let vault = self.vault()?;
        let sealed = vault.sealed_items()?;
        let known = found.leave_known(&vault.read(&sealed)?);
        if known > 0 {
            println!("Already here and left out: {known}.");
        }
        if found.passkeys > 0 {
            println!("Passkeys that cannot be imported yet: {}.", found.passkeys);
        }
        found.build_streets(&vault, streets::of(&vault, &sealed)?)?;
        let count = found.items.len();
        for (at, one) in found.items.into_iter().enumerate() {
            let added = vault.add(one.item);
            added.map_err(|error| format!("stopped after {at} of {count}: {error}"))?;
        }
        println!("Imported {count}.");
        println!("Delete {} now, anyone can read it.", from.display());
        Ok(())
    }

    pub fn export(&mut self, to: &Path) -> Result<()> {
        let ending = to.extension().unwrap_or_default().to_ascii_lowercase();
        let format = match ending.to_str() {
            Some("json") => Format::Json,
            Some("csv") => Format::Csv,
            _ => return Err("end the name of the file with .json or .csv".into()),
        };
        if to.exists() {
            return Err("this file exists already".into());
        }
        let vault = self.vault()?;
        let sealed = vault.sealed_items()?;
        let (entries, streets) = {
            let all = vault.contents(&sealed)?;
            (all.entries, all.streets)
        };
        let (file, left) = exchange::write(format, &entries, &streets)?;
        write_private(to, &file)?;
        println!(
            "Exported {}. Anyone can read the file.",
            entries.len() - left
        );
        if left > 0 {
            println!("CSV has no place for cards. Left out: {left}.");
        }
        Ok(())
    }

    pub fn login(&mut self, args: Login) -> Result<()> {
        let password = self.prompt.secret("Master password")?;
        let session = match args.here {
            true => here::open(&self.home, &password)?,
            false => {
                let step = Session::login(&args.server, &args.name, &password, &device_name("hv"))?;
                self.second_step(step)?
            }
        };
        self.home.save_session(&session)?;
        println!("Logged in as {}.", session.name);
        Ok(())
    }

    fn second_step(&self, step: LoginStep) -> Result<Session> {
        let half = match step {
            LoginStep::Done(session) => return Ok(session),
            LoginStep::More(half) => half,
        };
        let step = &half.step;
        // A passkey takes a browser, so there is another way for this.
        let label = match (&step.mail, step.totp) {
            (Some(mail), false) => {
                half.send_mail()?;
                eprintln!("A code was sent to {mail}.");
                "Code from the mail, or a backup code"
            }
            (_, true) => "Code from your authenticator app, or a backup code",
            (None, false) if step.backup => "Backup code",
            (None, false) => return Err("this account logs in with a passkey. Use the app".into()),
        };
        let code = self.prompt.secret(label)?.to_string();
        let short = code.chars().filter(char::is_ascii_digit).count() == 6
            && !code.chars().any(|c| c.is_ascii_alphabetic());
        Ok(half.finish(match short {
            true if step.totp => Proof::Totp { code },
            true => Proof::Mail { code },
            false => Proof::Backup { code },
        })?)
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
        vault.trash(&entry)?;
        println!(
            "Deleted {}. The app can bring it back for 30 days.",
            plain(&entry.item.name)
        );
        Ok(())
    }

    // --- agents -----------------------------------------------------------

    pub fn phone(&mut self, command: PhoneCommand) -> Result<()> {
        let vault = self.vault()?;
        let agents = vault.agents()?;
        let phones = || -> Result<Vec<_>> {
            let mut phones = vault.phones(&agents)?;
            phones.retain(|phone| !phone.name.is_empty());
            Ok(phones)
        };
        match command {
            PhoneCommand::Add => {
                let link = vault.add_phone(&agents)?;
                for row in blocks(&link.qr()?) {
                    println!("{row}");
                }
                println!(
                    "Scan this with the phone, or open there:\n  {}",
                    link.address
                );
                eprintln!("It works once, for 15 minutes. Whoever opens it can answer agents.");
                let end = Instant::now() + Duration::from_secs(15 * 60);
                while Instant::now() < end {
                    std::thread::sleep(Duration::from_secs(2));
                    if let Some(phone) = phones()?.iter().find(|phone| phone.id == link.id) {
                        println!("{} is paired.", plain(&phone.name));
                        return Ok(());
                    }
                }
                Err("the code ran out".into())
            }
            PhoneCommand::List => {
                let phones = phones()?;
                if phones.is_empty() {
                    println!("No phone is paired. Add one with: hv phone add");
                }
                for phone in phones {
                    println!("{}", plain(&phone.name));
                }
                Ok(())
            }
            PhoneCommand::Remove { name } => {
                let phones = phones()?;
                let same = |phone: &&vault_api::Phone| phone.name.eq_ignore_ascii_case(&name);
                let phone = phones.iter().find(same).ok_or("there is no such phone")?;
                vault.remove_phone(phone.id)?;
                println!("Removed {}.", plain(&phone.name));
                Ok(())
            }
        }
    }

    pub fn agent(&mut self, command: AgentCommand) -> Result<()> {
        match command {
            AgentCommand::Add { name, elsewhere } => {
                let session = self.home.session()?;
                here::check_reach(&session.server, elsewhere)?;
                let code = self.vault()?.add_agent(&name)?;
                self.set_up(&session.server, &code, elsewhere)
            }
            AgentCommand::Connect { app } => {
                let session = self.home.session()?;
                let (vault, folders) = (self.vault()?, Folders::here()?);
                let (server, owner) = (&session.server, &session.name);
                let name = connect::connect(&self.home, &folders, server, owner, &vault, app)?;
                println!("{} is connected as {}.", app.title(), plain(&name));
                println!("Start it again, and share items with: hv share ITEM {name}");
                Ok(())
            }
            AgentCommand::Disconnect { app } => {
                connect::disconnect(&self.home, &Folders::here()?, &self.vault()?, app)?;
                println!("{} is disconnected.", app.title());
                Ok(())
            }
            AgentCommand::Move { name, elsewhere } => {
                let session = self.home.session()?;
                here::check_reach(&session.server, elsewhere)?;
                let vault = self.vault()?;
                let code = vault.move_agent(find_agent(&vault, &name)?.account)?;
                self.set_up(&session.server, &code, elsewhere)
            }
            AgentCommand::Join { server, file } => {
                let code = self.prompt.secret("Setup code")?;
                let code = Code::parse(&code).map_err(|_| "this is not a setup code")?;
                if let Some(file) = file {
                    let text = fs::read_to_string(&file)?;
                    let (name, ticket) = approve::set_up_from_file(&self.home, &text, &code)?;
                    show_ticket(&name, &ticket);
                    return Ok(());
                }
                self.set_up(&server.unwrap_or_default(), &code, false)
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
        let (name, ticket) = approve::set_up_agent(&self.home, server, code)?;
        show_ticket(&name, &ticket);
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
        approve::unshare(&self.home, &vault, &mut entry, &agent)?;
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
        let mut look = approve::Look::default();
        loop {
            let waiting = look.waiting(&self.home, &vault)?;
            if waiting.is_empty() && !args.watch && !look.knows() {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            if waiting.is_empty() && !args.watch {
                println!("No agent is waiting.");
                return Ok(());
            }
            for one in &waiting {
                self.answer(&vault, &agents, &items, one)?;
                look.answered(one.request);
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
            match Reply::parse(&self.prompt.line(label)?, request.plan) {
                Ok(Reply::For(_)) if request.passkey.is_some() => eprintln!("no or once"),
                Ok(answer) => break answer,
                Err(why) => eprintln!("{why}"),
            }
        };
        let allowed = answer != Reply::No;
        match approve::answer(&self.home, vault, agent, one.request, request, answer) {
            Ok(()) if allowed => println!("Allowed."),
            Ok(()) => println!("Refused."),
            Err(error) => println!("Too late: {error}."),
        }
        Ok(())
    }

    pub fn plans(&mut self, args: Plans) -> Result<()> {
        let vault = self.vault()?;
        if let Some(name) = args.stop {
            let agent = find_agent(&vault, &name)?;
            let item = match &args.item {
                Some(item) => Some(find_item(&vault, item)?.id),
                None => None,
            };
            approve::stop(&self.home, agent.account, item)?;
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

/// A QR code for a terminal, two rows of it in each line. Light parts are
/// printed, because most terminals are dark.
fn blocks(qr: &[Vec<bool>]) -> Vec<String> {
    const EDGE: usize = 2;
    let side = qr.len() + 2 * EDGE;
    let light = |x: usize, y: usize| {
        let row = y.checked_sub(EDGE).and_then(|y| qr.get(y));
        let dark = row.and_then(|row| row.get(x.checked_sub(EDGE)?));
        !dark.copied().unwrap_or_default()
    };
    let line = |y: usize| {
        let part = |x| match (light(x, y), y + 1 < side && light(x, y + 1)) {
            (true, true) => '█',
            (true, false) => '▀',
            (false, true) => '▄',
            (false, false) => ' ',
        };
        (0..side).map(part).collect()
    };
    (0..side).step_by(2).map(line).collect()
}
