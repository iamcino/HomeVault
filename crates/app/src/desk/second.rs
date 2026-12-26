//! Two-step login to a server: what the account asks for besides the master
//! password, and doing that on this computer. A passkey is asked for on a page
//! of the server, in the person's own browser.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
};

use serde::Deserialize;
use vault_agents::{device_name, here};
use vault_api::{Assertion, Change, NewPasskey, Proof, SecondSettings};
use vault_client::second::{
    passkey_answer, passkey_site, HalfLogin, LoginStep, PasskeyPage, TotpSetup,
};
use vault_sync::{Error, WayBack};
use zeroize::Zeroizing;

use super::{explain, text, Desk, Result, Update};

const DONE: &str = "Xong. Bạn có thể quay lại Home Vault.<br>Done. You can go back to Home Vault.";

#[derive(Default)]
pub struct Second {
    /// A login that waits for its second step, and the password for opening
    /// the vault afterwards.
    half: Option<(HalfLogin, Zeroizing<String>)>,
    /// For an authenticator app, until a code from it comes back.
    setup: Option<TotpSetup>,
    job: Option<Job>,
}

/// The browser is open and asks for a passkey.
struct Job {
    answer: Receiver<std::result::Result<String, Error>>,
    stop: Arc<AtomicBool>,
    wish: Wish,
}

enum Wish {
    LogIn,
    Add {
        name: String,
        password: Zeroizing<String>,
    },
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How a login can go on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SecondView {
    pub totp: bool,
    pub backup: bool,
    /// A hint at the address, or nothing.
    pub mail: String,
    pub passkey: bool,
}

/// What the settings show.
#[derive(Clone, Debug, PartialEq)]
pub struct SecondRows {
    pub settings: SecondSettings,
    /// Passkeys work with the address of this server.
    pub can_passkey: bool,
}

/// What the page in the browser made.
#[derive(Deserialize)]
struct Made {
    id: String,
    rp_id: String,
    key: String,
}

impl Desk {
    /// Opens the vault, unless the account asks for more than the password.
    pub(super) fn log_in(&mut self, step: LoginStep, password: &str) -> Result<Vec<Update>> {
        self.second = Second::default();
        match step {
            LoginStep::Done(session) => {
                self.home.save_session(&session)?;
                self.open(session, password)?;
                Ok(self.passkey_unlocked())
            }
            LoginStep::More(half) => {
                self.second.half = Some((half, password.to_owned().into()));
                Ok(Vec::new())
            }
        }
    }

    fn half(&self) -> Result<&HalfLogin> {
        let half = self.second.half.as_ref().map(|(half, _)| half);
        half.ok_or_else(|| "this login took too long, start again".into())
    }

    pub(super) fn send_login_code(&self) -> Result<Vec<Update>> {
        self.half()?.send_mail()?;
        Ok(vec![Update::Mailed])
    }

    pub(super) fn finish_login(&mut self, proof: Proof) -> Result<Vec<Update>> {
        let session = self.half()?.finish(proof)?;
        let password = self.second.half.take().map(|(_, password)| password);
        self.log_in(LoginStep::Done(session), &password.unwrap_or_default())
    }

    pub(super) fn login_with_passkey(&mut self) -> Result<()> {
        let way = WayBack::open()?;
        let half = self.half()?;
        let page = PasskeyPage::Use { half }.address(way.port(), way.state());
        self.ask_browser(way, &page, Wish::LogIn)
    }

    fn ask_browser(&mut self, way: WayBack, page: &str, wish: Wish) -> Result<()> {
        self.computer.open_page(page)?;
        let (sender, answer) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            // Nobody waits for it any more when this fails.
            let _ = sender.send(way.wait(&stopped, DONE));
        });
        self.second.job = Some(Job { answer, stop, wish });
        Ok(())
    }

    pub(super) fn leave_browser(&mut self) {
        self.second.job = None;
    }

    pub(super) fn leave_login(&mut self) {
        self.second = Second::default();
    }

    /// Once a second. Gives what the window has to show, if anything is new.
    pub(super) fn tick_second(&mut self) -> Option<Vec<Update>> {
        let answer = match self.second.job.as_ref()?.answer.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Error::Answer),
            Ok(answer) => answer,
        };
        // Its own end of the line is done already.
        let mut job = self.second.job.take()?;
        let wish = std::mem::replace(&mut job.wish, Wish::LogIn);
        let done = match (answer, wish) {
            (Err(Error::Cancelled), _) => return Some(Vec::new()),
            (Err(error), _) => Err(error.into()),
            (Ok(answer), Wish::LogIn) => passkey_answer::<Assertion>(&answer)
                .map_err(Into::into)
                .and_then(|signed| self.finish_login(Proof::Passkey(signed))),
            (Ok(answer), Wish::Add { name, password }) => passkey_answer::<Made>(&answer)
                .map_err(Into::into)
                .and_then(|Made { id, rp_id, key }| {
                    let new = NewPasskey {
                        id,
                        name,
                        rp_id,
                        key,
                        vault_key: None,
                    };
                    self.change_second(Change::AddPasskey(new), &password)
                }),
        };
        let done = done.unwrap_or_else(|error| vec![Update::Failed(explain(&*error))]);
        Some([Update::Front].into_iter().chain(done).collect())
    }

    // --- the settings -----------------------------------------------------

    pub(super) fn new_totp(&mut self) -> Result<Vec<Update>> {
        let session = self.session.as_ref().ok_or("the vault is locked")?;
        let setup = TotpSetup::new(&session.name)?;
        let shown = Update::Totp {
            secret: setup.secret.clone(),
            qr: setup.qr()?,
        };
        self.second.setup = Some(setup);
        Ok(vec![shown])
    }

    pub(super) fn set_totp(&mut self, code: String, password: &str) -> Result<Vec<Update>> {
        let setup = self.second.setup.as_ref().ok_or("the vault is locked")?;
        let secret = setup.secret.clone();
        self.change_second(Change::SetTotp { secret, code }, password)
    }

    pub(super) fn add_passkey(&mut self, name: &str, password: &str) -> Result<Vec<Update>> {
        let session = self.session.as_ref().ok_or("the vault is locked")?;
        // Better now than after the person made one.
        session.unlock(password)?;
        let way = WayBack::open()?;
        let page = PasskeyPage::Make { session }.address(way.port(), way.state());
        let name = match name.trim() {
            "" => device_name("Home Vault"),
            name => name.into(),
        };
        let password = password.to_owned().into();
        self.ask_browser(way, &page, Wish::Add { name, password })?;
        Ok(Vec::new())
    }

    pub(super) fn change_second(&mut self, change: Change, password: &str) -> Result<Vec<Update>> {
        let session = self.session.as_ref().ok_or("the vault is locked")?;
        let codes = session.change_second(password, change)?.codes;
        let second = session.second().ok();
        self.second.setup = None;
        self.opened()?.second = second;
        let mut updates = vec![self.view(), Update::Done(text("Đã lưu", "Saved"))];
        if !codes.is_empty() {
            updates.push(Update::BackupCodes(codes));
        }
        Ok(updates)
    }

    pub(super) fn second_view(&self) -> Option<SecondView> {
        let (half, _) = self.second.half.as_ref()?;
        let site = passkey_site(half.server());
        let mut keys = half.step.passkeys.iter();
        Some(SecondView {
            totp: half.step.totp,
            backup: half.step.backup,
            mail: half.step.mail.clone().unwrap_or_default(),
            passkey: site.is_some_and(|site| keys.any(|key| key.rp_id == site)),
        })
    }

    pub(super) fn second_rows(&self) -> Option<SecondRows> {
        let session = self.session.as_ref()?;
        if here::is_here(&session.server) {
            return None;
        }
        Some(SecondRows {
            settings: self.open.as_ref()?.second.clone()?,
            can_passkey: passkey_site(&session.server).is_some(),
        })
    }

    pub(super) fn in_browser(&self) -> bool {
        self.second.job.is_some()
    }
}
