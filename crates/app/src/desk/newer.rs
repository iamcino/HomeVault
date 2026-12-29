//! Whether there is a newer Home Vault. Where the installer put this app, its
//! next one is fetched too, and starts when the person says so. Who says so
//! before it is here does not have to say it again. What goes wrong
//! is tried again by itself, told to the person, and kept in `update.log`,
//! which stays on this computer.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
};

use serde::{Deserialize, Serialize};
use vault_client::newer::{self, Newest, Source, Trouble};

use super::*;

/// Once a day, also when the app starts many times.
const LASTS: u64 = 86_400;
/// How long to wait after each failure. The last one stays.
const AGAIN: [u64; 4] = [60, 5 * 60, 30 * 60, 60 * 60];
const FILE: &str = "newest.json";
const LOG: &str = "update.log";
const LOG_SIZE: usize = 256 * 1024;
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub(super) struct Newer {
    known: Known,
    job: Option<Receiver<vault_client::Result<Option<Newest>>>>,
    /// When the next question may go out, after some that failed.
    asks: Waits,
    fetching: Option<Receiver<std::result::Result<(), Why>>>,
    /// How much of it is here, in percent.
    part: Arc<AtomicU64>,
    /// The part that people see.
    told: u64,
    /// The person said yes, and it starts as soon as it can.
    wanted: bool,
    fetches: Waits,
    /// The installer lies here, whole.
    ready: bool,
    /// Why it does not, or could not start.
    why: Option<Why>,
    /// The person waited for it, and has to hear of it wherever they are.
    pub(super) bad_news: Option<Text>,
}

#[derive(Default)]
struct Waits {
    failed: usize,
    until: Option<Instant>,
}

impl Waits {
    fn fail(&mut self) {
        let wait = AGAIN[self.failed.min(AGAIN.len() - 1)];
        self.failed += 1;
        self.until = Some(Instant::now() + Duration::from_secs(wait));
    }

    fn over(&self) -> bool {
        self.until.is_none_or(|until| until <= Instant::now())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Why {
    Fetch(Trouble),
    /// The folder does not take it.
    Disk(String),
    /// It was here, and is gone or changed.
    Gone,
    /// Windows does not start it.
    Blocked(String),
}

impl Why {
    fn told(&self) -> Text {
        match self {
            Self::Fetch(Trouble::Network(_)) => text(
                "Chưa tải được vì mất kết nối tới GitHub.",
                "It could not be fetched: no connection to GitHub.",
            ),
            Self::Fetch(Trouble::Status(404)) => text(
                "GitHub chưa có tệp cài của bản này.",
                "GitHub does not have the installer of this version yet.",
            ),
            Self::Fetch(Trouble::Status(_)) => text(
                "GitHub đang từ chối cho tải.",
                "GitHub refuses the download right now.",
            ),
            Self::Fetch(Trouble::Damaged) => text(
                "Tệp tải về không nguyên vẹn nên đã bỏ.",
                "The file arrived damaged and was thrown away.",
            ),
            Self::Disk(_) => text(
                "Chưa ghi được tệp. Hãy xem ổ đĩa còn chỗ không.",
                "The file could not be written. Check the free disk space.",
            ),
            Self::Gone => text(
                "Tệp cài vừa tải đã mất hoặc bị đổi. Phần mềm diệt virus có thể đã chặn.",
                "The installer is gone or was changed. Antivirus software may have blocked it.",
            ),
            Self::Blocked(_) => text(
                "Windows không cho chạy bộ cài. Phần mềm diệt virus có thể đã chặn.",
                "Windows did not start the installer. Antivirus software may have blocked it.",
            ),
        }
    }
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fetch(why) => write!(f, "fetch failed, {why}"),
            Self::Disk(why) => write!(f, "write failed, {why}"),
            Self::Gone => f.write_str("the installer is gone or was changed"),
            Self::Blocked(why) => write!(f, "the installer did not start, {why}"),
        }
    }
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
    /// The app can put it in place by itself. Elsewhere it has a page.
    pub able: bool,
    /// The installer is here.
    pub ready: bool,
    /// The person said yes.
    pub going: bool,
    /// How much of the installer is here, in percent.
    pub part: u64,
    /// Why it did not come. Empty when nothing went wrong.
    pub why: Text,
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
        let newest = newest.clone();
        let (Some(setup), Some(folder)) = (&newest.setup, self.computer.updates()) else {
            self.newer_page()?;
            return Ok(false);
        };
        if !self.newer.ready {
            // It starts once it is here.
            (self.newer.wanted, self.newer.why) = (true, None);
            self.newer.fetches = Waits::default();
            self.tick_newer();
            return Ok(false);
        }
        self.newer.wanted = true;
        let path = folder.join(&setup.name);
        // It lay on the disk for a while.
        let why = if std::fs::read(&path).is_ok_and(|file| setup.is(&file)) {
            match self.computer.update(&path) {
                Ok(()) => {
                    self.newer.wanted = false;
                    self.log_newer("the installer starts");
                    return Ok(true);
                }
                Err(error) => Why::Blocked(error.to_string()),
            }
        } else {
            Why::Gone
        };
        self.fail_newer(why);
        Ok(false)
    }

    /// Where people get it by hand.
    pub(super) fn newer_page(&mut self) -> Result<()> {
        let newest = self.newer.newest().ok_or("this is the newest version")?;
        let page = newer::page(&newest.version);
        self.computer.open_page(&page)
    }

    fn fail_newer(&mut self, why: Why) {
        self.log_newer(&why.to_string());
        if self.newer.wanted {
            self.newer.bad_news = Some(why.told());
        }
        (self.newer.ready, self.newer.wanted) = (false, false);
        self.newer.why = Some(why);
        self.newer.fetches.fail();
    }

    fn log_newer(&self, what: &str) {
        let to = self.newer.newest().map_or("?", |one| &one.version);
        let line = format!("{} {CURRENT} > {to}: {what}\n", stamp(now()));
        let path = self.home.path(LOG);
        let mut log = std::fs::read_to_string(&path).unwrap_or_default();
        if log.len() + line.len() > LOG_SIZE {
            // The newer half stays, from the start of a line.
            let half = log.len() / 2;
            let next = log.bytes().skip(half).position(|byte| byte == b'\n');
            log = log.split_off(next.map_or(log.len(), |at| half + at + 1));
        }
        // Nothing depends on it.
        let _ = std::fs::write(path, log + &line);
    }

    pub(super) fn newer_view(&self) -> NewerView {
        let newest = self.newer.newest();
        NewerView {
            on: self.settings.check_newer,
            version: newest.map(|one| one.version.clone()).unwrap_or_default(),
            able: newest.is_some_and(|one| one.setup.is_some())
                && self.computer.updates().is_some(),
            ready: self.newer.ready,
            going: self.newer.wanted,
            part: self.newer.told,
            why: self.newer.why.as_ref().map(Why::told).unwrap_or_default(),
        }
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_newer(&mut self) -> bool {
        let Some(source) = self.computer.releases() else {
            return false;
        };
        if !self.settings.check_newer {
            return false;
        }
        let folder = self.computer.updates();
        if let Some(job) = &self.newer.fetching {
            let done = match job.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => {
                    let part = self.newer.part.load(Ordering::Relaxed);
                    let more = std::mem::replace(&mut self.newer.told, part) != part;
                    return more && self.newer.wanted;
                }
                Err(TryRecvError::Disconnected) => Err(Why::Disk("it stopped".into())),
            };
            self.newer.fetching = None;
            match done {
                Ok(()) => {
                    self.log_newer("the installer is here");
                    (self.newer.ready, self.newer.why) = (true, None);
                    self.newer.fetches = Waits::default();
                }
                Err(why) => self.fail_newer(why),
            }
            return true;
        }
        let newer = &mut self.newer;
        if let (false, true, Some(folder), Some(newest)) =
            (newer.ready, newer.fetches.over(), folder, newer.newest())
        {
            if let Some(setup) = newest.setup.clone() {
                let (sender, answer) = mpsc::channel();
                (newer.part, newer.told) = Default::default();
                let part = newer.part.clone();
                let tell = move |now| part.store(now, Ordering::Relaxed);
                thread::spawn(move || {
                    let _ = sender.send(keep(&setup, &source, &folder, &tell));
                });
                newer.fetching = Some(answer);
                return false;
            }
        }
        if let Some(job) = &newer.job {
            let answer = match job.try_recv() {
                Ok(answer) => answer.map_err(|error| error.to_string()),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Err("it stopped".into()),
            };
            newer.job = None;
            let newest = match answer {
                Ok(newest) => newest,
                Err(why) => {
                    newer.asks.fail();
                    self.log_newer(&format!("the question failed, {why}"));
                    return false;
                }
            };
            newer.asks = Waits::default();
            let changed = newest != newer.known.newest;
            if changed {
                (newer.ready, newer.wanted, newer.why) = (false, false, None);
                newer.fetches = Waits::default();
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
        // A clock that was wrong must not stop this for years.
        let fresh = (newer.known.asked..newer.known.asked + LASTS).contains(&now());
        if fresh || !newer.asks.over() {
            return false;
        }
        let (sender, answer) = mpsc::channel();
        thread::spawn(move || {
            // Nobody waits for it when the app closes.
            let _ = sender.send(newer::after(&source, CURRENT));
        });
        newer.job = Some(answer);
        false
    }
}

/// Leaves the installer in the folder, and nothing else.
fn keep(
    setup: &newer::Setup,
    source: &Source,
    folder: &Path,
    tell: &dyn Fn(u64),
) -> std::result::Result<(), Why> {
    let path = folder.join(&setup.name);
    if std::fs::read(&path).is_ok_and(|file| setup.is(&file)) {
        return Ok(());
    }
    let file = setup.fetch(source, tell).map_err(Why::Fetch)?;
    let _ = std::fs::remove_dir_all(folder);
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(path, file));
    written.map_err(|error| Why::Disk(error.to_string()))
}

/// Seconds since 1970 as a time that people can read, in UTC.
fn stamp(seconds: u64) -> String {
    // Years that begin in March have their extra day at the end.
    let (days, rest) = (seconds / 86_400 + 719_468, seconds % 86_400);
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month < 3);
    let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}Z")
}

#[test]
fn the_log_has_readable_times() {
    assert_eq!(stamp(0), "1970-01-01 00:00:00Z");
    assert_eq!(stamp(1_709_210_096), "2024-02-29 12:34:56Z");
    assert_eq!(stamp(1_798_761_599), "2026-12-31 23:59:59Z");
}
