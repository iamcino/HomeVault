//! What `hv` and the broker say to each other: one JSON value per line, over a
//! socket that only exists on this machine.

use std::{
    fs::{File, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use interprocess::local_socket::{prelude::*, Listener, ListenerOptions, Name, Stream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;
use vault_api::Blob;
use vault_client::Lasts;
use vault_core::passkey::{Registration, Signed};

use crate::{
    home::Home,
    reference::{Field, Reference},
    Result, TICKET,
};

const MAX_LINE: u64 = 64 * 1024 * 1024;
pub const BROKER: &str = "broker";
const START: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize)]
pub struct Call {
    /// A broker left over from before an update makes way for a new one.
    pub version: String,
    pub ask: Ask,
}

/// What a value is for.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// It stays on this machine, or the owner knows that it does not.
    Use,
    /// It changes something for an agent elsewhere, so the owner is asked even
    /// for items that the agent may use by itself.
    Change,
    /// A browser elsewhere gets it. Only for items shared for that.
    Login,
    /// The one-time code for a login that was just allowed.
    LoginCode,
}

/// What a page asks of a passkey. The gateway made sure that the page may.
#[derive(Serialize, Deserialize)]
pub struct PasskeyUse {
    pub ticket: String,
    pub item: String,
    pub rp_id: String,
    pub purpose: String,
    pub command: String,
    /// How many seconds to wait for the owner.
    pub wait: u64,
}

/// How a request fails when the owner says no, or says nothing.
pub const NOT_WAITING: &str = "the agent is no longer waiting";
pub const SAID_NO: &str = "the owner said no";
/// An agent that gets files has no way to ask.
pub const CANNOT_ASK: &str = "this needs a yes from the owner, and a file cannot carry the question. Ask them to do it or to connect you another way";
pub const NO_ANSWER: &str = "the owner did not answer in time";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// Whether the ticket belongs to an agent of this machine.
    Known {
        ticket: String,
    },
    /// This agent is gone, and what the broker holds of it must go too.
    Forget {
        ticket: String,
    },
    /// The vault was replaced, so nothing that the broker holds counts.
    ForgetAll,
    /// One item, by name or id.
    Item {
        ticket: String,
        item: String,
    },
    Find {
        ticket: String,
        query: String,
        skip: usize,
        limit: usize,
    },
    /// All values one command needs, so the owner is asked once.
    Fill {
        ticket: String,
        references: Vec<Reference>,
        purpose: String,
        command: String,
        /// How many seconds to wait for the owner.
        wait: u64,
        what: What,
    },
    /// Makes a passkey, which the owner saves in the item.
    NewPasskey {
        about: PasskeyUse,
        user_id: String,
        user_name: String,
        /// The site has these already and wants no second one.
        exclude: Vec<String>,
    },
    SignPasskey {
        about: PasskeyUse,
        client_data: String,
        /// Those that the site would take. When empty, any for the site.
        allow: Vec<String>,
    },
    /// One approval for a whole piece of work.
    Plan {
        ticket: String,
        items: Vec<String>,
        lasts: Lasts,
        purpose: String,
        /// How many seconds to wait for the owner.
        wait: u64,
    },
    /// Ends what the owner allowed an agent for longer than once.
    StopPlans {
        agent: Uuid,
        /// Only for this item. Without it, for all.
        item: Option<Uuid>,
    },
    /// Requests that wait for the owner.
    Waiting,
    Decide {
        request: Uuid,
        sealed: Blob,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Item(FoundItem),
    /// Until when it lasts, unless it is until the owner stops it.
    Planned(Option<u64>),
    NewPasskey(Registration),
    Signed(Signed),
    Found(Found),
    Filled(Vec<Filled>),
    /// Comes before the real answer when the owner has to approve.
    Asking,
    Waiting(Vec<Waiting>),
    Done,
    Failed(String),
    OtherVersion,
}

#[derive(Serialize, Deserialize)]
pub struct Found {
    pub items: Vec<FoundItem>,
    pub total: usize,
    /// Items that did not come from the owner unchanged.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub damaged: usize,
}

fn is_zero(number: &usize) -> bool {
    *number == 0
}

#[derive(Serialize, Deserialize)]
pub struct FoundItem {
    #[serde(default, skip_serializing_if = "Uuid::is_nil")]
    pub id: Uuid,
    #[serde(rename = "ref")]
    pub reference: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    pub fields: Vec<Field>,
    /// The owner is asked before each use.
    /// Whether the owner has to approve the next use.
    pub asks: bool,
    /// Whether the agent can log in with it in a browser of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    /// The sites that the item has a passkey for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passkeys: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Filled {
    pub value: String,
    /// For a one-time code: the seconds until it stops working.
    pub seconds: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Waiting {
    pub request: Uuid,
    pub agent: Uuid,
    pub sealed: Blob,
}

/// Asks the broker, and starts it when it is not running.
pub fn ask(home: &Home, ask: Ask, on_asking: impl Fn()) -> Result<Answer> {
    let call = Call {
        version: env!("CARGO_PKG_VERSION").into(),
        ask,
    };
    let started = Instant::now();
    loop {
        let mut stream = BufReader::new(connect(home)?);
        let mut answer = send(stream.get_mut(), &call).and_then(|()| receive(&mut stream));
        // A broker that stops at this moment still takes the connection. It
        // did nothing with the call, so it is safe to ask the next one.
        let stopped = matches!(answer, Err(_) | Ok(None | Some(Answer::OtherVersion)));
        if stopped && started.elapsed() < START {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        if let Ok(Some(Answer::Asking)) = answer {
            on_asking();
            answer = receive(&mut stream);
        }
        return match answer {
            Ok(Some(Answer::Failed(why))) => Err(why.into()),
            Ok(None | Some(Answer::OtherVersion)) | Err(_) => {
                Err("the broker stopped before it answered. Try again".into())
            }
            Ok(Some(answer)) => Ok(answer),
        };
    }
}

/// Like `ask`, but `None` when no broker runs.
pub fn ask_running(home: &Home, what: Ask) -> Result<Option<Answer>> {
    match Stream::connect(name(home, BROKER)?) {
        Ok(_) => ask(home, what, || {}).map(Some),
        Err(_) => Ok(None),
    }
}

/// Stops the broker, if one runs, the way a newer version would.
pub fn stop(home: &Home) -> Result<()> {
    if let Ok(stream) = Stream::connect(name(home, BROKER)?) {
        let mut stream = BufReader::new(stream);
        let call = Call {
            version: "stop".into(),
            ask: Ask::Waiting,
        };
        // It may be stopping already, and then it does not answer.
        let _ = send(stream.get_mut(), &call).and_then(|()| receive::<Answer>(&mut stream));
    }
    // An update can only replace the program once it no longer runs.
    let lock = File::create(home.path("broker.lock"))?;
    let started = Instant::now();
    while lock.try_lock().is_err() {
        if started.elapsed() > START {
            return Err("the broker did not stop".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub fn send(stream: &mut impl Write, value: &impl Serialize) -> Result<()> {
    let mut line = zeroize::Zeroizing::new(serde_json::to_vec(value)?);
    line.push(b'\n');
    stream.write_all(&line)?;
    Ok(stream.flush()?)
}

/// `None` when the other side is done.
pub fn receive<T: DeserializeOwned>(stream: &mut impl BufRead) -> Result<Option<T>> {
    let mut line = zeroize::Zeroizing::new(Vec::new());
    match stream.take(MAX_LINE).read_until(b'\n', &mut line) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(serde_json::from_slice(&line)?)),
        // How Windows reports that the other side is gone.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// A program that others on this computer can talk to. It keeps its place as
/// long as the file is open.
pub struct Listening {
    pub listener: Listener,
    _lock: File,
}

/// `None` when another program has the place already.
pub fn listen(home: &Home, who: &str) -> Result<Option<Listening>> {
    let lock = File::create(home.path(&format!("{who}.lock")))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    let socket = home.path(&format!("{who}.sock"));
    // Holding the lock means that a socket still here is a leftover.
    #[cfg(unix)]
    let _ = std::fs::remove_file(&socket);
    let listener = ListenerOptions::new()
        .name(name(home, who)?)
        .create_sync()?;
    #[cfg(unix)]
    std::fs::set_permissions(&socket, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    #[cfg(not(unix))]
    let _ = socket;
    Ok(Some(Listening {
        listener,
        _lock: lock,
    }))
}

#[cfg(unix)]
pub fn name(home: &Home, who: &str) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    home.path(&format!("{who}.sock"))
        .to_fs_name::<GenericFilePath>()
}

/// Pipes on Windows share one list of names, so the folder is part of it.
#[cfg(windows)]
pub fn name(home: &Home, who: &str) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    use sha2::{Digest, Sha256};
    let folder = Sha256::digest(home.path("").as_os_str().as_encoded_bytes());
    let folder = data_encoding::HEXLOWER.encode(&folder[..16]);
    let who = match who {
        "broker" => String::new(),
        other => format!("{other}-"),
    };
    format!("home-vault-{who}{folder}").to_ns_name::<GenericNamespaced>()
}

fn connect(home: &Home) -> Result<Stream> {
    if let Ok(stream) = Stream::connect(name(home, BROKER)?) {
        return Ok(stream);
    }
    let started = Instant::now();
    let mut next_start = started;
    loop {
        // One that is started while the last one still stops gives up, so
        // once is not always enough.
        if Instant::now() >= next_start {
            start_broker()?;
            next_start = Instant::now() + Duration::from_millis(500);
        }
        match Stream::connect(name(home, BROKER)?) {
            Ok(stream) => return Ok(stream),
            Err(error) if started.elapsed() > START => {
                return Err(format!("the broker did not start: {error}").into())
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Starting two is harmless: the second one sees the first and stops.
fn start_broker() -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["broker", "--idle-exit"])
        .env_remove(TICKET)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
        keep_own_output();
    }
    command.spawn()?;
    Ok(())
}

/// Windows would hand our output pipe to the broker, and whoever reads it
/// would then wait until the broker stops.
#[cfg(windows)]
fn keep_own_output() {
    use windows_sys::Win32::{
        Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: both calls only take a handle by value, and fail cleanly
        // when there is none.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
}
