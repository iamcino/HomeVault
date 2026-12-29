//! A copy of what the server keeps, for when it is out of reach. It is sealed
//! once more, so that the names of agents are not in it for all to read.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use vault_agents::home::write_private;
use vault_client::Stock;

use super::*;

const FILE: &str = "server-copy";
/// How soon a server that did not answer is asked again.
const AGAIN: Duration = Duration::from_secs(15);

type Answer = vault_client::Result<(Stock, Option<Vec<Device>>)>;

pub(super) struct Away {
    home: Home,
    /// How old the copy is that is shown. None while the server answers.
    since: Option<SystemTime>,
    coming: Option<Receiver<Answer>>,
    /// Of the copy in the file, so that it is only written when it is new.
    written: Option<u64>,
}

impl Away {
    pub fn new(home: &Home) -> Self {
        Self {
            home: home.clone(),
            since: None,
            coming: None,
            written: None,
        }
    }

    pub fn is_away(&self) -> bool {
        self.since.is_some()
    }

    pub fn view(&self) -> Option<Text> {
        let old = self.since?.elapsed().unwrap_or_default().as_secs();
        let (count, vi, en) = age(old);
        Some(match count {
            0 => text("vừa xong", "a moment"),
            _ => Text(format!("{count} {vi} trước"), format!("{count} {en}")),
        })
    }

    pub fn forget(home: &Home) {
        let _ = std::fs::remove_file(home.path(FILE));
    }

    /// What was asked before is old news.
    fn came(&mut self, vault: &Vault, stock: &Stock) {
        self.since = None;
        self.coming = None;
        if vault.elsewhere().is_none() {
            return;
        }
        let plain = serde_json::to_vec(stock).unwrap_or_default();
        let mut hasher = DefaultHasher::new();
        plain.hash(&mut hasher);
        let hash = Some(hasher.finish());
        let path = self.home.path(FILE);
        if self.written == hash {
            // Its time says when the server was heard of last.
            let file = std::fs::File::options().write(true).open(path);
            let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
        } else if let Ok(sealed) = vault.seal(FILE, &plain) {
            // Without it only a day without the server is worse.
            self.written = write_private(&path, &sealed).ok().and(hash);
        }
    }

    fn failed(&mut self, error: &vault_client::Error) {
        match error {
            vault_client::Error::Network(_) => {
                let file = std::fs::metadata(self.home.path(FILE));
                let time = file.and_then(|file| file.modified());
                self.since = Some(time.unwrap_or_else(|_| SystemTime::now()));
            }
            // The owner took this device out, so nothing stays on it.
            error if error.is_logged_out() => Self::forget(&self.home),
            _ => {}
        }
    }
}

impl Open {
    pub(super) fn fetch(&mut self) -> Result<()> {
        self.fetched = Instant::now();
        let stock = self.vault.stock();
        let stock = stock.inspect_err(|error| self.away.failed(error))?;
        self.take(&stock)?;
        self.synced = now();
        self.away.came(&self.vault, &stock);
        self.vault.empty_trash(&mut self.trash);
        Ok(())
    }

    /// Shows the copy, if the server is out of reach and there is one.
    pub(super) fn open_copy(&mut self) -> bool {
        let sealed = std::fs::read(self.home().path(FILE)).unwrap_or_default();
        let plain = self.vault.unseal(FILE, &sealed).ok();
        let stock = plain.and_then(|plain| serde_json::from_slice(&plain).ok());
        self.away.is_away() && stock.is_some_and(|stock| self.take(&stock).is_ok())
    }

    fn home(&self) -> &Home {
        &self.away.home
    }

    fn take(&mut self, stock: &Stock) -> Result<()> {
        let Contents {
            mut entries,
            trash,
            streets,
        } = self.vault.contents(&stock.items)?;
        entries.sort_by_cached_key(|entry| entry.item.name.to_lowercase());
        self.agents = self.vault.agents_in(stock)?;
        self.shares = stock.shares.clone();
        (self.entries, self.trash, self.streets) = (entries, trash, streets);
        self.twice.look(&self.entries);
        // What was looked at may be gone.
        let is_there = match self.place {
            Where::Street(Some(id)) => self.streets.iter().any(|one| one.id == id),
            Where::Agent(id) => self.agents.iter().any(|one| one.account == id),
            _ => true,
        };
        if !is_there {
            self.place = Where::Everywhere;
        }
        self.leave_empty_place();
        Ok(())
    }
}

impl Desk {
    /// Once a second. Asks for what is new, without letting anyone wait for the
    /// server. Whether something is different now.
    pub(super) fn tick_server(&mut self) -> bool {
        let (Some(open), Some(session)) = (&mut self.open, &self.session) else {
            return false;
        };
        let was_away = open.away.is_away();
        let Some(coming) = &open.away.coming else {
            let every = if was_away { AGAIN } else { FRESH };
            if open.fetched.elapsed() <= every {
                return false;
            }
            let Some(elsewhere) = open.vault.elsewhere() else {
                return open.fetch().is_ok();
            };
            open.fetched = Instant::now();
            let (send, coming) = mpsc::channel();
            open.away.coming = Some(coming);
            let session = session.clone();
            thread::spawn(move || {
                let stock = elsewhere.stock();
                let all = stock.map(|stock| (stock, session.devices().ok()));
                // Nobody waits for it any more when this fails.
                let _ = send.send(all);
            });
            return false;
        };
        let answer = match coming.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                open.away.coming = None;
                return false;
            }
        };
        open.away.coming = None;
        let (stock, devices) = match answer {
            Ok(all) => all,
            Err(error) => {
                open.away.failed(&error);
                return open.away.is_away() != was_away;
            }
        };
        if open.take(&stock).is_err() {
            return false;
        }
        open.away.came(&open.vault, &stock);
        open.vault.empty_trash(&mut open.trash);
        if let Some(devices) = devices {
            open.devices = devices;
        }
        // Agents that are new get their keys for the phones.
        open.phones.look(&open.vault, &open.agents);
        if was_away {
            self.ask_about_account();
        }
        true
    }

    /// What the settings show of an account on a server.
    pub(super) fn ask_about_account(&mut self) {
        let (Some(open), Some(session)) = (&mut self.open, &self.session) else {
            return;
        };
        if open.away.is_away() || here::is_here(&session.server) {
            return;
        }
        open.mail = open.vault.mail().ok();
        open.second = session.second().ok();
        open.devices = devices(session);
    }
}
