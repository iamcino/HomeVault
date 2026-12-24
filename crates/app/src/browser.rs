//! What browsers may ask of the open vault. The extension keeps nothing: it
//! asks here, over the socket that `host` passes messages to.
//!
//! The questions themselves are in `vault_client::site`.

use std::{
    io::BufReader,
    sync::mpsc::{self, Sender},
    thread,
    time::Duration,
};

use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use vault_agents::{home::Home, wire, Result};
use vault_client::{plain, site::Call, Vault};
use vault_core::{
    code::Code,
    link::{greeting, Greeting, Link, To},
};

/// The name of the app's socket.
pub const APP: &str = "app";
const FILE: &str = "browsers";

/// One line from the extension.
#[derive(Deserialize)]
#[serde(untagged)]
enum Line {
    /// Needs no key, and tells nothing that is worth one.
    Open {
        ask: Simple,
    },
    Sealed(Sealed),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Simple {
    State,
    /// Brings the window up, so that people can unlock it.
    Show,
}

#[derive(Deserialize)]
pub struct Sealed {
    /// Which browser it is from.
    pub id: String,
    /// Counts up, so that nothing is taken twice.
    n: u64,
    #[serde(rename = "box")]
    sealed: String,
}

/// What a connection asks of the thread that has the vault.
pub enum Asked {
    State,
    Show,
    Sealed(Greeting, Sealed),
}

pub struct Question {
    pub asked: Asked,
    pub answer: Sender<Value>,
}

/// Listens until the app ends. `None` when the app runs already.
pub fn serve(home: &Home, ask: impl Fn(Question) + Clone + Send + 'static) -> Result<Option<()>> {
    use interprocess::local_socket::prelude::*;
    let Some(listening) = wire::listen(home, APP)? else {
        return Ok(None);
    };
    thread::spawn(move || {
        for stream in listening.listener.incoming() {
            let Ok(stream) = stream else {
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            let ask = ask.clone();
            // Failing here means that the browser went away.
            thread::spawn(move || talk(BufReader::new(stream), ask).map_err(|why| why.to_string()));
        }
    });
    Ok(Some(()))
}

/// For when people start the app a second time.
pub fn show_running(home: &Home) -> Result<()> {
    use interprocess::local_socket::prelude::*;
    let mut stream = interprocess::local_socket::Stream::connect(wire::name(home, APP)?)?;
    wire::send(&mut stream, &json!({ "ask": "show" }))?;
    // The answer comes once it is done.
    let mut stream = BufReader::new(stream);
    for _ in 0..2 {
        wire::receive::<Value>(&mut stream)?;
    }
    Ok(())
}

fn talk(
    mut stream: BufReader<interprocess::local_socket::Stream>,
    ask: impl Fn(Question),
) -> Result<()> {
    let greeting = greeting()?;
    let hello = json!({ "greeting": BASE64.encode(&greeting) });
    wire::send(stream.get_mut(), &hello)?;
    let mut last = 0;
    while let Some(line) = wire::receive::<Line>(&mut stream)? {
        let (asked, number) = match line {
            Line::Open { ask: Simple::State } => (Asked::State, None),
            Line::Open { ask: Simple::Show } => (Asked::Show, None),
            Line::Sealed(sealed) if sealed.n <= last => return Ok(()),
            Line::Sealed(sealed) => {
                last = sealed.n;
                (Asked::Sealed(greeting, sealed), Some(last))
            }
        };
        let (answer, answers) = mpsc::channel();
        ask(Question { asked, answer });
        let mut answer = answers.recv()?;
        if let Some(number) = number {
            answer["n"] = number.into();
        }
        wire::send(stream.get_mut(), &answer)?;
    }
    Ok(())
}

/// A browser that people paired with this app.
#[derive(Clone, Serialize, Deserialize)]
pub struct Paired {
    pub id: String,
    pub name: String,
    code: String,
}

/// All of them. The file can only be read while the vault is open.
#[derive(Default)]
pub struct Browsers {
    pub paired: Vec<Paired>,
    /// Shown to people, and not used by a browser yet.
    pub offered: Option<Paired>,
}

impl Browsers {
    pub fn load(home: &Home, vault: &Vault) -> Self {
        let read = || {
            let sealed = std::fs::read(home.path(FILE)).ok()?;
            serde_json::from_slice(&vault.unseal(FILE, &sealed).ok()?).ok()
        };
        Self {
            paired: read().unwrap_or_default(),
            offered: None,
        }
    }

    fn save(&self, home: &Home, vault: &Vault) -> Result<()> {
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(&self.paired)?);
        std::fs::write(home.path(FILE), vault.seal(FILE, &plain)?)?;
        Ok(())
    }

    pub fn forget_all(home: &Home) {
        let _ = std::fs::remove_file(home.path(FILE));
    }

    /// The code that people copy into the extension.
    pub fn offer(&mut self) -> Result<String> {
        let code = Code::generate()?;
        let text = code.to_text().to_string();
        self.offered = Some(Paired {
            id: Link::id(&code),
            name: String::new(),
            code: text.clone(),
        });
        Ok(text)
    }

    pub fn forget(&mut self, home: &Home, vault: &Vault, id: &str) -> Result<()> {
        self.paired.retain(|one| one.id != id);
        self.save(home, vault)
    }

    fn link(&self, id: &str) -> Option<Link> {
        let mut all = self.paired.iter().chain(&self.offered);
        let paired = all.find(|one| one.id == id)?;
        Some(Link::new(&Code::parse(&paired.code).ok()?))
    }

    /// Opens a message, hands it to `work`, and seals what comes out.
    pub fn answer(
        &self,
        greeting: &Greeting,
        message: &Sealed,
        work: impl FnOnce(Call) -> Result<Value>,
    ) -> Value {
        let Some(link) = self.link(&message.id) else {
            return json!({ "error": "unknown" });
        };
        let call = BASE64
            .decode(message.sealed.as_bytes())
            .ok()
            .and_then(|sealed| link.open(To::App, greeting, message.n, &sealed).ok());
        let Some(call) = call else {
            return json!({ "error": "unreadable" });
        };
        let answer = serde_json::from_slice(&call)
            .map_err(|_| "the extension is newer or older than the app".into())
            .and_then(work)
            .unwrap_or_else(|why| json!({ "failed": why.to_string() }));
        let plain = zeroize::Zeroizing::new(answer.to_string());
        match link.seal(To::Browser, greeting, message.n, plain.as_bytes()) {
            Ok(sealed) => json!({ "box": BASE64.encode(&sealed) }),
            Err(_) => json!({ "error": "unreadable" }),
        }
    }

    /// The first message from a new browser. From then on it is remembered.
    pub fn meet(&mut self, home: &Home, vault: &Vault, id: &str, name: &str) -> Result<bool> {
        let Some(mut new) = self.offered.take_if(|one| one.id == id) else {
            return Ok(false);
        };
        new.name = plain(name).chars().take(40).collect();
        self.paired.push(new);
        self.save(home, vault)?;
        Ok(true)
    }
}
