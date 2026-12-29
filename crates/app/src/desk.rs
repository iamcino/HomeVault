//! What the app does, apart from showing it. Everything that can take a while
//! happens here, away from the window.

mod away;
mod cloud;
mod exchange;
mod gate;
mod hello;
mod leaks;
pub mod library;
mod logos;
mod newer;
mod passkeys;
mod phones;
mod post;
mod second;
mod stay;
mod town;
mod twice;

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;
use vault_agents::{
    approve::{self, Reply},
    connect::{self, App, Folders},
    device_name, gateway, here,
    home::{shown, Home},
    now,
    tailnet::Tailscale,
    text::plain,
};
use vault_api::{Change, Device, GivenShare, MailSettings, Proof, SecondSettings, Use};
use vault_client::{
    about, second::LoginStep, site::Call, streets, Agent, Contents, Draft, Entry, Field, Lasts,
    Request, Session, Vault,
};
use vault_core::{
    code::Code as VaultCode,
    generator::{self, Options},
    item::{Item, Kind, Secret},
    own::{Hidden, Street, TRASH_KEEPS},
    strength::Strength,
    totp::Totp,
};

use vault_sync::{Provider, Service};

use crate::{
    browser::{Asked, Browsers, Question},
    show,
};

use second::Second;

pub use cloud::CloudRow;
pub use exchange::{ComingView, Step};
pub use gate::{GateState, GateView};
pub use leaks::LeaksView;
pub use logos::{read as read_logo, LogosView, Png};
pub use newer::NewerView;
pub use passkeys::{Listed, Offered, PasskeyQuestion, PasskeyView, Place, Verified};
#[cfg(any(windows, test))]
pub use passkeys::{Refusal, Wish};
pub use post::PostView;
pub use second::{SecondRows, SecondView};
pub use town::{Place as Where, StreetRow as TownStreet, Town};
pub use twice::{Tidy, TwiceView};

type Result<T> = vault_agents::Result<T>;

/// How long a copied secret stays in the clipboard.
const CLIPBOARD: Duration = Duration::from_secs(30);
/// How often changes from other devices are fetched.
const FRESH: Duration = Duration::from_secs(60);
/// With more items the names in the town are hard to read.
const CROWDED: usize = 120;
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
    /// Sets a new master password for someone who knows the old one.
    ChangePassword {
        old: String,
        password: String,
        again: String,
    },
    /// Logs out another device of the account.
    LogOutDevice(String),
    /// Makes a code that lets a phone answer agents.
    AddPhone,
    /// Nobody scanned it.
    LeavePhone,
    RemovePhone(String),
    /// Has a code sent to a new mail address of the account.
    SetMail(String),
    /// The code from that mail.
    ConfirmMail(String),
    /// Copies that vault into a file that the person chooses.
    Backup,
    /// Takes it from such a file.
    Restore,
    /// Looks into a file of another app.
    ReadFile,
    /// Adds what was found there.
    Bring,
    LeaveFile {
        delete: bool,
    },
    /// Writes a file for other apps. Everyone can read it, so it needs the
    /// master password.
    Export(String),
    /// About items that are there more than once.
    Tidy(Tidy),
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
    /// Whether to look for the passwords in lists of stolen ones.
    CheckLeaks(bool),
    /// Keeps the vault open on this computer until it is locked by hand.
    StayOpen {
        on: bool,
        password: String,
    },
    /// Shows the items in a cabinet instead of the town.
    ShowCabinet(bool),
    /// Goes on beside the clock when the window is closed.
    SetTray(bool),
    /// Starts with the computer.
    SetStart(bool),
    /// Keeps the window out of pictures and videos of the screen.
    HideScreen(bool),
    /// Locks the vault when the person locks the computer.
    LockWithComputer(bool),
    FetchLogos(bool),
    /// Whether to look for a newer version of this app.
    CheckNewer(bool),
    /// Puts the newer version in place, after fetching it if need be. Where the
    /// app cannot do that, shows its page.
    OpenNewer,
    /// Shows that page.
    NewerPage,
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
    /// A line up or down, in groups with so many beside each other.
    Leap(bool, usize),
    /// The items are shown in groups.
    Group(bool),
    Select(String),
    /// Goes to a street, to an agent's houses, or back to the whole town.
    Go(Where),
    AddStreet(String),
    RenameStreet {
        id: String,
        name: String,
    },
    RemoveStreet(String),
    /// Puts an item on a street. Without one it stands apart.
    MoveTo {
        item: String,
        street: String,
    },
    /// Opens the website of the chosen item.
    OpenSite,
    Copy(String),
    Reveal(String),
    /// Opens the form, for the chosen item or a new one.
    Edit {
        new: bool,
    },
    /// Asks for one value, to change it in its place.
    EditValue(String),
    /// A hidden field without a value goes away.
    SetValue {
        key: String,
        value: String,
    },
    AddHidden {
        name: String,
        value: String,
    },
    /// Copies a recovery code and crosses it out, or takes that back.
    UseCode(usize),
    /// Makes a password. With options, they stay for the next one.
    Generate(Option<Options>),
    /// Makes a password that can be pasted right away.
    NewPassword,
    Save(Box<Draft>),
    /// Puts the chosen item in the trash.
    Delete,
    /// Takes one out of the trash.
    Untrash(String),
    DeleteForGood(String),
    Share {
        agent: String,
        how: Sharing,
        browser: bool,
    },
    AddAgent {
        name: String,
        way: Way,
    },
    /// Agents elsewhere get no more files, and those there are go.
    StopPost,
    /// Lets agents elsewhere reach this vault.
    SetGate(bool),
    /// Opens what the person has to do for that.
    GatePage,
    RemoveAgent(String),
    /// Takes everything back that an agent may use.
    TakeAllBack(String),
    TakeBack {
        agent: String,
        item: String,
    },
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

/// Which files a window for choosing one shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    Backup,
    /// Of other apps.
    Passwords,
}

/// Where a new agent runs, and how it gets to the vault from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Here,
    /// Through the server, or without one through Tailscale.
    Elsewhere,
    /// Through files in a folder of the person, such as in Google Drive.
    Folder,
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
    Form(Box<Draft>),
    /// Like `Done`, but what is being typed stays.
    Said(Text),
    /// What a value is now, for changing it.
    Value(String, String),
    Password(String),
    /// Shown once and stored nowhere.
    Recovery(String),
    Ticket {
        agent: String,
        ticket: String,
    },
    /// The same for an agent elsewhere. It has a setup code for the server, or
    /// without one its ticket. With a file, the code is for that.
    Letter {
        agent: String,
        server: String,
        code: String,
        file: String,
    },
    /// The code for a new browser. Empty when it was used.
    Pairing(String),
    /// A new secret for an authenticator app, and its QR code.
    Totp {
        secret: String,
        qr: Vec<Vec<bool>>,
    },
    /// The code for a phone. Empty when it was used.
    Phone(Vec<Vec<bool>>),
    /// Shown once, like the recovery code.
    BackupCodes(Vec<String>),
    /// A mail with a code is on its way.
    Mailed,
    /// Brings the window up.
    Front,
    /// The app closes, for its installer.
    Leave,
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
    pub devices: Vec<DeviceRow>,
    /// The phones that may answer agents. None where no phone can.
    pub phones: Option<Vec<DeviceRow>>,
    /// The server is out of reach, and what is shown is as old as this.
    pub away: Option<Text>,
    /// Two-step login, as the server has it.
    pub second: Option<SecondRows>,
    /// A login waits for its second step, which can be done in these ways.
    pub login: Option<SecondView>,
    /// The browser is open and asks for a passkey.
    pub in_browser: bool,
    pub lock_after: u32,
    pub leaks: LeaksView,
    pub cabinet: bool,
    pub tray: bool,
    pub stays: Option<bool>,
    /// None where the app cannot do that.
    pub starts: Option<bool>,
    pub hides: Option<bool>,
    pub locks_along: Option<bool>,
    pub logos: LogosView,
    pub newer: NewerView,
    pub coming: ComingView,
    pub twice: TwiceView,
    pub trash: Vec<TrashRow>,
    pub making: Options,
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
    pub grouped: bool,
    /// How long ago it was the same as on the server.
    pub synced: Text,
    /// What else the search finds: things the app can do.
    pub actions: Vec<(&'static str, Text)>,
    pub detail: Option<Detail>,
    pub town: Town,
    /// Every agent, also those of the apps.
    pub guests: Vec<GuestRow>,
    /// What the agent that was chosen may use.
    pub lent: Vec<LentRow>,
    /// The AIs on this computer.
    pub apps: Vec<AppRow>,
    /// The agents that are none of those.
    pub agents: Vec<AgentRow>,
    pub waiting: Vec<WaitingRow>,
    pub plans: Vec<PlanRow>,
    pub gate: GateView,
    pub post: PostView,
    pub browsers: Vec<BrowserRow>,
    pub can_hello: bool,
    /// Windows Hello would work after a PIN is made.
    pub needs_pin: bool,
    /// Windows Hello opens the vault.
    pub hello: bool,
    pub offered: Offered,
    pub passkey: Option<PasskeyView>,
}

/// An item that can still be had back.
#[derive(Clone, Debug, PartialEq)]
pub struct TrashRow {
    pub id: String,
    pub name: String,
    pub left: Text,
}

/// Where the account is logged in.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub about: Text,
    pub current: bool,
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
    pub logo: Option<Png>,
    pub agents: usize,
    pub weak: bool,
    pub leaked: bool,
    /// Another item has the same password.
    pub twin: bool,
    /// The place of its group.
    pub group: usize,
    pub sort: library::Sort,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub row: Row,
    pub house: vault_town::House,
    pub street: String,
    /// The user name, and the password under it. For a card or a note it is
    /// what comes closest.
    pub first: FieldRow,
    pub safe: FieldRow,
    pub fields: Vec<FieldRow>,
    /// The recovery codes. They are empty while they are hidden.
    pub codes: Vec<CodeRow>,
    pub codes_seen: bool,
    /// The passwords from before, each with the day until which it was used.
    pub old: Vec<FieldRow>,
    /// From 0, weak, to 2. None without a password.
    pub strength: Option<i32>,
    /// How often it was seen among stolen ones.
    pub leaked: Option<Text>,
    pub logo: Option<Png>,
    /// Who has the same password.
    pub twins: String,
    pub has_site: bool,
    pub shares: Vec<ShareRow>,
    pub passkeys: Vec<String>,
    pub code: Option<Code>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeRow {
    pub code: String,
    /// On which day.
    pub used: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuestRow {
    pub id: String,
    pub name: String,
    pub count: usize,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LentRow {
    pub item: String,
    pub name: String,
    pub lasts: Text,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldRow {
    pub key: String,
    pub label: Text,
    /// Empty while a secret is hidden.
    pub value: String,
    pub secret: bool,
    pub filled: bool,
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
    /// How long it may use the item, and when it did the last time.
    pub lasts: Text,
    pub last: Text,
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
    /// How they look from the street.
    pub houses: Vec<(String, vault_town::House, Option<Png>)>,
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
    /// Asks others about the passwords, so only when the person wants it.
    check_leaks: bool,
    /// Asks the websites themselves, so only when the person wants it.
    fetch_logos: bool,
    /// Asks GitHub once a day.
    check_newer: bool,
    tray: bool,
    hide_screen: bool,
    /// The vault is locked when the computer is.
    lock_along: bool,
    /// None is what fits the number of items.
    cabinet: Option<bool>,
    /// The vault stays open, whatever `lock_after` says.
    stay: bool,
    /// Agents elsewhere may reach this vault. None until one needs it.
    gate: Option<bool>,
    /// The folder where agents elsewhere find their files.
    parcels: Option<vault_agents::parcels::Parcels>,
    /// How passwords are made.
    making: Options,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lock_after: 15,
            check_leaks: false,
            fetch_logos: false,
            check_newer: true,
            tray: false,
            hide_screen: false,
            lock_along: false,
            cabinet: None,
            stay: false,
            gate: None,
            parcels: None,
            making: Options::default(),
        }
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
    fn file_to_save(&mut self, files: Files, name: &str) -> Option<PathBuf>;
    fn file_to_open(&mut self, files: Files) -> Option<PathBuf>;
    fn folder_to_share(&mut self) -> Option<PathBuf>;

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

    /// Whether the app starts with the computer. None when it cannot.
    fn starts(&self) -> Option<bool> {
        None
    }
    fn set_start(&self, _on: bool) -> Result<()> {
        Err("this computer cannot start the app by itself".into())
    }
    /// Whether the system can close something for this person alone.
    fn can_keep(&self) -> bool {
        false
    }
    fn keep(&self, _what: &[u8]) -> Result<Vec<u8>> {
        Err("this computer cannot keep the vault open".into())
    }
    fn kept(&self, _closed: &[u8]) -> Result<Vec<u8>> {
        Err("this computer cannot keep the vault open".into())
    }
    /// Whether the person has locked the computer. None when nobody can tell.
    fn is_locked(&self) -> Option<bool> {
        None
    }
    /// Whether a window can be kept out of pictures of the screen.
    fn can_hide(&self) -> bool {
        cfg!(windows)
    }

    fn offered(&self) -> Offered {
        Offered::Cannot
    }
    /// Who knows about newer versions.
    fn releases(&self) -> Option<vault_client::newer::Source> {
        Some(vault_client::newer::Source::github())
    }
    /// Where the installer of the next version waits. None when no installer
    /// put this app here.
    fn updates(&self) -> Option<PathBuf> {
        None
    }
    /// Starts it. It closes the app, puts the new one in place and opens it.
    fn update(&mut self, _setup: &Path) -> Result<()> {
        Err("this app was not installed".into())
    }
    fn tailscale(&self) -> Option<Tailscale> {
        Tailscale::find()
    }
    /// Where the gateway for agents elsewhere listens.
    fn gate(&self) -> SocketAddr {
        gateway::LISTEN
    }
    /// Who knows about stolen passwords.
    fn leaks(&self) -> String {
        vault_client::leaks::SERVICE.into()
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
    newer: newer::Newer,
    gate: gate::Gate,
    post: post::Post,
    home: Home,
    computer: Box<dyn Computer>,
    settings: Settings,
    grouped: bool,
    session: Option<Session>,
    open: Option<Open>,
    copied: Option<(Secret, Instant)>,
    last_use: Instant,
    can_hello: bool,
    /// When it last tried to open the vault without a question.
    woke: Option<Instant>,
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
    trash: Vec<Entry>,
    streets: Vec<Street>,
    uses: town::Uses,
    leaks: leaks::Leaks,
    logos: logos::Logos,
    coming: Option<exchange::Coming>,
    twice: twice::Twice,
    place: Where,
    agents: Vec<Agent>,
    shares: Vec<GivenShare>,
    waiting: Vec<(Uuid, Uuid, Request)>,
    /// Requests known so far, also those that could not be read.
    seen: Vec<Uuid>,
    look: approve::Look,
    phones: phones::Phones,
    away: away::Away,
    query: String,
    chosen: Option<Uuid>,
    revealed: Vec<String>,
    fetched: Instant,
    /// When the server or the file last answered.
    synced: u64,
    /// The items are in the order of their groups.
    grouped: bool,
    browsers: Browsers,
    mail: Option<MailSettings>,
    second: Option<SecondSettings>,
    /// Empty when the vault is only on this computer.
    devices: Vec<Device>,
}

impl Desk {
    pub fn new(home: Home, computer: Box<dyn Computer>) -> Self {
        let settings = std::fs::read(home.path("app.json"));
        let settings = settings.map(|file| serde_json::from_slice(&file).unwrap_or_default());
        let grouped = show::kept_material(&home.path("material"), 0).0 == library::CLASSIC;
        Self {
            newer: newer::Newer::load(&home),
            gate: gate::Gate::default(),
            post: post::Post::default(),
            session: home.session().ok(),
            home,
            can_hello: computer.can_hello(),
            woke: None,
            needs_pin: computer.needs_pin(),
            offered: computer.offered(),
            listed: None,
            asked: None,
            apps: Vec::new(),
            cloud: cloud::Cloud::default(),
            second: Second::default(),
            computer,
            settings: settings.unwrap_or_default(),
            grouped,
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
            Cmd::Touch | Cmd::CopyText(_) | Cmd::Generate(None) | Cmd::EditValue(_)
        );
        let mut updates = match self.run(cmd) {
            Ok(updates) => updates,
            Err(error) => vec![Update::Failed(explain(&*error))],
        };
        self.list_passkeys();
        if !quiet {
            self.deliver();
            // First, so that what comes after finds the window up to date.
            updates.insert(0, self.view());
        }
        updates
    }

    fn run(&mut self, cmd: Cmd) -> Result<Vec<Update>> {
        match cmd {
            Cmd::Start => {
                self.open_gate();
                self.open_by_itself();
            }
            Cmd::Touch | Cmd::Tick | Cmd::Browser(_) => {}
            Cmd::Login {
                server,
                name,
                password,
            } => {
                let step = Session::login(
                    &address(&server),
                    name.trim(),
                    &password,
                    &device_name("Home Vault"),
                )?;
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
                    &device_name("Home Vault"),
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
                let (session, code) = Session::recover(
                    &address(&server),
                    &reset,
                    &code,
                    &password,
                    &device_name("Home Vault"),
                )?;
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
            Cmd::ChangePassword {
                old,
                password,
                again,
            } => {
                check_new(&password, &again)?;
                let here = self.opened()?.devices.is_empty();
                let session = self.session.as_mut();
                let session = session.ok_or("this device is not logged in")?;
                session.change_password(&old, &password)?;
                self.home.save_session(session)?;
                let devices = devices(session);
                self.opened()?.devices = devices;
                let done = match here {
                    true => text("Đã đổi mật khẩu chính", "Master password changed"),
                    false => text(
                        "Đã đổi mật khẩu chính. Các thiết bị khác cần đăng nhập lại",
                        "Master password changed. Other devices have to log in again",
                    ),
                };
                return Ok(vec![self.view(), Update::Done(done)]);
            }
            Cmd::LogOutDevice(id) => {
                let session = self.session.as_ref();
                let session = session.ok_or("this device is not logged in")?;
                session.remove_device(id.parse()?)?;
                let devices = devices(session);
                self.opened()?.devices = devices;
                let done = text("Đã đăng xuất thiết bị đó", "That device is logged out");
                return Ok(vec![self.view(), Update::Said(done)]);
            }
            Cmd::AddPhone => {
                let open = self.opened()?;
                let qr = open.phones.add(&open.vault, &open.agents)?;
                return Ok(vec![Update::Phone(qr)]);
            }
            Cmd::LeavePhone => {
                let open = self.opened()?;
                open.phones.leave(&open.vault);
                return Ok(Vec::new());
            }
            Cmd::RemovePhone(id) => {
                let open = self.opened()?;
                open.phones.remove(&open.vault, id.parse()?)?;
                let done = text(
                    "Điện thoại đó không trả lời được nữa",
                    "That phone can answer no more",
                );
                return Ok(vec![self.view(), Update::Said(done)]);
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
                let Some(file) = self
                    .computer
                    .file_to_save(Files::Backup, "Home Vault.homevault")
                else {
                    return Ok(Vec::new());
                };
                here::backup(&self.home, &file)?;
                return Ok(vec![Update::Done(text("Đã sao lưu", "Backup saved"))]);
            }
            Cmd::Restore => {
                let Some(file) = self.computer.file_to_open(Files::Backup) else {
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
            Cmd::ReadFile => self.read_file()?,
            Cmd::Bring => self.bring()?,
            Cmd::LeaveFile { delete } => return self.leave_file(delete),
            Cmd::Export(password) => return self.export(&password),
            Cmd::Tidy(what) => return self.tidy(what),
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
            Cmd::Lock => {
                self.open = None;
                self.forget_open()?;
            }
            Cmd::Logout => {
                let session = self.session.take().ok_or("this device is not logged in")?;
                self.open = None;
                let told = session.logout();
                self.home.forget_session()?;
                Browsers::forget_all(&self.home);
                town::Uses::forget(&self.home);
                leaks::Leaks::forget(&self.home);
                logos::Logos::forget(&self.home);
                away::Away::forget(&self.home);
                twice::Twice::forget(&self.home);
                // The next person is asked again.
                self.settings.check_leaks = false;
                self.settings.stay = false;
                self.forget_gate();
                // The files go too, if they can.
                let _ = self.stop_post();
                self.settings.parcels = None;
                self.forget_open()?;
                self.settings.fetch_logos = false;
                self.save_settings()?;
                self.forget_hello()?;
                if self.offered != Offered::Cannot {
                    self.computer.list_passkeys(&[])?;
                    self.listed = None;
                }
                told.map_err(|_| "logged out here, but the server did not hear it")?;
            }
            Cmd::LockAfter(minutes) => {
                self.settings.lock_after = minutes;
                self.save_settings()?;
            }
            Cmd::CheckLeaks(on) => self.check_leaks(on)?,
            Cmd::StayOpen { on, password } => {
                self.set_stay(on, &password)?;
                let done = match on {
                    true => text("Kho sẽ luôn mở trên máy này", "The vault stays open here"),
                    false => text(
                        "Kho lại tự khóa như trước",
                        "The vault locks by itself again",
                    ),
                };
                return Ok(vec![self.view(), Update::Done(done)]);
            }
            Cmd::ShowCabinet(on) => {
                self.settings.cabinet = Some(on);
                self.save_settings()?;
            }
            Cmd::SetTray(on) => {
                // Without it nobody would see that the app has started.
                if !on && self.computer.starts() == Some(true) {
                    self.computer.set_start(false)?;
                }
                self.settings.tray = on;
                self.save_settings()?;
            }
            Cmd::SetStart(on) => {
                self.computer.set_start(on)?;
                self.settings.tray |= on;
                self.save_settings()?;
            }
            Cmd::HideScreen(on) => {
                self.settings.hide_screen = on;
                self.save_settings()?;
            }
            Cmd::LockWithComputer(on) => {
                self.settings.lock_along = on;
                self.save_settings()?;
            }
            Cmd::FetchLogos(on) => self.fetch_logos(on)?,
            Cmd::CheckNewer(on) => self.check_newer(on)?,
            Cmd::NewerPage => self.newer_page()?,
            Cmd::OpenNewer => {
                if self.open_newer()? {
                    return Ok(vec![Update::Leave]);
                }
            }
            Cmd::Refresh => {
                self.find_apps();
                self.opened()?.fetch()?;
                if let (Some(open), Some(session)) = (&mut self.open, &self.session) {
                    open.devices = devices(session);
                }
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
            Cmd::Leap(down, columns) => self.opened()?.leap(down, columns),
            Cmd::Group(on) => {
                self.grouped = on;
                if let Some(open) = &mut self.open {
                    open.grouped = on;
                }
            }
            Cmd::Select(id) => {
                let open = self.opened()?;
                open.chosen = id.parse().ok();
                open.revealed.clear();
            }
            Cmd::Go(place) => {
                let open = self.opened()?;
                open.place = place;
                open.query.clear();
                open.chosen = None;
                open.revealed.clear();
            }
            Cmd::AddStreet(name) => {
                let open = self.opened()?;
                let street = Street {
                    id: Uuid::new_v4(),
                    name: street_name(&name)?,
                    style: vault_town::plan::next_style(open.streets.iter().map(|one| one.style)),
                };
                let place = Where::Street(Some(street.id));
                open.change_streets(|streets| streets.push(street))?;
                if !open.grouped {
                    open.place = place;
                }
            }
            Cmd::RenameStreet { id, name } => {
                let (id, name): (Uuid, _) = (id.parse()?, street_name(&name)?);
                self.opened()?.change_streets(|streets| {
                    let street = streets.iter_mut().find(|one| one.id == id);
                    if let Some(street) = street {
                        street.name = name;
                    }
                })?;
            }
            Cmd::RemoveStreet(id) => {
                let id: Uuid = id.parse()?;
                let open = self.opened()?;
                // Its houses then are on no street, wherever they say they are.
                open.change_streets(|streets| streets.retain(|one| one.id != id))?;
                open.place = Where::Everywhere;
                return Ok(vec![Update::Done(text("Đã xóa phố", "Street removed"))]);
            }
            Cmd::MoveTo { item, street } => {
                let (item, street): (Uuid, _) = (item.parse()?, street.parse().ok());
                let open = self.opened()?;
                let entry = open.entries.iter_mut().find(|one| one.id == item);
                streets::put(&open.vault, entry.ok_or("the item is gone")?, street)?;
                open.fetch()?;
            }
            Cmd::OpenSite => {
                let entry = self.opened()?.chosen()?;
                let id = entry.id;
                let site = site(&entry.item).ok_or("this item has no website")?;
                self.computer.open_page(&site)?;
                self.used(id);
            }
            Cmd::Copy(key) => {
                let entry = self.opened()?.chosen()?;
                let id = entry.id;
                let value = match key.as_str() {
                    "totp" => code(&entry.item).map(|code| code.value),
                    _ => value(&entry.item, &key),
                };
                self.copy(value.ok_or("this field is empty")?)?;
                self.used(id);
                return Ok(vec![copied()]);
            }
            Cmd::CopyText(value) => {
                self.copy(value)?;
                return Ok(vec![copied()]);
            }
            Cmd::Reveal(key) => {
                let revealed = &mut self.opened()?.revealed;
                match revealed.iter().position(|one| *one == key) {
                    Some(at) => drop(revealed.remove(at)),
                    None => revealed.push(key),
                }
            }
            Cmd::EditValue(key) => {
                let entry = self.opened()?.chosen()?;
                let value = match key.as_str() {
                    "name" => Some(entry.item.name.clone()),
                    _ => value(&entry.item, &key),
                };
                return Ok(vec![Update::Value(key, value.unwrap_or_default())]);
            }
            Cmd::SetValue { key, value } => {
                self.opened()?
                    .change(|item| set_value(item, &key, &value))?;
                return Ok(vec![Update::Done(text("Đã lưu", "Saved"))]);
            }
            Cmd::AddHidden { name, value } => {
                if name.trim().is_empty() {
                    return Err("give the hidden field a name".into());
                }
                self.opened()?.change(|item| {
                    item.own.hidden.push(Hidden {
                        name: name.trim().into(),
                        value: value.into(),
                    });
                    Ok(())
                })?;
                return Ok(vec![Update::Done(text("Đã lưu", "Saved"))]);
            }
            Cmd::UseCode(at) => {
                let entry = self.opened()?.chosen()?;
                let (id, one) = (entry.id, entry.item.own.codes.get(at).cloned());
                let one = one.ok_or("the item is gone")?;
                let used = match one.used {
                    Some(_) => None,
                    None => Some(now()),
                };
                if used.is_some() {
                    self.copy(one.code.as_str().into())?;
                    self.used(id);
                }
                self.opened()?.change(|item| {
                    if let Some(one) = item.own.codes.get_mut(at) {
                        one.used = used;
                    }
                    Ok(())
                })?;
                return Ok(vec![Update::Said(match used {
                    Some(_) => text("Đã sao chép và gạch mã này", "Copied, and crossed out"),
                    None => text("Đã bỏ gạch", "Not crossed out any more"),
                })]);
            }
            Cmd::Edit { new } => {
                let draft = match new {
                    true => Draft {
                        login: true,
                        ..Draft::default()
                    },
                    false => Draft::of(self.opened()?.chosen()?),
                };
                return Ok(vec![Update::Form(Box::new(draft))]);
            }
            Cmd::Generate(options) => {
                if let Some(options) = options {
                    self.settings.making = options;
                    self.save_settings()?;
                }
                let password = generator::password(&self.settings.making)?;
                return Ok(vec![Update::Password(password.to_string())]);
            }
            Cmd::NewPassword => {
                let password = generator::password(&self.settings.making)?;
                self.copy(password.to_string())?;
                return Ok(vec![Update::Done(text(
                    "Đã sao chép một mật khẩu mới",
                    "A new password is copied",
                ))]);
            }
            Cmd::Save(draft) => {
                let is_new = draft.id.is_empty();
                let open = self.opened()?;
                open.save(*draft)?;
                let chosen = open.chosen.filter(|_| is_new);
                // It is built where the person looks.
                if let (Some(id), Where::Street(Some(street))) = (chosen, open.place) {
                    let entry = open.entries.iter_mut().find(|one| one.id == id);
                    streets::put(&open.vault, entry.ok_or("the item is gone")?, Some(street))?;
                    open.fetch()?;
                }
                if let Some(id) = chosen {
                    self.used(id);
                }
                return Ok(vec![Update::Done(text("Đã lưu", "Saved"))]);
            }
            Cmd::Delete => {
                let open = self.opened()?;
                open.vault.trash(open.chosen()?)?;
                open.chosen = None;
                open.fetch()?;
                return Ok(vec![Update::Done(text(
                    "Đã bỏ vào thùng rác, giữ 30 ngày",
                    "In the trash for 30 days",
                ))]);
            }
            Cmd::Untrash(id) => {
                let open = self.opened()?;
                let entry = open.trash.iter_mut().find(|one| one.id.to_string() == id);
                open.vault.restore(entry.ok_or("the item is gone")?)?;
                open.fetch()?;
                return Ok(vec![Update::Done(text("Đã khôi phục", "It is back"))]);
            }
            Cmd::DeleteForGood(id) => {
                let open = self.opened()?;
                let entry = open.trash.iter().find(|one| one.id.to_string() == id);
                open.vault.delete(entry.ok_or("the item is gone")?)?;
                open.fetch()?;
                return Ok(vec![Update::Done(text(
                    "Đã xóa vĩnh viễn",
                    "Deleted for good",
                ))]);
            }
            Cmd::Share {
                agent,
                how,
                browser,
            } => {
                let home = self.home.clone();
                self.opened()?.share(&home, &agent, how, browser)?;
            }
            Cmd::StopPost => self.stop_post()?,
            Cmd::AddAgent { name, way } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("give the agent a name".into());
                }
                if way == Way::Folder {
                    return Ok(self.add_by_post(name)?.into_iter().collect());
                }
                let elsewhere = way == Way::Elsewhere;
                let home = self.home.clone();
                let server = self.session.as_ref().map(|one| one.server.clone());
                let open = self.opened()?;
                let code = open.vault.add_agent(name)?;
                let server = server.ok_or("this device is not logged in")?;
                if elsewhere && !here::is_here(&server) {
                    open.fetch()?;
                    return Ok(vec![Update::Letter {
                        agent: called(name),
                        server,
                        code: code.to_text().to_string(),
                        file: String::new(),
                    }]);
                }
                let (agent, ticket) = approve::set_up_agent(&home, &server, &code)?;
                open.fetch()?;
                if elsewhere {
                    self.set_gate(true)?;
                    return Ok(vec![Update::Letter {
                        agent: called(&agent),
                        server: String::new(),
                        code: ticket.to_string(),
                        file: String::new(),
                    }]);
                }
                return Ok(vec![Update::Ticket {
                    agent: called(&agent),
                    ticket: ticket.to_string(),
                }]);
            }
            Cmd::SetGate(on) => self.set_gate(on)?,
            Cmd::GatePage => self.gate_page()?,
            Cmd::TakeBack { agent, item } => {
                let (home, item) = (self.home.clone(), item.parse()?);
                self.opened()?.take_back(&home, &agent, Some(item))?;
                return Ok(vec![Update::Said(text("Đã thu hồi", "Taken back"))]);
            }
            Cmd::TakeAllBack(agent) => {
                let home = self.home.clone();
                self.opened()?.take_back(&home, &agent, None)?;
                return Ok(vec![Update::Said(text("Đã thu hồi hết", "All taken back"))]);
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
                let season = show::season(SystemTime::now());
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
                let making = &self.settings.making;
                let answer = open.browsers.answer(&greeting, &message, |mut call| {
                    if let Call::Hello { browser } = &call {
                        met = Some(browser.clone());
                    }
                    if let Call::Generate { options } = &mut call {
                        *options = making.clone();
                    }
                    let done = call.run(vault, entries, vault_agents::now())?;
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
        self.session = Some(session);
        let browsers = Browsers::load(&self.home, &vault);
        let uses = town::Uses::load(&self.home, &vault);
        let leaks = match self.settings.check_leaks {
            true => leaks::Leaks::load(&self.home, &vault),
            false => leaks::Leaks::default(),
        };
        let logos = match self.settings.fetch_logos {
            true => logos::Logos::load(&self.home, &vault),
            false => logos::Logos::default(),
        };
        let twice = twice::Twice::load(&self.home, &vault);
        let mut open = Open {
            vault,
            streets: Vec::new(),
            uses,
            leaks,
            logos,
            coming: None,
            twice,
            place: Where::Everywhere,
            entries: Vec::new(),
            trash: Vec::new(),
            agents: Vec::new(),
            shares: Vec::new(),
            waiting: Vec::new(),
            seen: Vec::new(),
            look: approve::Look::default(),
            phones: phones::Phones::default(),
            query: String::new(),
            chosen: None,
            revealed: Vec::new(),
            fetched: Instant::now(),
            synced: 0,
            grouped: self.grouped,
            browsers,
            away: away::Away::new(&self.home),
            mail: None,
            second: None,
            devices: Vec::new(),
        };
        match open.fetch() {
            Ok(()) => open.phones = phones::Phones::load(&open.vault, &open.agents),
            Err(_) if open.open_copy() => {}
            Err(error) => return Err(error),
        }
        open.look_for_requests(&self.home)?;
        self.open = Some(open);
        self.ask_about_account();
        self.load_cloud();
        self.find_apps();
        self.stay_again();
        Ok(())
    }

    fn opened(&mut self) -> Result<&mut Open> {
        self.open
            .as_mut()
            .ok_or_else(|| "the vault is locked".into())
    }

    fn save_settings(&self) -> Result<()> {
        let settings = serde_json::to_vec(&self.settings)?;
        Ok(std::fs::write(self.home.path("app.json"), settings)?)
    }

    /// Turns on the lights of a house.
    fn used(&mut self, item: Uuid) {
        if let Some(open) = &mut self.open {
            open.uses.note(&self.home, &open.vault, item);
        }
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
        open.look.answered(id);
        open.waiting.retain(|one| one.0 != id);
        if passkey {
            open.fetch()?;
        }
        Ok(vec![Update::Done(match reply {
            Reply::No => text("Đã từ chối", "Refused"),
            _ => text("Đã cho phép", "Allowed"),
        })])
    }

    /// What the QR code for a phone says.
    #[cfg(test)]
    pub fn phone_address(&self) -> Option<&str> {
        self.open.as_ref()?.phones.address()
    }

    fn tick(&mut self) -> Vec<Update> {
        if let Some((value, _)) = self.copied.take_if(|(_, at)| at.elapsed() > CLIPBOARD) {
            self.computer.clear(value.as_str());
        }
        let limit = Duration::from_secs(u64::from(self.settings.lock_after) * 60);
        let stays = self.stays() == Some(true);
        if stays && self.open_by_itself() {
            return vec![self.view()];
        }
        let unused = !limit.is_zero() && self.last_use.elapsed() > limit;
        let gone = || self.settings.lock_along && self.computer.is_locked() == Some(true);
        if self.open.is_some() && !stays && (unused || gone()) {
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
        let done = self.tick_second().or_else(|| self.tick_coming());
        let done = done.or_else(|| self.tick_cloud());
        if let Some(updates) = done {
            self.list_passkeys();
            return [self.view()].into_iter().chain(updates).collect();
        }
        let news = self.tick_leaks()
            | self.tick_logos()
            | self.tick_newer()
            | self.tick_gate()
            | self.tick_server();
        if let Some(why) = self.newer.bad_news.take() {
            return vec![self.view(), Update::Said(why)];
        }
        let Some(open) = &mut self.open else {
            return match news {
                true => vec![self.view()],
                false => Vec::new(),
            };
        };
        if let Some(name) = open.phones.tick(&open.vault, &open.agents) {
            let done = Text(format!("Đã ghép {name}"), format!("{name} is paired"));
            return vec![self.view(), Update::Phone(Vec::new()), Update::Said(done)];
        }
        // Trouble with it is no reason to disturb anyone: it is tried again.
        let changed = open.look_for_requests(&self.home).unwrap_or_default();
        if changed || news {
            self.deliver();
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
            tray: self.settings.tray,
            making: self.settings.making.clone(),
            stays: self.stays(),
            starts: self.computer.starts(),
            hides: self
                .computer
                .can_hide()
                .then_some(self.settings.hide_screen),
            locks_along: self
                .computer
                .is_locked()
                .is_some()
                .then_some(self.settings.lock_along),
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
            let many = open.entries.len() > CROWDED;
            view.cabinet = self.settings.cabinet.unwrap_or(many);
            view.mail = open.mail.clone();
            view.devices = open.devices.iter().map(device_row).collect();
            view.phones = open.phones.rows();
            view.away = open.away.view();
            open.show(&self.home, &self.apps, &mut view);
            view.newer = self.newer_view();
            view.gate = self.gate_view();
            view.post = self.post_view();
            view.leaks = open.leaks_view(self.settings.check_leaks);
            view.logos = open.logos_view(self.settings.fetch_logos);
            view.coming = open.coming_view();
            view.twice = open.twice_view();
            view.trash = open.trash.iter().map(in_trash).collect();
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
        ("twice", text("Dọn mục trùng", "Tidy up duplicates")),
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
    /// When the last password that was stolen is a new one, the town is whole
    /// again.
    fn leave_empty_place(&mut self) {
        let leaked = |entry: &Entry| self.leaks.times(entry).is_some();
        if self.place == Where::Leaked && !self.entries.iter().any(leaked) {
            self.place = Where::Everywhere;
        }
    }

    fn change_streets(&mut self, change: impl FnOnce(&mut Vec<Street>)) -> Result<()> {
        let mut new = self.streets.clone();
        change(&mut new);
        streets::save(&self.vault, new)?;
        self.fetch()
    }

    /// Changes the chosen item. When that fails, it is as it was.
    fn change(&mut self, change: impl FnOnce(&mut Item) -> Result<()>) -> Result<()> {
        let chosen = self.chosen;
        let entry = self.entries.iter_mut().find(|one| Some(one.id) == chosen);
        let entry = entry.ok_or("choose an item first")?;
        let before = entry.item.clone();
        let done = change(&mut entry.item).and_then(|()| match entry.item == before {
            true => Ok(()),
            false => Ok(self.vault.update(entry)?),
        });
        if done.is_err() {
            entry.item = before;
            return done;
        }
        // They may stand in another order now.
        self.revealed.retain(|key| !key.starts_with(OLD));
        self.fetch()
    }

    /// Takes one item back from an agent, or all of them.
    fn take_back(&mut self, home: &Home, agent: &str, item: Option<Uuid>) -> Result<()> {
        let account: Uuid = agent.parse()?;
        let agent = self.agents.iter().find(|one| one.account == account);
        let agent = agent.ok_or("the agent is gone")?;
        for entry in &mut self.entries {
            let is_given = |share: &GivenShare| share.item == entry.id && share.to == account;
            if item.is_none_or(|item| item == entry.id) && self.shares.iter().any(is_given) {
                approve::unshare(home, &self.vault, entry, agent)?;
            }
        }
        self.fetch()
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
        let waiting = self.look.waiting(home, &self.vault)?;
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
        let mut wanted = self.waiting.iter().flat_map(|(.., request)| &request.items);
        if wanted.any(|id| self.entries.iter().all(|entry| entry.id != *id)) {
            // Shared a moment ago, on another device.
            self.fetch()?;
        }
        Ok(true)
    }

    /// What the search leaves, in the order of the list.
    fn row(&self, entry: &Entry) -> Row {
        let shares = self.shares.iter().filter(|share| share.item == entry.id);
        Row {
            id: entry.id.to_string(),
            name: plain(&entry.item.name),
            about: plain(about(&entry.item)),
            has_password: Field::Password.of(&entry.item).is_some(),
            logo: self.logo(entry),
            agents: shares.count(),
            weak: Self::is_weak(entry),
            leaked: self.leaks.times(entry).is_some(),
            twin: !self.twins(entry).is_empty(),
            group: self.group_of(entry),
            sort: library::sort(&entry.item),
        }
    }

    fn found(&self) -> Vec<&Entry> {
        let mut found = self.matches();
        if self.grouped {
            found.sort_by_key(|entry| self.group_of(entry));
        }
        found
    }

    fn matches(&self) -> Vec<&Entry> {
        let words = fold(&self.query);
        let words: Vec<_> = words.split_whitespace().collect();
        if words.is_empty() {
            let here = |entry: &&Entry| self.is_at(entry);
            return self.entries.iter().filter(here).collect();
        }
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
        view.grouped = self.grouped;
        view.synced = match self.synced {
            0 => Text::default(),
            at => synced(at),
        };
        view.at = found.iter().position(|one| Some(one.id) == self.chosen);
        view.items = found.into_iter().map(|entry| self.row(entry)).collect();
        view.actions = actions(&self.query);
        view.detail = self.chosen().ok().map(|entry| self.detail(home, entry));
        view.town = self.town();
        self.show_guests(home, view);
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
                houses: self
                    .town()
                    .houses
                    .into_iter()
                    .filter(|one| request.items.iter().any(|item| item.to_string() == one.id))
                    .map(|one| (one.name, one.house, one.logo))
                    .collect(),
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

    /// The agents beside the town, and what the chosen one may use.
    fn show_guests(&self, home: &Home, view: &mut View) {
        for agent in &self.agents {
            let on = self.place == Where::Agent(agent.account);
            let shares = self.shares.iter().filter(|share| share.to == agent.account);
            view.guests.push(GuestRow {
                id: agent.account.to_string(),
                name: called(&agent.name),
                count: shares.count(),
                on,
            });
            if !on {
                continue;
            }
            for entry in &self.entries {
                if let Some(share) = self.given(entry.id, agent.account) {
                    view.lent.push(LentRow {
                        item: entry.id.to_string(),
                        name: plain(&entry.item.name),
                        lasts: lasts(home, share),
                    });
                }
            }
        }
    }

    fn field(&self, item: &Item, key: &str, label: Text, secret: bool) -> FieldRow {
        let value = value(item, key);
        let hidden = secret && !self.revealed.iter().any(|one| one == key);
        FieldRow {
            key: key.into(),
            label,
            filled: value.is_some(),
            value: value.filter(|_| !hidden).unwrap_or_default(),
            secret,
        }
    }

    fn detail(&self, home: &Home, entry: &Entry) -> Detail {
        let item = &entry.item;
        let (first, safe, rest): (_, _, &[Field]) = match &item.kind {
            Kind::Card(_) => (
                Field::Holder,
                Some(Field::Number),
                &[
                    Field::ExpiryMonth,
                    Field::ExpiryYear,
                    Field::Code,
                    Field::Url,
                    Field::Notes,
                ],
            ),
            Kind::Login(_) => (
                Field::Username,
                Some(Field::Password),
                &[Field::Url, Field::Notes],
            ),
            _ => (Field::Notes, None, &[Field::Url]),
        };
        let shown = |field: Field| {
            // Notes are long, and people look at them to read them.
            let secret = field.is_secret() && field != Field::Notes;
            self.field(item, field.name(), label(field), secret)
        };
        let hidden = item.own.hidden.iter().enumerate().map(|(at, one)| {
            let name = plain(&one.name);
            let key = format!("{HIDDEN}{at}");
            self.field(item, &key, Text(name.clone(), name), true)
        });
        let logo = self.field(item, LOGO, text("Logo", "Logo"), false);
        let fields = rest.iter().copied().map(shown).chain([logo]).chain(hidden);
        let uses = match self.shares.iter().any(|share| share.item == entry.id) {
            true => home.uses(),
            false => Vec::new(),
        };
        let shares = self.agents.iter().map(|agent| {
            let given = self.given(entry.id, agent.account);
            let mut uses = uses.iter().rev();
            let last = uses.find(|one| one.item == entry.id && one.agent == agent.name);
            ShareRow {
                agent: agent.account.to_string(),
                name: called(&agent.name),
                how: match given.map(|share| share.usage) {
                    None => Sharing::No,
                    Some(Use::Ask) => Sharing::Ask,
                    Some(Use::Auto) => Sharing::Auto,
                },
                browser: given.is_some_and(|share| share.browser),
                lasts: given.map(|share| lasts(home, share)).unwrap_or_default(),
                last: last.map(|one| ago(one.at)).unwrap_or_default(),
            }
        });
        let passkeys = match &item.kind {
            Kind::Login(login) => login.passkeys.iter().map(|one| plain(&one.rp_id)).collect(),
            _ => Vec::new(),
        };
        let codes_seen = self.revealed.iter().any(|one| one == CODES);
        let codes = item.own.codes.iter().map(|one| CodeRow {
            code: match codes_seen {
                true => one.code.as_str().into(),
                false => String::new(),
            },
            used: one.used.map(day),
        });
        let old = item.own.old.iter().enumerate().map(|(at, one)| {
            let until = day(one.until);
            let label = Text(format!("Dùng tới {until}"), format!("Used until {until}"));
            self.field(item, &format!("{OLD}{at}"), label, true)
        });
        let password = Field::Password.of(item);
        let twins = self.twins(entry).into_iter();
        let twins: Vec<_> = twins.map(|one| plain(&one.item.name)).collect();
        let town = self.town();
        let id = entry.id.to_string();
        let house = town.houses.iter().find(|one| one.id == id);
        Detail {
            row: self.row(entry),
            house: house.map(|one| one.house).unwrap_or_default(),
            street: self
                .street_of(entry)
                .map(|one| one.id.to_string())
                .unwrap_or_default(),
            first: shown(first),
            safe: safe.map(shown).unwrap_or_default(),
            fields: fields.collect(),
            codes: codes.collect(),
            codes_seen,
            old: old.collect(),
            strength: password.map(|password| Strength::of(password) as i32),
            leaked: self.leaks.times(entry).map(leaks::counted),
            logo: self.logo(entry),
            twins: twins.join(", "),
            has_site: site(item).is_some(),
            shares: shares.collect(),
            passkeys,
            code: code(item),
        }
    }
}

/// What the parts are called that only the owner has.
const CODES: &str = "codes";
const HIDDEN: &str = "hidden:";
const LOGO: &str = "logo";
const OLD: &str = "old:";

fn value(item: &Item, key: &str) -> Option<String> {
    let value = if key == CODES {
        item.own.codes_text()
    } else if key == LOGO {
        item.own.logo.as_ref()?.link.clone()
    } else if let Some(at) = key.strip_prefix(HIDDEN) {
        let one = item.own.hidden.get(at.parse::<usize>().ok()?)?;
        one.value.as_str().into()
    } else if let Some(at) = key.strip_prefix(OLD) {
        let one = item.own.old.get(at.parse::<usize>().ok()?)?;
        one.password.as_str().into()
    } else {
        match field(key).ok()? {
            Field::Url => item.urls.join("\n"),
            field => field.of(item)?.into(),
        }
    };
    (!value.is_empty()).then_some(value)
}

fn set_value(item: &mut Item, key: &str, value: &str) -> Result<()> {
    if key == CODES {
        item.own.set_codes(value, now());
    } else if key == "old" {
        item.own.old.clear();
    } else if key == LOGO {
        item.own.logo = logos::chosen(value)?;
    } else if key == "name" {
        if value.trim().is_empty() {
            return Err("give the item a name".into());
        }
        item.name = value.trim().into();
    } else if let Some(at) = key.strip_prefix(HIDDEN) {
        let at: usize = at.parse()?;
        if at < item.own.hidden.len() {
            match value.is_empty() {
                true => drop(item.own.hidden.remove(at)),
                false => item.own.hidden[at].value = value.to_owned().into(),
            }
        }
    } else {
        field(key)?.set(item, value)?;
    }
    Ok(())
}

fn street_name(name: &str) -> Result<String> {
    match name.trim() {
        "" => Err("give the street a name".into()),
        name => Ok(name.chars().take(40).collect()),
    }
}

/// The address to open for an item. What is no website is not opened.
fn site(item: &Item) -> Option<String> {
    let url = item.urls.first()?.trim();
    let is_web = |url: &str| url.starts_with("https://") || url.starts_with("http://");
    if url.contains("://") {
        return is_web(url).then(|| url.into());
    }
    let host = url.split(['/', ':']).next().unwrap_or_default();
    if host.is_empty() || !host.contains('.') && host != "localhost" {
        return None;
    }
    // Things at home have no certificate.
    let at_home = host.parse::<std::net::Ipv4Addr>().is_ok()
        || host == "localhost"
        || host.ends_with(".local");
    Some(format!("http{}://{url}", if at_home { "" } else { "s" }))
}

/// How long an agent may use an item, in the words for its row.
fn lasts(home: &Home, share: &GivenShare) -> Text {
    let plans = home.plans(share.to);
    let plan = plans
        .iter()
        .map(|saved| &saved.plan)
        .find(|plan| plan.items.contains(&share.item) && plan.holds(now()));
    let left = |until: u64| lasting(Lasts::Seconds(until.saturating_sub(now())));
    match (plan, share.usage, share.expires) {
        (Some(plan), ..) if plan.until.is_some() => {
            let left = left(plan.until.unwrap_or_default());
            Text(format!("Còn {}", left.0), format!("{} left", left.1))
        }
        (None, Use::Ask, _) => text("Mỗi lần đều hỏi bạn", "Asks you every time"),
        (_, _, Some(until)) => {
            let left = left(until.max(0) as u64);
            Text(format!("Còn {}", left.0), format!("{} left", left.1))
        }
        _ => text("Tới khi bạn thu hồi", "Until you take it back"),
    }
}

/// How long ago something was, in the largest unit that says enough.
fn age(seconds: u64) -> (u64, &'static str, &'static str) {
    match seconds {
        0..3600 => (seconds / 60, "phút", "min"),
        3600..172_800 => (seconds / 3600, "giờ", "h"),
        _ => (seconds / 86_400, "ngày", "days"),
    }
}

fn ago(at: u64) -> Text {
    let (count, vi, en) = age(now().saturating_sub(at));
    match count {
        0 => text("Vừa dùng", "Used just now"),
        _ => Text(
            format!("Dùng {count} {vi} trước"),
            format!("Used {count} {en} ago"),
        ),
    }
}

fn synced(at: u64) -> Text {
    let (count, vi, en) = age(now().saturating_sub(at));
    match count {
        0 => text("Vừa đồng bộ", "Synced just now"),
        _ => Text(
            format!("Đồng bộ {count} {vi} trước"),
            format!("Synced {count} {en} ago"),
        ),
    }
}

/// The day of a time, in the way of the calendar.
fn day(at: u64) -> String {
    let days = at / 86_400 + 719_468;
    let era = days / 146_097;
    let of_era = days % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    format!("{day:02}/{month:02}/{year}")
}

fn copied() -> Update {
    Update::Said(text(
        "Đã sao chép. Tự xóa sau 30 giây",
        "Copied. Cleared in 30 seconds",
    ))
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
    let reference: vault_agents::reference::Reference = format!("hv://x/{key}").parse()?;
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

fn in_trash(entry: &Entry) -> TrashRow {
    let over = entry.item.own.trashed.unwrap_or_default() + TRASH_KEEPS;
    let days = over.saturating_sub(now()).div_ceil(86_400);
    TrashRow {
        id: entry.id.to_string(),
        name: plain(&entry.item.name),
        left: Text(format!("Còn {days} ngày"), format!("Days left: {days}")),
    }
}

/// Only shown in the settings, so nothing waits for it to work.
fn devices(session: &Session) -> Vec<Device> {
    match here::is_here(&session.server) {
        true => Vec::new(),
        false => session.devices().unwrap_or_default(),
    }
}

fn device_row(device: &Device) -> DeviceRow {
    DeviceRow {
        id: device.id.to_string(),
        name: plain(&device.name),
        about: match device.current {
            true => text("Thiết bị này", "This device"),
            false => ago(device.last_seen.max(0) as u64),
        },
        current: device.current,
    }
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
            "there are no passwords in this file",
            "Không đọc được mật khẩu nào trong tệp này",
        ),
        (
            "this file is encrypted",
            "Tệp này đã mã hóa. Hãy xuất lại dạng JSON không mã hóa",
        ),
        (
            "the folder is not there",
            "Không thấy thư mục đó. Mở Google Drive trên máy này, app sẽ tự thử lại",
        ),
        (
            "the folder cannot be written",
            "Không ghi được, app sẽ tự thử lại",
        ),
        ("the file is too large", "Tệp quá lớn"),
        ("the file cannot be read", "Không đọc được tệp"),
        ("the file cannot be saved", "Không lưu được tệp"),
        ("the file cannot be deleted", "Không xóa được tệp"),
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
        ("give the street a name", "Hãy đặt tên cho phố"),
        ("give the hidden field a name", "Hãy đặt tên cho ô ẩn"),
        ("this item has no website", "Mục này chưa có trang web"),
        ("this field is empty", "Ô này đang trống"),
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
        ("this is not a web address", "Đây không phải là link web"),
        ("the site cannot be reached", "Không vào được trang này"),
        (
            "there is no logo that can be shown",
            "Ở đó không có logo nào dùng được",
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
