//! Work that an agent asked for through the gateway. It can take longer than
//! the agent's program waits, so the agent asks again with the same request id
//! until the work is done. Asking twice never does the work twice.

use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::{home::Home, now, Result};

pub const OWNER_HAS: u64 = 600;
/// How long a result can be picked up.
const KEEP: u64 = 60 * 60;
const KEEP_IDS: u64 = 24 * 60 * 60;
const MOST_PER_AGENT: usize = 200;
const SENT: &str = "gateway-sent.txt";

/// The agent, by the proof of its ticket, and the id that it chose.
type Key = ([u8; 32], String);

pub struct Jobs {
    home: Home,
    all: Mutex<HashMap<Key, Job>>,
    changed: Condvar,
    /// Requests that were sent before the gateway was last started.
    lost: HashSet<String>,
    answer_after: Duration,
    /// Whether a result is given out only once and then forgotten.
    once: bool,
}

struct Job {
    /// What was asked. The same id cannot be used for something else.
    asked: Value,
    /// Told to the agent while it waits, so that it can tell the owner.
    about: Value,
    at: u64,
    state: State,
}

enum State {
    Working,
    AskingOwner { until: u64 },
    Done(std::result::Result<Value, String>),
}

/// Lets the work say how far it is.
pub struct Progress {
    jobs: Arc<Jobs>,
    key: Key,
}

impl Jobs {
    pub fn new(home: Home, answer_after: Duration, once: bool) -> Self {
        let text = fs::read_to_string(home.path(SENT)).unwrap_or_default();
        let time = now();
        let recent: Vec<_> = text
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(at, _)| at.parse().is_ok_and(|at: u64| at + KEEP_IDS > time))
            .collect();
        let lines: String = recent
            .iter()
            .map(|(at, id)| format!("{at} {id}\n"))
            .collect();
        // If this fails, old ids just stay for another day.
        let _ = fs::write(home.path(SENT), lines);
        Self {
            lost: recent.into_iter().map(|(_, id)| id.into()).collect(),
            home,
            all: Mutex::default(),
            changed: Condvar::new(),
            answer_after,
            once,
        }
    }

    /// Starts the work unless it was started before, and reports.
    pub fn run(
        self: &Arc<Self>,
        agent: [u8; 32],
        id: &str,
        asked: Value,
        about: Value,
        work: impl FnOnce(&Progress) -> Result<Value> + Send + 'static,
    ) -> Result<Value> {
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if !(8..=64).contains(&id.len()) || !id.chars().all(fits) {
            return Err(
                "request_id must be 8 to 64 letters, digits or dashes, new for each \
                        thing you want done. A UUID is best"
                    .into(),
            );
        }
        let key: Key = (agent, id.into());
        let mut all = self.lock();
        let time = now();
        all.retain(|_, job| !matches!(job.state, State::Done(_)) || job.at + KEEP > time);
        if let Some(job) = all.get(&key) {
            if job.asked != asked {
                return Err("this request_id was used for something else. Make a new one".into());
            }
        } else {
            if self.lost.contains(&stored_id(&key)) {
                return Err(LOST.into());
            }
            if all.keys().filter(|(owner, _)| *owner == agent).count() >= MOST_PER_AGENT {
                return Err("too many requests in one hour. Wait before you make more".into());
            }
            let job = Job {
                asked,
                about,
                at: time,
                state: State::Working,
            };
            all.insert(key.clone(), job);
            let progress = Progress {
                jobs: self.clone(),
                key: key.clone(),
            };
            thread::spawn(move || {
                let result = work(&progress).map_err(|error| error.to_string());
                progress.set(State::Done(result));
            });
        }
        drop(all);
        self.report(&key)
    }

    pub fn status(&self, agent: [u8; 32], id: &str) -> Result<Value> {
        let key: Key = (agent, id.into());
        if !self.lock().contains_key(&key) {
            return Err(match self.lost.contains(&stored_id(&key)) {
                true => LOST.into(),
                false => "there is no request with this id, or it ended over an hour ago".into(),
            });
        }
        self.report(&key)
    }

    /// Waits a little, so that quick work needs only one call.
    fn report(&self, key: &Key) -> Result<Value> {
        let end = Instant::now() + self.answer_after;
        let mut all = self.lock();
        loop {
            let job = all.get_mut(key).ok_or("the request is gone")?;
            if self.once && matches!(job.state, State::Done(Ok(_))) {
                let gone = "this was given out already. Ask again with a new request_id";
                let done = std::mem::replace(&mut job.state, State::Done(Err(gone.into())));
                let State::Done(Ok(value)) = done else {
                    unreachable!("checked above")
                };
                return Ok(value);
            }
            let (waiting_for, expires) = match &job.state {
                State::Done(Ok(value)) => return Ok(value.clone()),
                State::Done(Err(why)) => return Err(why.clone().into()),
                State::AskingOwner { until } => ("owner", Some(until.saturating_sub(now()))),
                State::Working => ("service", None),
            };
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let mut pending = json!({
                    "status": "pending",
                    "request_id": key.1,
                    "about": job.about,
                    "waiting_for": waiting_for,
                    "poll_after_seconds": 10,
                    "next": "call the tool \"status\" with this request_id",
                });
                if let Some(expires) = expires {
                    pending["expires_in_seconds"] = expires.into();
                }
                return Ok(pending);
            }
            all = self
                .changed
                .wait_timeout(all, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<Key, Job>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

const LOST: &str = "the gateway was restarted while it worked on this. Check at the service \
                    whether it worked, and only if it did not, ask again with a new request_id";

impl Progress {
    pub fn asking_owner(&self, seconds: u64) {
        let until = now() + seconds;
        self.set(State::AskingOwner { until });
    }

    pub fn working(&self) {
        self.set(State::Working);
    }

    /// Must be called right before something is sent that must not be sent
    /// twice. If the gateway stops now, the next one still knows.
    pub fn sending(&self) -> Result<()> {
        self.jobs.home.append(
            SENT,
            format!("{} {}\n", now(), stored_id(&self.key)).as_bytes(),
        )
    }

    fn set(&self, state: State) {
        if let Some(job) = self.jobs.lock().get_mut(&self.key) {
            job.state = state;
            job.at = now();
        }
        self.jobs.changed.notify_all();
    }
}

/// Two agents can choose the same id, so the agent is part of it.
fn stored_id(key: &Key) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::new()
        .chain_update(key.0)
        .chain_update(key.1.as_bytes())
        .finalize();
    data_encoding::HEXLOWER.encode(&hash[..16])
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::Error;

    fn jobs(home: &Home, once: bool) -> Arc<Jobs> {
        Arc::new(Jobs::new(home.clone(), Duration::from_millis(300), once))
    }

    fn text(result: Result<Value>) -> String {
        result.map_or_else(|error: Error| error.to_string(), |value| value.to_string())
    }

    #[test]
    fn asking_again_never_does_the_work_again() {
        let folder = std::env::temp_dir().join(format!("hv-jobs-{}", uuid::Uuid::new_v4()));
        let home = Home::at(folder.clone()).unwrap();
        let first = jobs(&home, false);
        let count = Arc::new(AtomicU32::new(0));
        let ask = |jobs: &Arc<Jobs>, agent: u8, id: &str, what: &str, takes: u64| {
            let count = count.clone();
            let work = move |progress: &Progress| {
                progress.sending()?;
                count.fetch_add(1, Ordering::SeqCst);
                progress.asking_owner(OWNER_HAS);
                thread::sleep(Duration::from_millis(takes));
                Ok(json!("done"))
            };
            text(jobs.run([agent; 32], id, json!(what), json!("Item"), work))
        };
        let slow = ask(&first, 1, "request-1", "a", 700);
        assert!(slow.contains("pending") && slow.contains("owner"), "{slow}");
        thread::sleep(Duration::from_millis(500));
        assert_eq!(ask(&first, 1, "request-1", "a", 0), "\"done\"");
        assert_eq!(text(first.status([1; 32], "request-1")), "\"done\"");
        assert!(ask(&first, 1, "request-1", "b", 0).contains("something else"));
        assert_eq!(count.load(Ordering::SeqCst), 1);

        // Another agent neither sees it nor is stopped by it.
        assert!(text(first.status([2; 32], "request-1")).contains("no request"));
        assert_eq!(ask(&first, 2, "request-1", "a", 0), "\"done\"");
        assert!(ask(&first, 1, "short", "a", 0).contains("8 to 64"));

        let once = jobs(&home, true);
        assert_eq!(ask(&once, 1, "secret-1", "a", 0), "\"done\"");
        assert!(ask(&once, 1, "secret-1", "a", 0).contains("already"));
        assert_eq!(count.load(Ordering::SeqCst), 3);

        let restarted = jobs(&home, false);
        assert!(ask(&restarted, 1, "request-1", "a", 0).contains("restarted"));
        assert!(text(restarted.status([1; 32], "request-1")).contains("restarted"));
        assert_eq!(count.load(Ordering::SeqCst), 3);
        let _ = fs::remove_dir_all(folder);
    }
}
