//! What `hv` and the broker say to each other: one JSON value per line, over a
//! socket that only exists on this machine.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use interprocess::local_socket::{prelude::*, Name, Stream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use uuid::Uuid;
use vault_api::Blob;

use crate::{
    home::Home,
    reference::{Field, Reference},
    Result, TICKET,
};

const MAX_LINE: u64 = 64 * 1024 * 1024;
const START: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize)]
pub struct Call {
    /// A broker left over from before an update makes way for a new one.
    pub version: String,
    pub ask: Ask,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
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
    #[serde(rename = "ref")]
    pub reference: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    pub fields: Vec<Field>,
    /// The owner is asked before each use.
    pub asks: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Filled {
    pub value: String,
    /// For a one-time code: the seconds until it stops working.
    pub seconds: Option<u64>,
}

#[derive(Serialize, Deserialize)]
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
        send(stream.get_mut(), &call)?;
        loop {
            match receive(&mut stream)? {
                Some(Answer::Asking) => on_asking(),
                Some(Answer::Failed(why)) => return Err(why.into()),
                Some(Answer::OtherVersion) if started.elapsed() < START => break,
                Some(Answer::OtherVersion) | None => {
                    return Err("the broker stopped before it answered. Try again".into())
                }
                Some(answer) => return Ok(answer),
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Like `ask`, but `None` when no broker runs.
pub fn ask_running(home: &Home, what: Ask) -> Result<Option<Answer>> {
    match Stream::connect(name(home)?) {
        Ok(_) => ask(home, what, || {}).map(Some),
        Err(_) => Ok(None),
    }
}

/// Stops the broker, if one runs, the way a newer version would.
pub fn stop(home: &Home) -> Result<()> {
    if let Ok(stream) = Stream::connect(name(home)?) {
        let mut stream = BufReader::new(stream);
        let call = Call {
            version: "stop".into(),
            ask: Ask::Waiting,
        };
        send(stream.get_mut(), &call)?;
        receive::<Answer>(&mut stream)?;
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

#[cfg(unix)]
pub fn name(home: &Home) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    home.path("broker.sock").to_fs_name::<GenericFilePath>()
}

/// Pipes on Windows share one list of names, so the folder is part of it.
#[cfg(windows)]
pub fn name(home: &Home) -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    use sha2::{Digest, Sha256};
    let folder = Sha256::digest(home.path("").as_os_str().as_encoded_bytes());
    let folder = data_encoding::HEXLOWER.encode(&folder[..16]);
    format!("home-vault-{folder}").to_ns_name::<GenericNamespaced>()
}

fn connect(home: &Home) -> Result<Stream> {
    if let Ok(stream) = Stream::connect(name(home)?) {
        return Ok(stream);
    }
    start_broker()?;
    let started = Instant::now();
    loop {
        match Stream::connect(name(home)?) {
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
