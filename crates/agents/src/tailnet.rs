//! Reaching the gateway from elsewhere through Tailscale, if the owner has it.
//! Only their own network gets there: nothing is opened to the internet.

use std::{
    io::{BufRead, BufReader, Read},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

use serde_json::Value;

use crate::{Error, Result};

/// The first one that nothing else uses is taken.
const PORTS: [u16; 3] = [443, 8443, 10000];
/// Tailscale gets a certificate, which takes a moment.
const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Tailscale is not on this computer.
    Missing,
    /// It is off, or nobody has logged in to it.
    Off,
    /// The owner has to allow HTTPS for their network, on this page.
    Allow(String),
    /// Agents in the owner's network find the gateway here.
    At(String),
}

pub struct Tailscale(PathBuf);

impl Tailscale {
    pub fn find() -> Option<Self> {
        let name = if cfg!(windows) {
            "tailscale.exe"
        } else {
            "tailscale"
        };
        let mut places = Vec::new();
        if let Some(programs) = std::env::var_os("ProgramFiles") {
            places.push(PathBuf::from(programs).join("Tailscale"));
        }
        if let Some(path) = std::env::var_os("PATH") {
            places.extend(std::env::split_paths(&path));
        }
        let files = places.into_iter().filter(|place| place.is_absolute());
        let mut files = files.map(|place| place.join(name));
        files.find(|file| file.is_file()).map(Self)
    }

    pub fn at(program: &Path) -> Self {
        Self(program.into())
    }

    /// Makes the gateway at this address reachable.
    pub fn open(&self, gateway: SocketAddr) -> Result<Reach> {
        let Some(name) = self.name()? else {
            return Ok(Reach::Off);
        };
        let taken = self.taken()?;
        let ours = |port: &u16| proxy(&taken, &name, *port) == Some(target(gateway));
        let port = match PORTS.iter().find(|port| ours(port)) {
            Some(port) if !is_public(&taken, &name, *port) => *port,
            _ => {
                let free = |port: &&u16| !is_taken(&taken, &name, **port);
                let port = PORTS.iter().find(free);
                let port = *port.ok_or("Tailscale already serves something else on every port")?;
                let at = [format!("--https={port}"), target(gateway)];
                if let Some(page) = self.serve(&["serve", "--bg", "--yes", &at[0], &at[1]])? {
                    return Ok(Reach::Allow(page));
                }
                port
            }
        };
        Ok(Reach::At(match port {
            443 => format!("https://{name}"),
            port => format!("https://{name}:{port}"),
        }))
    }

    /// Leaves what others serve as it is.
    pub fn close(&self, gateway: SocketAddr) -> Result<()> {
        let Some(name) = self.name()? else {
            return Ok(());
        };
        let taken = self.taken()?;
        for port in PORTS {
            if proxy(&taken, &name, port) == Some(target(gateway)) {
                let port = format!("--https={port}");
                self.serve(&["serve", "--yes", &port, "--set-path=/", "off"])?;
            }
        }
        Ok(())
    }

    /// The name of this computer in the owner's network.
    fn name(&self) -> Result<Option<String>> {
        let status = self.json(&["status", "--json", "--peers=false"])?;
        let name = status["Self"]["DNSName"].as_str().unwrap_or_default();
        let name = name.trim_end_matches('.');
        let on = status["BackendState"] == "Running" && !name.is_empty();
        Ok(on.then(|| name.to_owned()))
    }

    fn taken(&self) -> Result<Value> {
        self.json(&["serve", "status", "--json"])
    }

    fn json(&self, args: &[&str]) -> Result<Value> {
        let output = self.command(args).stderr(Stdio::null()).output()?;
        // `status` fails when nobody is logged in, and still says so in JSON.
        let found = serde_json::from_slice(&output.stdout);
        Ok(found.map_err(|_| "Tailscale does not answer")?)
    }

    /// Gives the page where HTTPS has to be allowed, if it is not yet.
    /// Tailscale would wait there until that is done.
    fn serve(&self, args: &[&str]) -> Result<Option<String>> {
        let mut command = self.command(args);
        let mut running = Running(command.stderr(Stdio::piped()).spawn()?);
        let (sender, lines) = mpsc::channel();
        let out = running.0.stdout.take().ok_or("no output")?;
        let said = sender.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(|line| line.ok()) {
                let page = line.split_whitespace().find(|word| is_page(word));
                if let Some(page) = page {
                    let _ = said.send(Some(page.to_owned()));
                }
            }
            let _ = said.send(None);
        });
        match lines.recv_timeout(PATIENCE) {
            Ok(Some(page)) => return Ok(Some(page)),
            Ok(None) => {}
            Err(_) => return Err("Tailscale does not answer".into()),
        }
        if running.0.wait()?.success() {
            return Ok(None);
        }
        let mut why = String::new();
        if let Some(mut error) = running.0.stderr.take() {
            let _ = error.read_to_string(&mut why);
        }
        let why = why.lines().find(|line| !line.trim().is_empty());
        let why = crate::text::plain(why.unwrap_or("it did not say why"));
        Err(Error::from(format!("Tailscale refused: {why}")))
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.0);
        command.args(args);
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        }
        command
    }
}

/// Ends with whoever waits for it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn is_page(word: &str) -> bool {
    word.starts_with("https://login.tailscale.com/")
}

fn target(gateway: SocketAddr) -> String {
    format!("http://{gateway}")
}

fn proxy(taken: &Value, name: &str, port: u16) -> Option<String> {
    let site = &taken["Web"][format!("{name}:{port}")];
    let proxy = site["Handlers"]["/"]["Proxy"].as_str()?;
    Some(proxy.trim_end_matches('/').to_owned())
}

/// Whether the whole internet gets there.
fn is_public(taken: &Value, name: &str, port: u16) -> bool {
    taken["AllowFunnel"][format!("{name}:{port}")] == true
}

fn is_taken(taken: &Value, name: &str, port: u16) -> bool {
    let here = |config: &Value| {
        !config["TCP"][port.to_string()].is_null()
            || !config["Web"][format!("{name}:{port}")].is_null()
            || is_public(config, name, port)
    };
    let running = taken["Foreground"].as_object();
    here(taken) || running.is_some_and(|all| all.values().any(here))
}

#[cfg(all(test, unix))]
mod tests {
    use std::{io::ErrorKind, os::unix::fs::PermissionsExt};

    use super::*;

    const GATEWAY: &str = "127.0.0.1:8771";

    /// Stands for the real program, and writes down what it was asked to do.
    fn fake(name: &str, status: &str, taken: &str, serve: &str) -> (Tailscale, PathBuf) {
        let folder = std::env::temp_dir().join(format!("hv-tailnet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (program, log) = (folder.join("tailscale"), folder.join("log"));
        let script = format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n'status --json') echo '{status}';;\n\
             'serve status') echo '{taken}';;\n*) echo \"$@\" >> '{}'; {serve};;\nesac\n",
            log.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Another test that starts a program can hold the new file open for
        // a moment, and until then it cannot run.
        let run = || Command::new(&program).args(["status", "--json"]).output();
        while run().is_err_and(|why| why.kind() == ErrorKind::ExecutableFileBusy) {
            std::thread::yield_now();
        }
        (Tailscale::at(&program), log)
    }

    const ON: &str = r#"{"BackendState":"Running","Self":{"DNSName":"pc.cat.ts.net."}}"#;

    #[test]
    fn it_serves_only_where_nothing_else_is() {
        let gateway = GATEWAY.parse().unwrap();
        let (off, _) = fake("off", r#"{"BackendState":"NeedsLogin"}"#, "{}", "exit 1");
        assert_eq!(off.open(gateway).unwrap(), Reach::Off);

        let (free, log) = fake("free", ON, "{}", "true");
        let at = Reach::At("https://pc.cat.ts.net".into());
        assert_eq!(free.open(gateway).unwrap(), at);
        let asked = std::fs::read_to_string(log).unwrap();
        let expected = "serve --bg --yes --https=443 http://127.0.0.1:8771\n";
        assert_eq!(asked, expected);

        let other = r#"{"TCP":{"443":{"HTTPS":true}},"Web":{"pc.cat.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}}}"#;
        let (busy, log) = fake("busy", ON, other, "true");
        let at = Reach::At("https://pc.cat.ts.net:8443".into());
        assert_eq!(busy.open(gateway).unwrap(), at);
        // What others serve stays.
        busy.close(gateway).unwrap();
        assert!(!std::fs::read_to_string(log).unwrap().contains("off"));

        let ours = other.replace("3000", "8771");
        let (ours, log) = fake("ours", ON, &ours, "true");
        let at = Reach::At("https://pc.cat.ts.net".into());
        assert_eq!(ours.open(gateway).unwrap(), at);
        assert!(!log.exists(), "it is there already");
        ours.close(gateway).unwrap();
        let asked = std::fs::read_to_string(log).unwrap();
        assert_eq!(asked, "serve --yes --https=443 --set-path=/ off\n");
    }

    #[test]
    fn it_never_uses_what_the_internet_sees() {
        let public = r#"{"TCP":{"443":{"HTTPS":true}},"Web":{"pc.cat.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:8771"}}}},"AllowFunnel":{"pc.cat.ts.net:443":true}}"#;
        let (public, _) = fake("public", ON, public, "true");
        let at = Reach::At("https://pc.cat.ts.net:8443".into());
        assert_eq!(public.open(GATEWAY.parse().unwrap()).unwrap(), at);
    }

    #[test]
    fn the_owner_allows_https_first() {
        let asks = "echo; echo '    https://login.tailscale.com/f/serve?node=n1'; sleep 60";
        let (asks, _) = fake("asks", ON, "{}", asks);
        let page = "https://login.tailscale.com/f/serve?node=n1".to_owned();
        let found = asks.open(GATEWAY.parse().unwrap()).unwrap();
        assert_eq!(found, Reach::Allow(page));

        let (refuses, _) = fake("refuses", ON, "{}", "echo 'access denied' >&2; exit 1");
        let why = refuses.open(GATEWAY.parse().unwrap()).unwrap_err();
        assert_eq!(why.to_string(), "Tailscale refused: access denied");
    }
}
