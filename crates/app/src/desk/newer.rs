//! Whether there is a newer Home Vault. Where the installer put this app, its
//! next one is fetched too, and starts when the person says so.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use serde::{Deserialize, Serialize};
use vault_client::newer::{self, Newest};

use super::*;

/// Once a day, also when the app starts many times.
const LASTS: u64 = 86_400;
const AGAIN: Duration = Duration::from_secs(60 * 60);
const FILE: &str = "newest.json";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub(super) struct Newer {
    known: Known,
    job: Option<Receiver<vault_client::Result<Option<Newest>>>>,
    fetching: Option<Receiver<bool>>,
    /// The installer lies here, whole. False when it cannot be had.
    fetched: Option<bool>,
    failed: Option<Instant>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    asked: u64,
    newest: Option<Newest>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewerView {
    pub on: bool,
    /// Empty when this one is the newest.
    pub version: String,
    /// The app can put it in place by itself.
    pub ready: bool,
}

impl Newer {
    pub fn load(home: &Home) -> Self {
        let known = std::fs::read(home.path(FILE)).unwrap_or_default();
        Self {
            known: serde_json::from_slice(&known).unwrap_or_default(),
            ..Self::default()
        }
    }

    /// The person may have it by now.
    fn newest(&self) -> Option<&Newest> {
        let newest = self.known.newest.as_ref()?;
        newer::is_after(&newest.version, CURRENT).then_some(newest)
    }
}

impl Desk {
    pub(super) fn check_newer(&mut self, on: bool) -> Result<()> {
        self.settings.check_newer = on;
        self.newer = Newer::default();
        let _ = std::fs::remove_file(self.home.path(FILE));
        self.save_settings()?;
        self.tick_newer();
        Ok(())
    }

    /// True when the installer has started and waits for the app to close.
    pub(super) fn open_newer(&mut self) -> Result<bool> {
        let newest = self.newer.newest().ok_or("this is the newest version")?;
        if self.newer.fetched == Some(true) {
            if let (Some(setup), Some(folder)) = (&newest.setup, self.computer.updates()) {
                let path = folder.join(&setup.name);
                // It lay on the disk for a while.
                if std::fs::read(&path).is_ok_and(|file| setup.is(&file)) {
                    self.computer.update(&path)?;
                    return Ok(true);
                }
            }
        }
        self.computer.open_page(&newer::page(&newest.version))?;
        Ok(false)
    }

    pub(super) fn newer_view(&self) -> NewerView {
        let newest = self.newer.newest();
        // Where the app can put it in place, it is told once that is so.
        let comes = newest.is_some_and(|one| one.setup.is_some())
            && self.newer.fetched.is_none()
            && self.computer.updates().is_some();
        let version = newest.filter(|_| !comes).map(|one| one.version.clone());
        NewerView {
            on: self.settings.check_newer,
            version: version.unwrap_or_default(),
            ready: self.newer.fetched == Some(true),
        }
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_newer(&mut self) -> bool {
        let service = self.computer.releases();
        if !self.settings.check_newer || service.is_empty() {
            return false;
        }
        let folder = self.computer.updates();
        let newer = &mut self.newer;
        if let Some(job) = &newer.fetching {
            newer.fetched = match job.try_recv() {
                Ok(done) => Some(done),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Some(false),
            };
            newer.fetching = None;
            return true;
        }
        if let (None, Some(folder), Some(newest)) = (newer.fetched, folder, newer.newest()) {
            if let Some(setup) = newest.setup.clone() {
                let (sender, answer) = mpsc::channel();
                thread::spawn(move || {
                    let _ = sender.send(keep(&setup, &service, &folder).is_ok());
                });
                newer.fetching = Some(answer);
                return false;
            }
        }
        if let Some(job) = &newer.job {
            let answer = match job.try_recv() {
                Ok(answer) => answer.ok(),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            newer.job = None;
            let Some(newest) = answer else {
                newer.failed = Some(Instant::now() + AGAIN);
                return false;
            };
            let changed = newest != newer.known.newest;
            if changed {
                newer.fetched = None;
            }
            newer.known = Known {
                asked: now(),
                newest,
            };
            if let Ok(known) = serde_json::to_vec(&newer.known) {
                // Without it GitHub is only asked once more.
                let _ = std::fs::write(self.home.path(FILE), known);
            }
            return changed;
        }
        let soon = newer.failed.is_some_and(|until| until > Instant::now());
        // A clock that was wrong must not stop this for years.
        let fresh = (newer.known.asked..newer.known.asked + LASTS).contains(&now());
        if soon || fresh {
            return false;
        }
        let (sender, answer) = mpsc::channel();
        thread::spawn(move || {
            // Nobody waits for it when the app closes.
            let _ = sender.send(newer::after(&service, CURRENT));
        });
        newer.job = Some(answer);
        false
    }
}

/// Leaves the installer in the folder, and nothing else.
fn keep(setup: &newer::Setup, service: &str, folder: &Path) -> Result<()> {
    let path = folder.join(&setup.name);
    if std::fs::read(&path).is_ok_and(|file| setup.is(&file)) {
        return Ok(());
    }
    let file = setup.fetch(service)?;
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder)?;
    Ok(std::fs::write(path, file)?)
}
