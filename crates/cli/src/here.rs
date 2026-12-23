//! The vault of someone who has no server. It is one file on this computer,
//! with one person in it, and works like an account on a server otherwise.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use vault_client::{Error as ClientError, Session, LOCAL};
use vault_core::code::Code;
use vault_server::local::Local;

use crate::{
    device_name,
    home::Home,
    now,
    wire::{self, Ask},
    Result,
};

/// What stands where the address of a server would.
pub fn address(home: &Home) -> Result<String> {
    let file = home.vault_file();
    let file = file
        .to_str()
        .ok_or("the path of the vault is not valid text")?;
    Ok(format!("{LOCAL}{file}"))
}

pub fn is_here(server: &str) -> bool {
    server.starts_with(LOCAL)
}

/// Whether there is a vault on this computer, open or not.
pub fn exists(home: &Home) -> Result<bool> {
    Ok(owner(home)?.is_some())
}

fn owner(home: &Home) -> Result<Option<String>> {
    // Opening it would make the file.
    if !home.vault_file().exists() {
        return Ok(None);
    }
    Ok(vault(home)?.store().people()?.into_iter().next())
}

fn known_owner(home: &Home) -> Result<String> {
    Ok(owner(home)?.ok_or("there is no vault on this computer yet")?)
}

fn vault(home: &Home) -> Result<Arc<Local>> {
    Local::at(&home.vault_file()).map_err(|error| ClientError::Here(error.to_string()).into())
}

/// Gives the recovery code too, which is stored nowhere.
pub fn create(home: &Home, password: &str) -> Result<(Session, Code)> {
    if exists(home)? {
        return Err("there is a vault on this computer already".into());
    }
    let invite = vault(home)?.store().invite(None, now() as i64)?.code;
    let made = Session::register(
        &address(home)?,
        &invite,
        &person(),
        password,
        &device_name(),
    )?;
    Ok(made)
}

pub fn open(home: &Home, password: &str) -> Result<Session> {
    let name = known_owner(home)?;
    match Session::login(&address(home)?, &name, password, &device_name()) {
        // The name is right, so it can only be the password.
        Err(error) if error.is_logged_out() => Err(ClientError::WrongPassword.into()),
        other => Ok(other?),
    }
}

/// Sets a new master password. Gives a new recovery code.
pub fn recover(home: &Home, code: &str, password: &str) -> Result<(Session, Code)> {
    const WRONG: &str = "the recovery code is wrong";
    let name = known_owner(home)?;
    let code = Code::parse(code).map_err(|_| WRONG)?;
    let reset = vault(home)?.store().reset_code(&name, now() as i64)?;
    let device = device_name();
    match Session::recover(&address(home)?, &name, &reset, &code, password, &device) {
        Err(error) if error.is_logged_out() => Err(WRONG.into()),
        other => Ok(other?),
    }
}

/// Whether an agent can reach the vault from where it will be.
pub fn check_reach(server: &str, elsewhere: bool) -> Result<()> {
    match elsewhere && is_here(server) {
        true => Err(
            "your vault is only on this computer, so an agent elsewhere cannot reach \
                     it. Add the agent here, and let it in with: hv gateway"
                .into(),
        ),
        false => Ok(()),
    }
}

/// Replaces `to` when it is there.
pub fn backup(home: &Home, to: &Path) -> Result<()> {
    known_owner(home)?;
    let new = with_ending(to, "new");
    let _ = fs::remove_file(&new);
    let saved = vault(home)?
        .store()
        .backup(&new)
        .map_err(Into::into)
        .and_then(|()| Ok(fs::rename(&new, to)?));
    if saved.is_err() {
        let _ = fs::remove_file(&new);
    }
    saved
}

/// Logs this device out, and gives the file that keeps the vault that was here.
pub fn restore(home: &Home, from: &Path) -> Result<Option<PathBuf>> {
    let logged_in = home.session().ok();
    if logged_in.is_some_and(|session| !is_here(&session.server)) {
        return Err("this device is logged in to a server. Log out first".into());
    }
    let kept = vault(home)?.restore(from, now() as i64)?;
    // The token in it is not known to the vault that is here now.
    let _ = home.forget_session();
    // It holds what agents could use in the old vault.
    wire::ask_running(home, Ask::ForgetAll)?;
    Ok(kept)
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    name.into()
}

/// Agents and the app show this name. Nobody has to type it.
fn person() -> String {
    let name = std::env::var("USERNAME").or_else(|_| std::env::var("USER"));
    let name = name.unwrap_or_default().trim().to_lowercase();
    let fits = (1..=64).contains(&name.chars().count()) && !name.contains('@');
    match fits {
        true => name,
        false => "me".into(),
    }
}
