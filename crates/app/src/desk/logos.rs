//! The logos of the websites. No website is asked before the person turns it
//! on, and then only its front page, by this computer itself.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Arc, Mutex, PoisonError,
    },
    thread,
};

use data_encoding::BASE64;
use vault_core::own::Logo;
use vault_logo::{find, front, Error, MAX_KEPT};

use super::*;

/// A small PNG in Base64.
pub type Png = Arc<str>;

/// Websites change their logos now and then.
const LASTS: u64 = 60 * 86_400;
const NONE_LASTS: u64 = 7 * 86_400;
const FILE: &str = "logos";
/// So many websites are asked at once.
const AT_ONCE: usize = 4;

type Answer = (String, vault_logo::Result<Vec<u8>>);

#[derive(Serialize, Deserialize)]
struct Known {
    /// None when the website has none.
    logo: Option<Png>,
    asked: u64,
}

#[derive(Default)]
pub(super) struct Logos {
    /// By the front page of the website.
    known: BTreeMap<String, Known>,
    job: Option<Job>,
    /// Could not be reached. They are asked again when the vault is next
    /// opened.
    away: BTreeSet<String>,
}

struct Job {
    answers: Receiver<Answer>,
    left: Arc<Mutex<VecDeque<String>>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        left.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogosView {
    pub on: bool,
    pub sites: usize,
    pub found: usize,
    pub busy: bool,
}

impl Logos {
    pub fn load(home: &Home, vault: &Vault) -> Self {
        let sealed = std::fs::read(home.path(FILE)).unwrap_or_default();
        let plain = vault.unseal(FILE, &sealed);
        let known = plain.map(|plain| serde_json::from_slice(&plain).unwrap_or_default());
        Self {
            known: known.unwrap_or_default(),
            ..Self::default()
        }
    }

    /// It would tell which websites the person uses, so it is sealed. Without
    /// it the websites are only asked once more.
    fn save(&self, home: &Home, vault: &Vault) {
        let plain = serde_json::to_vec(&self.known).unwrap_or_default();
        if let Ok(sealed) = vault.seal(FILE, &plain) {
            let _ = vault_agents::home::write_private(&home.path(FILE), &sealed);
        }
    }

    pub fn forget(home: &Home) {
        let _ = std::fs::remove_file(home.path(FILE));
    }

    fn start(&mut self, sites: VecDeque<String>) {
        let (sender, answers) = mpsc::channel();
        let left = Arc::new(Mutex::new(sites));
        for _ in 0..AT_ONCE {
            let (left, sender) = (left.clone(), sender.clone());
            thread::spawn(move || loop {
                let next = left
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .pop_front();
                let Some(site) = next else { return };
                let found = find(&site);
                // Nobody waits for it any more when this fails.
                if sender.send((site, found)).is_err() {
                    return;
                }
            });
        }
        self.job = Some(Job { answers, left });
    }
}

impl Desk {
    pub(super) fn fetch_logos(&mut self, on: bool) -> Result<()> {
        self.settings.fetch_logos = on;
        self.save_settings()?;
        if !on {
            Logos::forget(&self.home);
        }
        if let Some(open) = &mut self.open {
            open.logos = Logos::default();
        }
        self.tick_logos();
        Ok(())
    }

    /// Once a second. Whether there is something new to show.
    pub(super) fn tick_logos(&mut self) -> bool {
        let Some(open) = self.open.as_mut().filter(|_| self.settings.fetch_logos) else {
            return false;
        };
        let mut sites: BTreeSet<_> = open.entries.iter().filter_map(asked).collect();
        let logos = &mut open.logos;
        if let Some(job) = &logos.job {
            let mut new = false;
            loop {
                match job.answers.try_recv() {
                    Ok((site, Err(Error::Unreachable))) => drop(logos.away.insert(site)),
                    Ok((site, found)) => {
                        let logo = found.ok().map(|png| BASE64.encode(&png).into());
                        logos.known.insert(site, Known { logo, asked: now() });
                        new = true;
                    }
                    Err(TryRecvError::Empty) => return new,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            logos.job = None;
            logos.save(&self.home, &open.vault);
            return true;
        }
        // Those that nobody has any more.
        logos.known.retain(|site, _| sites.contains(site));
        sites.retain(|site| {
            let old = |known: &Known| {
                let lasts = if known.logo.is_some() {
                    LASTS
                } else {
                    NONE_LASTS
                };
                known.asked + lasts < now()
            };
            !logos.away.contains(site) && logos.known.get(site).is_none_or(old)
        });
        if sites.is_empty() {
            return false;
        }
        logos.start(sites.into_iter().collect());
        true
    }
}

/// The website that is asked for the logo of an item. None when the person
/// chose one.
fn asked(entry: &Entry) -> Option<String> {
    let item = &entry.item;
    match item.own.logo {
        Some(_) => None,
        None => item.urls.iter().find_map(|url| front(url)),
    }
}

impl Open {
    pub(super) fn logo(&self, entry: &Entry) -> Option<Png> {
        if let Some(logo) = &entry.item.own.logo {
            return Some(logo.picture.as_str().into());
        }
        // Most of the time nothing is known, and then this is for nothing.
        if self.logos.known.is_empty() {
            return None;
        }
        self.logos.known.get(&asked(entry)?)?.logo.clone()
    }

    pub(super) fn logos_view(&self, on: bool) -> LogosView {
        let sites: BTreeSet<_> = self.entries.iter().filter_map(asked).collect();
        let known = |site: &&String| {
            let known = self.logos.known.get(*site);
            known.is_some_and(|known| known.logo.is_some())
        };
        LogosView {
            on,
            sites: sites.len(),
            found: sites.iter().filter(known).count(),
            busy: self.logos.job.is_some(),
        }
    }
}

/// Gets the logo that the person has given a link to. Nothing takes it away.
pub(super) fn chosen(link: &str) -> Result<Option<Logo>> {
    let link = link.trim();
    if link.is_empty() {
        return Ok(None);
    }
    let picture = find(link).map_err(|why| match why {
        Error::Address => "this is not a web address",
        Error::Unreachable => "the site cannot be reached",
        Error::Nothing => "there is no logo that can be shown",
    })?;
    Ok(Some(Logo {
        link: link.into(),
        picture: BASE64.encode(&picture),
    }))
}

/// The PNG, for the window.
pub fn read(logo: &str) -> Option<Vec<u8>> {
    let png = BASE64.decode(logo.as_bytes()).ok()?;
    (png.len() <= MAX_KEPT).then_some(png)
}
