//! Keeps the vault on this computer the same as on the person's others,
//! through Google Drive or OneDrive. The network is left to a thread of its
//! own, so that the app never waits for it.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use uuid::Uuid;
use vault_agents::{
    here,
    home::{write_private, Home},
    now,
};
use vault_client::Vault;
use vault_sync::{Drive, Error, Outcome, Provider, Remote, Service, SignIn, State};

use super::{explain, text, Desk, Open, Result, Text, Update};

const FILE: &str = here::SYNC_FILE;
const CONTEXT: &str = "sync-state/v1";
/// How often to look for what others changed.
const PAUSE: Duration = Duration::from_secs(5 * 60);
/// What is changed here goes out after a moment, so that several changes in a
/// row go together.
const CALM: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(60);
const SIGNED_IN: &str =
    "Xong. Bạn có thể quay lại Home Vault.<br>Done. You can go back to Home Vault.";

#[derive(Clone, Debug, PartialEq)]
pub struct CloudRow {
    pub id: String,
    pub title: String,
    pub linked: bool,
    pub about: Text,
    /// It has to be connected again.
    pub ended: bool,
}

#[derive(Default)]
pub struct Cloud {
    state: Option<State>,
    job: Option<Job>,
    /// What the vault looked like when it was last brought together.
    marks: Option<u64>,
    /// When it last worked, and when to try next.
    worked: Option<Instant>,
    next: Option<Instant>,
    failed: Option<Text>,
    ended: bool,
    /// A vault that was found, and waits for its master password.
    found: Option<(Provider, String, Remote)>,
}

struct Job {
    answer: Receiver<Done>,
    stop: Arc<AtomicBool>,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Connect(Provider),
    Join(Provider),
    Sync(u64),
}

enum Done {
    SignedIn(String),
    Found(String, Remote),
    Synced(Box<State>, Outcome),
    Failed(Error),
}

impl Kind {
    fn signs_in(self) -> bool {
        !matches!(self, Kind::Sync(_))
    }
}

/// Changes along with every item.
fn marks(open: &Open) -> u64 {
    let mut hasher = DefaultHasher::new();
    for entry in &open.entries {
        (entry.id, entry.revision()).hash(&mut hasher);
    }
    hasher.finish()
}

fn save(home: &Home, vault: &Vault, state: &State) -> Result<()> {
    let sealed = vault.seal(CONTEXT, &serde_json::to_vec(state)?)?;
    write_private(&home.path(FILE), &sealed)
}

fn load(home: &Home, vault: &Vault) -> Option<State> {
    let sealed = std::fs::read(home.path(FILE)).ok()?;
    serde_json::from_slice(&vault.unseal(CONTEXT, &sealed).ok()?).ok()
}

fn sync(
    home: &Home,
    vault: &Vault,
    account: Uuid,
    service: Service,
    mut state: State,
    stop: &AtomicBool,
) -> std::result::Result<(Box<State>, Outcome), Error> {
    let mut drive = Drive::new(service, state.refresh.clone());
    let store = here::vault(home).map_err(|_| Error::Answer)?;
    let keep = |state: &State| match stop.load(Ordering::Relaxed) {
        true => Err(Error::Cancelled),
        false => save(home, vault, state).map_err(|error| Error::Here(error.to_string())),
    };
    let done = vault_sync::run(
        vault,
        account,
        store.store(),
        &mut state,
        &mut drive,
        now(),
        keep,
    );
    let outcome = done?;
    if state.refresh != drive.refresh() {
        state.refresh = drive.refresh().into();
        keep(&state)?;
    }
    Ok((Box::new(state), outcome))
}

impl Desk {
    fn start(&mut self, kind: Kind, work: impl FnOnce(&AtomicBool) -> Done + Send + 'static) {
        let (sender, answer) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            // Nobody waits for it any more when this fails.
            let _ = sender.send(work(&stopped));
        });
        self.cloud.job = Some(Job { answer, stop, kind });
    }

    pub(super) fn stop_cloud(&mut self) {
        if let Some(job) = self.cloud.job.take() {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    fn sign_in(&mut self, id: &str, join: bool) -> Result<()> {
        let provider = Provider::parse(id).ok_or("there is no such storage")?;
        let service = self.computer.service(provider);
        let service = service.ok_or("there is no such storage")?;
        self.stop_cloud();
        self.cloud.failed = None;
        let sign_in = SignIn::start(service.clone())?;
        self.computer.open_page(&sign_in.page()?)?;
        let kind = match join {
            true => Kind::Join(provider),
            false => Kind::Connect(provider),
        };
        self.start(kind, move |stop| {
            let done = sign_in.wait(stop, SIGNED_IN).and_then(|refresh| {
                if !join {
                    return Ok(Done::SignedIn(refresh));
                }
                let mut drive = Drive::new(service, refresh);
                let remote = Remote::find(&mut drive)?;
                Ok(Done::Found(drive.refresh().into(), remote))
            });
            done.unwrap_or_else(Done::Failed)
        });
        Ok(())
    }

    pub(super) fn connect_cloud(&mut self, id: &str) -> Result<()> {
        let session = self.session.as_ref().filter(|_| self.open.is_some());
        let session = session.ok_or("the vault is locked")?;
        if !here::is_here(&session.server) {
            return Err("your server keeps your devices the same already".into());
        }
        self.sign_in(id, false)
    }

    /// For a computer that has no vault yet.
    pub(super) fn join_cloud(&mut self, id: &str) -> Result<()> {
        self.cloud.found = None;
        self.sign_in(id, true)
    }

    pub(super) fn leave_found(&mut self) {
        self.stop_cloud();
        self.cloud.found = None;
    }

    pub(super) fn open_found(&mut self, password: &str) -> Result<()> {
        let (_, _, remote) = self.cloud.found.as_ref().ok_or("choose it again")?;
        let person = remote.open(password)?;
        let session = here::join(&self.home, &person, password)?;
        self.home.save_session(&session)?;
        // Before it opens, which looks for what is left from the last time.
        let (provider, refresh, _) = self.cloud.found.take().ok_or("choose it again")?;
        let state = State::new(provider, refresh);
        save(&self.home, &session.unlock(password)?, &state)?;
        self.open(session, password)
    }

    pub(super) fn disconnect_cloud(&mut self) -> Result<()> {
        self.stop_cloud();
        self.cloud = Cloud::default();
        here::forget_sync(&self.home)
    }

    pub(super) fn sync_now(&mut self) {
        self.cloud.next = None;
        self.cloud.marks = None;
        self.cloud.ended = false;
        self.look_at_cloud();
    }

    /// After the vault was opened.
    pub(super) fn load_cloud(&mut self) {
        self.stop_cloud();
        let Some(open) = &self.open else { return };
        self.cloud = Cloud {
            state: load(&self.home, &open.vault),
            ..Cloud::default()
        };
        self.look_at_cloud();
    }

    /// Starts a new round when it is time.
    fn look_at_cloud(&mut self) {
        let (Some(open), Some(session)) = (&self.open, &self.session) else {
            return;
        };
        let Some(state) = self.cloud.state.clone() else {
            return;
        };
        let due = self.cloud.next.is_none_or(|next| next <= Instant::now());
        if self.cloud.job.is_some() || self.cloud.ended || !due {
            return;
        }
        let Some(service) = self.computer.service(state.provider) else {
            return;
        };
        let Ok(vault) = session.unlock_with_key(*open.vault.key()) else {
            return;
        };
        let (home, account) = (self.home.clone(), session.account);
        let kind = Kind::Sync(marks(open));
        self.start(kind, move |stop| {
            match sync(&home, &vault, account, service, state, stop) {
                Ok((state, outcome)) => Done::Synced(state, outcome),
                Err(error) => Done::Failed(error),
            }
        });
    }

    /// Once a second. Gives what the window has to show, if anything is new.
    pub(super) fn tick_cloud(&mut self) -> Option<Vec<Update>> {
        let Some(job) = &self.cloud.job else {
            let new = self.open.as_ref().map(marks);
            let sooner = Instant::now() + CALM;
            if self.cloud.marks.is_some() && self.cloud.marks != new {
                self.cloud.marks = new;
                let next = self.cloud.next.map_or(sooner, |next| next.min(sooner));
                self.cloud.next = Some(next);
            }
            self.look_at_cloud();
            return self.cloud.job.is_some().then(Vec::new);
        };
        let done = match job.answer.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Done::Failed(Error::Answer),
        };
        let kind = job.kind;
        self.cloud.job = None;
        let front = if kind.signs_in() {
            vec![Update::Front]
        } else {
            Vec::new()
        };
        match (kind, done) {
            (Kind::Connect(provider), Done::SignedIn(refresh)) => {
                let open = self.open.as_ref()?;
                // Signing in again goes on where it ended.
                let state = match self.cloud.state.take() {
                    Some(known) if known.provider == provider => {
                        let mut known = known;
                        known.refresh = refresh;
                        known
                    }
                    _ => State::new(provider, refresh),
                };
                self.cloud = Cloud::default();
                match save(&self.home, &open.vault, &state) {
                    Ok(()) => self.cloud.state = Some(state),
                    Err(error) => return Some(vec![Update::Failed(explain(&*error))]),
                }
                self.look_at_cloud();
            }
            (Kind::Join(provider), Done::Found(refresh, remote)) => {
                self.cloud.found = Some((provider, refresh, remote));
            }
            (Kind::Sync(before), Done::Synced(state, outcome)) => {
                self.cloud.state = Some(*state);
                self.cloud.failed = None;
                self.cloud.worked = Some(Instant::now());
                self.cloud.next = Some(Instant::now() + PAUSE);
                if let (Some(person), Some(session)) = (outcome.password, &mut self.session) {
                    session.set_password(person.kdf, person.vault_key);
                    let saved = self.home.save_session(session);
                    if let Err(error) = saved {
                        return Some(vec![Update::Failed(explain(&*error))]);
                    }
                }
                let open = self.open.as_mut()?;
                let same = marks(open) == before;
                if outcome.changed && open.fetch().is_err() {
                    return Some(Vec::new());
                }
                // What was changed here meanwhile still has to go out.
                self.cloud.marks = Some(if same { marks(open) } else { before });
            }
            (_, Done::Failed(error)) => return Some(self.cloud_failed(kind, &error, front)),
            _ => {}
        }
        Some(front)
    }

    fn cloud_failed(&mut self, kind: Kind, error: &Error, front: Vec<Update>) -> Vec<Update> {
        if matches!(error, Error::Cancelled) {
            return Vec::new();
        }
        let why = explain(error);
        // Two vaults cannot become one, and it would only fail again.
        let never = matches!(error, Error::OtherVault);
        if never && !kind.signs_in() {
            let _ = self.disconnect_cloud();
        }
        if never || kind.signs_in() {
            return front.into_iter().chain([Update::Failed(why)]).collect();
        }
        self.cloud.ended = matches!(error, Error::SignedOut | Error::NotAllowed);
        self.cloud.failed = Some(why);
        self.cloud.next = Some(Instant::now() + AGAIN);
        Vec::new()
    }

    pub(super) fn signing_in(&self) -> bool {
        let job = self.cloud.job.as_ref();
        job.is_some_and(|job| job.kind.signs_in())
    }

    pub(super) fn found_title(&self) -> &'static str {
        let found = self.cloud.found.as_ref();
        found.map_or("", |(provider, ..)| provider.title())
    }

    pub(super) fn cloud_rows(&self) -> Vec<CloudRow> {
        let linked = self.cloud.state.as_ref().map(|state| state.provider);
        let rows = Provider::ALL.into_iter().filter(|one| {
            linked.map_or(self.computer.service(*one).is_some(), |linked| {
                linked == *one
            })
        });
        rows.map(|one| CloudRow {
            id: one.id().into(),
            title: one.title().into(),
            linked: linked.is_some(),
            about: match linked {
                Some(_) => self.cloud_about(),
                None => text("Chỉ lưu bản đã mã hóa", "Keeps only the encrypted vault"),
            },
            ended: self.cloud.ended,
        })
        .collect()
    }

    fn cloud_about(&self) -> Text {
        if self.cloud.job.is_some() {
            return text("Đang đồng bộ", "Syncing");
        }
        if let Some(failed) = &self.cloud.failed {
            return failed.clone();
        }
        match self.cloud.worked {
            Some(_) => text("Đã đồng bộ", "Up to date"),
            None => text("Chưa đồng bộ", "Not synced yet"),
        }
    }
}
