//! What the app does, apart from showing it. Everything that can take a while
//! happens here, away from the window.

mod cloud;
mod hello;
mod passkeys;
mod second;

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;
use vault_api::{Change, GivenShare, MailSettings, Proof, SecondSettings, Use};
use vault_cli::{
    approve::{self, Reply},
    connect::{self, App, Folders},
    device_name, here,
    home::{shown, Home},
    now,
    prompt::plain,
    wire::{self, Answer, Ask},
};
use vault_client::{
    about, second::LoginStep, site::Call, Agent, Draft, Entry, Field, Lasts, Request, Session,
    Vault,
};
use vault_core::{
    code::Code as VaultCode,
    generator,
    item::{Item, Kind, Secret},
    totp::Totp,
};

use vault_sync::{Provider, Service};

use crate::{
    browser::{Asked, Browsers, Question},
    show,
};

use second::Second;

pub use cloud::CloudRow;
pub use passkeys::{Listed, Offered, PasskeyQuestion, PasskeyView, Place, Verified};
#[cfg(any(windows, test))]
pub use passkeys::{Refusal, Wish};
pub use second::{SecondRows, SecondView};

type Result<T> = vault_cli::Result<T>;

/// How long a copied secret stays in the clipboard.
const CLIPBOARD: Duration = Duration::from_secs(30);
/// How often changes from other devices are fetched.
const FRESH: Duration = Duration::from_secs(60);
const SHORTEST_PASSWORD: usize = 12;

pub enum Cmd {
    Start,
    Login {
        server: String,
        name: String,
        password: String,
    },
    Register {
        server: String,
        invite: String,
        name: String,
        password: String,
        again: String,
    },
    /// Makes a vault on this computer, for people without a server.
    Create {
        password: String,
        again: String,
    },
    /// Logs in to the vault on this computer.
    OpenHere(String),
    /// Sets a new master password for that vault.
    Recover {
        code: String,
        password: String,
        again: String,
    },
    /// Has a reset code mailed, for an account on a server.
    AskReset {
        server: String,
        name: String,
    },
    /// Sets a new master password for that account.
    Reset {
        server: String,
        reset: String,
        code: String,
        password: String,
        again: String,
    },
    /// The second step of a login: has a code mailed for it.
    SendLoginCode,
    FinishLogin(Proof),
    /// Asks for a passkey in the browser.
    LoginWithPasskey,
    /// Stops waiting for the browser.
    LeaveBrowser,
    /// Gives this login up.
    LeaveLogin,
    /// Makes a secret for an authenticator app.
    NewTotp,
    /// Turns two-step login with it on, with a code from it.
    SetTotp {
        code: String,
        password: String,
    },
    /// Makes a passkey in the browser.
    AddPasskey {
        name: String,
        password: String,
    },
    ChangeSecond {
        change: Change,
        password: String,
    },
    /// Has a code sent to a new mail address of the account.
    SetMail(String),
    /// The code from that mail.
    ConfirmMail(String),
    /// Copies that vault into a file that the person chooses.
    Backup,
    /// Takes it from such a file.
    Restore,
    /// Keeps it the same as on other computers, through this storage.
    ConnectCloud(String),
    DisconnectCloud,
    SyncNow,
    /// Looks there for the vault of another computer.
    JoinCloud(String),
    /// Stops waiting for the browser, or for the password of what was found.
    LeaveCloud,
    /// With the master password of the vault that was found.
    OpenCloud(String),
    Unlock(String),
    UnlockWithHello,
    /// Whether Windows Hello may open the vault from now on.
    SetHello(bool),
    /// Where people make the PIN that Windows Hello needs.
    PinSettings,
    /// Whether Windows offers this app as a place for passkeys.
    OfferPasskeys(bool),
    /// Where people allow that.
    PasskeySettings,
    /// Windows asks for a passkey.
    #[cfg_attr(not(windows), allow(dead_code))]
    Passkey(PasskeyQuestion),
    /// The one to use, and the master password if that was asked for.
    UsePasskey {
        id: String,
        password: String,
    },
    /// From the window, or from Windows with the number of its question.
    RefusePasskey(Option<u128>),
    Lock,
    Logout,
    LockAfter(u32),
    /// Someone is there.
    Touch,
    /// Once a second.
    Tick,
    Refresh,
    Search(String),
    /// To the next item in the list, or the one before.
    Step(i32),
    Select(String),
    Copy(String),
    Reveal(String),
    /// Opens the form, for the chosen item or a new one.
    Edit {
        new: bool,
    },
    Generate,
    /// Makes a password that can be pasted right away.
    NewPassword,
    Save(Draft),
    Delete,
    Share {
        agent: String,
        how: Sharing,
        browser: bool,
    },
    AddAgent(String),
    RemoveAgent(String),
    /// By the id of an AI on this computer.
    Connect(String),
    Disconnect(String),
    /// Looks for AIs again.
    FindApps,
    Answer {
        request: String,
        reply: String,
        /// Not needed for a no. Empty to use Windows Hello instead.
        password: String,
    },
    Stop {
        agent: String,
        item: String,
    },
    CopyText(String),
    /// Shows a code for a new browser. Whoever has it gets every password, so
    /// it needs the master password.
    PairBrowser(String),
    ForgetBrowser(String),
    Browser(Question),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    No,
    Ask,
    Auto,
}

/// What the window has to show.
#[derive(Debug)]
pub enum Update {
    All(Box<View>),
    Code(Code),
    Form(Draft),
    Password(String),
    /// Shown once and stored nowhere.
    Recovery(String),
    Ticket {
        agent: String,
        ticket: String,
    },
    /// The code for a new browser. Empty when it was used.
    Pairing(String),
    /// A new secret for an authenticator app, and its QR code.
    Totp {
        secret: String,
        qr: Vec<Vec<bool>>,
    },
    /// Shown once, like the recovery code.
    BackupCodes(Vec<String>),
    /// A mail with a code is on its way.
    Mailed,
    /// Brings the window up.
    Front,
    /// Brings it up for a question about a passkey.
    Asked,
    /// That question is answered, so people can go back to where they were.
    Back,
    /// What was asked for is done, so its form can close.
    Done(Text),
    Failed(Text),
}

/// Vietnamese and English.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text(pub String, pub String);

fn text(vi: &str, en: &str) -> Text {
    Text(vi.into(), en.into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    LoggedOut,
    Locked,
    Open,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub stage: Stage,
    /// Empty when the vault is only on this computer.
    pub server: String,
    /// Whether there is a vault on this computer to log in to.
    pub has_here: bool,
    pub account: String,
    /// Not known when the vault is only on this computer.
    pub mail: Option<MailSettings>,
    /// Two-step login, as the server has it.
    pub second: Option<SecondRows>,
    /// A login waits for its second step, which can be done in these ways.
    pub login: Option<SecondView>,
    /// The browser is open and asks for a passkey.
    pub in_browser: bool,
    pub lock_after: u32,
    /// Where the vault can be kept in sync.
    pub clouds: Vec<CloudRow>,
    /// The browser is open for signing in there.
    pub signing_in: bool,
    /// Where a vault was found that waits for its password.
    pub found: String,
    pub total: usize,
    pub items: Vec<Row>,
    /// Where the chosen one is among them.
    pub at: Option<usize>,
    /// What else the search finds: things the app can do.
    pub actions: Vec<(&'static str, Text)>,
    pub detail: Option<Detail>,
    /// The AIs on this computer.
    pub apps: Vec<AppRow>,
    /// The agents that are none of those.
    pub agents: Vec<AgentRow>,
    pub waiting: Vec<WaitingRow>,
    pub plans: Vec<PlanRow>,
    pub browsers: Vec<BrowserRow>,
    pub can_hello: bool,
    /// Windows Hello would work after a PIN is made.
    pub needs_pin: bool,
    /// Windows Hello opens the vault.
    pub hello: bool,
    pub offered: Offered,
    pub passkey: Option<PasskeyView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRow {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub about: String,
    pub has_password: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub row: Row,
    pub fields: Vec<FieldRow>,
    pub shares: Vec<ShareRow>,
    pub passkeys: Vec<String>,
    pub code: Option<Code>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldRow {
    pub key: String,
    pub label: Text,
    /// Empty while a secret is hidden.
    pub value: String,
    pub secret: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Code {
    pub value: String,
    pub seconds: u64,
    pub period: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShareRow {
    pub agent: String,
    pub name: String,
    pub how: Sharing,
    pub browser: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppRow {
    pub id: String,
    pub title: String,
    /// Who it is in the vault, once it is connected.
    pub agent: Option<AgentRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentRow {
    pub id: String,
    pub name: String,
    pub items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaitingRow {
    pub request: String,
    pub agent: String,
    pub items: Vec<String>,
    pub command: String,
    pub purpose: String,
    pub change: bool,
    pub passkey: bool,
    /// For how long, when it asks for a whole piece of work.
    pub plan: Option<Text>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub agent: String,
    pub agent_name: String,
    pub item: String,
    pub item_name: String,
    pub lasts: Text,
    pub changes: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// In minutes. 0 means never.
    lock_after: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { lock_after: 15 }
    }
}

/// What the app changes on this computer.
pub trait Computer {
    fn set(&mut self, text: &str) -> Result<()>;
    /// Only if nothing else was copied since.
    fn clear(&mut self, text: &str);
    /// So that browsers find this program.
    fn tell_browsers(&self, home: &Home) -> Result<()>;
    /// Where the AIs here keep their settings.
    fn folders(&self) -> Result<Folders> {
        Folders::here()
    }

    /// Opens a page in the person's browser.
    fn open_page(&mut self, url: &str) -> Result<()>;
    /// None when this program cannot sign in there.
    fn service(&self, provider: Provider) -> Option<Service> {
        provider.service()
    }
    /// Asks where to save a file. None when the person changed their mind.
    fn file_to_save(&mut self, name: &str) -> Option<PathBuf>;
    fn file_to_open(&mut self) -> Option<PathBuf>;

    /// Whether Windows Hello is set up here.
    fn can_hello(&self) -> bool {
        false
    }
    /// Whether it is only missing because nobody made a PIN.
    fn needs_pin(&self) -> bool {
        false
    }
    fn pin_settings(&self) -> Result<()> {
        Ok(())
    }
    /// Asks for a finger, a face or the PIN, and signs. `new` makes the key.
    fn hello_sign(&mut self, _new: bool, _what: &[u8]) -> Result<Vec<u8>> {
        Err("there is no Windows Hello here".into())
    }

    fn offered(&self) -> Offered {
        Offered::Cannot
    }
    fn offer_passkeys(&mut self, _on: bool) -> Result<()> {
        Err("this Windows cannot use passkeys from other apps".into())
    }
    fn passkey_settings(&self) -> Result<()> {
        Ok(())
    }
    fn list_passkeys(&mut self, _all: &[Listed]) -> Result<()> {
        Ok(())
    }
    /// Whether the person who uses the passkey is here.
    fn verify(&mut self, _place: &Place, _user: &str, _hint: &str) -> Verified {
        Verified::Cannot
    }
}

pub struct Desk {
    home: Home,
    computer: Box<dyn Computer>,
    settings: Settings,
    session: Option<Session>,
    open: Option<Open>,
    copied: Option<(Secret, Instant)>,
    last_use: Instant,
    can_hello: bool,
    needs_pin: bool,
    offered: Offered,
    /// What Windows has in its list now.
    listed: Option<Vec<Listed>>,
    asked: Option<passkeys::Asked>,
    /// The AIs on this computer, and which agent each one is.
    apps: Vec<(App, Option<Uuid>)>,
    cloud: cloud::Cloud,
    second: Second,
}

struct Open {
    vault: Vault,
    entries: Vec<Entry>,
    agents: Vec<Agent>,
    shares: Vec<GivenShare>,
    waiting: Vec<(Uuid, Uuid, Request)>,
    /// Requests known so far, also those that could not be read.
    seen: Vec<Uuid>,
    query: String,
    chosen: Option<Uuid>,
    revealed: Vec<Field>,
    fetched: Instant,
    browsers: Browsers,
    mail: Option<MailSettings>,
    second: Option<SecondSettings>,
}

impl Desk {
    pub fn new(home: Home, computer: Box<dyn Computer>) -> Self {
        let settings = std::fs::read(home.path("app.json"));
        let settings = settings.map(|file| serde_json::from_slice(&file).unwrap_or_default());
        Self {
            session: home.session().ok(),
            home,
            can_hello: computer.can_hello(),
            needs_pin: computer.needs_pin(),
            offered: computer.offered(),
            listed: None,
            asked: None,
            apps: Vec::new(),
            cloud: cloud::Cloud::default(),
            second: Second::default(),
            computer,
            settings: settings.unwrap_or_default(),
            open: None,
            copied: None,
            last_use: Instant::now(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether Windows waits for an answer about a passkey.
    pub fn is_asked(&self) -> bool {
        self.asked.is_some()
    }

    pub fn handle(&mut self, cmd: Cmd) -> Vec<Update> {
        if matches!(cmd, Cmd::Tick) {
            return self.tick();
        }
        if let Cmd::Browser(question) = cmd {
            return self.browser(question);
        }
        self.last_use = Instant::now();
        let quiet = matches!(
            cmd,
            Cmd::Touch | Cmd::Copy(_) | Cmd::CopyText(_) | Cmd::Generate
        );
        let mut updates = match self.run(cmd) {
            Ok(updates) => updates,
            Err(error) => vec![Update::Failed(explain(&*error))],
        };
        self.list_passkeys();
        if !quiet {
            // First, so that what comes after finds the window up to date.
            updates.insert(0, self.view());
        }
        updates
    }

    fn run(&mut self, cmd: Cmd) -> Result<Vec<Update>> {
        match cmd {
            Cmd::Start | Cmd::Touch | Cmd::Tick | Cmd::Browser(_) => {}
            Cmd::Login {
                server,
                name,
                password,
            } => {
                let step =
                    Session::login(&address(&server), name.trim(), &password, &device_name())?;
                return self.log_in(step, &password);
            }
            Cmd::Register {
                server,
                invite,
                name,
                password,
                again,
            } => {
                check_new(&password, &again)?;
                let made = Session::register(
                    &address(&server),
                    invite.trim(),
                    name.trim(),
                    &password,
                    &device_name(),
                )?;
                return Ok(self.start_with(made, &password));
            }
            Cmd::Create { password, again } => {
                check_new(&password, &again)?;
                let made = here::create(&self.home, &password)?;
                return Ok(self.start_with(made, &password));
            }
            Cmd::OpenHere(password) => {
                let session = here::open(&self.home, &password)?;
                self.home.save_session(&session)?;
                self.open(session, &password)?;
                return Ok(self.passkey_unlocked());
            }
            Cmd::Recover {
                code,
                password,
                again,
            } => {
                check_new(&password, &again)?;
                let made = here::recover(&self.home, &code, &password)?;
                return Ok(self.start_with(made, &password));
            }
            Cmd::AskReset { server, name } => {
                Session::ask_reset(&address(&server), name.trim())?;
                return Ok(vec![Update::Mailed]);
            }
            Cmd::Reset {
                server,
                reset,
                code,
                password,
                again,
            } => {
                check_new(&password, &again)?;
                let code = VaultCode::parse(&code).map_err(|_| vault_client::Error::WrongCode)?;
                let (session, code) =
                    Session::recover(&address(&server), &reset, &code, &password, &device_name())?;
                return Ok(match session {
                    Ok(LoginStep::Done(session)) => self.start_with((session, code), &password),
                    Ok(more) => {
                        let mut updates = vec![Update::Recovery(code.to_text().to_string())];
                        updates.extend(self.log_in(more, &password)?);
                        updates
                    }
                    Err(_) => vec![
                        Update::Recovery(code.to_text().to_string()),
                        Update::Failed(text(
                            "Mật khẩu đã đổi, nhưng chưa đăng nhập được. Hãy đăng nhập lại",
                            "The password is changed, but logging in failed. Log in again",
                        )),
                    ],
                });
            }
            Cmd::SendLoginCode => return self.send_login_code(),
            Cmd::FinishLogin(proof) => return self.finish_login(proof),
            Cmd::LoginWithPasskey => self.login_with_passkey()?,
            Cmd::LeaveBrowser => self.leave_browser(),
            Cmd::LeaveLogin => self.leave_login(),
            Cmd::NewTotp => return self.new_totp(),
            Cmd::SetTotp { code, password } => return self.set_totp(code, &password),
            Cmd::AddPasskey { name, password } => return self.add_passkey(&name, &password),
            Cmd::ChangeSecond { change, password } => {
                return self.change_second(change, &password);
            }
            Cmd::SetMail(email) => {
                self.opened()?.vault.set_mail(&email)?;
                return Ok(vec![Update::Mailed]);
            }
            Cmd::ConfirmMail(code) => {
                let open = self.opened()?;
                open.vault.confirm_mail(&code)?;
                open.mail = open.vault.mail().ok();
                let done = Update::Done(text("Đã lưu email", "Mail address saved"));
                return Ok(vec![self.view(), done]);
            }
            Cmd::ConnectCloud(id) => self.connect_cloud(&id)?,
            Cmd::DisconnectCloud => self.disconnect_cloud()?,
            Cmd::SyncNow => self.sync_now(),
            Cmd::JoinCloud(id) => self.join_cloud(&id)?,
            Cmd::LeaveCloud => self.leave_found(),
            Cmd::OpenCloud(password) => {
                self.open_found(&password)?;
                return Ok(self.passkey_unlocked());
            }
            Cmd::Backup => {
                let Some(file) = self.computer.file_to_save("Home Vault.homevault") else {
                    return Ok(Vec::new());
                };
                here::backup(&self.home, &file)?;
                return Ok(vec![Update::Done(text("Đã sao lưu", "Backup saved"))]);
            }
            Cmd::Restore => {
                let Some(file) = self.computer.file_to_open() else {
                    return Ok(Vec::new());
                };
                let done = match here::restore(&self.home, &file)? {
                    None => text("Đã lấy lại kho", "Your vault is back"),
                    Some(kept) => Text(
                        format!("Đã lấy lại kho. Kho cũ nằm ở {}", shown(&kept)),
                        format!("Your vault is back. The old one is in {}", shown(&kept)),
                    ),
                };
                return Ok(vec![Update::Done(done)]);
            }
            Cmd::Unlock(password) => {
                let session = self.session.clone().ok_or("this device is not logged in")?;
                self.open(session, &password)?;
                return Ok(self.passkey_unlocked());
            }
            Cmd::UnlockWithHello => {
                self.unlock_with_hello()?;
                return Ok(self.passkey_unlocked());
            }
            Cmd::SetHello(on) => self.set_hello(on)?,
            Cmd::OfferPasskeys(on) => {
                let done = self.computer.offer_passkeys(on);
                self.offered = self.computer.offered();
                self.listed = None;
                done?;
                if self.offered == Offered::Waiting {
                    self.computer.passkey_settings()?;
                }
            }
            Cmd::PinSettings => self.computer.pin_settings()?,
            Cmd::PasskeySettings => self.computer.passkey_settings()?,
            Cmd::Passkey(question) => return Ok(self.passkey_asked(question)),
            Cmd::UsePasskey { id, password } => return self.use_passkey(id, &password),
            Cmd::RefusePasskey(transaction) => return Ok(self.refuse_passkey(transaction)),
            Cmd::Lock => self.open = None,
            Cmd::Logout => {
                let session = self.session.take().ok_or("this device is not logged in")?;
                self.open = None;
                let told = session.logout();
                self.home.forget_session()?;
                Browsers::forget_all(&self.home);
                self.forget_hello()?;
                if self.offered != Offered::Cannot {
                    self.computer.list_passkeys(&[])?;
                    self.listed = None;
                }
                told.map_err(|_| "logged out here, but the server did not hear it")?;
            }
            Cmd::LockAfter(minutes) => {
                self.settings.lock_after = minutes;
                let settings = serde_json::to_vec(&self.settings)?;
                std::fs::write(self.home.path("app.json"), settings)?;
            }
            Cmd::Refresh => {
                self.find_apps();
                self.opened()?.fetch()?;
            }
            Cmd::FindApps => self.find_apps(),
            Cmd::Connect(id) => {
                let app = App::parse(&id).ok_or("there is no such app")?;
                let (home, folders) = (self.home.clone(), self.computer.folders()?);
                let session = self.session.clone().ok_or("this device is not logged in")?;
                let open = self.opened()?;
                let (server, owner) = (&session.server, &session.name);
                connect::connect(&home, &folders, server, owner, &open.vault, app)?;
                open.fetch()?;
                self.find_apps();
                let title = app.title();
                return Ok(vec![Update::Done(Text(
                    format!("Đã kết nối. Hãy mở lại {title} để dùng"),
                    format!("Connected. Start {title} again to use it"),
                ))]);
            }
            Cmd::Disconnect(id) => {
                let app = App::parse(&id).ok_or("there is no such app")?;
                let (home, folders) = (self.home.clone(), self.computer.folders()?);
                let open = self.opened()?;
                let done = connect::disconnect(&home, &folders, &open.vault, app);
                open.fetch()?;
                self.find_apps();
                done?;
                return Ok(vec![Update::Done(text("Đã ngắt kết nối", "Disconnected"))]);
            }
            Cmd::RemoveAgent(id) => {
                let open = self.opened()?;
                open.vault.remove_agent(id.parse()?)?;
                open.fetch()?;
                return Ok(vec![Update::Done(text("Đã xóa agent", "Agent removed"))]);
            }
            Cmd::Search(query) => {
                let open = self.opened()?;
                open.query = query;
                // Enter works on the first one found, without choosing it.
                if !open.query.trim().is_empty() {
                    let found = open.found();
                    if !found.iter().any(|entry| Some(entry.id) == open.chosen) {
                        open.chosen = found.first().map(|entry| entry.id);
                        open.revealed.clear();
                    }
                }
            }
            Cmd::Step(by) => {
                let open = self.opened()?;
                let found = open.found();
                let at = found.iter().position(|one| Some(one.id) == open.chosen);
                let last = found.len().saturating_sub(1);
                let next = at.map_or(0, |at| at.saturating_add_signed(by as isize).min(last));
                open.chosen = found.get(next).map(|entry| entry.id);
                open.revealed.clear();
            }
            Cmd::Select(id) => {
                let open = self.opened()?;
                open.chosen = id.parse().ok();
                open.revealed.clear();
            }
            Cmd::Copy(key) => {
                let entry = self.opened()?.chosen()?;
                let field = field(&key)?;
                let value = field.of(&entry.item).ok_or("this field is empty")?;
                let value = match field {
                    Field::Totp => Totp::parse(value)?.code(now()).0,
                    _ => value.to_owned(),
                };
                self.copy(value)?;
                return Ok(vec![copied()]);
            }
            Cmd::CopyText(value) => {
                self.copy(value)?;
                return Ok(vec![copied()]);
            }
            Cmd::Reveal(key) => {
                let field = field(&key)?;
                let revealed = &mut self.opened()?.revealed;
                match revealed.iter().position(|one| *one == field) {
                    Some(at) => drop(revealed.remove(at)),
                    None => revealed.push(field),
                }
            }
            Cmd::Edit { new } => {
                let draft = match new {
                    true => Draft {
                        login: true,
                        ..Draft::default()
                    },
                    false => Draft::of(self.opened()?.chosen()?),
                };
                return Ok(vec![Update::Form(draft)]);
            }
            Cmd::Generate => {
                let password = generator::password(&Default::default())?;
                return Ok(vec![Update::Password(password.to_string())]);
            }
            Cmd::NewPassword => {
                let password = generator::password(&Default::default())?;
                self.copy(password.to_string())?;
                return Ok(vec![Update::Done(text(
                    "Đã sao chép một mật khẩu mới",
                    "A new password is copied",
                ))]);
            }
            Cmd::Save(draft) => {
                self.opened()?.save(draft)?;
                return Ok(vec![Update::Done(text("Đã lưu", "Saved"))]);
            }
            Cmd::Delete => {
                let open = self.opened()?;
                open.vault.delete(open.chosen()?)?;
                open.chosen = None;
                open.fetch()?;
                return Ok(vec![Update::Done(text("Đã xóa", "Deleted"))]);
            }
            Cmd::Share {
                agent,
                how,
                browser,
            } => {
                let home = self.home.clone();
                self.opened()?.share(&home, &agent, how, browser)?;
            }
            Cmd::AddAgent(name) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("give the agent a name".into());
                }
                let home = self.home.clone();
                let server = self.session.as_ref().map(|one| one.server.clone());
                let open = self.opened()?;
                let code = open.vault.add_agent(name)?;
                let server = server.ok_or("this device is not logged in")?;
                let (agent, ticket) = approve::set_up_agent(&home, &server, &code)?;
                open.fetch()?;
                return Ok(vec![Update::Ticket {
                    agent,
                    ticket: ticket.to_string(),
                }]);
            }
            Cmd::Answer {
                request,
                reply,
                password,
            } => return self.answer(&request, &reply, &password),
            Cmd::Stop { agent, item } => {
                approve::stop(&self.home, agent.parse()?, Some(item.parse()?))?;
                let done = text("Đã thu hồi quyền", "Taken back");
                return Ok(vec![Update::Done(done)]);
            }
            Cmd::PairBrowser(password) => {
                self.check_password(&password)?;
                self.computer.tell_browsers(&self.home)?;
                let code = self.opened()?.browsers.offer()?;
                return Ok(vec![Update::Pairing(code)]);
            }
            Cmd::ForgetBrowser(id) => {
                let home = self.home.clone();
                let open = self.opened()?;
                open.browsers.forget(&home, &open.vault, &id)?;
            }
        }
        Ok(Vec::new())
    }

    fn find_apps(&mut self) {
        // Without a home folder there is nothing to find.
        let Ok(folders) = self.computer.folders() else {
            return;
        };
        if let Ok(program) = connect::program() {
            folders.repair(&program);
        }
        self.apps = App::ALL
            .into_iter()
            .filter(|app| folders.has(*app))
            .map(|app| (app, folders.agent(&self.home, app)))
            .collect();
    }

    fn check_password(&self, password: &str) -> Result<()> {
        let session = self
            .session
            .as_ref()
            .ok_or("this device is not logged in")?;
        session.unlock(password)?;
        Ok(())
    }

    /// Always answers, because the browser waits for it.
    fn browser(&mut self, question: Question) -> Vec<Update> {
        let mut updates = Vec::new();
        let state = match (&self.session, &self.open) {
            (_, Some(_)) => "open",
            _ => "locked",
        };
        let answer = match (question.asked, &mut self.open) {
            // The extension wears what the app wears.
            (Asked::State, _) => {
                let season = show::is_season(SystemTime::now());
                let (material, _) = show::kept_material(&self.home.path("material"), season);
                json!({ "state": state, "material": material })
            }
            (Asked::Show, _) => {
                updates.push(Update::Front);
                json!({ "state": state })
            }
            (Asked::Sealed(..), None) => json!({ "error": "locked" }),
            (Asked::Sealed(greeting, message), Some(open)) => {
                let (mut in_use, mut changed, mut met) = (false, false, None);
                let (computer, copied) = (&mut self.computer, &mut self.copied);
                let vault = &open.vault;
                let entries = &mut open.entries;
                let answer = open.browsers.answer(&greeting, &message, |call| {
                    if let Call::Hello { browser } = &call {
                        met = Some(browser.clone());
                    }
                    let done = call.run(vault, entries, vault_cli::now())?;
                    (in_use, changed) = (done.in_use, done.changed);
                    if let Some(value) = done.copy {
                        computer.set(&value)?;
                        *copied = Some((value.into(), Instant::now()));
                    }
                    Ok(done.answer)
                });
                if in_use {
                    self.last_use = Instant::now();
                }
                if let Some(name) = met {
                    // When it cannot be saved, the browser has to be paired
                    // again next time.
                    let met = open.browsers.meet(&self.home, vault, &message.id, &name);
                    if met.unwrap_or_default() {
                        changed = true;
                        updates.push(Update::Pairing(String::new()));
                        updates.push(Update::Done(text(
                            "Đã ghép trình duyệt",
                            "The browser is paired",
                        )));
                    }
                }
                if changed {
                    // It was saved. Seeing it can wait for the next try.
                    let _ = open.fetch();
                    updates.insert(0, self.view());
                }
                answer
            }
        };
        // Failing means that the browser went away.
        let _ = question.answer.send(answer);
        updates
    }

    fn open(&mut self, session: Session, password: &str) -> Result<()> {
        let vault = session.unlock(password)?;
        self.open_with(session, vault)
    }

    fn open_with(&mut self, session: Session, vault: Vault) -> Result<()> {
        // Only shown in the settings, so nothing waits for it to work.
        let (mail, second) = match here::is_here(&session.server) {
            true => (None, None),
            false => (vault.mail().ok(), session.second().ok()),
        };
        self.session = Some(session);
        let browsers = Browsers::load(&self.home, &vault);
        let mut open = Open {
            vault,
            entries: Vec::new(),
            agents: Vec::new(),
            shares: Vec::new(),
            waiting: Vec::new(),
            seen: Vec::new(),
            query: String::new(),
            chosen: None,
            revealed: Vec::new(),
            fetched: Instant::now(),
            browsers,
            mail,
            second,
        };
        open.fetch()?;
        open.look_for_requests(&self.home)?;
        self.open = Some(open);
        self.load_cloud();
        self.find_apps();
        Ok(())
    }

    fn opened(&mut self) -> Result<&mut Open> {
        self.open
            .as_mut()
            .ok_or_else(|| "the vault is locked".into())
    }

    fn copy(&mut self, value: String) -> Result<()> {
        self.computer.set(&value)?;
        self.copied = Some((value.into(), Instant::now()));
        Ok(())
    }

    /// A program on this computer could press the button, so a yes needs the
    /// master password or Windows Hello even while the vault is open.
    fn answer(&mut self, request: &str, reply: &str, password: &str) -> Result<Vec<Update>> {
        let id: Uuid = request.parse()?;
        let gone = "the agent is no longer waiting";
        let waiting = self.opened()?.waiting.iter().find(|one| one.0 == id);
        let (_, account, request) = waiting.ok_or(gone)?.clone();
        let reply = Reply::parse(reply, request.plan)?;
        if reply != Reply::No {
            match password.is_empty() && self.has_hello() {
                true => self.check_hello()?,
                false => self.check_password(password)?,
            }
        }
        let home = self.home.clone();
        let open = self.opened()?;
        let agent = open.agents.iter().find(|one| one.account == account);
        let passkey = request.passkey.is_some();
        approve::answer(&home, &open.vault, agent.ok_or(gone)?, id, request, reply)?;
        open.waiting.retain(|one| one.0 != id);
        if passkey {
            open.fetch()?;
        }
        Ok(vec![Update::Done(match reply {
            Reply::No => text("Đã từ chối", "Refused"),
            _ => text("Đã cho phép", "Allowed"),
        })])
    }

    fn tick(&mut self) -> Vec<Update> {
        if let Some((value, _)) = self.copied.take_if(|(_, at)| at.elapsed() > CLIPBOARD) {
            self.computer.clear(value.as_str());
        }
        let limit = Duration::from_secs(u64::from(self.settings.lock_after) * 60);
        if self.open.is_some() && !limit.is_zero() && self.last_use.elapsed() > limit {
            self.open = None;
            return vec![self.view()];
        }
        if self.needs_pin && self.open.is_some() {
            // People make it in another window.
            self.needs_pin = self.computer.needs_pin();
            if !self.needs_pin {
                self.can_hello = self.computer.can_hello();
                return vec![self.view()];
            }
        }
        if self.offered == Offered::Waiting {
            // People allow it in another window.
            self.offered = self.computer.offered();
            if self.offered != Offered::Waiting {
                self.list_passkeys();
                return vec![self.view()];
            }
        }
        let done = self.tick_second().or_else(|| self.tick_cloud());
        if let Some(updates) = done {
            self.list_passkeys();
            return [self.view()].into_iter().chain(updates).collect();
        }
        let Some(open) = &mut self.open else {
            return Vec::new();
        };
        // Trouble with either is no reason to disturb anyone: it is tried again.
        let mut changed = open.look_for_requests(&self.home).unwrap_or_default();
        if open.fetched.elapsed() > FRESH {
            open.fetched = Instant::now();
            changed |= open.fetch().is_ok();
        }
        if changed {
            self.list_passkeys();
            return vec![self.view()];
        }
        let code = open.chosen().ok().and_then(|entry| code(&entry.item));
        code.map(Update::Code).into_iter().collect()
    }

    /// Opens an account that was just made, or has a new recovery code.
    fn start_with(&mut self, made: (Session, VaultCode), password: &str) -> Vec<Update> {
        let (session, code) = made;
        let code = Update::Recovery(code.to_text().to_string());
        // Whatever fails from here on, the code has to be seen.
        let opened = self
            .home
            .save_session(&session)
            .and_then(|()| self.open(session, password));
        let after = match opened {
            Ok(()) => self.passkey_unlocked(),
            Err(error) => vec![Update::Failed(explain(&*error))],
        };
        [code].into_iter().chain(after).collect()
    }

    fn view(&self) -> Update {
        let mut view = View {
            lock_after: self.settings.lock_after,
            can_hello: self.can_hello,
            needs_pin: self.needs_pin,
            hello: self.has_hello(),
            offered: self.offered,
            passkey: self.asked.as_ref().map(passkeys::Asked::view),
            clouds: self.cloud_rows(),
            signing_in: self.signing_in(),
            found: self.found_title().into(),
            login: self.second_view(),
            second: self.second_rows(),
            in_browser: self.in_browser(),
            ..View::default()
        };
        if let Some(session) = &self.session {
            view.stage = Stage::Locked;
            if !here::is_here(&session.server) {
                view.server = session.server.clone();
            }
            view.account = session.name.clone();
        } else {
            // One that cannot be opened is there too, and says so when tried.
            view.has_here = here::exists(&self.home).unwrap_or(true);
        }
        if let Some(open) = &self.open {
            view.stage = Stage::Open;
            view.mail = open.mail.clone();
            open.show(&self.home, &self.apps, &mut view);
            let browsers = open.browsers.paired.iter();
            view.browsers = browsers
                .map(|one| BrowserRow {
                    id: one.id.clone(),
                    name: one.name.clone(),
                })
                .collect();
        }
        Update::All(Box::new(view))
    }
}

/// Without capitals and accents, so that "ngan hang" finds "Ngân hàng".
fn fold(text: &str) -> String {
    const PLAIN: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('d', "đ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
    ];
    // Some systems write an accent as a letter of its own.
    let letters = text.chars().flat_map(char::to_lowercase);
    let letters = letters.filter(|letter| !('\u{300}'..='\u{36f}').contains(letter));
    let plain = |letter| PLAIN.iter().find(|(_, all)| all.contains(letter));
    letters
        .map(|letter| plain(letter).map_or(letter, |(plain, _)| *plain))
        .collect()
}

/// The name of an agent, as people write it. The server keeps account names in
/// small letters, with a dash where there is a space.
fn called(name: &str) -> String {
    const BRANDS: [&str; 7] = [
        "ChatGPT", "DeepSeek", "GitHub", "GPT", "OpenAI", "OpenClaw", "OpenCode",
    ];
    let name = plain(name);
    let words = name.split(['-', '_', ' ']).filter(|word| !word.is_empty());
    let words = words.map(|word| {
        let brand = BRANDS.iter().find(|brand| brand.eq_ignore_ascii_case(word));
        let mut letters = word.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        brand.map_or_else(
            || first.chain(letters).collect(),
            |brand| (*brand).to_owned(),
        )
    });
    let shown: Vec<String> = words.collect();
    match shown.is_empty() {
        true => name,
        false => shown.join(" "),
    }
}

/// The things to do whose name has every word of the search.
fn actions(query: &str) -> Vec<(&'static str, Text)> {
    let words = fold(query);
    let words: Vec<_> = words.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let all = [
        ("add", text("Thêm mục", "Add item")),
        (
            "password",
            text("Tạo mật khẩu và sao chép", "Make a password and copy it"),
        ),
        ("agents", text("Mở Agent", "Open Agents")),
        ("settings", text("Mở Cài đặt", "Open Settings")),
        ("lock", text("Khóa kho", "Lock the vault")),
    ];
    let fits = |(_, name): &(_, Text)| {
        [&name.0, &name.1].into_iter().any(|name| {
            let name = fold(name);
            let starts = |word| name.split_whitespace().any(|one| one.starts_with(word));
            words.iter().all(|word| starts(*word))
        })
    };
    all.into_iter().filter(fits).collect()
}

impl Open {
    fn fetch(&mut self) -> Result<()> {
        let mut entries = self.vault.items()?;
        entries.sort_by_cached_key(|entry| entry.item.name.to_lowercase());
        self.agents = self.vault.agents()?;
        self.shares = self.vault.shares()?;
        self.entries = entries;
        self.fetched = Instant::now();
        Ok(())
    }

    fn chosen(&self) -> Result<&Entry> {
        let entry = self.entries.iter().find(|one| Some(one.id) == self.chosen);
        entry.ok_or_else(|| "choose an item first".into())
    }

    fn save(&mut self, draft: Draft) -> Result<()> {
        self.chosen = Some(draft.save(&self.vault, &mut self.entries)?);
        self.revealed.clear();
        self.fetch()
    }

    fn share(&mut self, home: &Home, agent: &str, how: Sharing, browser: bool) -> Result<()> {
        let account: Uuid = agent.parse()?;
        let at = self.agents.iter().position(|one| one.account == account);
        let at = at.ok_or("the agent is gone")?;
        let usage = match how {
            Sharing::Ask => Use::Ask,
            Sharing::Auto => Use::Auto,
            Sharing::No => {
                self.chosen()?;
                let chosen = self.chosen;
                let entry = self.entries.iter_mut().find(|one| Some(one.id) == chosen);
                let entry = entry.ok_or("the item is gone")?;
                approve::unshare(home, &self.vault, entry, &self.agents[at])?;
                return self.fetch();
            }
        };
        let entry = self.chosen()?;
        // A time limit set with `hv share --for` stays.
        let given = self.given(entry.id, account);
        let expires = given.and_then(|share| share.expires);
        self.vault
            .share(entry, &self.agents[at], usage, browser, expires)?;
        self.fetch()
    }

    fn given(&self, item: Uuid, agent: Uuid) -> Option<&GivenShare> {
        let mut shares = self.shares.iter();
        shares.find(|share| share.item == item && share.to == agent)
    }

    /// Says whether anything changed.
    fn look_for_requests(&mut self, home: &Home) -> Result<bool> {
        let waiting = match wire::ask_running(home, Ask::Waiting)? {
            Some(Answer::Waiting(waiting)) => waiting,
            _ => Vec::new(),
        };
        let mut seen: Vec<_> = waiting.iter().map(|one| one.request).collect();
        seen.sort();
        if seen == self.seen {
            return Ok(false);
        }
        self.seen = seen;
        if waiting
            .iter()
            .any(|one| !self.agents.iter().any(|agent| agent.account == one.agent))
        {
            self.fetch()?;
        }
        // Those that people already see stay where they are.
        self.waiting
            .retain(|known| waiting.iter().any(|one| one.request == known.0));
        for one in waiting {
            // One that cannot be read is not from an agent of this vault.
            let agent = self.agents.iter().find(|known| known.account == one.agent);
            let request = agent.and_then(|agent| {
                self.vault
                    .read_request(agent, one.request, &one.sealed)
                    .ok()
            });
            if let Some(request) = request {
                if self.waiting.iter().all(|known| known.0 != one.request) {
                    self.waiting.push((one.request, one.agent, request));
                }
            }
        }
        Ok(true)
    }

    /// What the search leaves, in the order of the list.
    fn found(&self) -> Vec<&Entry> {
        let words = fold(&self.query);
        let words: Vec<_> = words.split_whitespace().collect();
        let fits = |entry: &&Entry| {
            let text = [entry.item.name.as_str(), about(&entry.item)]
                .into_iter()
                .chain(entry.item.urls.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            let text = fold(&text);
            words.iter().all(|word| text.contains(word))
        };
        self.entries.iter().filter(fits).collect()
    }

    fn show(&self, home: &Home, apps: &[(App, Option<Uuid>)], view: &mut View) {
        let found = self.found();
        view.total = self.entries.len();
        view.at = found.iter().position(|one| Some(one.id) == self.chosen);
        view.items = found.into_iter().map(row).collect();
        view.actions = actions(&self.query);
        view.detail = self.chosen().ok().map(|entry| self.detail(entry));
        let names: HashMap<_, _> = self
            .entries
            .iter()
            .map(|entry| (entry.id, plain(&entry.item.name)))
            .collect();
        let name = |id: &Uuid| names.get(id).cloned().unwrap_or_else(|| "?".into());
        view.agents = self
            .agents
            .iter()
            .map(|agent| AgentRow {
                id: agent.account.to_string(),
                name: called(&agent.name),
                items: self
                    .shares
                    .iter()
                    .filter(|share| share.to == agent.account)
                    .map(|share| name(&share.item))
                    .collect(),
            })
            .collect();
        for (app, account) in apps {
            let account = account.map(|account| account.to_string());
            let at = view
                .agents
                .iter()
                .position(|one| Some(&one.id) == account.as_ref());
            view.apps.push(AppRow {
                id: app.id().into(),
                title: app.title().into(),
                agent: at.map(|at| view.agents.remove(at)),
            });
        }
        let agent = |id: &Uuid| {
            let known = self.agents.iter().find(|agent| agent.account == *id);
            known.map_or_else(|| "?".into(), |agent| called(&agent.name))
        };
        view.waiting = self
            .waiting
            .iter()
            .map(|(id, account, request)| WaitingRow {
                request: id.to_string(),
                agent: agent(account),
                items: request.items.iter().map(name).collect(),
                command: match &request.passkey {
                    Some(passkey) => {
                        format!("{}, {}", plain(&passkey.rp_id), plain(&passkey.user_name))
                    }
                    None if request.plan.is_some() => String::new(),
                    None => plain(&request.command),
                },
                purpose: plain(&request.purpose),
                change: request.change,
                passkey: request.passkey.is_some(),
                plan: request.plan.map(lasting),
            })
            .collect();
        for one in &self.agents {
            for saved in home.plans(one.account) {
                let plan = saved.plan;
                if !plan.holds(now()) {
                    continue;
                }
                let lasts = plan.until.map_or(Lasts::Always, |until| {
                    Lasts::Seconds(until.saturating_sub(now()))
                });
                view.plans.extend(plan.items.iter().map(|item| PlanRow {
                    agent: one.account.to_string(),
                    agent_name: called(&one.name),
                    item: item.to_string(),
                    item_name: name(item),
                    lasts: lasting(lasts),
                    changes: plan.changes,
                }));
            }
        }
    }

    fn detail(&self, entry: &Entry) -> Detail {
        let fields = Field::filled(&entry.item)
            .into_iter()
            .filter(|field| *field != Field::Totp)
            .map(|field| {
                // Notes are long, and people look at them to read them.
                let secret = field.is_secret() && field != Field::Notes;
                let urls = entry.item.urls.join("\n");
                let value = match field {
                    Field::Url => &urls,
                    _ => field.of(&entry.item).unwrap_or_default(),
                };
                FieldRow {
                    key: field.name().into(),
                    label: label(field),
                    value: match secret && !self.revealed.contains(&field) {
                        true => String::new(),
                        false => value.into(),
                    },
                    secret,
                }
            })
            .collect();
        let shares = self.agents.iter().map(|agent| {
            let given = self.given(entry.id, agent.account);
            ShareRow {
                agent: agent.account.to_string(),
                name: called(&agent.name),
                how: match given.map(|share| share.usage) {
                    None => Sharing::No,
                    Some(Use::Ask) => Sharing::Ask,
                    Some(Use::Auto) => Sharing::Auto,
                },
                browser: given.is_some_and(|share| share.browser),
            }
        });
        let passkeys = match &entry.item.kind {
            Kind::Login(login) => login.passkeys.iter().map(|one| plain(&one.rp_id)).collect(),
            _ => Vec::new(),
        };
        Detail {
            row: row(entry),
            fields,
            shares: shares.collect(),
            passkeys,
            code: code(&entry.item),
        }
    }
}

fn copied() -> Update {
    Update::Done(text(
        "Đã sao chép. Tự xóa sau 30 giây",
        "Copied. Cleared in 30 seconds",
    ))
}

fn row(entry: &Entry) -> Row {
    Row {
        id: entry.id.to_string(),
        name: plain(&entry.item.name),
        about: plain(about(&entry.item)),
        has_password: Field::Password.of(&entry.item).is_some(),
    }
}

fn code(item: &Item) -> Option<Code> {
    let totp = Totp::parse(Field::Totp.of(item)?).ok()?;
    let time = now();
    Some(Code {
        value: totp.code(time).0,
        seconds: totp.period() - time % totp.period(),
        period: totp.period(),
    })
}

fn field(key: &str) -> Result<Field> {
    let reference: vault_cli::reference::Reference = format!("hv://x/{key}").parse()?;
    Ok(reference.field)
}

fn label(field: Field) -> Text {
    match field {
        Field::Username => text("Tên đăng nhập", "User name"),
        Field::Password => text("Mật khẩu", "Password"),
        Field::Totp => text("Mã một lần", "One-time code"),
        Field::Url => text("Trang web", "Website"),
        Field::Notes => text("Ghi chú", "Notes"),
        Field::Holder => text("Chủ thẻ", "Cardholder"),
        Field::Number => text("Số thẻ", "Card number"),
        Field::ExpiryMonth => text("Tháng hết hạn", "Expiry month"),
        Field::ExpiryYear => text("Năm hết hạn", "Expiry year"),
        Field::Code => text("Mã bảo mật", "Security code"),
    }
}

fn lasting(lasts: Lasts) -> Text {
    let Lasts::Seconds(seconds) = lasts else {
        return text("tới khi bạn thu hồi", "until you take it back");
    };
    let (count, vi, en) = match seconds / 3600 {
        0 => (seconds.div_ceil(60), "phút", "minutes"),
        hours @ 1..48 => (hours, "giờ", "hours"),
        hours => (hours / 24, "ngày", "days"),
    };
    Text(format!("{count} {vi}"), format!("{count} {en}"))
}

/// People type a name, not an address.
fn check_new(password: &str, again: &str) -> Result<()> {
    if password.chars().count() < SHORTEST_PASSWORD {
        return Err("use at least 12 characters. A few random words work well".into());
    }
    if password != again {
        return Err("the two passwords are different".into());
    }
    Ok(())
}

fn address(server: &str) -> String {
    let server = server.trim().trim_end_matches('/');
    match server.contains("://") {
        true => server.into(),
        false => format!("https://{server}"),
    }
}

/// The parts below speak English only. These are the messages that people
/// are likely to see.
fn explain(error: &(dyn std::error::Error + 'static)) -> Text {
    let en = error.to_string();
    let known = [
        ("the master password is wrong", "Mật khẩu chính không đúng"),
        ("the server cannot be reached", "Không kết nối được máy chủ"),
        (
            "use at least 12 characters",
            "Dùng ít nhất 12 ký tự. Vài từ ngẫu nhiên là tốt",
        ),
        (
            "the two passwords are different",
            "Hai mật khẩu không giống nhau",
        ),
        (
            "logged out here, but",
            "Đã đăng xuất ở đây, nhưng máy chủ chưa nhận được",
        ),
        ("the vault is locked", "Kho đang khóa"),
        (
            "the cloud storage cannot be reached",
            "Không kết nối được, sẽ tự thử lại",
        ),
        (
            "the cloud storage refused",
            "Dịch vụ từ chối, sẽ tự thử lại",
        ),
        (
            "the sign-in to the cloud storage has ended",
            "Phiên đăng nhập đã hết. Hãy kết nối lại",
        ),
        ("the cloud storage is full", "Hết dung lượng lưu trữ"),
        (
            "was not allowed to use the cloud storage",
            "Bạn chưa cho phép Home Vault dùng thư mục riêng của nó",
        ),
        (
            "another vault is in this cloud storage",
            "Ở đó đã có một kho khác. Hãy dùng tài khoản khác",
        ),
        (
            "there is no vault in this cloud storage",
            "Ở đó chưa có kho nào của Home Vault",
        ),
        (
            "another device has a newer version",
            "Máy khác dùng bản Home Vault mới hơn. Hãy cập nhật app",
        ),
        (
            "the reset code or the recovery code is wrong",
            "Mã đặt lại hoặc mã khôi phục không đúng",
        ),
        ("the recovery code is wrong", "Mã khôi phục không đúng"),
        (
            "not set up to send mail",
            "Máy chủ này chưa bật gửi mail. Hãy xin mã từ người giữ máy chủ",
        ),
        (
            "the code is wrong or was used already",
            "Mã không đúng hoặc đã dùng rồi",
        ),
        (
            "this login took too long",
            "Lần đăng nhập này đã quá lâu. Hãy đăng nhập lại",
        ),
        (
            "a code was sent a moment ago",
            "Mã vừa được gửi. Hãy đợi một phút rồi thử lại",
        ),
        ("add a mail address first", "Hãy thêm email trước"),
        (
            "this passkey cannot be used here",
            "Không dùng được passkey này ở đây",
        ),
        ("too many attempts", "Thử quá nhiều lần. Hãy đợi vài phút"),
        (
            "the code is not valid or has expired",
            "Mã không đúng hoặc đã hết hạn",
        ),
        (
            "not a Home Vault backup",
            "Tệp này không phải bản sao lưu của Home Vault, hoặc đã hỏng",
        ),
        (
            "the backup file cannot be read",
            "Không đọc được tệp sao lưu",
        ),
        (
            "made by a newer version",
            "Tệp này do bản Home Vault mới hơn tạo ra. Hãy cập nhật app",
        ),
        (
            "the backup file exists or cannot be made",
            "Không ghi được vào nơi này. Hãy chọn thư mục khác",
        ),
        (
            "the vault on this computer cannot be opened",
            "Không mở được kho trên máy này",
        ),
        (
            "there is a vault on this computer already",
            "Máy này đã có kho rồi",
        ),
        (
            "cannot change",
            "Không sửa được tệp cấu hình của AI này. Tệp vẫn nguyên như cũ",
        ),
        ("is already connected", "AI này đã được kết nối"),
        (
            "this device is not logged in",
            "Thiết bị này chưa đăng nhập",
        ),
        ("give the item a name", "Hãy đặt tên cho mục này"),
        ("give the agent a name", "Hãy đặt tên cho agent"),
        (
            "this is not a one-time code setup",
            "Mã thiết lập 2FA không đúng",
        ),
        ("the agent is no longer waiting", "Agent không còn chờ nữa"),
        (
            "Windows Hello has changed",
            "Windows Hello đã thay đổi. Hãy dùng mật khẩu chính",
        ),
        (
            "Windows Hello was cancelled",
            "Bạn chưa xác nhận bằng Windows Hello",
        ),
        ("the item is gone", "Mục này không còn nữa"),
        (
            "is not a time",
            "Thời gian không đúng. Ví dụ: 30m, 8h, 90d hoặc always",
        ),
    ];
    let vi = known.iter().find(|(part, _)| en.contains(part));
    let vi = vi.map_or(en.as_str(), |(_, vi)| vi).to_owned();
    let mut letters = en.chars();
    let first = letters.next().map(|one| one.to_uppercase().to_string());
    Text(vi, first.unwrap_or_default() + letters.as_str())
}
