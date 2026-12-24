//! Browsers let an extension talk to one program that they start themselves.
//! That is this program again. It only passes messages between the browser and
//! the app that people see, and cannot read them.

use std::{
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use interprocess::local_socket::{prelude::*, Stream};
use serde_json::{json, Value};
use vault_agents::{connect, home::Home, wire, Result};

use crate::browser::APP;

const NAME: &str = "pw.cino.home_vault";
/// Follows from the key in the extension's manifest.
const CHROMIUM: &str = "mhifmhkbphedaepicmajcbobhaoeblmn";
const GECKO: &str = "home-vault@cino.pw";
/// Browsers allow no more in one message.
const LONGEST: u32 = 1024 * 1024;

/// Browsers add to the command who is asking, and nobody else does.
pub fn is_wanted(args: &[String]) -> bool {
    let chromium = format!("chrome-extension://{CHROMIUM}/");
    args.iter().any(|arg| *arg == chromium || arg == GECKO)
}

pub fn run(home: &Home) -> Result<()> {
    let mut app = None;
    let (mut browser, mut out) = (io::stdin().lock(), io::stdout().lock());
    while let Some(message) = read(&mut browser)? {
        let mut answer = app.as_mut().and_then(|app| pass(app, &message));
        // What is sealed was meant for a connection that is gone.
        if answer.is_none() && message.get("box").is_none() {
            app = connect(home, message["ask"] == "show");
            if let Some(app) = &mut app {
                let greeting: Option<Value> = wire::receive(app).unwrap_or_default();
                if let Some(greeting) = greeting {
                    tell(&mut out, &greeting)?;
                    answer = pass(app, &message);
                }
            }
        }
        if answer.is_none() {
            app = None;
        }
        tell(&mut out, &answer.unwrap_or(json!({ "state": "closed" })))?;
    }
    Ok(())
}

fn pass(app: &mut BufReader<Stream>, message: &Value) -> Option<Value> {
    wire::send(app.get_mut(), message).ok()?;
    wire::receive(app).ok()?
}

/// Starts the app only when people asked for it.
fn connect(home: &Home, start: bool) -> Option<BufReader<Stream>> {
    let try_it = || Stream::connect(wire::name(home, APP).ok()?).ok();
    let mut stream = try_it();
    if stream.is_none() && start {
        let mut command = Command::new(std::env::current_exe().ok()?);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // It must outlive this program and the browser.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            std::os::windows::process::CommandExt::creation_flags(
                &mut command,
                CREATE_BREAKAWAY_FROM_JOB,
            );
        }
        command.spawn().ok()?;
        let started = Instant::now();
        while stream.is_none() && started.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(50));
            stream = try_it();
        }
    }
    stream.map(BufReader::new)
}

/// Each message comes after its length.
fn read(from: &mut impl Read) -> Result<Option<Value>> {
    let mut length = [0; 4];
    match from.read_exact(&mut length) {
        Ok(()) => {}
        // The browser is done with us.
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let length = u32::from_ne_bytes(length);
    if length > LONGEST {
        return Err("the message is too long".into());
    }
    let mut message = vec![0; length as usize];
    from.read_exact(&mut message)?;
    Ok(Some(serde_json::from_slice(&message)?))
}

fn tell(out: &mut impl Write, message: &Value) -> Result<()> {
    let message = message.to_string();
    let length = u32::try_from(message.len())?.to_ne_bytes();
    out.write_all(&length)?;
    out.write_all(message.as_bytes())?;
    Ok(out.flush()?)
}

/// Tells the browsers of this person where the program is.
pub fn register(home: &Home) -> Result<()> {
    let program = connect::program()?;
    places(home, &|chromium| {
        let mut manifest = json!({
            "name": NAME,
            "description": "Home Vault",
            "path": program,
            "type": "stdio",
        });
        match chromium {
            true => {
                manifest["allowed_origins"] = json!([format!("chrome-extension://{CHROMIUM}/")])
            }
            false => manifest["allowed_extensions"] = json!([GECKO]),
        }
        manifest.to_string()
    })
}

fn write(folder: &Path, text: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let file = folder.join(format!("{NAME}.json"));
    // Not touched when nothing changed, because it happens at every start.
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text) {
        std::fs::write(&file, text)?;
    }
    Ok(file)
}

/// Each browser on Linux looks in its own folder.
#[cfg(not(windows))]
fn places(_: &Home, manifest: &dyn Fn(bool) -> String) -> Result<()> {
    let config = dirs::config_dir().ok_or("no home folder found")?;
    for browser in [
        "google-chrome",
        "google-chrome-beta",
        "chromium",
        "microsoft-edge",
        "BraveSoftware/Brave-Browser",
        "vivaldi",
        "opera",
    ] {
        let folder = config.join(browser);
        if folder.is_dir() {
            write(&folder.join("NativeMessagingHosts"), &manifest(true))?;
        }
    }
    let person = dirs::home_dir().ok_or("no home folder found")?;
    let gecko = person.join(".mozilla/native-messaging-hosts");
    write(&gecko, &manifest(false))?;
    Ok(())
}

/// On Windows the registry tells browsers where to look.
#[cfg(windows)]
fn places(home: &Home, manifest: &dyn Fn(bool) -> String) -> Result<()> {
    for (folder, chromium, browsers) in [
        (
            "browser-chromium",
            true,
            // Brave and Opera look where Chrome does.
            &[
                r"Google\Chrome",
                r"Microsoft\Edge",
                "Chromium",
                r"BraveSoftware\Brave-Browser",
                "Vivaldi",
            ][..],
        ),
        ("browser-gecko", false, &["Mozilla"][..]),
    ] {
        let file = write(&home.path(folder), &manifest(chromium))?;
        let file = file.to_str().ok_or("the folder has a strange name")?;
        // What Rust gives for a folder can have this in front, and browsers
        // do not understand it.
        let file = file.strip_prefix(r"\\?\").unwrap_or(file);
        for browser in browsers {
            let key = format!(r"Software\{browser}\NativeMessagingHosts\{NAME}");
            windows_registry::CURRENT_USER
                .create(key)?
                .set_string("", file)?;
        }
    }
    Ok(())
}
