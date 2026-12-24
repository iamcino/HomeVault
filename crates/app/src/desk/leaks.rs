//! Passwords that were stolen somewhere. Nothing is asked before the person
//! turns it on.

use std::{
    collections::BTreeSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
};

use vault_client::leaks::{self, Known};
use vault_core::leaks::Print;

use super::*;

const AGAIN: Duration = Duration::from_secs(10 * 60);
const FILE: &str = "leaks";

type Answer = vault_client::Result<Vec<(Print, u64)>>;

#[derive(Default)]
pub(super) struct Leaks {
    known: Known,
    job: Option<Job>,
    /// It did not work, and is tried again then.
    failed: Option<Instant>,
}

struct Job {
    answers: Receiver<Answer>,
    stop: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeaksView {
    pub on: bool,
    pub checked: usize,
    pub found: usize,
    pub busy: bool,
    pub failed: bool,
}

impl Leaks {
    pub fn load(home: &Home, vault: &Vault) -> Self {
        let sealed = std::fs::read(home.path(FILE)).unwrap_or_default();
        let plain = vault.unseal(FILE, &sealed);
        let known = plain.map(|plain| serde_json::from_slice(&plain).unwrap_or_default());
        Self {
            known: known.unwrap_or_default(),
            ..Self::default()
        }
    }

    /// Without it everything is only asked once more.
    fn save(&self, home: &Home, vault: &Vault) {
        let plain = serde_json::to_vec(&self.known).unwrap_or_default();
        if let Ok(sealed) = vault.seal(FILE, &plain) {
            let _ = vault_agents::home::write_private(&home.path(FILE), &sealed);
        }
    }

    pub fn forget(home: &Home) {
        let _ = std::fs::remove_file(home.path(FILE));
    }

    /// How often the password of an item was seen. None when it is not known
    /// to be there.
    pub fn times(&self, entry: &Entry) -> Option<u64> {
        self.known.times(entry)
    }

    fn start(&mut self, service: String, prints: BTreeSet<Print>) {
        let (sender, answers) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            let all: Vec<_> = prints.into_iter().collect();
            for some in all.chunk_by(|one, next| one.shared() == next.shared()) {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let answer = leaks::times(&service, some);
                let failed = answer.is_err();
                let answer = answer.map(|times| some.iter().cloned().zip(times).collect());
                // Nobody waits for it any more when this fails.
                if sender.send(answer).is_err() || failed {
                    return;
                }
            }
        });
        self.job = Some(Job { answers, stop });
    }
}

impl Desk {
    pub(super) fn check_leaks(&mut self, on: bool) -> Result<()> {
        self.settings.check_leaks = on;
        self.save_settings()?;
        if !on {
            Leaks::forget(&self.home);
        }
        if let Some(open) = &mut self.open {
            open.leaks = Leaks::default();
            open.leave_empty_place();
        }
        self.tick_leaks();
        Ok(())
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_leaks(&mut self) -> bool {
        let Some(open) = self.open.as_mut().filter(|_| self.settings.check_leaks) else {
            return false;
        };
        let leaks = &mut open.leaks;
        if let Some(job) = &leaks.job {
            let mut new = false;
            loop {
                match job.answers.try_recv() {
                    Ok(Ok(some)) => {
                        leaks.known.learn(some, now());
                        new = true;
                    }
                    Ok(Err(_)) => leaks.failed = Some(Instant::now() + AGAIN),
                    Err(TryRecvError::Empty) => return new,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            leaks.job = None;
            leaks.save(&self.home, &open.vault);
            return true;
        }
        if leaks.failed.is_some_and(|until| until > Instant::now()) {
            return false;
        }
        let prints = leaks.known.due(&open.entries, now());
        if prints.is_empty() {
            return false;
        }
        leaks.failed = None;
        leaks.start(self.computer.leaks(), prints);
        true
    }
}

impl Open {
    pub(super) fn leaks_view(&self, on: bool) -> LeaksView {
        let checked = |entry: &&Entry| self.leaks.known.is_checked(entry);
        let leaked = |entry: &&Entry| self.leaks.times(entry).is_some();
        LeaksView {
            on,
            checked: self.entries.iter().filter(checked).count(),
            found: self.entries.iter().filter(leaked).count(),
            busy: self.leaks.job.is_some(),
            failed: self.leaks.failed.is_some(),
        }
    }
}

/// A number as people write it.
pub(super) fn counted(times: u64) -> Text {
    let digits = times.to_string();
    let parts: Vec<_> = digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|part| String::from_utf8_lossy(part))
        .collect();
    Text(parts.join("."), parts.join(","))
}
