//! Whether there is a newer Home Vault. The app only says so: it neither
//! downloads nor starts anything.

use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use serde::{Deserialize, Serialize};
use vault_client::newer;

use super::*;

/// Once a day, also when the app starts many times.
const LASTS: u64 = 86_400;
const AGAIN: Duration = Duration::from_secs(60 * 60);
const FILE: &str = "newest.json";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub(super) struct Newer {
    known: Known,
    job: Option<Receiver<vault_client::Result<Option<String>>>>,
    failed: Option<Instant>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    asked: u64,
    version: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewerView {
    pub on: bool,
    /// Empty when this one is the newest.
    pub version: String,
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
    fn version(&self) -> Option<&str> {
        let version = self.known.version.as_deref()?;
        newer::is_after(version, CURRENT).then_some(version)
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

    pub(super) fn open_newer(&mut self) -> Result<()> {
        let version = self.newer.version().ok_or("this is the newest version")?;
        self.computer.open_page(&newer::page(version))
    }

    pub(super) fn newer_view(&self) -> NewerView {
        NewerView {
            on: self.settings.check_newer,
            version: self.newer.version().unwrap_or_default().into(),
        }
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_newer(&mut self) -> bool {
        let service = self.computer.releases();
        if !self.settings.check_newer || service.is_empty() {
            return false;
        }
        let newer = &mut self.newer;
        if let Some(job) = &newer.job {
            let answer = match job.try_recv() {
                Ok(answer) => answer.ok(),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            newer.job = None;
            let Some(version) = answer else {
                newer.failed = Some(Instant::now() + AGAIN);
                return false;
            };
            let before = newer.version().map(str::to_owned);
            newer.known = Known {
                asked: now(),
                version,
            };
            if let Ok(known) = serde_json::to_vec(&newer.known) {
                // Without it GitHub is only asked once more.
                let _ = std::fs::write(self.home.path(FILE), known);
            }
            return newer.version() != before.as_deref();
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
