//! `hv`, the command line tool of Home Vault. The owner manages the vault with
//! it, and agents use what the owner shares with them.

mod agent;
pub mod approve;
pub mod broker;
pub mod connect;
pub mod gateway;
mod guide;
pub mod here;
pub mod home;
mod jobs;
mod mask;
mod owner;
pub mod prompt;
pub mod reference;
pub mod wire;

use std::{path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};

use crate::{home::Home, prompt::Prompt};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// The variable that holds an agent's ticket.
pub const TICKET: &str = "HV_AGENT";

/// Like `env` and `docker run`: tells a failure of `hv` from one of the command.
const HV_FAILED: u8 = 125;

#[derive(Parser)]
#[command(name = "hv", version, about = "Home Vault on the command line")]
struct Cli {
    /// Read the master password from the first line of standard input
    #[arg(long, global = true)]
    password_stdin: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Agent: list what the owner shared, without showing any secret
    Find(agent::Find),
    /// Agent: run a command with hv:// values filled in
    Run(agent::Run),
    /// Agent: print a one-time code
    Totp(agent::Totp),
    /// Agent: speak MCP on standard input and output. `hv agent connect` sets
    /// this up
    Mcp,
    /// Agent: how to use all this. Read it first
    Guide {
        /// Save it as a skill for the agents of this user instead, so that
        /// they find it by themselves
        #[arg(long)]
        install: bool,
        /// Print the one for agents that reach you through the gateway
        #[arg(long, conflicts_with = "install")]
        gateway: bool,
    },
    /// Make an account on a server, or a vault on this computer with --here
    Register(owner::Register),
    /// Log this device in
    Login(owner::Login),
    /// Log this device out
    Logout,
    /// Set a new master password with the recovery code
    Recover(owner::Recover),
    /// Copy the vault on this computer into one file
    Backup { file: PathBuf },
    /// Put the vault from such a file on this computer
    Restore { file: PathBuf },
    /// Add the passwords from a CSV or JSON file of a browser or another
    /// password manager
    Import { file: PathBuf },
    /// Write everything into a file for other apps, .json or .csv. The file is
    /// not encrypted
    Export { file: PathBuf },
    /// Add an item to the vault
    Add(owner::Add),
    /// List the items in the vault
    List { query: Option<String> },
    /// Print one value, such as hv://GitHub/password
    Get { reference: String },
    /// Delete an item
    Rm { item: String },
    /// Set up and manage agents
    #[command(subcommand)]
    Agent(owner::AgentCommand),
    /// Let an agent use an item
    Share(owner::Share),
    /// Take an item back from an agent
    Unshare { item: String, agent: String },
    /// Answer agents that are waiting for permission on this machine
    Approve(owner::Approve),
    /// Show the plans that you allowed agents on this machine, or end them
    Plans(owner::Plans),
    /// Show what agents used on this machine
    Log,
    /// Serve this machine's agents that run elsewhere, over MCP
    Gateway(gateway::Args),
    /// Hold the keys of this machine's agents. Starts by itself when needed
    Broker(BrokerArgs),
}

#[derive(Args)]
struct BrokerArgs {
    /// Stop after an hour without requests
    #[arg(long)]
    idle_exit: bool,
    /// Stop the broker that is running, for example before an update
    #[arg(long, conflicts_with = "idle_exit")]
    stop: bool,
}

pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let failed = match cli.command {
        Command::Run(_) => HV_FAILED,
        _ => 1,
    };
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("hv: {error}");
            ExitCode::from(failed)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    if let Command::Guide { install, gateway } = cli.command {
        guide::run(install, gateway)?;
        return Ok(ExitCode::SUCCESS);
    }
    let home = Home::open()?;
    let command = match cli.command {
        Command::Find(find) => return agent::find(&home, find),
        Command::Run(run) => return agent::run(&home, run),
        Command::Totp(totp) => return agent::totp(&home, totp),
        Command::Mcp => {
            gateway::serve_here(home)?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::Broker(args) => {
            match args.stop {
                true => wire::stop(&home)?,
                false => broker::run(home, args.idle_exit)?,
            }
            return Ok(ExitCode::SUCCESS);
        }
        other => other,
    };
    if std::env::var_os(TICKET).is_some() {
        return Err("this command is for the owner. Agents use: hv find, hv run, hv totp".into());
    }
    let mut owner = owner::Owner {
        home,
        prompt: Prompt::new(cli.password_stdin),
    };
    match command {
        Command::Register(args) => owner.register(args),
        Command::Login(args) => owner.login(args),
        Command::Logout => owner.logout(),
        Command::Recover(args) => owner.recover(args),
        Command::Backup { file } => owner.backup(&file),
        Command::Restore { file } => owner.restore(&file),
        Command::Import { file } => owner.import(&file),
        Command::Export { file } => owner.export(&file),
        Command::Add(args) => owner.add(args),
        Command::List { query } => owner.list(query.as_deref().unwrap_or_default()),
        Command::Get { reference } => owner.get(&reference),
        Command::Rm { item } => owner.remove(&item),
        Command::Agent(command) => owner.agent(command),
        Command::Share(args) => owner.share(args),
        Command::Unshare { item, agent } => owner.unshare(&item, &agent),
        Command::Approve(args) => owner.approve(args),
        Command::Plans(args) => owner.plans(args),
        Command::Log => owner.log(),
        Command::Gateway(args) => gateway::run(owner.home, args),
        Command::Guide { .. }
        | Command::Find(_)
        | Command::Run(_)
        | Command::Totp(_)
        | Command::Mcp
        | Command::Broker(_) => {
            unreachable!("handled above")
        }
    }?;
    Ok(ExitCode::SUCCESS)
}

pub fn device_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .unwrap_or_default();
    match name.trim() {
        "" => "hv".into(),
        name => format!("hv on {name}"),
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invite_code_may_start_with_a_dash() {
        let line = "hv register --server x --name cino --invite -kM7XVN5";
        let cli = Cli::try_parse_from(line.split(' ')).map_err(|error| error.to_string());
        assert!(matches!(cli.unwrap().command, Command::Register(_)));
    }
}
