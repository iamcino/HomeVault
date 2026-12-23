//! The real window against a real server and broker. Only the screen, the
//! clipboard and the program of the agent are not there.

use std::{
    cell::RefCell, net::SocketAddr, path::PathBuf, rc::Rc, sync::Arc, thread, time::Duration,
};

use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, Model};
use uuid::Uuid;
use vault_cli::{
    broker,
    home::Home,
    wire::{self, Answer, Ask, What},
    Result,
};
use vault_client::Lasts;
use vault_server::{
    http::{now, router, App as Server},
    mail::Outbox,
    store::Store,
};

use crate::{
    desk::{Clipboard, Cmd, Desk},
    show::{self, *},
};

const PASSWORD: &str = "correct horse battery";
const TOTP: &str = "JBSWY3DPEHPK3PXP";

struct Copied(Rc<RefCell<String>>);

impl Clipboard for Copied {
    fn set(&mut self, text: &str) -> Result<()> {
        self.0.replace(text.into());
        Ok(())
    }
    fn clear(&mut self, text: &str) {
        let mut copied = self.0.borrow_mut();
        if *copied == text {
            copied.clear();
        }
    }
}

struct App {
    ui: AppWindow,
    desk: Desk,
    sent: Rc<RefCell<Vec<Cmd>>>,
    copied: Rc<RefCell<String>>,
    home: Home,
    folder: PathBuf,
    server: String,
    invite: String,
    _runtime: tokio::runtime::Runtime,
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
        let server = Arc::new(Server {
            store,
            limit: Default::default(),
            mail: Outbox::off(),
            behind_proxy: false,
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move {
            let service = router(server).into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, service).await
        });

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
        ui.show().unwrap();
        let copied = Rc::default();
        let mut app = Self {
            desk: Desk::new(home.clone(), Box::new(Copied(Rc::clone(&copied)))),
            ui,
            sent,
            copied,
            home,
            folder,
            server: address,
            invite,
            _runtime: runtime,
        };
        app.settle();
        app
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

    /// Pictures of the screens, to look at: set HOME_VAULT_SHOTS to a folder.
    fn shot(&self, name: &str) {
        let Some(folder) = std::env::var_os("HOME_VAULT_SHOTS").map(PathBuf::from) else {
            return;
        };
        // It is about the step before.
        self.state().set_toast_shown(false);
        let mut sizes = vec![(name.to_owned(), 1100, 700)];
        sizes.push((format!("{name}-narrow"), 560, 640));
        for (name, width, height) in sizes {
            for variant in cino_ui::render::VARIANTS {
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
    app.shot("login");
    app.write("Master password", "x");
    app.write("Server address", "http://127.0.0.1:1");
    app.click("Log in");
    assert!(app.state().get_error().contains("cannot be reached"));
    assert!(!app.state().get_busy());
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
    let password = |app: &App| {
        let fields = app.state().get_fields();
        let field = fields.iter().find(|one| one.key == "password");
        field.unwrap().value.to_string()
    };
    assert_eq!(password(&app), "");
    app.click("Show");
    assert_eq!(password(&app), "s3cret-of-github");
    app.click("Copy Password");
    assert_eq!(*app.copied.borrow(), "s3cret-of-github");
    assert_eq!(app.state().get_code().len(), 6);
    app.click("Cloudflare");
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
    app.shot("ticket");
    app.click("Done");
    app.click("Passwords");
    app.click("GitHub");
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
    app.click("Show");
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
