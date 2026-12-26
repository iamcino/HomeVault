//! Where `hv` keeps its files on this machine.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::{Blob, ForPhone};
use vault_client::{parcel::PARCEL, AgentLogin, Plan, Session, LOCAL};
use vault_core::code::{Code, Purpose};

use crate::{here, Result};

const MAX_LOG: u64 = 5 * 1024 * 1024;

#[derive(Clone)]
pub struct Home(PathBuf);

/// One use of an item. Names are left out, because item names are secret too.
#[derive(Serialize, Deserialize)]
pub struct UseRecord {
    pub at: u64,
    pub agent: String,
    pub item: Uuid,
    pub field: String,
    pub command: String,
    /// What the agent said it was for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub purpose: String,
}

/// A plan that the owner allowed. What counts is `sealed`, which only the owner
/// can make. `plan` can have fewer items, when some were stopped since.
#[derive(Clone, Serialize, Deserialize)]
pub struct SavedPlan {
    pub request: Uuid,
    pub sealed: Blob,
    pub plan: Plan,
    /// The phone that made it, when it was not the owner's own key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<Uuid>,
}

/// A path as people know it. Windows puts `\\?\` in front of paths that it has
/// looked up.
pub fn shown(path: &Path) -> String {
    let path = path.display().to_string();
    match path.strip_prefix(r"\\?\") {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => plain.into(),
        _ => path,
    }
}

impl Home {
    pub fn open() -> Result<Self> {
        let path = match std::env::var_os("HOME_VAULT_HOME") {
            Some(path) => PathBuf::from(path),
            None => dirs::config_dir()
                .ok_or("no home folder found. Set HOME_VAULT_HOME")?
                .join("home-vault"),
        };
        Self::at(path)
    }

    pub fn at(path: PathBuf) -> Result<Self> {
        create_private_dir(&path)
            .map_err(|error| format!("cannot use {}: {error}", path.display()))?;
        Ok(Self(fs::canonicalize(path)?))
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// The file of the vault on this computer, for people without a server.
    pub fn vault_file(&self) -> PathBuf {
        self.path("vault.db")
    }

    /// Where a login for the vault on this computer says the server is. The
    /// folder may have moved since, so what a file says does not count.
    fn point_here(&self, server: &mut String) -> Result<()> {
        if server.starts_with(LOCAL) {
            *server = here::address(self)?;
        }
        Ok(())
    }

    pub fn session(&self) -> Result<Session> {
        match fs::read(self.path("session.json")) {
            Ok(bytes) => {
                let mut session: Session = serde_json::from_slice(&bytes)?;
                self.point_here(&mut session.server)?;
                Ok(session)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err("this device is not logged in. Run: hv login".into())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn save_session(&self, session: &Session) -> Result<()> {
        write_private(&self.path("session.json"), &serde_json::to_vec(session)?)
    }

    pub fn forget_session(&self) -> Result<()> {
        Ok(fs::remove_file(self.path("session.json"))?)
    }

    /// The file is sealed with the ticket, so agents on one machine cannot
    /// read each other's keys.
    pub fn save_agent(&self, ticket: &Code, login: &AgentLogin) -> Result<()> {
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(login)?);
        let sealed = ticket.seal(Purpose::AgentTicket, b"login", &plain)?;
        create_private_dir(&self.path("agents"))?;
        write_private(&self.agent_file(ticket), &sealed)
    }

    pub fn agent(&self, ticket: &Code) -> Result<AgentLogin> {
        let sealed = fs::read(self.agent_file(ticket))
            .map_err(|_| "no agent on this machine has this ticket. Ask the owner")?;
        let plain = ticket.open(Purpose::AgentTicket, b"login", &sealed)?;
        let mut login: AgentLogin = serde_json::from_slice(&plain)?;
        self.point_here(&mut login.server)?;
        if login.has_parcel() {
            login.server = format!("{PARCEL}{}", self.parcel_file(login.account).display());
        }
        Ok(login)
    }

    pub fn forget_agent(&self, ticket: &Code) -> Result<()> {
        match fs::remove_file(self.agent_file(ticket)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// The newest file that the owner of this agent sent.
    fn parcel_file(&self, agent: Uuid) -> PathBuf {
        self.path("parcels").join(agent.to_string())
    }

    pub fn save_parcel(&self, agent: Uuid, text: &str) -> Result<()> {
        create_private_dir(&self.path("parcels"))?;
        write_private(&self.parcel_file(agent), text.trim().as_bytes())
    }

    fn agent_file(&self, ticket: &Code) -> PathBuf {
        let name = HEXLOWER.encode(&ticket.proof(Purpose::AgentTicket));
        self.path("agents").join(name)
    }

    pub fn plans(&self, agent: Uuid) -> Vec<SavedPlan> {
        let file = fs::read(self.path("plans").join(agent.to_string()));
        let plans = file.map(|bytes| serde_json::from_slice(&bytes).unwrap_or_default());
        plans.unwrap_or_default()
    }

    pub fn save_plans(&self, agent: Uuid, plans: &[SavedPlan]) -> Result<()> {
        create_private_dir(&self.path("plans"))?;
        let path = self.path("plans").join(agent.to_string());
        write_private(&path, &serde_json::to_vec(plans)?)
    }

    /// The phones that the owner lets answer this agent. Their keys are sealed.
    pub fn phones(&self, agent: Uuid) -> Vec<ForPhone> {
        let file = fs::read(self.path("phones").join(agent.to_string()));
        let phones = file.map(|bytes| serde_json::from_slice(&bytes).unwrap_or_default());
        phones.unwrap_or_default()
    }

    pub fn save_phones(&self, agent: Uuid, phones: &[ForPhone]) -> Result<()> {
        create_private_dir(&self.path("phones"))?;
        let path = self.path("phones").join(agent.to_string());
        write_private(&path, &serde_json::to_vec(phones)?)
    }

    pub fn log_uses(&self, uses: &[UseRecord]) -> Result<()> {
        let path = self.path("uses.jsonl");
        if fs::metadata(&path).is_ok_and(|file| file.len() > MAX_LOG) {
            fs::rename(&path, self.path("uses.old.jsonl"))?;
        }
        let mut lines = Vec::new();
        for one in uses {
            serde_json::to_writer(&mut lines, one)?;
            lines.push(b'\n');
        }
        self.append("uses.jsonl", &lines)
    }

    pub fn append(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let mut options = private_options();
        let mut file = options.append(true).create(true).open(self.path(name))?;
        Ok(io::Write::write_all(&mut file, bytes)?)
    }

    pub fn uses(&self) -> Vec<UseRecord> {
        let text = fs::read_to_string(self.path("uses.jsonl")).unwrap_or_default();
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

fn private_options() -> fs::OpenOptions {
    #[allow(unused_mut)]
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Never leaves a half-written file behind.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let new = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = private_options().write(true).create_new(true).open(&new)?;
    io::Write::write_all(&mut file, bytes)?;
    file.sync_all()?;
    drop(file);
    Ok(fs::rename(new, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_look_as_people_know_them() {
        assert_eq!(shown(Path::new(r"\\?\C:\Users\ann")), r"C:\Users\ann");
        for same in [r"\\?\UNC\nas\vault", r"C:\Users", "/home/ann"] {
            assert_eq!(shown(Path::new(same)), same);
        }
    }
}
