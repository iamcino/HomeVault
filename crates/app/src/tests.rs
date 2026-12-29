//! The real window against a real server and broker. Only the screen, the
//! clipboard and the program of the agent are not there.

use std::{
    cell::{Cell, RefCell},
    net::SocketAddr,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use data_encoding::{BASE64, BASE64URL_NOPAD};
use i_slint_backend_testing::{ElementHandle, ElementQuery};
use serde_json::{json, Value};
use slint::{
    platform::{Key, WindowEvent},
    ComponentHandle, Model,
};
use uuid::Uuid;
use vault_agents::{
    approve, broker,
    connect::Folders,
    home::Home,
    tailnet::Tailscale,
    wire::{self, Answer, Ask, What},
    Result,
};
use vault_client::newer::Source;
use vault_client::{second::LoginStep, Lasts, Session};
use vault_core::{
    code::{Code, Purpose},
    ctap,
    link::{greeting, Greeting, Link, To},
    passkey::{client_data, Passkey},
    totp::Totp,
};
use vault_server::{
    http::{now, router, App as Server},
    mail::{Letter, Outbox},
    store::Store,
};

use vault_core::leaks::Print;
use vault_sync::{Provider, Service};

use crate::{
    browser::{Asked, Question, Sealed},
    desk::{
        Cmd, Computer, Desk, Files, Listed, Offered, PasskeyQuestion, Place, Refusal, Verified,
        Wish,
    },
    show::{self, *},
};

#[path = "../../sync/src/fake.rs"]
mod fake;

const PASSWORD: &str = "correct horse battery";
const TOTP: &str = "JBSWY3DPEHPK3PXP";

/// What a computer with Windows Hello does.
#[derive(Default)]
struct Fake {
    copied: RefCell<String>,
    /// Stands for the key that Windows keeps. None without Windows Hello.
    key: RefCell<Option<u8>>,
    /// Whether the person shows that they are here.
    here: Cell<bool>,
    /// Nobody made a PIN for Windows Hello yet.
    no_pin: Cell<bool>,
    asked: Cell<u32>,
    listed: RefCell<Vec<Listed>>,
    /// Where the AIs of this computer would be.
    apps: RefCell<PathBuf>,
    /// What the person picks when asked for a file.
    file: RefCell<Option<PathBuf>>,
    cloud: RefCell<Option<Service>>,
    /// Who knows about stolen passwords.
    leaks: RefCell<String>,
    starts: Cell<bool>,
    /// The person has locked the computer.
    locked: Cell<bool>,
    /// Stands for the program of that name.
    tailscale: RefCell<Option<PathBuf>>,
    person: Cell<u8>,
    /// Who knows about newer versions.
    releases: RefCell<Option<Source>>,
    page: RefCell<String>,
    /// Where installers wait, and the one that was started.
    updates: RefCell<Option<PathBuf>>,
    updated: RefCell<Option<PathBuf>>,
    /// On the person's security key.
    passkey: Arc<Mutex<Option<Passkey>>>,
}

struct Copied(Rc<Fake>);

impl Computer for Copied {
    fn can_hello(&self) -> bool {
        !self.0.no_pin.get()
    }
    fn needs_pin(&self) -> bool {
        self.0.no_pin.get()
    }
    fn hello_sign(&mut self, new: bool, what: &[u8]) -> Result<Vec<u8>> {
        self.0.asked.set(self.0.asked.get() + 1);
        if !self.0.here.get() {
            return Err("Windows Hello was cancelled".into());
        }
        if new {
            self.0.key.replace(Some(7));
        }
        let key = self.0.key.borrow().ok_or("no key")?;
        Ok([what, &[key]].concat())
    }
    fn offered(&self) -> Offered {
        Offered::Yes
    }
    fn list_passkeys(&mut self, all: &[Listed]) -> Result<()> {
        self.0.listed.replace(all.into());
        Ok(())
    }
    fn verify(&mut self, _: &Place, _: &str, _: &str) -> Verified {
        self.0.asked.set(self.0.asked.get() + 1);
        match (self.0.key.borrow().is_some(), self.0.here.get()) {
            (false, _) => Verified::Cannot,
            (true, true) => Verified::Yes,
            (true, false) => Verified::No,
        }
    }
    fn set(&mut self, text: &str) -> Result<()> {
        self.0.copied.replace(text.into());
        Ok(())
    }
    fn clear(&mut self, text: &str) {
        let mut copied = self.0.copied.borrow_mut();
        if *copied == text {
            copied.clear();
        }
    }
    fn open_page(&mut self, url: &str) -> Result<()> {
        self.0.page.replace(url.into());
        let page = url.to_owned();
        let key = self.0.passkey.clone();
        thread::spawn(move || match page.contains("/passkey#") {
            true => drop(browser_page(&page, &key)),
            false if page.contains('?') => drop(fake::agree(&page)),
            false => {}
        });
        Ok(())
    }
    fn service(&self, provider: Provider) -> Option<Service> {
        let service = self.0.cloud.borrow().clone();
        service.filter(|service| service.provider == provider)
    }
    fn tailscale(&self) -> Option<Tailscale> {
        self.0.tailscale.borrow().as_deref().map(Tailscale::at)
    }
    fn gate(&self) -> SocketAddr {
        ([127, 0, 0, 1], 0).into()
    }
    fn releases(&self) -> Option<Source> {
        self.0.releases.borrow().clone()
    }
    fn updates(&self) -> Option<PathBuf> {
        self.0.updates.borrow().clone()
    }
    fn update(&mut self, setup: &Path) -> Result<()> {
        self.0.updated.replace(Some(setup.into()));
        Ok(())
    }
    fn starts(&self) -> Option<bool> {
        Some(self.0.starts.get())
    }

    fn set_start(&self, on: bool) -> Result<()> {
        self.0.starts.set(on);
        Ok(())
    }

    fn can_keep(&self) -> bool {
        true
    }

    fn keep(&self, what: &[u8]) -> Result<Vec<u8>> {
        Ok(what.iter().map(|byte| byte ^ self.0.person.get()).collect())
    }

    fn kept(&self, closed: &[u8]) -> Result<Vec<u8>> {
        match self.0.person.get() {
            0x5a => self.keep(closed),
            _ => Err("it is not for this person".into()),
        }
    }

    fn can_hide(&self) -> bool {
        true
    }

    fn is_locked(&self) -> Option<bool> {
        Some(self.0.locked.get())
    }

    fn leaks(&self) -> String {
        self.0.leaks.borrow().clone()
    }
    fn file_to_save(&mut self, _: Files, _: &str) -> Option<PathBuf> {
        self.0.file.borrow().clone()
    }
    fn file_to_open(&mut self, _: Files) -> Option<PathBuf> {
        self.0.file.borrow().clone()
    }
    fn folder_to_share(&mut self) -> Option<PathBuf> {
        self.0.file.borrow().clone()
    }
    fn tell_browsers(&self, _: &Home) -> Result<()> {
        Ok(())
    }
    fn folders(&self) -> Result<Folders> {
        Ok(Folders::at(&self.0.apps.borrow()))
    }
}

struct App {
    ui: AppWindow,
    desk: Desk,
    sent: Rc<RefCell<Vec<Cmd>>>,
    computer: Rc<Fake>,
    home: Home,
    folder: PathBuf,
    server: String,
    invite: String,
    letters: tokio::sync::mpsc::Receiver<(String, Letter)>,
    /// The server, and where it runs. None while it is out of reach.
    behind: Arc<Server>,
    runtime: Option<tokio::runtime::Runtime>,
}

fn serve(server: Arc<Server>, at: SocketAddr) -> (tokio::runtime::Runtime, SocketAddr) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = tokio::net::TcpListener::bind(at);
    let listener = runtime.block_on(listener).unwrap();
    let at = listener.local_addr().unwrap();
    runtime.spawn(async move {
        let service = router(server).into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(listener, service).await
    });
    (runtime, at)
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl App {
    fn new() -> Self {
        cino_ui::render::init().unwrap();
        let store = Store::in_memory().unwrap();
        let invite = store.invite(None, now()).unwrap().code;
        let (mail, letters) = Outbox::new();
        let server = Arc::new(Server {
            store,
            limit: Default::default(),
            mail,
            behind_proxy: false,
            web: &[],
        });
        let (runtime, at) = serve(server.clone(), ([127, 0, 0, 1], 0).into());
        let address = format!("http://{at}");

        let id = Uuid::new_v4().simple().to_string();
        let folder = std::env::temp_dir().join(format!("hv-app-{}", &id[..8]));
        let home = Home::at(folder.clone()).unwrap();
        let broker = home.clone();
        thread::spawn(move || broker::run(broker, false).map_err(|error| error.to_string()));
        while wire::ask_running(&home, Ask::Waiting).unwrap().is_none() {
            thread::sleep(Duration::from_millis(10));
        }

        let ui = AppWindow::new().unwrap();
        ui.global::<Lang>().set_english(true);
        ui.global::<Motion>().set_reduced(true);
        let sent = Rc::new(RefCell::new(vec![Cmd::Start]));
        let queue = sent.clone();
        show::connect(&ui, move |cmd| queue.borrow_mut().push(cmd));
        // For the pictures, in the order of the app's settings.
        let mut season = 4;
        if let Ok(material) = std::env::var("HOME_VAULT_MATERIAL") {
            season = if material.starts_with('5') { 5 } else { 4 };
            std::fs::write(home.path("material"), material).unwrap();
        }
        show::choose_material(&ui, home.path("material"), season);
        ui.show().unwrap();
        let computer: Rc<Fake> = Rc::default();
        computer.apps.replace(folder.join("apps"));
        computer.person.set(0x5a);
        let mut app = Self {
            desk: Desk::new(home.clone(), Box::new(Copied(Rc::clone(&computer)))),
            ui,
            sent,
            computer,
            home,
            folder,
            server: address,
            invite,
            letters,
            behind: server,
            runtime: Some(runtime),
        };
        app.settle();
        app
    }

    fn lose_server(&mut self) {
        self.runtime.take().unwrap().shutdown_background();
        let at = self.server.trim_start_matches("http://").to_owned();
        while std::net::TcpStream::connect(&at).is_ok() {
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn find_server(&mut self) {
        let at = self.server.trim_start_matches("http://").parse().unwrap();
        self.runtime = Some(serve(self.behind.clone(), at).0);
    }

    fn state(&self) -> State<'_> {
        self.ui.global::<State>()
    }

    /// Does what the window asked for, the way the other thread would.
    fn settle(&mut self) {
        loop {
            slint::platform::update_timers_and_animations();
            // Lists make their rows only when they are drawn.
            let (window, none) = (self.ui.window(), Duration::ZERO);
            cino_ui::render::render(window, 1100, 700, 1.0, none).unwrap();
            let sent: Vec<_> = self.sent.borrow_mut().drain(..).collect();
            if sent.is_empty() {
                return;
            }
            for cmd in sent {
                let updates = self.desk.handle(cmd);
                show::update(&self.ui, updates);
            }
        }
    }

    fn all(&self, label: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.ui, label).collect()
    }

    /// The last one, because a dialog comes after what it covers.
    fn button(&self, label: &str) -> ElementHandle {
        let found = self.all(label).into_iter().rev();
        let mut buttons = found.filter(|one| {
            matches!(
                one.accessible_role(),
                Some(
                    i_slint_backend_testing::AccessibleRole::Button
                        | i_slint_backend_testing::AccessibleRole::ListItem
                        | i_slint_backend_testing::AccessibleRole::Tab
                        | i_slint_backend_testing::AccessibleRole::RadioButton
                        | i_slint_backend_testing::AccessibleRole::Switch
                )
            )
        });
        let button = buttons.next();
        button.unwrap_or_else(|| panic!("there is no button {label}"))
    }

    fn click(&mut self, label: &str) {
        let button = self.button(label);
        assert_ne!(button.accessible_enabled(), Some(false), "{label} is off");
        button.invoke_accessible_default_action();
        self.settle();
    }

    /// Opens this sheet of the settings, if it is not open yet.
    fn sheet(&mut self, name: &str) {
        self.look_below();
        if self.button(name).accessible_expanded() != Some(true) {
            self.click(name);
        }
    }

    /// Makes the window so high that nothing has to be scrolled to.
    fn look_below(&self) {
        let window = self.ui.window();
        cino_ui::render::render(window, 1100, 1500, 1.0, Duration::ZERO).unwrap();
    }

    /// For what is further down than the window shows.
    fn click_below(&mut self, label: &str) {
        self.look_below();
        self.click(label);
    }

    /// What a hand does on the keyboard, one key after the other.
    fn keys(&mut self, keys: impl IntoIterator<Item = impl Into<slint::SharedString>>) {
        for text in keys {
            let text = text.into();
            let window = self.ui.window();
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            self.settle();
        }
    }

    /// Like Ctrl+U.
    fn with_ctrl(&mut self, key: &str) {
        let text = slint::SharedString::from(Key::Control);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.keys([key]);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// What a program can read here, an AI that drives the computer reads too.
    fn is_not_read_out(&self, secret: &str) {
        let all = ElementQuery::from_root(&self.ui).find_all();
        assert!(!all.is_empty());
        for one in all {
            let words = [one.accessible_value(), one.accessible_label()];
            assert!(!words.iter().flatten().any(|text| text.contains(secret)));
        }
    }

    fn write(&mut self, label: &str, text: &str) {
        let found = self.all(label).into_iter().rev();
        let mut fields = found.filter(|one| {
            one.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::TextInput)
        });
        let field = fields.next();
        let field = field.unwrap_or_else(|| panic!("there is no field {label}"));
        field.set_accessible_value(text);
        self.settle();
    }

    fn register(&mut self) {
        self.click("Use my own server");
        self.click("Create a new account");
        let (server, invite) = (self.server.clone(), self.invite.clone());
        self.write("Server address", &server);
        self.write("Invite code", &invite);
        self.write("Account name", "cino");
        self.write("Master password", PASSWORD);
        self.write("Master password again", PASSWORD);
        self.click("Create account");
        assert_eq!(self.state().get_error(), "");
        assert_ne!(self.state().get_recovery(), "");
        self.shot("recovery");
        self.is_not_read_out(&self.state().get_recovery());
        self.click("I wrote it down");
        assert_eq!(self.state().get_recovery(), "");
    }

    fn add(&mut self, name: &str, user: &str, password: &str, totp: &str) {
        self.click("Add item");
        self.write("Name", name);
        self.write("User name", user);
        self.write("Password", password);
        self.write("One-time code setup", totp);
        self.write("Website", &format!("https://{}.com", name.to_lowercase()));
        self.shot("form");
        self.click("Save");
        assert_eq!(self.state().get_error(), "");
        assert!(!self.state().get_form_open());
    }

    /// What `hv` does for an agent. It waits for the owner in a thread.
    fn ask(&mut self, ask: Ask) -> thread::JoinHandle<Result<Answer>> {
        let home = self.home.clone();
        let before = self.state().get_waiting().row_count();
        let asked = thread::spawn(move || wire::ask(&home, ask, || {}));
        for _ in 0..500 {
            self.sent.borrow_mut().push(Cmd::Tick);
            self.settle();
            if self.state().get_waiting().row_count() > before {
                return asked;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("the request did not come");
    }

    fn until(&mut self, what: &str, there: impl Fn(&Self) -> bool) {
        for _ in 0..500 {
            self.sent.borrow_mut().push(Cmd::Tick);
            self.settle();
            if there(self) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("{what} did not come");
    }

    /// Pictures of the screens, to look at: set HOME_VAULT_SHOTS to a folder,
    /// and HOME_VAULT_SHOT to the names of a few, with commas.
    fn shot(&self, name: &str) {
        let Some(folder) = std::env::var_os("HOME_VAULT_SHOTS").map(PathBuf::from) else {
            return;
        };
        let few = std::env::var("HOME_VAULT_SHOT").unwrap_or_default();
        if !few.is_empty() && !few.split(',').any(|one| one == name) {
            return;
        }
        // It is about the step before.
        self.state().set_toast_shown(false);
        let mut sizes = vec![(name.to_owned(), 1100, 700)];
        sizes.push((format!("{name}-narrow"), 560, 640));
        if name.ends_with("settings") {
            sizes.push((format!("{name}-whole"), 1100, 1080));
        }
        for (name, width, height) in sizes {
            for variant in cino_ui::render::VARIANTS {
                // A few pictures show each language and each light once.
                let is_twice = !few.is_empty() && variant.dark != variant.english;
                if is_twice || folder.join(variant.file_name(&name)).exists() {
                    continue;
                }
                self.ui.global::<Theme>().set_dark(variant.dark);
                self.ui.global::<Lang>().set_english(variant.english);
                let settle = Duration::from_millis(300);
                let window = self.ui.window();
                let image = cino_ui::render::render(window, width, height, 2.0, settle).unwrap();
                let png = cino_ui::render::encode_png(&image);
                std::fs::write(folder.join(variant.file_name(&name)), png).unwrap();
            }
        }
        self.ui.global::<Theme>().set_dark(false);
        self.ui.global::<Lang>().set_english(true);
        let window = self.ui.window();
        cino_ui::render::render(window, 1100, 700, 1.0, Duration::ZERO).unwrap();
    }
}

fn fill(ticket: &str, item: &str, purpose: &str) -> Ask {
    Ask::Fill {
        ticket: ticket.into(),
        references: vec![format!("hv://{item}/password").parse().unwrap()],
        purpose: purpose.into(),
        command: "gh release create v1.4.0".into(),
        wait: 60,
        what: What::Use,
    }
}

#[test]
fn a_person_keeps_passwords_and_decides_what_agents_do() {
    let mut app = App::new();
    app.shot("start");
    app.click("Use my own server");
    app.shot("login");
    app.write("Master password", "x");
    app.write("Server address", "http://127.0.0.1:1");
    app.click("Log in");
    assert!(app.state().get_error().contains("cannot be reached"));
    assert!(!app.state().get_busy());
    app.click("Back");
    app.register();
    app.shot("empty");

    // Items: kept, found, shown and copied.
    app.add("GitHub", "cino", "s3cret-of-github", TOTP);
    app.add("Cloudflare", "cino@example.com", "other-secret", "");
    app.click("Add item");
    app.click("Save");
    assert_eq!(app.state().get_error(), "Give the item a name");
    assert!(app.state().get_form_open());
    app.click("Generate");
    assert!(app.state().get_draft().password.len() >= 16);
    app.click("Cancel");
    assert_eq!(app.state().get_error(), "");
    app.click("GitHub");
    let password = |app: &App| app.state().get_safe().value.to_string();
    assert_eq!(password(&app), "");
    app.click("Show Password");
    assert_eq!(password(&app), "s3cret-of-github");
    app.click("Copy Password");
    assert_eq!(*app.computer.copied.borrow(), "s3cret-of-github");
    assert_eq!(app.state().get_code().len(), 6);
    app.click("Back to town");
    app.click("Cloudflare");
    app.click("Back to town");
    app.click("GitHub");
    assert_eq!(password(&app), "", "hidden again");

    // An agent, with one item shared.
    app.click("Agent");
    app.shot("no-agents");
    app.click("Add agent");
    app.write("Agent name", "claude");
    app.click("Add");
    let ticket = app.state().get_ticket().to_string();
    assert!(!ticket.is_empty());
    assert_eq!(app.state().get_ticket_agent(), "Claude");
    app.shot("ticket");
    app.click("Done");
    app.click("Passwords");
    app.click("GitHub");
    app.click("Add to this house");
    app.click("Let an agent use it");
    app.click("Ask");
    assert!(app.state().get_shares().row_data(0).unwrap().how == Sharing::Ask);
    app.shot("item");

    // The wrong master password allows nothing.
    let asked = app.ask(fill(&ticket, "GitHub", "Publish the release you asked for"));
    app.click("Agent (1)");
    app.shot("request");
    app.write("Master password to allow it", "not this one");
    app.click("Allow");
    assert_eq!(app.state().get_error(), "The master password is wrong");
    assert!(!asked.is_finished());
    app.write("Master password to allow it", PASSWORD);
    app.click("Allow");
    assert_eq!(app.state().get_error(), "");
    match asked.join().unwrap().unwrap() {
        Answer::Filled(values) => assert_eq!(values[0].value, "s3cret-of-github"),
        _ => panic!("the agent got something else"),
    }
    assert_eq!(app.state().get_plans().row_count(), 0, "it was only once");

    // A no needs no password.
    let asked = app.ask(fill(&ticket, "GitHub", ""));
    // By then the server has told about it too. Once answered it must not
    // come back from there.
    let told = Instant::now();
    while told.elapsed() < Duration::from_secs(6) {
        app.sent.borrow_mut().push(Cmd::Tick);
        app.settle();
        thread::sleep(Duration::from_millis(50));
    }
    app.click("Refuse");
    assert_eq!(
        asked.join().unwrap().err().unwrap().to_string(),
        wire::SAID_NO
    );

    // A whole piece of work, as long as the owner wants, until taken back.
    let asked = app.ask(Ask::Plan {
        ticket: ticket.clone(),
        items: vec!["GitHub".into()],
        lasts: Lasts::Always,
        purpose: "Look after your releases".into(),
        wait: 60,
    });
    app.shot("plan");
    app.write("Master password to allow it", PASSWORD);
    app.click("Allow");
    assert!(matches!(asked.join().unwrap(), Ok(Answer::Planned(None))));
    app.shot("allowed");
    let again = wire::ask(&app.home, fill(&ticket, "GitHub", ""), || panic!("asked"));
    assert!(matches!(again, Ok(Answer::Filled(_))));
    app.click("Take back");
    assert_eq!(app.state().get_plans().row_count(), 0);

    // Locking leaves nothing in the window.
    app.click("Settings");
    app.shot("settings");
    app.click("Passwords");
    app.click("GitHub");
    app.click("Show Password");
    app.sent.borrow_mut().push(Cmd::Lock);
    app.settle();
    assert_eq!(app.state().get_fields().row_count(), 0);
    assert_eq!(app.state().get_items().row_count(), 0);
    app.shot("locked");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    app.click("Cloudflare");
    app.click("Delete item");
    app.shot("delete");
    app.click("Delete");
    assert_eq!(app.state().get_total(), 1);
}

#[test]
fn an_ai_on_this_computer_is_connected_with_one_button() {
    let mut app = App::new();
    let apps = app.folder.join("apps");
    for folder in [".claude", ".codex", ".config/opencode", "config/Claude"] {
        std::fs::create_dir_all(apps.join(folder)).unwrap();
    }
    app.register();
    app.add("GitHub", "cino", "s3cret-of-github", "");
    app.click("Agent");
    assert_eq!(app.state().get_apps().row_count(), 4);
    app.shot("apps");
    let settings = apps.join("config/Claude/claude_desktop_config.json");
    std::fs::write(&settings, "{ broken").unwrap();
    app.click("Connect Claude Desktop");
    assert!(app.state().get_error().contains("Cannot change"));
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{ broken");
    std::fs::remove_file(&settings).unwrap();
    app.click("Connect Claude Desktop");
    assert_eq!(app.state().get_error(), "");
    let row = |app: &App| app.state().get_apps().row_data(1).unwrap();
    assert_eq!(row(&app).agent.name, "Claude Desktop");
    assert_eq!(
        app.state().get_agents().row_count(),
        0,
        "it is not there twice"
    );

    app.click("Passwords");
    app.click("GitHub");
    app.click("Add to this house");
    app.click("Let an agent use it");
    app.click("Ask");
    app.click("Agent");
    assert_eq!(row(&app).agent.items, "GitHub");
    app.shot("connected");
    let text = std::fs::read_to_string(&settings).unwrap();
    let text: Value = serde_json::from_str(&text).unwrap();
    let entry = &text["mcpServers"]["home-vault"];
    let ticket = entry["env"]["HV_AGENT"].as_str().unwrap().to_string();
    let find = Ask::Known { ticket };
    assert!(wire::ask(&app.home, find, || {}).is_ok());

    app.click("Disconnect Claude Desktop");
    app.shot("disconnect");
    app.click("Disconnect");
    assert!(!row(&app).connected);
    assert!(!std::fs::read_to_string(&settings)
        .unwrap()
        .contains("home-vault"));

    // One that was added by hand can be removed as well.
    app.click("Add agent");
    app.write("Agent name", "muse");
    app.click("Add");
    app.click("Done");
    app.click("Remove Muse");
    app.click("Remove");
    assert_eq!(app.state().get_agents().row_count(), 0);
}

/// Without a server, and with this computer off: a file in the person's own
/// Google Drive carries what the agent may use.
#[test]
fn an_agent_gets_its_items_from_a_folder() {
    let mut app = App::new();
    app.click("Use this computer");
    app.write("Master password", PASSWORD);
    app.write("Master password again", PASSWORD);
    app.click("Create vault");
    app.click("I wrote it down");
    app.add("GitHub", "cino", "s3cret-of-github", "");
    let drive = app.folder.join("My Drive");
    std::fs::create_dir(&drive).unwrap();
    app.click("Agent");
    app.click("Add agent");
    app.write("Agent name", "Muse");
    app.click("Elsewhere, such as in the cloud");
    app.shot("add-folder");
    // Whoever chooses no folder has changed nothing.
    app.computer.file.replace(None);
    app.click("Add");
    assert_eq!(app.state().get_agents().row_count(), 0);
    app.computer.file.replace(Some(drive.clone()));
    app.click("Add agent");
    app.write("Agent name", "Muse");
    app.click("Elsewhere, such as in the cloud");
    app.click("Add");
    app.shot("letter-file");
    app.click("Copy the message");
    let words = app.computer.copied.borrow().clone();
    let code = app.state().get_letter_code().to_string();
    assert!(words.contains("Home Vault/Muse.txt") && words.contains(&code));
    app.click("Done");
    app.shot("agents-folder");

    // On the agent's own machine.
    let file = drive.join("Home Vault").join("Muse.txt");
    let read = || std::fs::read_to_string(&file).unwrap();
    let there = Home::at(app.folder.join("there")).unwrap();
    let code = Code::parse(&code).unwrap();
    let (_, ticket) = approve::set_up_from_file(&there, &read(), &code).unwrap();
    let login = there.agent(&Code::parse(&ticket).unwrap()).unwrap();
    assert_eq!(login.check_parcel(&read()).unwrap(), 0);
    let shared = |app: &mut App, how| {
        let id = app.state().get_items().iter().next().unwrap().id;
        app.state().invoke_select(id);
        app.settle();
        let agent = app.state().get_shares().iter().next().unwrap().agent;
        app.state().invoke_share(agent, how, true);
        app.settle();
        login.check_parcel(&read()).unwrap()
    };
    assert_eq!(shared(&mut app, Sharing::Ask), 0);
    assert_eq!(shared(&mut app, Sharing::Auto), 1);
    assert_eq!(shared(&mut app, Sharing::No), 0);

    // The folder goes away, and the person sees it.
    let away = app.folder.join("away");
    std::fs::rename(&drive, &away).unwrap();
    app.state().invoke_share(
        app.state().get_shares().iter().next().unwrap().agent,
        Sharing::Auto,
        true,
    );
    app.settle();
    assert!(app.state().get_post_why().en.contains("is not there"));
    app.shot("folder-gone");
    std::fs::rename(&away, &drive).unwrap();
    app.click("Stop");
    assert!(!file.exists());
    assert_eq!(app.state().get_post_folder(), "");
}

/// The agent runs on a server somewhere, and its owner sits here. Later the
/// owner takes a phone along.
/// Without a server the app itself lets them in, through Tailscale.
#[test]
#[cfg(unix)]
fn an_agent_in_the_cloud_reaches_a_vault_on_this_computer() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = App::new();
    app.click("Use this computer");
    app.write("Master password", PASSWORD);
    app.write("Master password again", PASSWORD);
    app.click("Create vault");
    app.click("I wrote it down");
    app.add("GitHub", "cino", "s3cret-of-github", "");
    app.click("Agent");
    app.click("Add agent");
    app.write("Agent name", "Muse");
    app.click("Elsewhere, such as in the cloud");
    app.click("My Tailscale");
    app.shot("add-elsewhere");
    app.click("Add");
    let state = |app: &App| app.state().get_gate();
    assert!(state(&app) == GateState::Missing);
    app.shot("letter-missing");
    app.click("Get Tailscale");
    assert_eq!(
        *app.computer.page.borrow(),
        "https://tailscale.com/download"
    );

    // The person installs it, and allows HTTPS there.
    let (tailscale, page) = (
        app.folder.join("tailscale"),
        "https://login.tailscale.com/f/1",
    );
    let write = |serve: &str| {
        let status = r#"{"BackendState":"Running","Self":{"DNSName":"pc.cat.ts.net."}}"#;
        let script = format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n'status --json') echo '{status}';;\n\
             'serve status') echo '{{}}';;\n*) {serve};;\nesac\n"
        );
        let new = tailscale.with_extension("new");
        std::fs::write(&new, script).unwrap();
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::rename(new, &tailscale).unwrap();
    };
    write(&format!("echo {page}; sleep 60"));
    app.computer.tailscale.replace(Some(tailscale.clone()));
    app.until("the page", |app| state(app) == GateState::Allow);
    app.click("Allow HTTPS");
    assert_eq!(*app.computer.page.borrow(), page);
    write("true");
    app.until("the address", |app| state(app) == GateState::Open);
    assert_eq!(app.state().get_gate_address(), "https://pc.cat.ts.net");
    app.shot("letter-here");
    app.click("Copy the message");
    let words = app.computer.copied.borrow().clone();
    let token = app.state().get_letter_code().to_string();
    assert!(words.contains("https://pc.cat.ts.net") && !words.contains(&token));
    app.click("Copy the token");
    assert_eq!(*app.computer.copied.borrow(), token);
    app.click("Done");
    assert_eq!(app.state().get_letter_code(), "");
    app.shot("agents-elsewhere");

    // The agent gets in with its token, and nobody else does.
    let at = app.desk.gate_at().unwrap();
    let find = |token: &str| {
        let request = vault_client::connections().post(format!("http://{at}/tool/find"));
        let request = request.header("authorization", format!("Bearer {token}"));
        let mut answer = request.send("{}").ok()?;
        let said = answer.body_mut().read_to_string().unwrap();
        Some((answer.status().as_u16(), said))
    };
    let (status, said) = find(&token).unwrap();
    assert!(status == 200 && said.contains("items"), "{said}");
    assert_eq!(find(&Code::generate().unwrap().to_text()).unwrap().0, 401);

    app.click("Turn off");
    assert!(state(&app) == GateState::Closed);
    app.until("the end", |_| find(&token).is_none());
    app.click("Turn on");
    app.until("the address", |app| state(app) == GateState::Open);
}

#[test]
fn a_person_answers_agents_elsewhere_and_pairs_a_phone() {
    let mut app = App::new();
    // Phones need a domain, not a number.
    app.server = app.server.replace("127.0.0.1", "localhost");
    app.register();
    let session = match Session::login(&app.server, "cino", PASSWORD, "Server").unwrap() {
        LoginStep::Done(session) => session,
        LoginStep::More(_) => panic!("there is no second step"),
    };
    let vault = session.unlock(PASSWORD).unwrap();
    let there = app.folder.join("there");
    let home = Home::at(there).unwrap();
    let broker = home.clone();
    thread::spawn(move || broker::run(broker, false).map_err(|error| error.to_string()));
    while wire::ask_running(&home, Ask::Waiting).unwrap().is_none() {
        thread::sleep(Duration::from_millis(10));
    }
    let code = vault.add_agent("build-bot").unwrap();
    let (_, ticket) = approve::set_up_agent(&home, &app.server, &code).unwrap();
    let item = vault_core::item::Item {
        name: "GitHub".into(),
        kind: vault_core::item::Kind::Login(vault_core::item::Login {
            password: "s3cret".to_owned().into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let entry = vault.add(item).unwrap();
    let agents = vault.agents().unwrap();
    vault
        .share(&entry, &agents[0], vault_api::Use::Ask, false, None)
        .unwrap();

    let asking = home.clone();
    let asked = thread::spawn(move || {
        let ask = fill(&ticket, "GitHub", "Publish the release");
        wire::ask(&asking, ask, || {})
    });
    app.until("the request", |app| {
        app.state().get_waiting().row_count() == 1
    });
    let row = app.state().get_waiting().row_data(0).unwrap();
    assert_eq!(row.agent, "Build Bot");
    assert_eq!(row.items, "GitHub", "it was not here before");
    app.click("Agent (1)");
    app.write("Master password to allow it", PASSWORD);
    app.click("Allow");
    assert_eq!(app.state().get_error(), "");
    assert!(matches!(asked.join().unwrap(), Ok(Answer::Filled(_))));

    app.click("Settings");
    app.sheet("Answer agents from your phone");
    app.click("Show QR code");
    assert!(app.state().get_has_phone_code());
    app.shot("phone");
    let address = app.desk.phone_address().unwrap();
    let (page, code) = address.split_once('#').unwrap();
    assert_eq!(page, format!("{}/phone", app.server));
    let proof = Code::parse(code).unwrap().proof(Purpose::Phone);
    let pair = json!({ "proof": BASE64.encode(&proof), "name": "Pixel" });
    let mut answer = vault_client::connections()
        .post(format!("{}/api/phone/pair", app.server))
        .header("content-type", "application/json")
        .send(pair.to_string())
        .unwrap();
    let said = answer.body_mut().read_to_string().unwrap();
    assert!(answer.status().is_success(), "{said}");
    app.until("the phone", |app| !app.state().get_has_phone_code());
    assert_eq!(app.state().get_phones().row_data(0).unwrap().name, "Pixel");
    app.shot("phones");
    app.click("Remove Pixel");
    assert_eq!(app.state().get_error(), "");
    assert_eq!(app.state().get_phones().row_count(), 0);

    // An agent with a machine of its own needs no gateway.
    app.click("Agent");
    app.click("Add agent");
    app.write("Agent name", "Muse");
    app.click("Elsewhere, such as in the cloud");
    app.click("Add");
    app.shot("letter-server");
    app.click("Copy the message");
    let words = app.computer.copied.borrow().clone();
    let code = words.split("Setup code: ").nth(1).unwrap();
    let code = Code::parse(code.lines().next().unwrap()).unwrap();
    let (name, _) = approve::set_up_agent(&home, &app.server, &code).unwrap();
    assert_eq!(name, "Muse");
    assert!(app.state().get_gate() == GateState::Unused);
}

#[test]
fn what_was_typed_for_one_request_does_not_count_for_the_next() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "s3cret-of-github", "");
    app.click("Agent");
    app.click("Add agent");
    app.write("Agent name", "claude");
    app.click("Add");
    let ticket = app.state().get_ticket().to_string();
    app.click("Done");
    app.click("Passwords");
    app.click("GitHub");
    app.click("Add to this house");
    app.click("Let an agent use it");
    app.click("Ask");
    app.click("Agent");
    let first = app.ask(fill(&ticket, "GitHub", "first"));
    let second = app.ask(fill(&ticket, "GitHub", "second"));
    let row = app.state().get_waiting().row_data(0).unwrap();
    assert_eq!(row.purpose, "first", "the one that came first stays on top");
    let field = || app.all("Master password to allow it").remove(0);
    field().set_accessible_value(PASSWORD);
    app.settle();
    // The first one goes away, answered in another window.
    app.state()
        .invoke_answer(row.request, "no".into(), "".into());
    app.settle();
    assert!(first.join().unwrap().is_err());
    assert_eq!(
        app.state().get_waiting().row_data(0).unwrap().purpose,
        "second"
    );
    let allow = app.button("Allow");
    assert_eq!(
        allow.accessible_enabled(),
        Some(false),
        "nothing is typed for it"
    );
    app.click("Refuse");
    assert!(second.join().unwrap().is_err());
}

/// What the extension does, without a browser.
struct Browser {
    link: Link,
    id: String,
    greeting: Greeting,
    number: u64,
}

impl Browser {
    fn new(code: &str) -> Self {
        let code = Code::parse(code).unwrap();
        Self {
            link: Link::new(&code),
            id: Link::id(&code),
            greeting: greeting().unwrap(),
            number: 0,
        }
    }

    /// The answer as the browser gets it, still sealed.
    fn send(&mut self, app: &mut App, call: &Value) -> Value {
        self.number += 1;
        let call = call.to_string();
        let sealed = self
            .link
            .seal(To::App, &self.greeting, self.number, call.as_bytes());
        let message =
            json!({ "id": self.id, "n": self.number, "box": BASE64.encode(&sealed.unwrap()) });
        let message: Sealed = serde_json::from_value(message).unwrap();
        let (answer, answers) = std::sync::mpsc::channel();
        let asked = Asked::Sealed(self.greeting, message);
        app.sent
            .borrow_mut()
            .push(Cmd::Browser(Question { asked, answer }));
        app.settle();
        answers.recv().unwrap()
    }

    fn ask(&mut self, app: &mut App, call: Value) -> Value {
        let answer = self.send(app, &call);
        let sealed = answer["box"].as_str().unwrap_or_else(|| panic!("{answer}"));
        let sealed = BASE64.decode(sealed.as_bytes()).unwrap();
        let plain = self
            .link
            .open(To::Browser, &self.greeting, self.number, &sealed);
        serde_json::from_slice(&plain.unwrap()).unwrap()
    }
}

#[test]
fn a_paired_browser_gets_logins_and_passkeys_for_its_page() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "s3cret-of-github", TOTP);
    app.add("Cloudflare", "cino", "s3cret-of-cloudflare", "");

    // Pairing takes the master password.
    app.click("Settings");
    app.sheet("Browsers");
    app.click_below("Pair a browser");
    app.write("Master password", "not this one");
    app.click("Continue");
    assert_eq!(app.state().get_error(), "The master password is wrong");
    assert_eq!(app.state().get_pairing(), "");
    app.write("Master password", PASSWORD);
    app.shot("pair");
    app.click("Continue");
    let code = app.state().get_pairing().to_string();
    app.shot("pairing");
    let mut browser = Browser::new(&code);
    let hello = json!({ "call": "hello", "browser": "Firefox" });
    assert_eq!(browser.ask(&mut app, hello.clone()), json!({}));
    assert_eq!(app.state().get_pairing(), "", "the code is used up");
    let row = app.state().get_browsers().row_data(0).unwrap();
    assert_eq!(row.name, "Firefox");
    app.shot("paired");

    // The extension looks like the app.
    std::fs::write(app.home.path("material"), "2").unwrap();
    let (answer, answers) = std::sync::mpsc::channel();
    let asked = Asked::State;
    app.sent
        .borrow_mut()
        .push(Cmd::Browser(Question { asked, answer }));
    app.settle();
    let state = answers.recv().unwrap();
    assert_eq!(state, json!({ "state": "open", "material": 2 }));

    // Nobody else gets anything.
    let mut stranger = Browser::new(&Code::generate().unwrap().to_text());
    assert_eq!(stranger.send(&mut app, &hello)["error"], "unknown");
    stranger.id = browser.id.clone();
    assert_eq!(stranger.send(&mut app, &hello)["error"], "unreadable");

    // Logins, only for the page.
    let page = "https://github.com/login";
    let found = browser.ask(&mut app, json!({ "call": "logins", "url": page }));
    let items = found["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["username"], "cino");
    assert!(!found.to_string().contains("s3cret"));
    let id = items[0]["id"].clone();
    let filled = browser.ask(&mut app, json!({ "call": "fill", "url": page, "id": id }));
    assert_eq!(filled["password"], "s3cret-of-github");
    assert_eq!(filled["code"]["value"].as_str().unwrap().len(), 6);
    let other = "https://github.example.com";
    // A strong password is made the way the person chose it in the app.
    app.sent
        .borrow_mut()
        .push(Cmd::Generate(Some(vault_core::generator::Options {
            length: 12,
            symbols: false,
            ..Default::default()
        })));
    app.settle();
    let made = browser.ask(&mut app, json!({ "call": "generate" }));
    let made = made["password"].as_str().unwrap();
    assert!(made.len() == 12 && made.chars().all(char::is_alphanumeric));
    let refused = browser.ask(&mut app, json!({ "call": "fill", "url": other, "id": id }));
    assert_eq!(refused["failed"], "this item belongs to another site");
    let copy = json!({ "call": "copy", "url": page, "id": id, "field": "password" });
    assert_eq!(browser.ask(&mut app, copy), json!({}));
    assert_eq!(*app.computer.copied.borrow(), "s3cret-of-github");

    // A passkey, kept with the password and used again.
    let new = |url: &str, exclude: &[Value]| {
        json!({
            "call": "new_passkey", "url": url, "rp_id": "github.com", "rp_name": "GitHub",
            "user_id": "dXNlcg", "user_name": "cino", "challenge": "Y2hhbGxlbmdl",
            "exclude": exclude, "id": id,
        })
    };
    let refused = browser.ask(&mut app, new("https://cloudflare.com", &[]));
    assert!(refused["failed"].is_string());
    let made = browser.ask(&mut app, new(page, &[]));
    let passkey = made["id"].clone();
    assert!(passkey.is_string(), "{made}");
    let again = browser.ask(&mut app, new(page, std::slice::from_ref(&passkey)));
    assert!(again["failed"].is_string());
    let find = json!({ "call": "passkeys", "url": page, "rp_id": "github.com" });
    let found = browser.ask(&mut app, find);
    assert_eq!(found["items"][0]["id"], passkey);
    assert_eq!(found["items"][0]["item"], "GitHub");
    let signed = browser.ask(
        &mut app,
        json!({
            "call": "sign_passkey", "url": page, "rp_id": "github.com",
            "challenge": "Y2hhbGxlbmdl", "id": passkey,
        }),
    );
    assert_eq!(signed["user_id"], "dXNlcg");
    assert!(signed["signature"].is_string());

    // A new login shows up in the window.
    let site = "https://new.example.com/signup";
    let save = json!({ "call": "save", "url": site, "username": "ann", "password": "fresh one" });
    assert!(browser.ask(&mut app, save)["id"].is_string());
    assert_eq!(app.state().get_total(), 3);

    // Locked is locked for browsers too, and the pairing is still there after.
    app.sent.borrow_mut().push(Cmd::Lock);
    app.settle();
    assert_eq!(browser.send(&mut app, &hello)["error"], "locked");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    assert_eq!(browser.ask(&mut app, hello.clone()), json!({}));
    app.click("Settings");
    app.sheet("Browsers");
    app.click_below("Forget");
    assert_eq!(browser.send(&mut app, &hello)["error"], "unknown");
}

/// What Windows passes on when a site asks.
fn passkey(app: &mut App, wish: Wish) -> mpsc::Receiver<std::result::Result<Vec<u8>, Refusal>> {
    let (answer, answered) = mpsc::channel();
    let place = Place {
        window: 1,
        transaction: 5,
    };
    let question = PasskeyQuestion {
        wish,
        place,
        answer,
    };
    app.sent.borrow_mut().push(Cmd::Passkey(question));
    app.settle();
    answered
}

fn new_passkey(user: &str) -> Wish {
    Wish::New(ctap::New {
        client_data_hash: [7; 32],
        rp_id: "example.com".into(),
        rp_name: "Example".into(),
        user_id: BASE64URL_NOPAD.encode(user.as_bytes()),
        user_name: user.into(),
        exclude: Vec::new(),
    })
}

fn log_in(allow: &[String]) -> Wish {
    Wish::Get(ctap::Get {
        client_data_hash: [7; 32],
        rp_id: "example.com".into(),
        allow: allow.into(),
    })
}

#[test]
fn windows_gets_passkeys_from_the_vault() {
    let mut app = App::new();
    app.register();
    app.add("Example", "ann", "secret", "");
    app.computer.here.set(true);

    // Without Windows Hello, the master password shows who is there.
    let made = passkey(&mut app, new_passkey("ann"));
    assert!(made.try_recv().is_err());
    app.write("Master password", "wrong");
    app.click("Continue");
    assert_eq!(app.state().get_error(), "The master password is wrong");
    app.write("Master password", PASSWORD);
    app.click("Continue");
    assert!(made.try_recv().unwrap().is_ok());
    assert!(!app.state().get_has_passkey());
    let listed = app.computer.listed.borrow().clone();
    assert_eq!(
        (&*listed[0].rp_id, &*listed[0].user_name),
        ("example.com", "ann")
    );

    // With it, one look is enough, and the window stays where it is.
    app.sent.borrow_mut().push(Cmd::SetHello(true));
    app.settle();
    assert!(app.state().get_hello());
    app.computer.asked.set(0);
    assert!(passkey(&mut app, log_in(&[])).try_recv().unwrap().is_ok());
    assert_eq!(app.computer.asked.get(), 1);
    app.computer.here.set(false);
    let refused = passkey(&mut app, log_in(&[]));
    assert_eq!(refused.try_recv().unwrap(), Err(Refusal::Cancelled));
    app.computer.here.set(true);

    // While it is locked, opening the vault is that one look.
    app.sent.borrow_mut().push(Cmd::Lock);
    app.settle();
    app.computer.asked.set(0);
    assert!(passkey(&mut app, log_in(&[])).try_recv().unwrap().is_ok());
    assert_eq!(app.computer.asked.get(), 1);

    // Two accounts on one site: the person chooses, unless the site knows.
    let made = passkey(&mut app, new_passkey("bob"));
    assert!(made.try_recv().unwrap().is_ok());
    let known = listed[0].id.clone();
    let known = passkey(&mut app, log_in(&[known]));
    assert!(known.try_recv().unwrap().is_ok());
    let choosing = passkey(&mut app, log_in(&[]));
    assert!(choosing.try_recv().is_err());
    app.shot("passkey");
    let busy = passkey(&mut app, log_in(&[]));
    assert_eq!(busy.try_recv().unwrap(), Err(Refusal::Busy));
    app.click("Use");
    assert!(choosing.try_recv().unwrap().is_ok());

    // Windows takes back only its own question.
    let gone = passkey(&mut app, log_in(&[]));
    app.sent.borrow_mut().push(Cmd::RefusePasskey(Some(4)));
    app.settle();
    assert!(gone.try_recv().is_err());
    app.sent.borrow_mut().push(Cmd::RefusePasskey(Some(5)));
    app.settle();
    assert_eq!(gone.try_recv().unwrap(), Err(Refusal::Cancelled));
    let other = passkey(&mut app, log_in(&["bm9uZQ".into()]));
    assert_eq!(other.try_recv().unwrap(), Err(Refusal::Missing));

    // Another key in Windows does not open the vault.
    app.sent.borrow_mut().push(Cmd::Lock);
    app.settle();
    app.computer.key.replace(Some(8));
    app.click("Use Windows Hello");
    assert!(app.state().get_error().contains("Use the master password"));
    app.shot("locked-hello");
}

/// Without a server, an address, an invite or a name.
#[test]
fn a_person_without_a_server_keeps_the_vault_on_this_computer() {
    let mut app = App::new();
    app.click("Use this computer");
    app.write("Master password", PASSWORD);
    app.write("Master password again", "something else");
    app.click("Create vault");
    assert!(app.state().get_error().contains("different"));
    app.write("Master password again", PASSWORD);
    app.shot("here-new");
    app.click("Create vault");
    assert_eq!(app.state().get_error(), "");
    let code = app.state().get_recovery();
    assert_ne!(code, "");
    app.click("I wrote it down");
    app.add("GitHub", "cino", "s3cret", TOTP);
    assert_eq!(app.state().get_items().row_count(), 1);

    let backup = app.folder.join("mine.homevault");
    app.computer.file.replace(Some(backup.clone()));
    app.click("Settings");
    app.shot("here-settings");
    app.click("Save to a file");
    assert_eq!(app.state().get_error(), "");
    assert_eq!(app.state().get_toast(), "Backup saved");
    assert!(backup.exists());

    // Logging out keeps the vault. The backup takes its place.
    app.click("Log out");
    assert!(app.state().get_has_here());
    app.computer.file.replace(None);
    app.click("Open a backup file");
    assert!(!app.state().get_busy());
    app.computer.file.replace(Some(backup));
    app.click("Open a backup file");
    assert_eq!(app.state().get_error(), "");
    assert!(app.state().get_toast().contains("Your vault is back"));
    app.shot("here-start");
    app.click("Open the vault on this computer");
    app.write("Master password", "not the password");
    app.click("Open");
    assert!(app.state().get_error().contains("master password is wrong"));
    app.write("Master password", PASSWORD);
    app.click("Open");
    assert_eq!(app.state().get_items().row_count(), 1);

    // Forgotten, and set again with the code.
    app.click("Settings");
    app.click("Lock the vault");
    app.shot("here-locked");
    app.click("Forgot the password");
    app.write("Recovery code", &code);
    app.write("New master password", "a new long password");
    app.write("Master password again", "a new long password");
    app.shot("here-recover");
    app.click("Change password");
    assert_eq!(app.state().get_error(), "");
    assert_ne!(app.state().get_recovery(), code);
    app.click("I wrote it down");
    assert_eq!(app.state().get_items().row_count(), 1);
}

/// Of an account on a server, on a computer that is locked.
#[test]
fn a_forgotten_password_of_an_account_is_set_again() {
    let mut app = App::new();
    app.click("Use my own server");
    app.click("Create a new account");
    let (server, invite) = (app.server.clone(), app.invite.clone());
    app.write("Server address", &server);
    app.write("Invite code", &invite);
    app.write("Account name", "cino");
    app.write("Master password", PASSWORD);
    app.write("Master password again", PASSWORD);
    app.click("Create account");
    let code = app.state().get_recovery();
    app.click("I wrote it down");
    app.add("GitHub", "cino", "s3cret", TOTP);

    // First the server has to know where to send a code.
    app.click("Settings");
    app.click("Add address");
    app.write("Email", "cino@example.com");
    app.shot("mail");
    app.click("Send a code");
    let (to, Letter::ConfirmEmail { code: mailed }) = app.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    assert_eq!(to, "cino@example.com");
    app.write("Code from the mail", "not the code");
    app.click("Confirm");
    assert!(app.state().get_error().contains("not valid"));
    app.write("Code from the mail", &mailed);
    app.shot("mail-code");
    app.click("Confirm");
    assert_eq!(app.state().get_error(), "");
    assert!(!app.state().get_mail_open());
    assert_eq!(app.state().get_mail(), "cino@example.com");
    app.shot("mail-settings");

    app.click("Lock the vault");
    app.click("Forgot the password");
    app.shot("reset-ask");
    app.click("Mail me a code");
    let (_, Letter::Reset { code: reset }) = app.letters.try_recv().unwrap() else {
        panic!("no reset code");
    };
    let new = "a new long password";
    app.write("Reset code", &reset);
    app.write("Recovery code", "ABCD");
    app.write("New master password", new);
    app.write("Master password again", new);
    app.click("Change password");
    let wrong = "The reset code or the recovery code is wrong";
    assert_eq!(app.state().get_error(), wrong);
    app.write("Recovery code", &code);
    app.shot("reset");
    app.click("Change password");
    assert_eq!(app.state().get_error(), "");
    assert_ne!(app.state().get_recovery(), code);
    app.click("I wrote it down");
    assert_eq!(app.state().get_items().row_count(), 1);

    // Logged out, people type which account it is.
    app.click("Settings");
    app.click("Log out");
    app.click("Use my own server");
    app.shot("server-login");
    app.click("Forgot the password");
    app.write("Server address", &server);
    app.write("Account name", "cino");
    app.click("I have a code");
    app.write("Reset code", &reset);
    app.write("Recovery code", &code);
    app.write("New master password", PASSWORD);
    app.write("Master password again", PASSWORD);
    app.click("Change password");
    assert_eq!(app.state().get_error(), wrong);
    app.click("Back");
    app.write("Master password", new);
    app.click("Log in");
    assert_eq!(app.state().get_items().row_count(), 1);
}

/// What the page of the server does in a browser. See `passkey.js`.
fn browser_page(page: &str, key: &Mutex<Option<Passkey>>) -> String {
    let (_, wish) = page.split_once("/passkey#").unwrap();
    let wish: Vec<_> = wish
        .split('&')
        .filter_map(|one| one.split_once('='))
        .collect();
    let find = |name: &str| wish.iter().find(|(key, _)| *key == name).unwrap().1;
    let mut key = key.lock().unwrap();
    let answer = if wish.contains(&("make", "1")) {
        let made = Passkey::generate("localhost", find("user"), find("name")).unwrap();
        let made = key.insert(made);
        let public = made.register().unwrap().public_key;
        serde_json::json!({ "id": made.id, "rp_id": made.rp_id, "key": public })
    } else {
        let key = key.as_ref().unwrap();
        assert_eq!(find("id"), key.id);
        let origin = "http://localhost:1";
        let client = client_data("webauthn.get", find("challenge"), origin).unwrap();
        let signed = key.sign(client.as_bytes()).unwrap();
        serde_json::json!({
            "id": signed.id,
            "client_data": BASE64URL_NOPAD.encode(client.as_bytes()),
            "authenticator_data": signed.authenticator_data,
            "signature": signed.signature,
        })
    };
    let answer = BASE64URL_NOPAD.encode(answer.to_string().as_bytes());
    let path = format!("/?state={}&code={answer}", find("state"));
    fake::visit(&format!("http://127.0.0.1:{}", find("port")), &path)
}

#[test]
fn a_new_device_needs_a_second_step() {
    let mut app = App::new();
    // Browsers have no passkeys for a bare number.
    app.server = app.server.replace("127.0.0.1", "localhost");
    app.register();
    app.click("Settings");
    app.sheet("Two-step login");
    app.shot("steps-off");

    // An authenticator app.
    app.click("Authenticator app");
    let secret = app.state().get_totp_secret();
    let totp = Totp::parse(&secret).unwrap();
    let code = |ahead: u64| totp.code(now() as u64 + ahead).0;
    app.write("6-digit code from that app", "000000");
    app.write("Master password", PASSWORD);
    app.shot("steps-totp");
    app.is_not_read_out(&secret);
    app.click("Turn on");
    assert_eq!(
        app.state().get_error(),
        "The code is wrong or was used already"
    );
    app.write("6-digit code from that app", &code(0));
    app.click("Turn on");
    assert_eq!(app.state().get_error(), "");
    let codes = app.state().get_backup_codes().to_string();
    assert_eq!(codes.lines().count(), 10);
    app.shot("steps-codes");
    app.is_not_read_out(codes.lines().next().unwrap());
    app.click("I stored them");
    assert_eq!(app.state().get_totp_secret(), "");

    // A passkey, which is made in the browser.
    app.click("Add passkey");
    app.write("A name to know it by", "YubiKey");
    app.write("Master password", "not the password");
    app.click("Continue");
    assert!(app.state().get_error().contains("password is wrong"));
    app.write("Master password", PASSWORD);
    app.shot("steps-passkey");
    app.click("Continue");
    assert!(app.state().get_in_browser());
    wait(&mut app, |app| {
        app.state().get_step_passkeys().row_count() == 1
    });
    assert_eq!(app.state().get_error(), "");
    assert_eq!(
        app.state().get_backup_codes(),
        "",
        "the old ones still work"
    );
    app.shot("steps-settings");

    let log_in = |app: &mut App| {
        app.sheet("Account");
        app.click("Log out");
        app.click("Use my own server");
        let server = app.server.clone();
        app.write("Server address", &server);
        app.write("Account name", "cino");
        app.write("Master password", PASSWORD);
        app.click("Log in");
        assert_eq!(app.state().get_error(), "");
        assert!(app.state().get_second());
        assert!(app.state().get_stage() == Stage::LoggedOut);
    };
    log_in(&mut app);
    app.shot("step-app");
    app.write("6-digit code", "123");
    app.click("Log in");
    assert!(app.state().get_error().contains("wrong"));
    app.write("6-digit code", &code(30));
    app.click("Log in");
    assert_eq!(app.state().get_error(), "");
    assert!(app.state().get_stage() == Stage::Open);

    app.click("Settings");
    log_in(&mut app);
    app.click("Backup code");
    app.write("Backup code", codes.lines().next().unwrap());
    app.shot("step-backup");
    app.click("Log in");
    assert!(app.state().get_stage() == Stage::Open);

    app.click("Settings");
    assert_eq!(app.state().get_backup_left(), 9);
    log_in(&mut app);
    app.click("Use a passkey");
    assert!(app.state().get_in_browser());
    wait(&mut app, |app| app.state().get_stage() == Stage::Open);

    // Without the app, a passkey is what is left.
    app.click("Settings");
    app.sheet("Two-step login");
    app.click("Authenticator app");
    app.write("Master password", PASSWORD);
    app.click("Turn off");
    assert!(!app.state().get_has_totp());
    assert_eq!(app.state().get_backup_left(), 9);
    app.click_below("Remove YubiKey");
    app.write("Master password", PASSWORD);
    app.click("Remove");
    assert_eq!(app.state().get_step_passkeys().row_count(), 0);
    assert_eq!(app.state().get_backup_left(), 0);

    // Codes by mail, once there is an address.
    app.sheet("Account");
    app.click("Add address");
    app.write("Email", "cino@example.com");
    app.click("Send a code");
    let (_, Letter::ConfirmEmail { code: mailed }) = app.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    app.write("Code from the mail", &mailed);
    app.click("Confirm");
    app.sheet("Two-step login");
    app.click_below("Codes by mail");
    app.write("Master password", PASSWORD);
    app.click("Turn on");
    app.click("I stored them");
    while app.letters.try_recv().is_ok() {}
    log_in(&mut app);
    app.shot("step-mail");
    app.click("Send a code");
    let (to, Letter::LoginCode { code: mailed }) = app.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    assert_eq!(to, "cino@example.com");
    app.click("Back");
    assert!(!app.state().get_second());
    app.write("Master password", PASSWORD);
    app.click("Log in");
    app.click("Send a code");
    assert!(app.state().get_error().contains("a moment ago"));
    app.click("Backup code");
    app.write("Backup code", &mailed);
    app.click("Log in");
    assert!(app.state().get_error().contains("wrong"));
}

#[test]
fn without_a_pin_the_app_says_what_is_missing() {
    let mut app = App::new();
    app.computer.no_pin.set(true);
    app.desk = Desk::new(app.home.clone(), Box::new(Copied(app.computer.clone())));
    app.sent.borrow_mut().push(Cmd::Start);
    app.settle();
    app.click("Use this computer");
    app.write("Master password", PASSWORD);
    app.write("Master password again", PASSWORD);
    app.click("Create vault");
    app.click("I wrote it down");
    app.click("Settings");
    app.sheet("Security");
    app.shot("pin-settings");
    app.button("Make a PIN");
    assert!(!app.state().get_can_hello());
    // Made in the settings of Windows, while the app is open.
    app.computer.no_pin.set(false);
    app.sent.borrow_mut().push(Cmd::Tick);
    app.settle();
    assert!(app.all("Make a PIN").is_empty());
    assert!(app.state().get_can_hello());

    app.click("Appearance");
    app.click("Paper");
    assert_eq!(app.ui.global::<Material>().get_kind(), 2);
    let kept = std::fs::read_to_string(app.home.path("material")).unwrap();
    assert_eq!(kept, "2");

    // The look of the season goes away with it, and the one before comes back.
    app.click("Christmas");
    assert_eq!(app.ui.global::<Material>().get_kind(), 4);
    show::choose_material(&app.ui, app.home.path("material"), 4);
    assert_eq!(app.ui.global::<Material>().get_kind(), 4);
    show::choose_material(&app.ui, app.home.path("material"), 0);
    assert_eq!(app.ui.global::<Material>().get_kind(), 2);
    app.settle();
    assert!(app.all("Christmas").is_empty());

    // The next season is offered under its own name, and is not that one.
    app.click("Paper");
    std::fs::write(app.home.path("material"), "4 3").unwrap();
    show::choose_material(&app.ui, app.home.path("material"), 5);
    assert_eq!(app.ui.global::<Material>().get_kind(), 3);
    app.settle();
    app.click("Tết");
    assert_eq!(app.ui.global::<Material>().get_kind(), 5);
    let kept = std::fs::read_to_string(app.home.path("material")).unwrap();
    assert_eq!(kept, "5 3");
}

/// Lets the app go on until the other thread is done.
fn wait(app: &mut App, done: impl Fn(&App) -> bool) {
    for _ in 0..1000 {
        app.sent.borrow_mut().push(Cmd::Tick);
        app.settle();
        if done(app) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("it never came: {}", app.state().get_error());
}

#[test]
fn two_computers_share_a_vault_through_google_drive() {
    let (service, _runtime) = fake::start(Provider::Google);
    let computer = || {
        let mut app = App::new();
        app.computer.cloud.replace(Some(service.clone()));
        app.sent.borrow_mut().push(Cmd::Start);
        app.settle();
        app
    };
    let about = |app: &App| app.state().get_clouds().row_data(0).unwrap().about.en;
    let count = |app: &App| app.state().get_items().row_count();
    let mut one = computer();
    let mut two = computer();
    one.shot("sync-start");
    two.click("Get it from Google Drive");
    two.shot("sync-browser");
    wait(&mut two, |app| app.state().get_error() != "");
    let error = two.state().get_error();
    assert!(error.contains("no vault"), "{error}");

    one.click("Use this computer");
    one.write("Master password", PASSWORD);
    one.write("Master password again", PASSWORD);
    one.click("Create vault");
    one.click("I wrote it down");
    one.add("GitHub", "cino", "s3cret", "");
    one.click("Settings");
    one.sheet("Sync between computers");
    one.shot("sync-off");
    one.click("Connect Google Drive");
    wait(&mut one, |app| about(app) == "Up to date");
    one.shot("sync-on");

    two.click("Get it from Google Drive");
    wait(&mut two, |app| app.state().get_found() != "");
    two.shot("sync-found");
    two.write("Master password", "not the password");
    two.click("Open");
    let error = two.state().get_error();
    assert!(error.contains("master password is wrong"), "{error}");
    two.write("Master password", PASSWORD);
    two.click("Open");
    assert_eq!(two.state().get_error(), "");
    wait(&mut two, |app| count(app) == 1);

    // It goes out by itself, and is fetched when asked for.
    two.click("Passwords");
    two.add("Bank", "cino", "other", "");
    two.click("Settings");
    wait(&mut two, |app| about(app) == "Syncing");
    wait(&mut two, |app| about(app) == "Up to date");
    one.click("Sync now");
    wait(&mut one, |app| count(app) == 2);

    one.click("Disconnect");
    assert!(!one.state().get_clouds().row_data(0).unwrap().linked);
    assert_eq!(count(&one), 2);
}

#[test]
fn everything_is_found_and_done_from_the_keyboard() {
    let mut app = App::new();
    app.register();
    app.add("Bank", "cino", "b4nk", "");
    app.add("Điện lực", "cino@example.com", "d1en", TOTP);
    app.add("GitHub", "octo", "s3cret", "");
    let chosen = |app: &App| app.state().get_detail().name;

    // The search has the keyboard at once, and needs no accents.
    app.click("Lock the vault");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    app.keys("dien luc".chars().map(String::from));
    assert_eq!(app.state().get_items().row_count(), 1);
    assert_eq!(chosen(&app), "Điện lực");
    app.shot("found");
    app.keys([Key::Return]);
    assert_eq!(*app.computer.copied.borrow(), "d1en");
    app.shot("copied");
    app.with_ctrl("u");
    assert_eq!(*app.computer.copied.borrow(), "cino@example.com");
    app.with_ctrl("t");
    assert_eq!(app.computer.copied.borrow().len(), 6);

    // The arrows walk through the list and stay inside it.
    app.keys([Key::Escape]);
    assert_eq!(app.state().get_items().row_count(), 3);
    app.keys([Key::UpArrow, Key::UpArrow, Key::UpArrow]);
    assert_eq!(chosen(&app), "Bank");
    app.keys([Key::DownArrow]);
    assert_ne!(chosen(&app), "Bank");

    // What the app can do is found by its name.
    app.keys("setting".chars().map(String::from));
    assert_eq!(app.state().get_items().row_count(), 0);
    app.shot("command");
    app.keys([Key::Return]);
    app.look_below();
    app.button("Browsers");
    app.with_ctrl("f");
    app.look_below();
    assert!(app.all("Browsers").is_empty());
    app.with_ctrl("n");
    assert!(app.state().get_form_open());
    app.click("Cancel");
    app.with_ctrl("l");
    assert_eq!(app.state().get_stage(), Stage::Locked);
}

/// A town as large as a real one, looked at from everywhere.
#[test]
fn a_person_builds_streets_and_looks_into_houses() {
    let mut app = App::new();
    app.register();
    let codes = "1. 4f7a-91cc\n2. 88de-02ab\n3. c03f-77e1\n4. 19bd-e5f0\n5. aa21-6c0d";
    let streets = [
        (
            "Work",
            vec!["GitHub", "Figma", "Cloudflare", "Notion", "GitLab", "Slack"],
        ),
        (
            "Money",
            vec!["Vietcombank", "MoMo", "Techcombank", "PayPal"],
        ),
        ("Shops", vec!["Shopee", "Tiki", "Lazada", "Amazon", "eBay"]),
        ("Home", vec!["Home Assistant", "NAS", "Camera", "Router"]),
        ("Fun", vec!["YouTube", "Netflix", "Steam", "Spotify"]),
    ];
    for (street, items) in &streets {
        app.click("Add a street");
        app.write("Name of the street", street);
        app.click("Save street");
        for (at, name) in items.iter().enumerate() {
            let password = match (*name, at % 4) {
                ("Shopee" | "Lazada", _) => "Mua-sam-vui-ve-9".to_owned(),
                (_, 2) => format!("{name}1"),
                _ => format!("Kd8-{name}-vQ2m-xT7z"),
            };
            let totp = if *name == "GitHub" { TOTP } else { "" };
            app.add(name, "cino@example.com", &password, totp);
        }
    }
    let town = || app.ui.global::<Town>();
    assert_eq!(town().get_streets().row_count(), 5);
    app.click("Passwords");
    app.shot("town");
    app.click("Work");
    app.shot("town-street");
    app.click("Passwords");
    // A narrow window goes from one street to the next.
    let narrow = |app: &App| {
        cino_ui::render::render(app.ui.window(), 560, 640, 1.0, Duration::ZERO).unwrap();
    };
    let on = |app: &App| app.ui.global::<Town>().get_street_on();
    assert!(app.all("Next street").is_empty());
    for expected in [0, 1] {
        narrow(&app);
        app.click("Next street");
        assert_eq!(on(&app), expected);
    }
    for _ in 0..2 {
        narrow(&app);
        app.click("Street before");
    }
    assert_eq!(on(&app), -1);

    // Who may use what.
    app.click("Agent");
    for name in ["claude code", "codex"] {
        app.click("Add agent");
        app.write("Agent name", name);
        app.click("Add");
        app.click("Done");
    }
    app.click("Passwords");
    for name in ["GitHub", "NAS", "Notion"] {
        app.click(name);
        app.click("Add to this house");
        app.click("Let an agent use it");
        app.click("Auto");
        app.click("Back to town");
    }

    // One house, value by value.
    app.click("GitHub");
    app.click("Add recovery codes");
    app.write("Recovery codes", codes);
    app.click("Save");
    assert_eq!(app.state().get_error(), "");
    assert_eq!(app.state().get_codes_left(), 5);
    assert!(app
        .state()
        .get_codes()
        .iter()
        .all(|one| one.code.is_empty()));
    app.click("Show recovery codes");
    app.click("88de-02ab. Copy and mark as used");
    assert_eq!(*app.computer.copied.borrow(), "88de-02ab");
    assert_eq!(app.state().get_codes_left(), 4);
    app.shot("house");
    let used = app.state().get_codes().row_data(1).unwrap().used;
    app.click(&format!(
        "88de-02ab. Used {used}. Click to take the mark off"
    ));
    assert_eq!(app.state().get_codes_left(), 5);
    app.click("Add to this house");
    app.shot("house-add");
    if app.all("Add a hidden field").is_empty() {
        // The narrow picture made the house anew, with its menu closed.
        app.click("Add to this house");
    }
    app.click("Add a hidden field");
    app.write("Name of the hidden field", "PIN");
    app.write("What to hide", "2468");
    app.click("Save");
    let pin = |app: &App| {
        let fields = app.state().get_fields();
        let pin = fields.iter().find(|one| one.own);
        pin.map(|one| (one.filled, one.value.to_string()))
    };
    assert_eq!(pin(&app), Some((true, String::new())));
    app.click("Copy PIN");
    assert_eq!(*app.computer.copied.borrow(), "2468");
    app.click("Edit PIN");
    app.click("Delete");
    assert_eq!(pin(&app), None);
    app.click("Edit Password");
    app.click("Make new");
    let new = app.state().get_editing_text().to_string();
    assert!(new.len() >= 16);
    app.shot("house-edit");
    app.click("Save");
    app.click("Copy Password");
    assert_eq!(*app.computer.copied.borrow(), new);
    app.click("Edit name");
    app.write("Name", "");
    app.click("Save");
    assert_eq!(app.state().get_error(), "Give the item a name");
    app.write("Name", "GitHub");
    app.click("Save");
    app.click("Open the site of GitHub");
    app.click("Back to town");
    app.click("Camera");
    app.shot("house-weak");
    app.click("Back to town");

    // An agent, and everything back from it.
    app.click("What Codex may use");
    assert_eq!(app.state().get_lent().row_count(), 3);
    app.shot("agent");
    app.click("Take back NAS");
    assert_eq!(app.state().get_lent().row_count(), 2);
    app.click("Take all back");
    app.click("Take all back");
    assert_eq!(app.state().get_lent().row_count(), 0);
    app.click("All streets");

    // A house moves, and a street goes without its houses.
    let nas = app.state().get_items().iter().find(|one| one.name == "NAS");
    app.state().invoke_move_to(nas.unwrap().id, 4);
    app.settle();
    let count = |app: &App, at| {
        let streets = app.ui.global::<Town>().get_streets();
        streets.row_data(at).map(|one| one.count)
    };
    assert_eq!((count(&app, 3), count(&app, 4)), (Some(3), Some(5)));
    // By hand: Tiki is carried to the street that is called Money.
    let middle = |app: &App, label: &str| {
        let (one, size) = (
            app.button(label).absolute_position(),
            app.button(label).size(),
        );
        slint::LogicalPosition::new(one.x + size.width / 2.0, one.y + size.height / 2.0)
    };
    let (from, to) = (middle(&app, "Tiki"), middle(&app, "Money"));
    let half = slint::LogicalPosition::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    let button = slint::platform::PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position: from },
        WindowEvent::PointerPressed {
            position: from,
            button,
        },
        WindowEvent::PointerMoved { position: half },
        WindowEvent::PointerMoved { position: to },
        WindowEvent::PointerReleased {
            position: to,
            button,
        },
    ] {
        app.ui.window().dispatch_event(event);
        app.settle();
    }
    assert_eq!((count(&app, 1), count(&app, 2)), (Some(5), Some(4)));
    assert!(!app.state().get_inside(), "a drag is no click");
    app.click("Fun");
    app.click("Rename street");
    app.write("Name of the street", "Play");
    app.click("Save street");
    app.click("Remove street");
    app.click("Remove street");
    assert_eq!(count(&app, 4), Some(5), "the ones without a street");
    assert_eq!(app.state().get_total(), 23);

    app.with_ctrl("f");
    app.keys("li".chars().map(String::from));
    app.shot("search");
    app.click("Clear the search");
    app.click("Appearance");
    app.shot("looks");
}

#[test]
fn seasons_come_and_go() {
    let season = |seconds| show::season(UNIX_EPOCH + Duration::from_secs(seconds));
    let at = |seconds| season(seconds) == 4;
    // 2026-11-30, 2026-12-01, 2027-01-06, 2027-01-07, and after a leap day 2028-12-01.
    assert!(!at(1_796_083_199));
    assert!(at(1_796_083_200));
    assert!(at(1_799_279_999));
    assert!(!at(1_799_280_000));
    assert!(!at(1_859_241_599));
    assert!(at(1_859_241_600));
    // 2027-01-22, 2027-01-23, 2027-02-13 and 2027-02-14.
    let days = [1_800_662_399, 1_800_662_400, 1_802_563_199, 1_802_563_200];
    assert_eq!(days.map(season), [0, 5, 5, 0]);
}

/// The extension shows the same materials. They are painted here, once:
/// `HOME_VAULT_SURFACES=folder cargo test -p vault-app surfaces -- --ignored`,
/// which `tools/surfaces.py` does.
#[test]
#[ignore = "writes files for the extension"]
fn surfaces_for_the_extension() {
    let folder = PathBuf::from(std::env::var_os("HOME_VAULT_SURFACES").unwrap());
    cino_ui::render::init().unwrap();
    let ui = AppWindow::new().unwrap();
    show::choose_material(&ui, folder.join("none"), 5);
    let material = ui.global::<Material>();
    let save = |name: String, image: slint::Image| {
        let png = cino_ui::render::encode_png(&image.to_rgba8().unwrap());
        std::fs::write(folder.join(name + ".png"), png).unwrap();
    };
    let names = ["porcelain", "glass", "paper", "ink", "wool", "lacquer"];
    for (kind, name) in (0..).zip(names) {
        for (dark, mode) in [(false, "light"), (true, "dark")] {
            material.set_kind(kind);
            ui.global::<Theme>().set_dark(dark);
            let fill = material.get_fill();
            let paint = |part, width: f32, height: f32, radius, on, seed| {
                let (x, y) = (width / 2.0, height / 2.0);
                material.invoke_surface(
                    kind, part, width, height, radius, dark, fill, on, 0.0, 0.0, x, y, seed, 2.0,
                )
            };
            let (card, key) = (material.get_r_card(), material.get_r_key());
            let small = material.get_r_small();
            let all = [
                ("key", paint(0, 180.0, 44.0, key, 0.0, 3)),
                ("key-on", paint(0, 180.0, 44.0, key, 1.0, 3)),
                ("button", paint(0, 120.0, 34.0, small + 1.0, 0.0, 5)),
                ("button-on", paint(0, 120.0, 34.0, small + 1.0, 1.0, 5)),
                ("card", paint(1, 420.0, 260.0, card, 0.0, 7)),
                ("well", paint(2, 220.0, 44.0, key, 0.0, 8)),
                ("scene", paint(3, 1200.0, 190.0, 0.0, 0.0, 1)),
                ("rule", material.invoke_rule(kind, 640.0, dark, 5, 2.0)),
                (
                    "ground",
                    material.invoke_ground(kind, 1200.0, 800.0, dark, 1.0),
                ),
            ];
            for (part, image) in all {
                save(format!("{name}-{mode}-{part}"), image);
            }
        }
    }
}

/// Stands for Have I Been Pwned, and keeps what it was asked. It knows the
/// passwords that are `stolen`, each seen 1234 times.
fn leak_service(stolen: &[&str]) -> (String, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let prints: Vec<_> = stolen.iter().map(|one| Print::of(one)).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let lines = lines.map_while(|line| line.ok());
            let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let head = head.join("\n");
            let mut answer = format!("{}:0\r\n", "0".repeat(35));
            for print in &prints {
                if head.starts_with(&format!("GET /range/{} ", print.shared())) {
                    answer += &format!("{}:1234\r\n", &print.as_str()[5..]);
                }
            }
            heard.lock().unwrap().push(head);
            let long = answer.len();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-length: {long}\r\nconnection: close\r\n\r\n{answer}"
            );
        }
    });
    (address, asked)
}

#[test]
fn stolen_passwords_are_found_without_giving_one_away() {
    let stolen = "Kd8-Router-vQ2m-xT7z";
    let (service, asked) = leak_service(&[stolen]);
    let mut app = App::new();
    app.computer.leaks.replace("http://127.0.0.1:1".into());
    app.register();
    app.add("Router", "admin", stolen, "");
    app.add("GitHub", "cino", "Kd8-GitHub-vQ2m-xT7z", "");
    app.add("GitLab", "cino", "Kd8-GitHub-vQ2m-xT7z", "");
    for _ in 0..3 {
        app.sent.borrow_mut().push(Cmd::Tick);
        app.settle();
    }
    // Nobody is asked before the person wants it.
    assert_eq!(app.state().get_leaks(), LeaksRow::default());
    app.click("Settings");
    app.sheet("Security");
    let look = "Look for stolen passwords";
    app.click(look);
    wait(&mut app, |app| app.state().get_leaks().failed);
    assert_eq!(app.state().get_leaks().checked, 0);
    app.click(look);
    app.computer.leaks.replace(service);
    assert!(asked.lock().unwrap().is_empty());

    app.click(look);
    let done = |app: &App| app.state().get_leaks().checked == 3 && !app.state().get_leaks().busy;
    wait(&mut app, done);
    app.shot("leaks-settings");
    assert_eq!(app.state().get_leaks().found, 1);
    let requests = asked.lock().unwrap().clone();
    // Two items share a password, which is asked for once.
    assert_eq!(requests.len(), 2);
    for request in &requests {
        let path = request.split(' ').nth(1).unwrap();
        assert_eq!(path.len(), "/range/".len() + 5, "{path}");
        let request = request.to_lowercase();
        assert!(request.contains("add-padding: true"));
        for secret in ["cino", "kd8", "github", "router"] {
            assert!(!request.contains(secret), "{request}");
        }
    }

    app.click("Passwords");
    app.click("Stolen passwords");
    app.shot("leaks-town");
    let town = |app: &App| {
        let town = app.ui.global::<Town>();
        let rows: Vec<_> = town.get_rows().iter().map(|row| row.houses).collect();
        let all = rows
            .into_iter()
            .flat_map(|row| row.iter().collect::<Vec<_>>());
        all.collect::<Vec<_>>()
    };
    for house in town(&app) {
        let is_it = house.name == "Router";
        assert_eq!(
            (house.leaked, house.ajar, house.away),
            (is_it, is_it, !is_it)
        );
    }
    app.click("Router");
    assert_eq!(app.state().get_leaked().en, "1,234");
    app.shot("leaks-house");

    // It is known after the vault was locked, and nobody is asked again.
    app.with_ctrl("l");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    app.sent.borrow_mut().push(Cmd::Tick);
    app.settle();
    assert_eq!(app.state().get_leaks().found, 1);
    assert!(!app.state().get_leaks().busy);
    assert_eq!(asked.lock().unwrap().len(), 2);

    // A new password makes the door close.
    app.click("Stolen passwords");
    app.click("Router");
    app.click("Edit Password");
    app.write("Password", "Zm4-Router-pL9k-wB3n");
    app.click("Save");
    wait(&mut app, done);
    assert_eq!(app.state().get_leaks().found, 0);
    assert_eq!(app.state().get_leaked().en, "");
    assert!(town(&app).iter().all(|house| !house.leaked && !house.away));

    let kept = app.home.path("leaks");
    assert!(kept.exists());
    app.click("Settings");
    app.sheet("Security");
    app.click(look);
    assert!(!kept.exists());
}

#[test]
fn passwords_move_in_from_another_app_and_out_again() {
    let mut app = App::new();
    app.register();
    let file = app.folder.join("Chrome Passwords.csv");
    app.computer.file.replace(Some(file.clone()));
    std::fs::write(&file, "hello").unwrap();
    app.click("Import from a browser or another app");
    assert!(app.state().get_error().contains("no passwords"));

    app.add("GitHub", "cino", "s3cret", "");
    let table = "folder,name,login_uri,login_username,login_password,login_totp,notes\n\
        Work,GitHub,https://github.com,cino,s3cret,,\n\
        Work,GitLab,https://gitlab.com,cino,\"a,b\",,mine\n\
        Home/TV,Netflix,https://netflix.com,cino,x1,JBSWY3DPEHPK3PXP,\n\
        ,The door,,,,,482913\n";
    std::fs::write(&file, table).unwrap();
    app.click("Settings");
    app.sheet("Import and export");
    app.shot("exchange-settings");
    app.click("Choose a file");
    let coming = app.state().get_coming();
    assert_eq!((coming.new, coming.known, coming.folders), (3, 1, 2));
    app.shot("exchange-ask");
    // Nothing is there before the person says so.
    assert_eq!(app.state().get_total(), 1);
    app.click("Cancel");
    assert_eq!(app.state().get_coming().step, Coming::Nothing);
    app.click("Choose a file");
    app.click("Import");
    app.shot("exchange-running");
    wait(&mut app, |app| {
        app.state().get_coming().step == Coming::Done
    });
    app.shot("exchange-done");
    assert_eq!(app.state().get_total(), 4);
    let streets = app.ui.global::<Town>().get_streets();
    let names: Vec<_> = streets.iter().map(|one| one.name.en).collect();
    assert!(names.iter().any(|one| one == "Work"), "{names:?}");
    assert!(names.iter().any(|one| one == "Home/TV"), "{names:?}");
    app.click("Delete the file");
    assert!(!file.exists());

    for name in ["out.json", "out.csv"] {
        let out = app.folder.join(name);
        app.computer.file.replace(Some(out.clone()));
        app.click("Export to a file");
        app.write("Master password", "not the password");
        app.click("Choose where");
        assert!(app.state().get_error().contains("master password is wrong"));
        assert!(!out.exists());
        app.write("Master password", PASSWORD);
        app.shot("exchange-export");
        app.click("Choose where");
        assert_eq!(app.state().get_error(), "");
        assert!(!app.state().get_exporting());
        // All of it is known here.
        app.click("Choose a file");
        let coming = app.state().get_coming();
        assert_eq!((coming.new, coming.known), (0, 4), "{name}");
        app.click("Close");
    }
}

#[test]
fn the_same_login_twice_becomes_one() {
    let mut app = App::new();
    app.register();
    // The names differ, because each one also makes the address.
    let table = "name,url,username,password,note\n\
        GitHub,https://github.com,cino,one,\n\
        github.com,https://www.github.com/login,Cino,one,mine\n\
        Shop,https://shop.vn,cino,new,\n\
        shop.vn,https://shop.vn/x,cino,old,\n\
        GitLab,https://gitlab.com,cino,two,\n\
        gitlab.com,https://gitlab.com/login,cino,two,\n\
        Mail,https://mail.vn,cino,three,\n\
        mail.vn,https://mail.vn/x,cino,four,\n";
    let file = app.folder.join("Chrome.csv");
    std::fs::write(&file, table).unwrap();
    app.computer.file.replace(Some(file));
    app.click("Import from a browser or another app");
    app.click("Import");
    wait(&mut app, |app| {
        app.state().get_coming().step == Coming::Done
    });
    app.click("Keep the file");
    assert_eq!(app.state().get_total(), 8);
    app.shot("twice-town");

    // An agent that may use one copy may use what becomes of it.
    app.desk.handle(Cmd::AddAgent {
        name: "claude".into(),
        way: crate::desk::Way::Here,
    });
    let find = |app: &App, name: &str| {
        let items: Vec<_> = app.state().get_items().iter().collect();
        let found = items.into_iter().find(|one| one.name == name);
        found.map(|one| one.id)
    };
    let shop = find(&app, "shop.vn").unwrap();
    app.state().invoke_select(shop);
    app.settle();
    let agent = app.state().get_shares().iter().next().unwrap().agent;
    app.state().invoke_share(agent, Sharing::Ask, false);
    app.settle();

    app.click("Tidy up duplicates");
    let twice = app.state().get_twice();
    assert_eq!((twice.groups, twice.plain), (4, 2));
    app.click("Merge all 2");
    assert_eq!(app.state().get_error(), "");
    assert_eq!(app.state().get_total(), 6);
    app.click("Undo");
    assert_eq!(app.state().get_error(), "");
    assert_eq!(app.state().get_total(), 8);
    app.click("Merge all 2");
    assert_eq!(app.state().get_twice().groups, 2);

    while app
        .state()
        .get_copies()
        .iter()
        .all(|one| one.name != "Shop")
    {
        app.click("Later");
    }
    app.shot("twice-differ");
    app.is_not_read_out("new");
    app.click("Show passwords");
    let seen = app.state().get_copies();
    assert!(seen.iter().all(|one| !one.password.is_empty()));
    app.click("Shop, cino");
    app.click("Merge");
    assert_eq!(app.state().get_error(), "");
    assert!(app
        .state()
        .get_copies()
        .iter()
        .all(|one| one.password.is_empty()));
    let shop = find(&app, "Shop").unwrap();
    assert_eq!(find(&app, "shop.vn"), None);
    let given = |app: &mut App, id: &slint::SharedString| {
        app.state().invoke_select(id.clone());
        app.settle();
        let shares = app.state().get_shares();
        shares.iter().any(|one| one.how == Sharing::Ask)
    };
    assert!(given(&mut app, &shop));
    let fields: Vec<_> = app.state().get_fields().iter().collect();
    assert!(fields
        .iter()
        .any(|one| one.label.en == "Password (other copy)"));

    // All of it can be taken back, also what the agent may use.
    app.click("Undo");
    assert_eq!(app.state().get_error(), "");
    assert!(!given(&mut app, &shop));
    let again = find(&app, "shop.vn").unwrap();
    assert!(given(&mut app, &again));

    while app
        .state()
        .get_copies()
        .iter()
        .all(|one| one.name != "Shop")
    {
        app.click("Later");
    }
    app.click("Keep apart");
    app.click("Mail, cino");
    app.click("Keep only this");
    assert_eq!(app.state().get_twice().groups, 0);
    assert_eq!((find(&app, "mail.vn"), app.state().get_total()), (None, 5));
    app.shot("twice-done");
    app.click("Close duplicates");

    // Those that the person wants apart are not shown again.
    app.click("Lock the vault");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    assert_eq!(
        (app.state().get_total(), app.state().get_twice().groups),
        (5, 0)
    );
}

/// What GitHub does when it is asked.
#[derive(Clone, Copy, PartialEq)]
enum GitHub {
    Fine,
    /// Only the way that counts who asks.
    OnlyApi,
    Missing,
    Damaged,
    /// The connection ends in the middle of the installer.
    Breaks,
    /// Sends the installer once it is something else.
    Slow,
}

/// Plays GitHub, which knows a version 99.1.0. Keeps what it was asked.
fn releases(way: &Arc<Mutex<GitHub>>) -> (Option<Source>, Arc<Mutex<Vec<String>>>) {
    use sha2::{Digest, Sha256};
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let source = Source {
        web: format!("{address}/HomeVault"),
        api: format!("{address}/api"),
    };
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (heard, way) = (asked.clone(), way.clone());
    let digest = data_encoding::HEXLOWER.encode(&Sha256::digest("the installer"));
    let name = "HomeVault-Setup-99.1.0-x64.exe";
    let sums = format!("{digest}  {name}\n");
    let list = format!(
        r#"[{{"tag_name":"v99.1.0","draft":false,"prerelease":true,"assets":[
        {{"name":"{name}","digest":"sha256:{digest}"}}]}}]"#
    );
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let lines = lines.map_while(|line| line.ok());
            let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let path = head[0].split(' ').nth(1).unwrap();
            let installer = path.ends_with(name);
            let now = || *way.lock().unwrap();
            while installer && now() == GitHub::Slow {
                thread::sleep(Duration::from_millis(5));
            }
            let way = now();
            let answer = match path.rsplit('/').next().unwrap() {
                "refs?service=git-upload-pack" if way != GitHub::OnlyApi => {
                    "003e12ab refs/tags/v0.1.0\n003f12ab refs/tags/v99.1.0\n0000"
                }
                "SHA256SUMS" => &sums,
                "releases?per_page=20" => &list,
                file if file == name => match way {
                    GitHub::Missing => "",
                    GitHub::Damaged => "another thing",
                    GitHub::Breaks => "the inst",
                    _ => "the installer",
                },
                _ => "",
            };
            heard.lock().unwrap().push(head.join("\n"));
            let status = if answer.is_empty() { 404 } else { 200 };
            let long = answer.len() + if answer == "the inst" { 5 } else { 0 };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} OK\r\ncontent-length: {long}\r\nconnection: close\r\n\r\n{answer}"
            );
        }
    });
    (Some(source), asked)
}

#[test]
fn a_new_version_puts_itself_in_place() {
    let folder = std::env::temp_dir().join(format!("home-vault-updates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let (source, asked) = releases(&Arc::new(Mutex::new(GitHub::OnlyApi)));
    let mut app = App::new();
    app.register();
    app.computer.updates.replace(Some(folder.clone()));
    app.computer.releases.replace(source);
    wait(&mut app, |app| app.state().get_newer().ready);
    let heard = asked.lock().unwrap().join("\n");
    assert!(!heard.contains(env!("CARGO_PKG_VERSION")));
    app.shot("newer-ready");
    // Someone changes it before the person says yes.
    let setup = folder.join("HomeVault-Setup-99.1.0-x64.exe");
    std::fs::write(&setup, "another thing").unwrap();
    app.click("Update to 99.1.0");
    assert_eq!(*app.computer.updated.borrow(), None);
    let why = app.state().get_newer().why;
    assert!(why.en.starts_with("The installer is gone"), "{why:?}");
    // One press is enough, also when it has to come first.
    app.click("Try the update again");
    wait(&mut app, |app| app.computer.updated.borrow().is_some());
    assert_eq!(app.computer.updated.borrow().as_ref(), Some(&setup));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_update_waits_for_what_is_being_typed() {
    let folder = std::env::temp_dir().join(format!("home-vault-typed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let way = Arc::new(Mutex::new(GitHub::Slow));
    let (source, _) = releases(&way);
    let mut app = App::new();
    app.register();
    app.computer.updates.replace(Some(folder.clone()));
    app.computer.releases.replace(source);
    wait(&mut app, |app| app.state().get_newer().version == "99.1.0");
    app.click("Update to 99.1.0");
    assert!(app.state().get_newer().going);
    app.shot("newer-going");
    app.click("Add item");
    *way.lock().unwrap() = GitHub::Fine;
    wait(&mut app, |app| app.state().get_newer().ready);
    assert!(app.computer.updated.borrow().is_none());
    app.click("Cancel");
    wait(&mut app, |app| app.computer.updated.borrow().is_some());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_update_that_fails_says_why_and_can_be_tried_again() {
    let folder = std::env::temp_dir().join(format!("home-vault-again-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let way = Arc::new(Mutex::new(GitHub::Missing));
    let (source, asked) = releases(&way);
    let mut app = App::new();
    app.register();
    app.computer.updates.replace(Some(folder.clone()));
    app.computer.releases.replace(source);
    for (next, told) in [
        (GitHub::Missing, "GitHub does not have"),
        (GitHub::Damaged, "The file arrived damaged"),
        (GitHub::Breaks, "It could not be fetched"),
    ] {
        *way.lock().unwrap() = next;
        if next == GitHub::Missing {
            wait(&mut app, |app| !app.state().get_newer().why.en.is_empty());
            app.click("Settings");
            app.shot("newer-failed");
            app.click("Get it by hand");
            let page = app.computer.page.borrow().clone();
            assert_eq!(page, vault_client::newer::page("99.1.0"));
        } else {
            app.click("Try the update again");
        }
        wait(&mut app, |app| {
            let newer = app.state().get_newer();
            !newer.going && !newer.why.en.is_empty()
        });
        let newer = app.state().get_newer();
        assert!(newer.why.en.starts_with(told) && !newer.ready, "{newer:?}");
        assert!(!folder.exists());
    }
    let heard = asked.lock().unwrap().clone();
    let tries = heard.iter().filter(|one| one.contains("-x64.exe")).count();
    assert_eq!(tries, 9);

    *way.lock().unwrap() = GitHub::Fine;
    app.click("Try the update again");
    wait(&mut app, |app| app.computer.updated.borrow().is_some());
    let log = std::fs::read_to_string(app.home.path("update.log")).unwrap();
    for told in ["http 404", "not the one", "network", "is here", "starts"] {
        assert!(log.contains(told), "{told}: {log}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_new_version_is_only_told() {
    let (source, asked) = releases(&Arc::new(Mutex::new(GitHub::Fine)));
    let mut app = App::new();
    app.register();
    app.computer.releases.replace(source);
    wait(&mut app, |app| app.state().get_newer().version == "99.1.0");
    app.shot("newer-town");
    app.click("Settings");
    app.shot("newer-settings");
    app.click("See 99.1.0");
    let page = app.computer.page.borrow().clone();
    assert_eq!(page, vault_client::newer::page("99.1.0"));
    // It is known for the day, so nobody asks again.
    for _ in 0..3 {
        app.sent.borrow_mut().push(Cmd::Tick);
        app.settle();
    }
    let heard = asked.lock().unwrap().clone();
    // The versions, and the sums of the newest one.
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].contains("HomeVault") && !heard[0].contains(env!("CARGO_PKG_VERSION")));
    app.click("Say when there is a new version");
    assert_eq!(app.state().get_newer().version, "");
    assert!(!app.home.path("newest.json").exists());
}

/// A website with a blue sign for a logo. Keeps which of its pages were asked
/// for.
fn site_with_logo() -> (String, Arc<Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let lines = lines.map_while(|line| line.ok());
            let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let path = head[0].split(' ').nth(1).unwrap().to_owned();
            let sign = |colour: &str| {
                format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11" fill="{colour}"/><path fill="white" d="M10 6h4v12h-4z"/></svg>"#
                )
            };
            let answer = match path.as_str() {
                "/" => r#"<html><link rel="icon" href="/logo.svg">"#.to_owned(),
                "/logo.svg" => sign("blue"),
                "/mine.svg" => sign("green"),
                _ => "<html>Nothing".to_owned(),
            };
            heard.lock().unwrap().push(path);
            let long = answer.len();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-length: {long}\r\nconnection: close\r\n\r\n{answer}"
            );
        }
    });
    (address, asked)
}

#[test]
fn houses_carry_the_logos_of_their_websites() {
    let (site, asked) = site_with_logo();
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "Kd8-GitHub-vQ2m-xT7z", "");
    app.click("GitHub");
    app.click("Edit Website");
    app.write("Website", &format!("{site}/people/cino?token=1"));
    app.click("Save");
    app.sent.borrow_mut().push(Cmd::Tick);
    app.settle();
    let has_logo = |app: &App| app.state().get_logo().size().width > 0;
    assert!(!has_logo(&app));

    app.click("Settings");
    app.sheet("Security");
    let off = "Get the logos of websites";
    app.click("Get the logos of websites");
    let done = |app: &App| {
        let logos = app.state().get_logos();
        logos.on && !logos.busy
    };
    wait(&mut app, done);
    assert_eq!(app.state().get_logos().found, 1);
    app.shot("logos-settings");
    // Not the page that says who the person is there.
    assert_eq!(*asked.lock().unwrap(), ["/", "/logo.svg"]);
    app.click("Passwords");
    app.click("GitHub");
    assert!(has_logo(&app));
    app.shot("logos-house");

    // Kept for the next time, and nobody is asked again.
    app.with_ctrl("l");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    app.sent.borrow_mut().push(Cmd::Tick);
    app.settle();
    let town = app.ui.global::<Town>();
    let rows: Vec<_> = town.get_rows().iter().map(|row| row.houses).collect();
    let mut houses = rows.iter().flat_map(|row| row.iter());
    assert!(houses.all(|house| house.logo.size().width > 0));
    drop(town);
    app.shot("logos-town");
    assert_eq!(asked.lock().unwrap().len(), 2);

    // The person's own stays when the websites are not asked any more.
    app.click("GitHub");
    app.click("Add to this house");
    app.click("Another logo");
    app.write("Logo", &format!("{site}/nothing"));
    app.click("Save");
    assert_eq!(
        app.state().get_error(),
        "There is no logo that can be shown"
    );
    app.write("Logo", &format!("{site}/mine.svg"));
    app.click("Save");
    assert_eq!(app.state().get_error(), "");
    let kept = app.home.path("logos");
    assert!(kept.exists());
    app.click("Settings");
    app.sheet("Security");
    app.click(off);
    assert!(!kept.exists());
    app.click("Passwords");
    app.click("GitHub");
    assert!(has_logo(&app));
    app.shot("logos-own");
    app.click("Edit Logo");
    app.click("Delete");
    assert!(!has_logo(&app));
}

#[test]
fn a_new_master_password_logs_out_the_other_devices() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "Kd8-GitHub-vQ2m-xT7z", "");
    let login = |name: &str, password: &str| {
        let step = Session::login(&app.server, "cino", password, name).unwrap();
        let LoginStep::Done(session) = step else {
            panic!("there is no second step")
        };
        session
    };
    let (laptop, phone) = (login("Laptop", PASSWORD), login("Phone", PASSWORD));
    app.sent.borrow_mut().push(Cmd::Refresh);
    app.settle();
    let names = |app: &App| {
        let rows = app.state().get_devices();
        rows.iter()
            .map(|one| one.name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app)[1..], ["Laptop", "Phone"]);

    app.click("Settings");
    app.sheet("Logged in devices");
    app.shot("devices-settings");
    app.click("Log out Laptop");
    assert_eq!(names(&app)[1..], ["Phone"]);
    assert!(laptop.devices().is_err() && phone.devices().is_ok());

    let new = "seven quiet lamps by the river";
    app.sheet("Account");
    app.click("Change master password");
    app.write("Current password", "not the password");
    app.write("New password", new);
    app.write("New password again", new);
    app.shot("password-change");
    app.click("Change password");
    assert_eq!(app.state().get_error(), "The master password is wrong");
    app.write("Current password", PASSWORD);
    app.click("Change password");
    assert_eq!(app.state().get_error(), "");
    assert!(app.state().get_changing() == StepChange::None);
    assert_eq!(names(&app).len(), 1);
    assert!(phone.devices().is_err());

    // This one stays, and opens with the new one.
    app.with_ctrl("l");
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    assert!(app.state().get_stage() == Stage::Locked);
    app.write("Master password", new);
    app.click("Unlock");
    assert!(app.state().get_stage() == Stage::Open);
    assert_eq!(app.state().get_total(), 1);
}

#[test]
fn a_vault_opens_while_its_server_is_out_of_reach() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "Kd8-GitHub-vQ2m-xT7z", TOTP);
    let copy = app.home.path("server-copy");
    let sealed = std::fs::read(&copy).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("GitHub"));
    let open = |app: &mut App| {
        app.with_ctrl("l");
        app.write("Master password", PASSWORD);
        app.click("Unlock");
        app.state().get_stage() == Stage::Open
    };

    app.lose_server();
    assert!(open(&mut app));
    assert!(app.state().get_is_away() && app.state().get_total() == 1);
    app.shot("away");
    app.click("GitHub");
    app.click("Copy Password");
    assert_eq!(*app.computer.copied.borrow(), "Kd8-GitHub-vQ2m-xT7z");
    // A change needs the server, and nothing is lost by trying.
    app.sent.borrow_mut().push(Cmd::SetValue {
        key: "notes".into(),
        value: "of the office".into(),
    });
    app.settle();
    let error = app.state().get_error();
    assert!(error.starts_with("The server cannot be reached"), "{error}");
    app.click("Try again");
    assert!(app.state().get_is_away());

    app.find_server();
    app.click("Try again");
    assert!(!app.state().get_is_away() && app.state().get_devices().row_count() == 1);

    // A device that was taken out keeps nothing.
    let step = Session::login(&app.server, "cino", PASSWORD, "Phone").unwrap();
    let LoginStep::Done(phone) = step else {
        panic!("there is no second step")
    };
    let devices = phone.devices().unwrap();
    let this = devices.iter().find(|one| !one.current).unwrap();
    phone.remove_device(this.id).unwrap();
    assert!(!open(&mut app) && !copy.exists());
}

#[test]
fn changes_on_two_devices_come_together() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "Kd8-GitHub-vQ2m-xT7z", "");
    let step = Session::login(&app.server, "cino", PASSWORD, "Phone").unwrap();
    let LoginStep::Done(phone) = step else {
        panic!("there is no second step")
    };
    let vault = phone.unlock(PASSWORD).unwrap();
    let mut entries = vault.items().unwrap();
    let mut draft = vault_client::Draft::of(&entries[0]);
    draft.username = "cino@phone".into();
    draft.password = "Rw4-phone-nB6c-pL9s".into();
    draft.save(&vault, &mut entries).unwrap();

    // The app does not know of it yet.
    app.click("GitHub");
    for (key, value) in [
        ("notes", "of the office"),
        ("password", "Zt5-desk-hJ3k-mV8q"),
    ] {
        app.sent.borrow_mut().push(Cmd::SetValue {
            key: key.into(),
            value: value.into(),
        });
        app.settle();
        assert_eq!(app.state().get_error(), "");
    }
    let entry = vault.items().unwrap().remove(0);
    let draft = vault_client::Draft::of(&entry);
    assert_eq!(draft.username, "cino@phone");
    assert_eq!(draft.notes, "of the office");
    assert_eq!(draft.password, "Zt5-desk-hJ3k-mV8q");
    let old = &entry.item.own.old;
    let old: Vec<_> = old.iter().map(|one| one.password.as_str()).collect();
    assert_eq!(old, ["Rw4-phone-nB6c-pL9s", "Kd8-GitHub-vQ2m-xT7z"]);
}

#[test]
fn the_vault_locks_together_with_the_computer() {
    let mut app = App::new();
    app.register();
    let lock = |app: &mut App, on| {
        app.computer.locked.set(on);
        app.sent.borrow_mut().push(Cmd::Tick);
        app.settle();
        app.state().get_stage() == Stage::Locked
    };
    // Only when it was asked for.
    assert!(!lock(&mut app, true) && !lock(&mut app, false));
    app.click("Settings");
    app.sheet("Security");
    app.click("Lock together with Windows");
    app.shot("lock-settings");
    assert!(!lock(&mut app, false) && lock(&mut app, true));
}

#[test]
fn the_app_stays_and_starts_only_when_it_is_told_to() {
    let mut app = App::new();
    app.register();
    app.click("Settings");
    app.sheet("The app on this computer");
    let now = |app: &App| {
        let state = app.state();
        (state.get_tray(), state.get_starts(), state.get_hides())
    };
    assert_eq!(now(&app), (false, false, false));
    app.shot("app-settings");
    // Starting without a window needs the icon beside the clock.
    app.click("Start with the computer");
    assert_eq!(now(&app), (true, true, false));
    assert!(app.computer.starts.get());
    app.click("Stay when the window is closed");
    assert_eq!(now(&app), (false, false, false));
    assert!(!app.computer.starts.get());
    app.click("Stay when the window is closed");
    app.sheet("Security");
    app.click("Hide from screenshots");
    assert_eq!(now(&app), (true, false, true));
    // It is about this computer, not about who uses it.
    app.desk = Desk::new(app.home.clone(), Box::new(Copied(app.computer.clone())));
    app.sent.borrow_mut().push(Cmd::Start);
    app.settle();
    assert_eq!(now(&app), (true, false, true));
}

#[test]
fn the_vault_stays_open_until_it_is_locked_by_hand() {
    let mut app = App::new();
    app.register();
    let restart = |app: &mut App| {
        app.desk = Desk::new(app.home.clone(), Box::new(Copied(app.computer.clone())));
        app.sent.borrow_mut().push(Cmd::Start);
        app.settle();
        app.state().get_stage() == Stage::Open
    };
    let kept = app.home.path("stay.json");
    let settings = |app: &mut App| {
        app.click("Settings");
        app.sheet("Security");
    };
    assert!(!restart(&mut app));
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    settings(&mut app);
    app.click("Stay open on this computer");
    app.write("Master password", "not the password");
    app.click_below("Turn on");
    assert_eq!(app.state().get_error(), "The master password is wrong");
    assert!(!kept.exists());
    app.write("Master password", PASSWORD);
    app.shot("stay-dialog");
    app.click_below("Turn on");
    assert!(app.state().get_stays() && kept.exists());
    app.shot("stay-settings");
    assert!(restart(&mut app));

    // Locking by hand counts, also after a restart, and once.
    app.with_ctrl("l");
    assert!(!kept.exists() && !restart(&mut app));
    app.sent.borrow_mut().push(Cmd::Tick);
    app.settle();
    assert!(app.state().get_stage() == Stage::Locked);
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    assert!(restart(&mut app));

    // Another person cannot use the file.
    app.computer.person.set(0x11);
    assert!(!restart(&mut app) && !kept.exists());
    app.computer.person.set(0x5a);
    app.write("Master password", PASSWORD);
    app.click("Unlock");
    settings(&mut app);
    app.click("Stay open on this computer");
    assert!(!kept.exists() && !restart(&mut app));
}

#[test]
fn many_items_stand_in_a_cabinet() {
    let mut app = App::new();
    app.register();
    app.add("Router", "admin", "admin", "");
    assert!(!app.state().get_cabinet());
    // A lot of them come from another device.
    let step = Session::login(&app.server, "cino", PASSWORD, "Phone").unwrap();
    let LoginStep::Done(phone) = step else {
        panic!("there is no second step")
    };
    let vault = phone.unlock(PASSWORD).unwrap();
    let names = [
        "GitHub",
        "GitLab",
        "Figma",
        "Notion",
        "Slack",
        "MoMo",
        "PayPal",
        "Techcombank",
        "Shopee",
        "Netflix",
        "Spotify",
        "Steam",
    ];
    let mut none = Vec::new();
    for at in 0..130 {
        let turn = at / names.len();
        let draft = vault_client::Draft {
            login: true,
            name: match turn {
                0 => names[at].into(),
                _ => format!("{} {}", names[at % names.len()], turn + 1),
            },
            username: "cino@example.com".into(),
            password: format!("Kd8-{at}-vQ2m-xT7z-Rw"),
            ..Default::default()
        };
        draft.save(&vault, &mut none).unwrap();
    }
    app.sent.borrow_mut().push(Cmd::Refresh);
    app.settle();
    assert_eq!(app.state().get_items().row_count(), 131);
    assert!(app.state().get_cabinet());
    app.shot("cabinet");
    // Only those that can be seen are made.
    let drawers = names.iter().map(|name| app.all(name).len()).sum::<usize>();
    assert!(drawers < 12, "{drawers}");

    app.write("Search the vault", "router");
    app.shot("cabinet-found");
    app.click("Router");
    assert_eq!(app.state().get_detail().name, "Router");
    assert!(app.state().get_inside());
    app.click("Back to the cabinet");
    app.click("Show the town");
    assert!(!app.state().get_cabinet());
}

#[test]
fn what_was_deleted_or_changed_can_be_had_back() {
    let mut app = App::new();
    app.register();
    app.add("GitHub", "cino", "first-Pass1", "");

    // A website takes no symbols, and nothing longer than 12.
    app.click("GitHub");
    app.click("Edit Password");
    app.click("Make new");
    assert_eq!(app.state().get_editing_text().len(), 20);
    app.click("Symbols");
    for _ in 0..4 {
        app.click("Shorter");
    }
    let made = app.state().get_editing_text();
    assert_eq!(made.len(), 12);
    assert!(made.chars().all(|c| c.is_ascii_alphanumeric()), "{made}");
    app.shot("house-make");
    app.click("Save");
    let old = app.state().get_old();
    assert_eq!(old.row_count(), 1);
    assert_eq!(old.row_data(0).unwrap().value, "");
    app.click("Show old passwords");
    let label = old.row_data(0).unwrap().label.en;
    app.click(&format!("Show {label}"));
    let seen = app.state().get_old().row_data(0).unwrap().value;
    assert_eq!(seen, "first-Pass1");
    app.click(&format!("Copy {label}"));
    assert_eq!(*app.computer.copied.borrow(), "first-Pass1");
    app.shot("house-old");

    app.click("Delete item");
    app.click("Delete");
    assert_eq!(app.state().get_total(), 0);
    app.click("Settings");
    app.sheet("Trash");
    app.shot("trash-settings");
    app.click("Put back GitHub");
    assert_eq!(app.state().get_total(), 1);
    assert_eq!(app.state().get_trash().row_count(), 0);
}

#[test]
fn a_bank_card_is_added_in_the_form() {
    let mut app = App::new();
    app.register();
    app.click("Add item");
    app.click("Bank card");
    app.write("Name", "Visa");
    app.write("Card number", "4111 1111 1111 1111");
    app.write("Name on the card", "CINO");
    app.write("Month it expires", "09");
    app.write("Year it expires", "2030");
    app.write("CVV", "123");
    app.shot("form-card");
    app.click("Save");
    app.click("Visa");
    assert_eq!(app.state().get_first().value, "CINO");
    assert!(app.state().get_safe().filled);
    app.shot("house-card");
}

/// Classic: the same vault without a town. The streets are groups of a library.
#[test]
fn classic_shows_the_vault_as_a_library() {
    let mut app = App::new();
    app.register();
    app.click("Appearance");
    app.click("Classic");
    app.shot("classic-looks");
    app.click("Appearance");
    let classic = |app: &App| app.ui.global::<Theme>().get_classic();
    assert!(classic(&app));
    let kept = std::fs::read_to_string(app.home.path("material")).unwrap();
    assert!(kept.starts_with("9 "), "{kept}");
    app.shot("classic-empty");

    let groups = [
        (
            "Work",
            vec!["Company mail", "GitHub", "Board", "Figma", "Server"],
        ),
        ("Money", vec!["City bank", "PayPal", "Insurance"]),
        ("Shops", vec!["Books", "Market shop", "Train tickets"]),
        ("Home", vec!["Wi-Fi", "Camera", "Netflix", "Electricity"]),
    ];
    for (group, items) in &groups {
        app.click("New group");
        app.write("Name of the group", group);
        app.click("Save group");
        for name in items {
            let password = match *name {
                "Market shop" | "Books" => "Mua-sam-vui-ve-9".to_owned(),
                "Camera" => "camera1".to_owned(),
                _ => format!("Kd8-{name}-vQ2m-xT7z"),
            };
            let totp = if *name == "City bank" { TOTP } else { "" };
            app.add(name, "ann@example.com", &password, totp);
            let one = app.state().get_items().iter().find(|one| one.name == *name);
            let at = app.state().get_groups().row_count() as i32 - 1;
            let at = at.min(groups.iter().position(|one| one.0 == *group).unwrap() as i32);
            app.state().invoke_move_to(one.unwrap().id, at);
            app.settle();
        }
    }
    let names = |app: &App| -> Vec<(String, usize)> {
        let groups = app.state().get_groups();
        let row = |one: GroupRow| (one.name.en.to_string(), one.items.row_count());
        groups.iter().map(row).collect()
    };
    let expected = [("Work", 5), ("Money", 3), ("Shops", 3), ("Home", 4)];
    let expected: Vec<_> = expected
        .map(|(name, count)| (name.to_owned(), count))
        .into();
    assert_eq!(names(&app), expected);
    app.keys([Key::Escape]);
    app.shot("classic-library");

    // The card beside it.
    app.click("City bank");
    assert_eq!(app.state().get_detail().name, "City bank");
    app.click("Copy Password");
    assert_eq!(*app.computer.copied.borrow(), "Kd8-City bank-vQ2m-xT7z");
    app.click("Copy one-time code");
    assert_eq!(app.computer.copied.borrow().len(), 6);
    app.click("Add to this item");
    app.shot("classic-add");
    if app.all("2FA recovery codes").is_empty() || app.all("Add a hidden field").is_empty() {
        // The narrow picture made the card anew, with its menu closed.
        app.click("Add to this item");
    }
    app.click("2FA recovery codes");
    app.write("Recovery codes", "4f7a-91cc 88de-02ab c03f-77e1 19bd-e5f0");
    app.click("Save");
    app.click("Show recovery codes");
    app.click("88de-02ab. Copy and mark as used");
    assert_eq!(app.state().get_codes_left(), 3);
    app.shot("classic-card");
    app.click("Add to this item");
    app.click("Add a hidden field");
    app.write("Name of the hidden field", "PIN");
    app.write("What to hide", "2468");
    app.click("Save");
    app.click("Copy PIN");
    assert_eq!(*app.computer.copied.borrow(), "2468");
    app.click("Edit PIN");
    app.shot("classic-edit");
    app.click("Delete");
    assert!(app.all("Copy PIN").is_empty());
    app.click("Edit item");
    app.write("User name", "ann");
    app.click("Save");
    assert_eq!(app.state().get_first().value, "ann");

    // The arrow keys go through the groups as they stand there.
    cino_ui::render::render(app.ui.window(), 1100, 700, 1.0, Duration::ZERO).unwrap();
    let chosen = |app: &App| app.state().get_detail().name.to_string();
    app.click("Board");
    app.keys([Key::RightArrow]);
    assert_eq!(chosen(&app), "Company mail");
    app.keys([Key::DownArrow]);
    assert_eq!(chosen(&app), "Insurance");
    app.keys([Key::UpArrow, Key::LeftArrow, Key::LeftArrow]);
    assert_eq!(chosen(&app), "Board");

    // A reused password is told, and can be changed at once.
    app.click("Books");
    app.shot("classic-twin");
    app.click("Make a new password");
    let new = app.state().get_editing_text().to_string();
    app.shot("classic-password");
    app.click("Save");
    app.click("Copy Password");
    assert_eq!(*app.computer.copied.borrow(), new);

    // An agent, and everything back from it.
    app.click("Agent");
    app.click("Add agent");
    app.write("Agent name", "codex");
    app.click("Add");
    app.click("Done");
    app.click("Passwords");
    app.click("GitHub");
    app.click("Add to this item");
    app.click("Let an agent use it");
    app.click("Auto");
    app.click("Done");
    app.shot("classic-shared");
    app.click("Agent");
    app.shot("classic-agents");
    let guest = app.state().get_guests().row_data(0).unwrap().id;
    app.click("Passwords");
    app.state().invoke_go("agent".into(), guest);
    app.settle();
    assert_eq!(app.state().get_items().row_count(), 1);
    app.shot("classic-agent");
    app.click("Take all back");
    app.click("Take all back");
    app.click("Show all");
    assert_eq!(app.state().get_items().row_count(), 15);

    // Large words, and the colours of a contrast theme.
    app.click("City bank");
    app.ui.global::<Theme>().set_text_scale(1.5);
    app.shot("classic-large");
    app.ui.global::<Theme>().set_text_scale(1.0);
    app.ui.global::<Theme>().set_high_contrast(true);
    app.shot("classic-contrast");
    app.ui.global::<Theme>().set_high_contrast(false);
    app.keys([Key::Escape]);

    // A group gets another name, and goes without its items.
    app.click("Edit group Shops");
    app.write("Name of the group", "Buying");
    app.shot("classic-group");
    if app.all("Save group").is_empty() {
        app.click("Edit group Shops");
        app.write("Name of the group", "Buying");
    }
    app.click("Save group");
    app.click("Edit group Buying");
    app.click("Remove group");
    app.click("Remove group");
    assert_eq!(names(&app).last().unwrap(), &("No group yet".to_owned(), 3));

    // The search narrows the library itself.
    app.with_ctrl("f");
    app.keys("ba".chars().map(String::from));
    app.shot("classic-search");
    assert_eq!(names(&app), [("Money".to_owned(), 1)]);
    app.keys([Key::Escape]);
    app.keys("xyz".chars().map(String::from));
    app.shot("classic-nothing");
    app.keys([Key::Escape]);
    app.click("Settings");
    app.shot("classic-settings");
    app.click("Passwords");
    app.with_ctrl("l");
    app.shot("classic-locked");
    app.write("Master password", PASSWORD);
    app.click("Unlock");

    // Back in a material the town is there again.
    app.click("Appearance");
    app.click("Porcelain");
    assert!(!classic(&app));
    app.click("Appearance");
    app.click("Money");
    assert_eq!(app.ui.global::<Town>().get_street_on(), 1);
}
