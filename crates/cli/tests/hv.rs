//! The real `hv` program against a real server, as an owner and as agents.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use axum::{
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{json, Value};
use uuid::Uuid;
use vault_api::{Change, Use};
use vault_client::{second::TotpSetup, Session};
use vault_core::{
    item::{Item, Kind, Login},
    totp::Totp,
};
use vault_server::{
    http::{now, router, App},
    mail::Outbox,
    store::Store,
};

const PASSWORD: &str = "correct horse battery";
const SECRET: &str = "s3cret-of-github";
/// Codes change every 5 seconds, so that the tests need not wait long.
const TOTP: &str = "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&period=5";

struct World {
    folder: PathBuf,
    server: String,
    app: Option<Arc<App>>,
    recovery: String,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = self.hv(&["broker", "--stop"]).output();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl World {
    /// A server, and an owner with two items.
    fn new() -> Self {
        let store = Store::in_memory().unwrap();
        let invite = store.invite(None, now()).unwrap().code;
        let app = Arc::new(App {
            store,
            limit: Default::default(),
            mail: Outbox::off(),
            behind_proxy: false,
            web: &[],
        });
        let served = Arc::clone(&app);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move {
            let service = router(served).into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, service).await
        });
        let id = Uuid::new_v4().simple().to_string();
        let mut world = Self {
            folder: std::env::temp_dir().join(format!("hv-{}", &id[..8])),
            server,
            app: Some(app),
            recovery: String::new(),
            runtime: Some(runtime),
        };
        let mut register = vec!["register", "--name", "cino", "--invite", &invite];
        register.extend(["--server", &world.server]);
        let out = world.owner(&register, &[]);
        assert!(out.contains("recovery code"));
        world.recovery = out.lines().last().unwrap().trim().into();
        let github = ["add", "GitHub", "--username", "cino", "--totp"];
        world.owner(&github, &[SECRET, TOTP]);
        world.owner(&["add", "My shop"], &["other-secret"]);
        world
    }

    fn hv(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hv"));
        command
            .args(args)
            .env("HOME_VAULT_HOME", &self.folder)
            .env_remove("HV_AGENT");
        command
    }

    fn try_owner(&self, args: &[&str], answers: &[&str]) -> Output {
        let mut child = self
            .hv(args)
            .arg("--password-stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = [&[PASSWORD], answers].concat().join("\n") + "\n";
        // Fails when the command needs no input and is done already.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn owner(&self, args: &[&str], answers: &[&str]) -> String {
        let out = self.try_owner(args, answers);
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        stdout(&out)
    }

    /// Makes an agent and gives back its ticket.
    fn agent(&self, name: &str) -> String {
        let out = self.owner(&["agent", "add", name], &[]);
        ticket(&out)
    }

    fn as_agent(&self, ticket: &str, args: &[&str]) -> Command {
        let mut command = self.hv(args);
        command.env("HV_AGENT", ticket);
        command
    }

    fn run_as(&self, ticket: &str, args: &[&str]) -> Output {
        self.as_agent(ticket, args).output().unwrap()
    }

    /// Answers the next request, once there is one.
    fn approve(&self, answer: &str) -> Output {
        let started = Instant::now();
        loop {
            let out = self.try_owner(&["approve"], &[answer]);
            assert!(out.status.success(), "{}", stderr(&out));
            if !stdout(&out).contains("No agent") {
                return out;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "no request");
        }
    }
}

fn ticket(out: &str) -> String {
    let (_, ticket) = out.split_once("HV_AGENT=").expect("a ticket");
    ticket.lines().next().unwrap().trim().into()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// `hv run` arguments that print the variable `X`.
fn print_x(value: &str) -> Vec<String> {
    let shell = match cfg!(windows) {
        true => ["cmd", "/C", "echo it is %X%"],
        false => ["sh", "-c", "echo it is $X"],
    };
    ["run", "--env", &format!("X={value}"), "--"]
        .into_iter()
        .chain(shell)
        .map(Into::into)
        .collect()
}

fn args(owned: &[String]) -> Vec<&str> {
    owned.iter().map(String::as_str).collect()
}

#[test]
fn an_owner_keeps_items() {
    let world = World::new();
    let list = world.owner(&["list"], &[]);
    assert!(list.contains("GitHub  [username,password,totp]"), "{list}");
    assert!(!list.contains(SECRET));
    let get = |what: &str| world.owner(&["get", what], &[]);
    assert_eq!(get("hv://github/password").trim(), SECRET);
    assert_eq!(get("hv://GitHub/totp").trim().len(), 6);

    let mut wrong = world.hv(&["list", "--password-stdin"]);
    let mut child = wrong
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"wrong one\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(stderr(&out).contains("master password is wrong"));

    world.owner(&["rm", "My shop"], &[]);
    assert!(!world.owner(&["list"], &[]).contains("My shop"));
    world.owner(&["logout"], &[]);
    assert!(stderr(&world.try_owner(&["list"], &[])).contains("not logged in"));
    world.owner(&["login", "--server", &world.server, "--name", "cino"], &[]);
    assert!(world.owner(&["list"], &[]).contains("GitHub"));
}

#[test]
fn an_agent_uses_only_what_is_shared_and_never_prints_it() {
    let world = World::new();
    let claude = world.agent("claude");
    // This starts the broker, which must not keep our output pipe open.
    let started = Instant::now();
    assert!(stderr(&world.run_as(&claude, &["find"])).contains("nothing found"));
    assert!(started.elapsed() < Duration::from_secs(20));

    world.owner(&["share", "GitHub", "claude", "--auto"], &[]);
    // Known right away, although the last look at the server is recent.
    thread::sleep(Duration::from_secs(1));
    let use_github = print_x("hv://GitHub/password");
    let out = world.run_as(&claude, &args(&use_github));
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "it is [hidden by hv]");
    let out = world.run_as(&claude, &args(&print_x("hv://GitHub/username")));
    assert_eq!(stdout(&out).trim(), "it is cino");

    let found = world.run_as(&claude, &["find", "git"]);
    assert_eq!(
        stdout(&found).trim(),
        "hv://GitHub  cino  [username,password,totp]"
    );
    let json = stdout(&world.run_as(&claude, &["find", "--json"]));
    assert!(json.contains(r#""ref":"hv://GitHub""#) && !json.contains(SECRET));

    for refused in [
        "hv://My shop/password",
        "hv://GitHub/seed",
        "hv://GitHub/notes",
    ] {
        let out = world.run_as(&claude, &args(&print_x(refused)));
        assert_eq!(out.status.code(), Some(125), "{refused}");
        assert!(stdout(&out).is_empty());
    }
    let get = world.run_as(&claude, &["get", "hv://GitHub/password"]);
    assert!(!get.status.success() && stdout(&get).is_empty());

    // Another agent, and someone with a made-up ticket, get nothing.
    let codex = world.agent("codex");
    let out = world.run_as(&codex, &args(&use_github));
    assert!(stderr(&out).contains("nothing named"), "{}", stderr(&out));
    let fake = codex.replace(&codex[..4], "ABCD");
    let out = world.run_as(&fake, &["find"]);
    assert!(stderr(&out).contains("ticket"), "{}", stderr(&out));

    let log = world.owner(&["log"], &[]);
    assert!(log.contains("claude  GitHub/password"), "{log}");

    // No secret, item name or key is on the disk in the clear.
    for file in files(&world.folder) {
        let bytes = fs::read(&file).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(SECRET), "{}", file.display());
        let ticket = claude.replace('-', "");
        assert!(!text.contains(&claude) && !text.contains(&ticket));
        assert!(!text.contains("GitHub"), "{}", file.display());
    }
}

fn files(folder: &std::path::Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => files(&path),
                false => vec![path],
            }
        })
        .collect()
}

#[test]
fn the_owner_is_asked_once_for_everything_a_command_needs() {
    let world = World::new();
    let claude = world.agent("claude");
    world.owner(&["share", "GitHub", "claude"], &[]);
    world.owner(&["share", "My shop", "claude"], &[]);
    let mut both = print_x("hv://GitHub/password");
    both.splice(1..1, ["--env", "Y=hv://My shop/password"].map(String::from));
    both.splice(1..1, ["--purpose", "ship\u{1b}[2J it"].map(String::from));

    let ask = |wait: &str| {
        let mut args = both.clone();
        args.splice(1..1, ["--wait", wait].map(String::from));
        let mut command = world.as_agent(&claude, &[]);
        command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    };
    let out = ask("0").output().unwrap();
    assert!(stderr(&out).contains("did not answer"), "{}", stderr(&out));

    let child = ask("60").spawn().unwrap();
    let asked = stderr(&world.approve("no"));
    assert!(asked.contains("claude wants to use"), "{asked}");
    assert!(asked.contains("GitHub  cino") && asked.contains("My shop"));
    assert!(asked.contains("says: ship [2J it"), "{asked:?}");
    let out = child.wait_with_output().unwrap();
    assert!(stderr(&out).contains("said no") && stdout(&out).is_empty());

    let child = ask("60").spawn().unwrap();
    world.approve("once");
    let out = child.wait_with_output().unwrap();
    assert_eq!(stdout(&out).trim(), "it is [hidden by hv]");
    let out = ask("0").output().unwrap();
    assert!(stderr(&out).contains("did not answer"), "once means once");

    let child = ask("60").spawn().unwrap();
    world.approve("5m");
    assert!(child.wait_with_output().unwrap().status.success());
    let out = ask("0").output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(world.owner(&["log"], &[]).contains("says: ship [2J it"));
}

#[test]
fn agents_never_get_the_same_one_time_code() {
    let world = World::new();
    let tickets = [world.agent("one"), world.agent("two"), world.agent("three")];
    for name in ["one", "two", "three"] {
        world.owner(&["share", "GitHub", name, "--auto"], &[]);
    }
    let children = tickets.each_ref().map(|ticket| {
        let mut command = world.as_agent(ticket, &["totp", "GitHub"]);
        command.stdout(Stdio::piped()).spawn().unwrap()
    });
    let codes = children.map(|child| stdout(&child.wait_with_output().unwrap()));
    assert!(codes.iter().all(|code| code.trim().len() == 6), "{codes:?}");
    assert!(codes[0] != codes[1] && codes[1] != codes[2] && codes[0] != codes[2]);
}

#[test]
fn taking_back_moving_and_stopping_work_at_once() {
    let world = World::new();
    let old = world.agent("claude");
    world.owner(&["share", "GitHub", "claude", "--auto"], &[]);
    let use_github = print_x("hv://GitHub/password");
    assert!(world.run_as(&old, &args(&use_github)).status.success());

    let out = world.owner(&["agent", "move", "claude", "--elsewhere"], &[]);
    let code = out.lines().last().unwrap().trim().to_string();
    let join = ["agent", "join", "--server", &world.server];
    let mut child = world
        .hv(&join)
        .arg("--password-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let line = format!("{code}\n");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let new = ticket(&stdout(&child.wait_with_output().unwrap()));
    assert!(world.run_as(&new, &args(&use_github)).status.success());

    // A new broker has nothing cached, so it hears from the server at once.
    world.hv(&["broker", "--stop"]).output().unwrap();
    let out = world.run_as(&old, &["find"]);
    assert!(
        stderr(&out).contains("moved it elsewhere"),
        "{}",
        stderr(&out)
    );

    world.owner(&["unshare", "GitHub", "claude"], &[]);
    let started = Instant::now();
    while world.run_as(&new, &args(&use_github)).status.success() {
        assert!(started.elapsed() < Duration::from_secs(25));
        thread::sleep(Duration::from_millis(500));
    }
    world.owner(&["agent", "stop"], &[]);
    world.hv(&["broker", "--stop"]).output().unwrap();
    assert!(!world.run_as(&new, &["find"]).status.success());
}

#[test]
fn a_short_outage_of_the_server_goes_unnoticed() {
    let mut world = World::new();
    let claude = world.agent("claude");
    world.owner(&["share", "GitHub", "claude", "--auto"], &[]);
    let use_github = print_x("hv://GitHub/password");
    assert!(world.run_as(&claude, &args(&use_github)).status.success());
    world.runtime.take().unwrap().shutdown_background();
    assert!(world.run_as(&claude, &args(&use_github)).status.success());
    // Nothing is kept on the disk for later.
    world.hv(&["broker", "--stop"]).output().unwrap();
    let out = world.run_as(&claude, &args(&use_github));
    assert!(
        stderr(&out).contains("cannot be reached"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn the_exit_code_and_the_ticket_stay_where_they_belong() {
    let world = World::new();
    let claude = world.agent("claude");
    let shell = |unix: &'static str, windows: &'static str| match cfg!(windows) {
        true => ["run", "--", "cmd", "/C", windows],
        false => ["run", "--", "sh", "-c", unix],
    };
    let out = world.run_as(&claude, &shell("exit 7", "exit 7"));
    assert_eq!(out.status.code(), Some(7));
    let out = world.run_as(&claude, &shell("env", "set"));
    assert!(!stdout(&out).contains("HV_AGENT"));
}

#[test]
fn agents_find_out_how_it_works() {
    let folder = std::env::temp_dir().join(format!("hv-guide-{}", Uuid::new_v4().simple()));
    fs::create_dir(&folder).unwrap();
    let guide = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hv"));
        command.args(args).env("HOME_VAULT_SKILLS", &folder);
        let out = command.output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        stdout(&out)
    };
    let text = guide(&["guide"]);
    assert!(text.starts_with("---\nname: home-vault\n"));
    let gateway = guide(&["guide", "--gateway"]);
    assert!(gateway.starts_with("---\nname: home-vault-gateway\n"));
    guide(&["guide", "--install"]);
    for place in [".claude", ".agents"] {
        let file = folder.join(place).join("skills/home-vault/SKILL.md");
        assert_eq!(fs::read_to_string(file).unwrap(), text);
    }
    let _ = fs::remove_dir_all(&folder);
}

/// Starts what an AI's settings say, the way the AI does, and asks it.
fn talk(entry: &Value, lines: &[Value]) -> Vec<Value> {
    let text = |value: &Value| value.as_str().unwrap().to_string();
    let mut command = Command::new(text(&entry["command"]));
    command.args(entry["args"].as_array().unwrap().iter().map(text));
    for (name, value) in entry["env"].as_object().unwrap() {
        command.env(name, text(value));
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for line in lines {
        writeln!(input, "{line}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    let answers = stdout(&out);
    let answers = answers.lines().map(serde_json::from_str);
    let mut answers: Vec<Value> = answers.collect::<Result<_, _>>().unwrap();
    answers.sort_by_key(|answer| answer["id"].as_u64());
    answers
}

#[test]
fn an_ai_on_this_machine_is_connected_with_one_command() {
    let world = World::new();
    let apps = world.folder.join("apps");
    fs::create_dir_all(apps.join(".claude")).unwrap();
    let settings = apps.join(".claude.json");
    let before = "{\n  \"theme\": \"dark\"\n}\n";
    fs::write(&settings, before).unwrap();
    let agent = |what: &str, app: &str| {
        let mut command = world.hv(&["agent", what, app, "--password-stdin"]);
        command
            .env("HOME_VAULT_APPS", &apps)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let _ = writeln!(child.stdin.take().unwrap(), "{PASSWORD}");
        child.wait_with_output().unwrap()
    };
    assert!(stderr(&agent("connect", "codex")).contains("not found"));
    // Someone on this server has the short name already.
    world.agent("claude-code");
    let out = agent("connect", "claude-code");
    assert!(
        stdout(&out).contains("as cino-claude-code"),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&agent("connect", "claude-code")).contains("already connected"));
    world.owner(&["share", "GitHub", "cino-claude-code", "--auto"], &[]);

    let read = || -> Value { serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap() };
    let now = read();
    assert_eq!(now["theme"], "dark");
    let entry = &now["mcpServers"]["home-vault"];
    let ask = |id: u32, method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {} });
    let modern = json!({
        "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" },
        "name": "find",
    });
    let answers = talk(
        entry,
        &[
            ask(1, "initialize", hello),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            ask(2, "tools/list", json!({})),
            ask(3, "tools/call", json!({ "name": "find", "arguments": {} })),
            ask(4, "tools/call", modern),
        ],
    );
    assert_eq!(answers.len(), 4, "a notification has no answer");
    let told = answers[0]["result"]["instructions"].as_str().unwrap();
    assert!(told.starts_with("You are cino-claude-code"), "{told}");
    assert!(answers[1]["result"]["tools"].as_array().unwrap().len() >= 5);
    for answer in &answers[2..] {
        let found = &answer["result"]["structuredContent"];
        assert_eq!(found["items"][0]["name"], "GitHub", "{answer}");
        assert_eq!(found["total"], 1);
    }

    let old = entry.clone();
    let out = agent("disconnect", "claude-code");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(read()["mcpServers"], json!({}));
    assert!(!world.owner(&["agent", "list"], &[]).contains("cino-claude"));
    let answers = talk(&old, &[ask(1, "tools/call", json!({ "name": "find" }))]);
    assert!(!answers.iter().any(|one| one.to_string().contains("GitHub")));
}

/// The gateway of a world, as an agent far away sees it.
struct Gateway {
    child: Option<Child>,
    url: String,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Gateway {
    fn start(world: &World) -> Self {
        let args = ["gateway", "--listen", "127.0.0.1:0", "--answer-after", "3"];
        let mut child = world.hv(&args).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let url = line.trim().strip_prefix("Listening on ").unwrap().into();
        let child = Some(child);
        Self { child, url }
    }

    /// Another address of a gateway that runs already.
    fn at(url: String) -> Self {
        Self { child: None, url }
    }

    fn post(&self, ticket: &str, headers: &[(&str, &str)], body: &Value) -> (u16, Value) {
        let mut request = ureq::http::Request::post(&self.url)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {ticket}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(body.to_string()).unwrap();
        let mut response = vault_client::connections().run(request).unwrap();
        let text = response.body_mut().read_to_string().unwrap();
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        (response.status().as_u16(), value)
    }

    /// Calls a tool the way current clients do. An error has a reason.
    fn call(&self, ticket: &str, tool: &str, arguments: Value) -> Value {
        let headers = [
            ("mcp-protocol-version", "2026-07-28"),
            ("mcp-method", "tools/call"),
            ("mcp-name", tool),
        ];
        let params = json!({ "name": tool, "arguments": arguments, "_meta": modern() });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        let (status, answer) = self.post(ticket, &headers, &body);
        assert_eq!(status, 200, "{answer}");
        assert_eq!(answer["result"]["resultType"], "complete", "{answer}");
        let result = answer["result"]["structuredContent"].clone();
        let failed = answer["result"]["isError"].as_bool().unwrap();
        let fine = ["done", "pending"].contains(&result["status"].as_str().unwrap_or_default());
        assert_eq!(failed, !fine, "{answer}");
        result
    }
}

fn modern() -> Value {
    json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28" })
}

/// A service that repeats what it is sent, and counts the requests.
fn echo(world: &World) -> (String, Arc<AtomicU32>) {
    let count = Arc::new(AtomicU32::new(0));
    let counter = count.clone();
    let answer = move |request: axum::extract::Request| async move {
        counter.fetch_add(1, Ordering::SeqCst);
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 1_000_000).await.unwrap();
        let text = format!(
            "{} {} {:?} {body:?}",
            parts.method, parts.uri, parts.headers
        );
        let status = match parts.uri.path() {
            "/away" => 302,
            _ => 200,
        };
        axum::response::Response::builder()
            .status(status)
            .header("location", "/elsewhere")
            .header("set-cookie", "session=1")
            .body(axum::body::Body::from(text))
            .unwrap()
    };
    let runtime = world.runtime.as_ref().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(answer);
    runtime.spawn(async move { axum::serve(listener, router).await });
    (url, count)
}

#[test]
fn an_agent_elsewhere_uses_a_secret_without_seeing_it() {
    let world = World::new();
    let (service, count) = echo(&world);
    let muse = world.agent("muse");
    let add = ["add", "Api", "--username", "cino", "--url", &service];
    world.owner(&add, &["key-of/the api"]);
    world.owner(&["share", "Api", "muse", "--auto"], &[]);
    world.owner(&["share", "GitHub", "muse", "--auto"], &[]);
    let gateway = Gateway::start(&world);

    let found = gateway.call(&muse, "find", json!({ "query": "api" }));
    assert_eq!(found["items"][0]["name"], "Api", "{found}");
    assert!(!found.to_string().contains("key-of"));

    let ask = |id: &str, more: Value| {
        let mut arguments = json!({
            "item": "Api", "method": "GET", "url": format!("{service}/things"),
            "headers": { "X-Note": "hello" }, "purpose": "list my things", "request_id": id,
        });
        for (name, value) in more.as_object().unwrap() {
            arguments[name] = value.clone();
        }
        gateway.call(&muse, "call_api", arguments)
    };
    let done = ask("request-1", json!({}));
    let body = done["body"].as_str().unwrap();
    assert_eq!(done["http_status"], 200, "{done}");
    assert!(body.contains("Bearer [hidden by hv]"), "{body}");
    assert!(body.contains("hello") && !done.to_string().contains("key-of"));
    assert!(!done.to_string().contains("session=1"));
    assert_eq!(ask("request-1", json!({})), done);
    assert_eq!(count.load(Ordering::SeqCst), 1, "sent once");

    let basic = ask("request-2", json!({ "auth": "basic" }));
    let body = basic["body"].as_str().unwrap();
    assert!(body.contains("Basic [hidden by hv]"), "{body}");
    let own = ask("request-3", json!({ "auth": "header:X-Api-Key" }));
    let body = own["body"].as_str().unwrap();
    assert!(body.contains(r#""x-api-key": "[hidden by hv]""#), "{body}");
    let away = ask("request-4", json!({ "url": format!("{service}/away") }));
    assert_eq!(away["http_status"], 302, "{away}");
    assert_eq!(count.load(Ordering::SeqCst), 4, "no redirect is followed");

    let refused = [
        (json!({ "url": "https://evil.example/" }), "only be used at"),
        (
            json!({ "url": service.replace("http://", "http://a:b@") }),
            "login",
        ),
        (
            json!({ "url": service.replace("127.0.0.1", "localhost") }),
            "only be used at",
        ),
        (
            json!({ "headers": { "Host": "evil.example" } }),
            "cannot be set",
        ),
        (json!({ "auth": "header:Cookie" }), "auth must be"),
        (json!({ "item": "GitHub" }), "no address"),
        (json!({ "item": "My shop" }), ""),
        (json!({ "purpose": " " }), "purpose"),
        (json!({ "body": "hello" }), "cannot have a body"),
        (json!({ "reveal": true }), "unknown field"),
    ];
    for (number, (change, why)) in refused.into_iter().enumerate() {
        let answer = ask(&format!("refused-{number}"), change.clone());
        let reason = answer["reason"].as_str().unwrap_or_default();
        assert_eq!(answer["status"], "failed", "{change}: {answer}");
        assert!(reason.contains(why), "{change}: {answer}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 4);

    // A change needs approval, even for an item that is shared with --auto.
    let change = ask("request-5", json!({ "method": "post", "body": "new" }));
    assert_eq!(change["waiting_for"], "owner", "{change}");
    assert_eq!(count.load(Ordering::SeqCst), 4);

    let totp = json!({ "item": "GitHub", "purpose": "log in", "request_id": "code-number-1" });
    let code = gateway.call(&muse, "totp", totp);
    assert_eq!(code["code"].as_str().unwrap().len(), 6, "{code}");
    let log = world.owner(&["log"], &[]);
    assert!(log.contains("list my things"), "{log}");
}

#[test]
fn an_agent_elsewhere_asks_again_until_the_owner_answers() {
    let world = World::new();
    let (service, count) = echo(&world);
    let muse = world.agent("muse");
    world.owner(&["add", "Api", "--url", &service], &["key-of-the-api"]);
    world.owner(&["share", "Api", "muse"], &[]);
    let gateway = Gateway::start(&world);
    let ask = |id: &str| {
        let arguments = json!({
            "item": "Api", "method": "DELETE", "url": format!("{service}/things/7"),
            "purpose": "tidy up", "request_id": id,
        });
        gateway.call(&muse, "call_api", arguments)
    };
    let end = |id: &str| loop {
        let answer = gateway.call(&muse, "status", json!({ "request_id": id }));
        if answer["status"] != "pending" {
            return answer;
        }
    };

    let pending = ask("request-1");
    assert_eq!(pending["status"], "pending", "{pending}");
    assert_eq!(pending["waiting_for"], "owner", "{pending}");
    assert_eq!(pending["about"]["item"], "Api", "{pending}");
    assert_eq!(pending["about"]["purpose"], "tidy up", "{pending}");
    assert!(pending["expires_in_seconds"].as_u64().unwrap() > 500);
    let asked = stderr(&world.approve("once"));
    assert!(
        asked.contains(&format!("DELETE {service}/things/7")),
        "{asked}"
    );
    assert_eq!(end("request-1")["http_status"], 200);
    assert_eq!(ask("request-1")["http_status"], 200);
    assert_eq!(count.load(Ordering::SeqCst), 1);

    assert_eq!(ask("request-2")["status"], "pending");
    world.approve("no");
    let no = end("request-2");
    assert_eq!(no["status"], "denied", "{no}");
    assert!(no["reason"].as_str().unwrap().contains("said no"), "{no}");
    assert_eq!(count.load(Ordering::SeqCst), 1);

    drop(gateway);
    let gateway = Gateway::start(&world);
    let lost = gateway.call(&muse, "status", json!({ "request_id": "request-1" }));
    assert!(
        lost["reason"].as_str().unwrap().contains("restarted"),
        "{lost}"
    );
}

#[test]
fn the_gateway_speaks_both_generations_of_mcp() {
    let world = World::new();
    let muse = world.agent("muse");
    let gateway = Gateway::start(&world);
    let body = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });

    let hello = body("initialize", json!({ "protocolVersion": "2025-06-18" }));
    let (status, answer) = gateway.post(&muse, &[], &hello);
    assert_eq!((status, &answer["id"]), (200, &json!(7)));
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    assert_eq!(gateway.post(&muse, &[], &ready).0, 202);
    let old = [("mcp-protocol-version", "2025-06-18")];
    let (_, list) = gateway.post(&muse, &old, &body("tools/list", json!({})));
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 5);
    assert!(list["result"]["resultType"].is_null());

    let new = [
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", "server/discover"),
    ];
    let discover = body("server/discover", json!({ "_meta": modern() }));
    let (status, answer) = gateway.post(&muse, &new, &discover);
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["result"]["supportedVersions"][0], "2026-07-28");
    let (status, answer) = gateway.post(&muse, &new[..1], &discover);
    assert_eq!((status, &answer["error"]["code"]), (400, &json!(-32020)));
    let future = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2099-01-01" } });
    let (status, answer) = gateway.post(&muse, &[], &body("tools/list", future));
    assert_eq!((status, &answer["error"]["code"]), (400, &json!(-32022)));

    let list = body("tools/list", json!({}));
    let stranger = world.agent("other").replace(char::is_alphanumeric, "A");
    assert_eq!(gateway.post(&stranger, &[], &list).0, 401);
    let page = [("origin", "https://evil.example")];
    assert_eq!(gateway.post(&muse, &page, &list).0, 403);
    let out = world
        .hv(&["gateway", "--listen", "0.0.0.0:0"])
        .output()
        .unwrap();
    assert!(!out.status.success() && stderr(&out).contains("only listens on this machine"));
}

#[test]
fn one_approval_can_cover_a_whole_piece_of_work() {
    let world = World::new();
    let (service, count) = echo(&world);
    let muse = world.agent("muse");
    let other = world.agent("other");
    world.owner(&["add", "Api", "--url", &service], &["key-of-the-api"]);
    world.owner(&["share", "Api", "muse"], &[]);
    world.owner(&["share", "GitHub", "muse"], &[]);
    world.owner(&["share", "Api", "other"], &[]);
    let gateway = Gateway::start(&world);
    let ask_as = |ticket: &str, method: &str| {
        let arguments = json!({
            "item": "Api", "method": method, "url": format!("{service}/things"),
            "purpose": "weekly report", "request_id": Uuid::new_v4().to_string(),
        });
        gateway.call(ticket, "call_api", arguments)["status"].clone()
    };
    let ask = |method: &str| ask_as(&muse, method);
    let plan = |id: &str, hours: u64| {
        let arguments = json!({
            "items": ["Api"], "hours": hours, "purpose": "weekly report", "request_id": id,
        });
        gateway.call(&muse, "plan", arguments)
    };

    assert_eq!(plan("no-time-at-all", 0)["status"], "failed");
    let pending = plan("plan-number-1", 48);
    assert_eq!(pending["about"]["items"], json!(["Api"]), "{pending}");
    assert!(pending["expires_in_seconds"].as_u64().unwrap() > 40_000);
    let mut child = world.hv(&["approve", "--password-stdin"]);
    let child = child.stdin(Stdio::piped()).stderr(Stdio::piped());
    let mut child = child.stdout(Stdio::piped()).spawn().unwrap();
    let answers = format!("{PASSWORD}\nonce\nyes\n");
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(answers.as_bytes()).unwrap();
    let asked = stderr(&child.wait_with_output().unwrap());
    assert!(asked.contains("as often as it needs"), "{asked}");
    assert!(
        asked.contains("for 2 days") && asked.contains("is not a time"),
        "{asked}"
    );
    let done = gateway.call(&muse, "status", json!({ "request_id": "plan-number-1" }));
    assert_eq!(done["status"], "done", "{done}");

    let found = gateway.call(&muse, "find", json!({}));
    let asks = |name: &str| {
        let items = found["items"].as_array().unwrap();
        items.iter().find(|item| item["name"] == name).unwrap()["asks"].clone()
    };
    assert_eq!((asks("Api"), asks("GitHub")), (json!(false), json!(true)));
    assert_eq!(ask("GET"), "done");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(ask_as(&other, "GET"), "pending", "a plan is for one agent");
    world.approve("no");
    assert_eq!(ask("DELETE"), "pending", "a change still asks");
    world.approve("no");
    assert_eq!(count.load(Ordering::SeqCst), 1);

    // It outlives the broker, unless someone changed what the owner allowed.
    assert!(world.owner(&["plans"], &[]).contains("weekly report"));
    let _ = world.hv(&["broker", "--stop"]).output();
    assert_eq!(ask("GET"), "done");
    world.owner(&["plans", "--stop", "muse"], &[]);
    assert!(world.owner(&["plans"], &[]).contains("Nothing is allowed"));
    assert_eq!(ask("GET"), "pending");
    // Neither does a yes to a look allow a change.
    world.approve("5m");
    assert_eq!(ask("GET"), "done");
    assert_eq!(ask("DELETE"), "pending");
}

#[test]
fn an_approval_can_last_until_the_owner_takes_it_back() {
    let world = World::new();
    let (service, _) = echo(&world);
    let muse = world.agent("muse");
    for item in ["Api", "Other"] {
        world.owner(&["add", item, "--url", &service], &["key-of-the-api"]);
        world.owner(&["share", item, "muse"], &[]);
    }
    let gateway = Gateway::start(&world);
    let ask = |item: &str, method: &str| {
        let arguments = json!({
            "item": item, "method": method, "url": format!("{service}/things"),
            "purpose": "weekly report", "request_id": Uuid::new_v4().to_string(),
        });
        gateway.call(&muse, "call_api", arguments)["status"].clone()
    };
    let restart = || world.hv(&["broker", "--stop"]).output().unwrap();

    assert_eq!(ask("Api", "GET"), "pending");
    world.approve("always");
    restart();
    assert_eq!(ask("Api", "GET"), "done");
    assert_eq!(ask("Api", "DELETE"), "pending", "that was a yes to a look");
    world.approve("always");
    restart();
    assert_eq!(ask("Api", "DELETE"), "done");
    let plans = world.owner(&["plans"], &[]);
    assert!(plans.contains("until you stop it, also changes"), "{plans}");

    // Without hours, an agent asks for work that has no end.
    let plan = json!({ "items": ["Other"], "purpose": "each day", "request_id": "request-1" });
    let pending = gateway.call(&muse, "plan", plan);
    let action = pending["about"]["action"].as_str().unwrap();
    assert!(action.contains("until the owner stops it"), "{pending}");
    world.approve("yes");
    let done = gateway.call(&muse, "status", json!({ "request_id": "request-1" }));
    assert_eq!(done["lasts_for_seconds"], Value::Null, "{done}");
    assert_eq!(ask("Other", "GET"), "done");

    // It ends for one item alone, and does not come back with the item.
    world.owner(&["unshare", "Api", "muse"], &[]);
    world.owner(&["share", "Api", "muse"], &[]);
    restart();
    assert_eq!(ask("Api", "GET"), "pending");
    assert_eq!(ask("Other", "GET"), "done");
    world.owner(&["plans", "--stop", "muse", "--item", "Other"], &[]);
    assert_eq!(ask("Other", "GET"), "pending");
}

#[test]
fn an_agent_can_do_everything_from_its_shell() {
    let world = World::new();
    let (service, count) = echo(&world);
    let muse = world.agent("muse");
    world.owner(&["add", "Api", "--url", &service], &["key-of-the-api"]);
    world.owner(&["share", "Api", "muse"], &[]);
    let gateway = Gateway::start(&world);
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../skills/home-vault-gateway/hv.py"
    );
    let python = std::env::var("HOME_VAULT_TEST_PYTHON").unwrap_or(match cfg!(windows) {
        true => "python".into(),
        false => "python3".into(),
    });
    let run = |args: &[&str]| {
        let out = Command::new(&python)
            .arg(script)
            .args(args)
            .env("HOME_VAULT_GATEWAY", gateway.url.replace("/mcp", ""))
            .env("HOME_VAULT_TOKEN", &muse)
            .env("NO_PROXY", "127.0.0.1")
            .output()
            .unwrap();
        let all = stdout(&out) + &stderr(&out);
        assert!(!all.contains("key-of-the-api"), "{all}");
        let answer: Value = serde_json::from_str(stdout(&out).trim()).expect(&all);
        (answer, out.status.success())
    };

    let (found, good) = run(&["find", "api"]);
    assert!(good && found["items"][0]["asks"] == true, "{found}");
    let why = ["--purpose", "weekly report", "--wait", "1"];
    let (pending, good) = run(&[&["plan", "Api", "--until-stopped"], &why[..]].concat());
    assert!(!good && pending["status"] == "pending", "{pending}");
    world.approve("yes");
    let id = pending["request_id"].as_str().unwrap();
    let (done, good) = run(&["status", id]);
    assert!(good && done["status"] == "done", "{done}");
    let url = format!("{service}/things");
    let (done, good) = run(&[&["call", "Api", "GET", &url], &why[..]].concat());
    assert!(good && done["status"] == "done", "{done}");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let evil = [&["call", "Api", "GET", "https://evil.example/"], &why[..]].concat();
    let (failed, good) = run(&evil);
    assert!(!good && failed["status"] == "failed", "{failed}");
}

#[test]
fn a_plan_that_someone_changed_does_not_count() {
    let world = World::new();
    let (service, _) = echo(&world);
    let muse = world.agent("muse");
    world.owner(&["add", "Api", "--url", &service], &["key-of-the-api"]);
    world.owner(&["share", "Api", "muse"], &[]);
    let gateway = Gateway::start(&world);
    let plan = json!({ "items": ["Api"], "hours": 1, "purpose": "x", "request_id": "request-1" });
    gateway.call(&muse, "plan", plan);
    world.approve("yes");
    let status = json!({ "request_id": "request-1" });
    assert_eq!(gateway.call(&muse, "status", status)["status"], "done");

    let _ = world.hv(&["broker", "--stop"]).output();
    let file = fs::read_dir(world.folder.join("plans")).unwrap().next();
    let file = file.unwrap().unwrap().path();
    let mut saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    saved[0]["request"] = json!(Uuid::new_v4());
    fs::write(&file, saved.to_string()).unwrap();
    let found = gateway.call(&muse, "find", json!({}));
    assert_eq!(found["items"][0]["asks"], true, "{found}");
}

#[test]
fn only_the_login_script_gets_a_password() {
    let world = World::new();
    let (service, _) = echo(&world);
    let muse = world.agent("muse");
    let add = [
        "add",
        "Site",
        "--username",
        "cino",
        "--url",
        &service,
        "--totp",
    ];
    world.owner(&add, &["site-password", TOTP]);
    world.owner(&["share", "Site", "muse", "--auto"], &[]);
    let gateway = Gateway::start(&world);
    let base = gateway.url.replace("/mcp", "");
    let post = |path: &str, body: Value| {
        let to = Gateway::at(format!("{base}{path}"));
        let (status, answer) = to.post(&muse, &[], &body);
        assert_eq!(status, 200, "{answer}");
        answer
    };
    let login = |id: &str, url: &str| {
        post(
            "/login",
            json!({ "item": "Site", "url": url, "purpose": "log in", "request_id": id }),
        )
    };
    let page = format!("{service}/login?next=/");
    let code = json!({ "item": "Site", "url": page });

    let answer = login("request-1", &page);
    let reason = answer["reason"].as_str().unwrap();
    assert!(reason.contains("--browser"), "{answer}");

    world.owner(&["share", "Site", "muse", "--auto", "--browser"], &[]);
    let started = Instant::now();
    let answer = loop {
        // The broker looks for changes every 15 seconds.
        let id = Uuid::new_v4().to_string();
        let answer = login(&id, &page);
        if answer["status"] == "done" {
            break login(&id, &page);
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{answer}");
        thread::sleep(Duration::from_millis(500));
    };
    assert!(answer["reason"].as_str().unwrap().contains("already"));
    assert_eq!(
        post("/login/code", code.clone())["code"]
            .as_str()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(post("/login/code", code.clone())["status"], "failed");

    let answer = login("request-2", &page);
    assert_eq!(answer["password"], "site-password", "{answer}");
    assert_eq!(answer["username"], "cino");
    assert_eq!(answer["has_code"], true);
    let status = gateway.call(&muse, "status", json!({ "request_id": "request-2" }));
    assert_eq!(status["status"], "failed", "no tool can show it: {status}");
    assert_eq!(
        login("request-3", "https://evil.example/")["status"],
        "failed"
    );
    let elsewhere = json!({ "item": "Site", "url": "https://evil.example/" });
    assert_eq!(post("/login/code", elsewhere)["status"], "failed");
}

/// A site that asks for the user name, then the password, then a code.
fn site(world: &World) -> String {
    let form = |action: &str, field: &str| {
        let form = format!("<form method=post action={action}>{field}<button>Go</button></form>");
        axum::response::Html(form)
    };
    let router = axum::Router::new()
        .route(
            "/passkeys",
            get(|| async { axum::response::Html(PASSKEY_PAGE) }),
        )
        .route("/saved", get(|| async { "saved" }))
        .route("/inside", get(|| async { "inside" }))
        .route(
            "/login",
            get(move || async move { form("/user", "<input name=username>") }),
        )
        .route(
            "/user",
            post(move |body: String| async move {
                match body.as_str() {
                    "username=cino" => form("/password", "<input type=password name=password>"),
                    _ => form("/user", "wrong <input name=username>"),
                }
            }),
        )
        .route(
            "/password",
            post(move |body: String| async move {
                match body.as_str() {
                    "password=site-password" => form("/code", "<input name=otp>"),
                    _ => form("/password", "wrong <input type=password name=password>"),
                }
            }),
        )
        .route(
            "/code",
            post(move |body: String| async move {
                let totp = Totp::parse(SITE_TOTP).unwrap();
                let time = now() as u64;
                let right = [time, time - 30].map(|time| format!("otp={}", totp.code(time).0));
                match right.contains(&body) {
                    true => {
                        let stay = [("set-cookie", "in=1; Max-Age=600; Path=/start")];
                        (stay, "Welcome").into_response()
                    }
                    false => form("/code", "wrong <input name=otp>").into_response(),
                }
            }),
        )
        .route(
            "/start",
            get(move |headers: axum::http::HeaderMap| async move {
                match headers.contains_key("cookie") {
                    true => axum::response::Redirect::to("/inside").into_response(),
                    false => form("/user", "<input name=username>").into_response(),
                }
            }),
        );
    let runtime = world.runtime.as_ref().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    runtime.spawn(async move { axum::serve(listener, router).await });
    url
}

const SITE_TOTP: &str = "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP";

/// Makes and checks passkeys the way sites do, but in the page itself.
const PASSKEY_PAGE: &str = r#"<button id=make>Add</button><button id=use>Use a passkey</button><p>
<script>
const say = (text) => document.querySelector('p').textContent = text;
const challenge = crypto.getRandomValues(new Uint8Array(32));
const same = (a, b) => a.length === b.length && a.every((byte, at) => byte === b[at]);
const fail = (error) => say('error: ' + error);
make.onclick = async () => {
  const made = await navigator.credentials.create({ publicKey: {
    rp: { name: 'Test' }, challenge, pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
    user: { id: new Uint8Array([1, 2, 3]), name: 'cino', displayName: 'Cino' },
  } });
  if (!(made instanceof PublicKeyCredential)) return fail('type');
  localStorage.made = JSON.stringify([...new Uint8Array(made.response.getPublicKey())]);
  location = '/saved';
};
use.onclick = async () => {
  const { response } = await navigator.credentials.get({ publicKey: { challenge } });
  const spki = new Uint8Array(JSON.parse(localStorage.made));
  const kind = { name: 'ECDSA', namedCurve: 'P-256', hash: 'SHA-256' };
  const key = await crypto.subtle.importKey('spki', spki, kind, false, ['verify']);
  // From DER to two numbers of 32 bytes.
  const der = new Uint8Array(response.signature);
  const raw = new Uint8Array(64);
  for (let at = 2, end = 32; end <= 64; end += 32) {
    const number = der.slice(at + 2, at + 2 + der[at + 1]);
    at += 2 + number.length;
    const short = number.slice(-32);
    raw.set(short, end - short.length);
  }
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', response.clientDataJSON));
  const signed = new Uint8Array([...new Uint8Array(response.authenticatorData), ...hash]);
  if (!await crypto.subtle.verify(kind, key, raw, signed)) return fail('signature');
  const data = JSON.parse(new TextDecoder().decode(response.clientDataJSON));
  const sent = atob(data.challenge.replaceAll('-', '+').replaceAll('_', '/'));
  if (!same(Uint8Array.from(sent, (c) => c.charCodeAt(0)), challenge)) return fail('challenge');
  if (data.origin !== location.origin || data.type !== 'webauthn.get') return fail('origin');
  if (!same(new Uint8Array(response.userHandle), new Uint8Array([1, 2, 3]))) return fail('user');
  location = '/inside';
};
</script>"#;

/// HOME_VAULT_TEST_PYTHON is a Python that has Playwright and its Chromium.
#[test]
#[ignore = "needs a browser"]
fn the_login_script_logs_in_without_showing_a_secret() {
    let world = World::new();
    // Passkeys need a name, not a number.
    let site = site(&world).replace("127.0.0.1", "localhost");
    let muse = world.agent("muse");
    let add = [
        "add",
        "Site",
        "--username",
        "cino",
        "--url",
        &site,
        "--totp",
    ];
    world.owner(&add, &["site-password", SITE_TOTP]);
    world.owner(
        &["add", "Old", "--username", "cino", "--url", &site],
        &["old-password"],
    );
    world.owner(&["share", "Site", "muse", "--browser"], &[]);
    world.owner(&["share", "Old", "muse", "--auto", "--browser"], &[]);
    let gateway = Gateway::start(&world);

    let python = std::env::var("HOME_VAULT_TEST_PYTHON").unwrap_or("python3".into());
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../skills/home-vault-gateway/hv.py"
    );
    let profile = world.folder.join("browser");
    let port = {
        // Free again at the end of this block.
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        probe.local_addr().unwrap().port().to_string()
    };
    let run = |item: &str, page: &str, more: &[&str]| {
        Command::new(&python)
            .args([
                script,
                "login",
                item,
                &format!("{site}{page}"),
                "--purpose",
                "test it",
            ])
            .args(more)
            .args(["--port", &port, "--profile", profile.to_str().unwrap()])
            .env("HOME_VAULT_GATEWAY", gateway.url.replace("/mcp", ""))
            .env("HOME_VAULT_TOKEN", &muse)
            .env_remove("HTTPS_PROXY")
            .env_remove("https_proxy")
            // A proxy for the web is not for the browser on this machine.
            .env("http_proxy", "http://127.0.0.1:9")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env_remove("no_proxy")
            .env_remove("NO_PROXY")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let approve = |child: &mut Child| {
        // When the script ends early, what it says is worth more than a timeout.
        loop {
            let out = world.try_owner(&["approve"], &["once"]);
            if !stdout(&out).contains("No agent") {
                return out;
            }
            if let Ok(Some(_)) = child.try_wait() {
                let mut said = String::new();
                let _ = child.stdout.take().unwrap().read_to_string(&mut said);
                panic!("the script ended: {said}");
            }
        }
    };
    let result = |child: Child| -> (Value, String) {
        let out = child.wait_with_output().unwrap();
        let all = stdout(&out) + &stderr(&out);
        assert!(!all.contains("-password"), "{all}");
        (serde_json::from_str(stdout(&out).trim()).expect(&all), all)
    };

    let mut child = run("Site", "/login", &[]);
    let asked = stderr(&approve(&mut child));
    assert!(asked.contains(&format!("log in at {site}")), "{asked}");
    let (answer, all) = result(child);
    assert_eq!(answer["status"], "logged_in", "{all}");
    assert_eq!(answer["url"], format!("{site}/code"));

    // The browser keeps its cookies, so nobody is asked again.
    let (answer, all) = result(run("Site", "/start", &[]));
    assert_eq!(answer["status"], "already_in", "{all}");
    assert_eq!(answer["url"], format!("{site}/inside"));

    let (answer, all) = result(run("Old", "/login", &[]));
    assert_eq!(answer["status"], "failed", "{all}");
    assert!(
        answer["reason"].as_str().unwrap().contains("still asks"),
        "{all}"
    );

    let mut child = run("Site", "/passkeys", &["--add-passkey", "--submit", "#make"]);
    let asked = stderr(&approve(&mut child));
    assert!(asked.contains("save a new passkey in"), "{asked}");
    assert!(asked.contains("for localhost, account cino"), "{asked}");
    let (answer, all) = result(child);
    assert_eq!(answer["status"], "passkey_saved", "{all}");
    assert_eq!(answer["url"], format!("{site}/saved"));

    let mut child = run("Site", "/passkeys", &["--passkey"]);
    let asked = stderr(&approve(&mut child));
    assert!(asked.contains("with the passkey"), "{asked}");
    let (answer, all) = result(child);
    assert_eq!(answer["status"], "logged_in", "{all}");
    assert_eq!(answer["url"], format!("{site}/inside"));
    let (answer, all) = result(run("Old", "/passkeys", &["--passkey"]));
    let reason = answer["reason"].as_str().unwrap();
    assert!(reason.contains("no passkey for this site"), "{all}");

    // The browser stays open for the agent. Here it has to go.
    let close = "import sys; from playwright.sync_api import sync_playwright as p\n\
                 with p() as p: p.chromium.connect_over_cdp(sys.argv[1])\
                 .new_browser_cdp_session().send('Browser.close')";
    let address = answer["browser"].as_str().unwrap();
    let _ = Command::new(&python).args(["-c", close, address]).output();
}

/// `cargo test --release -p vault-cli -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn how_fast_it_is_with_many_agents() {
    const AGENTS: usize = 100;
    const ITEMS: usize = 5_000;
    let world = World::new();
    let session = Session::login(&world.server, "cino", PASSWORD, "test")
        .unwrap()
        .done()
        .unwrap();
    let vault = session.unlock(PASSWORD).unwrap();
    let mut tickets = Vec::new();
    for number in 0..AGENTS {
        let name = format!("agent-{number}");
        let code = vault.add_agent(&name).unwrap();
        let args = [
            "agent",
            "join",
            "--server",
            &world.server,
            "--password-stdin",
        ];
        let mut child = world
            .hv(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let line = format!("{}\n", *code.to_text());
        child
            .stdin
            .take()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        tickets.push(ticket(&stdout(&child.wait_with_output().unwrap())));
    }
    let agents = vault.agents().unwrap();
    // The first agent gets everything, the others share it out.
    for number in 0..ITEMS {
        let item = Item {
            name: format!("item-{number}"),
            kind: Kind::Login(Login {
                password: format!("password-{number}").into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let entry = vault.add(item).unwrap();
        let share = |agent: usize| {
            let name = format!("agent-{agent}");
            let agent = agents.iter().find(|agent| agent.name == name).unwrap();
            vault.share(&entry, agent, Use::Auto, false, None).unwrap();
        };
        share(0);
        share(1 + number % (AGENTS - 1));
    }

    let time = |ticket: &str, args: &[&str]| {
        let started = Instant::now();
        let out = world.run_as(ticket, args);
        assert!(out.status.success(), "{}", stderr(&out));
        started.elapsed()
    };
    println!(
        "first find, {ITEMS} items: {:?}",
        time(&tickets[0], &["find"])
    );
    println!("first find, 50 items: {:?}", time(&tickets[1], &["find"]));
    let report = |what: &str, mut times: Vec<Duration>| {
        times.sort();
        let at = |share: usize| times[(times.len() - 1) * share / 100];
        println!("{what}: p50 {:?}, p95 {:?}", at(50), at(95));
    };
    let find = ["find", "item-49", "--json"];
    let fill = print_x("hv://item-0/password");
    report(
        "hv --version",
        (0..100)
            .map(|_| time(&tickets[0], &["--version"]))
            .collect(),
    );
    report(
        "hv find, 5000 items",
        (0..100).map(|_| time(&tickets[0], &find)).collect(),
    );
    report(
        "hv find, 50 items",
        (0..100).map(|_| time(&tickets[1], &find)).collect(),
    );
    report(
        "hv run",
        (0..100).map(|_| time(&tickets[1], &args(&fill))).collect(),
    );
    let started = Instant::now();
    let times = thread::scope(|scope| {
        let all: Vec<_> = tickets
            .iter()
            .map(|ticket| scope.spawn(|| (0..5).map(|_| time(ticket, &find)).collect::<Vec<_>>()))
            .collect();
        all.into_iter()
            .flat_map(|one| one.join().unwrap())
            .collect()
    });
    report("hv find, all agents at once", times);
    println!("500 calls in {:?}", started.elapsed());
}

/// The vault of someone without a server, on this computer only.
#[test]
fn a_vault_without_a_server() {
    let id = Uuid::new_v4().simple().to_string();
    let folder = std::env::temp_dir().join(format!("hv-{}", &id[..8]));
    let mut world = World {
        server: String::new(),
        app: None,
        recovery: String::new(),
        runtime: None,
        folder,
    };
    let fails = |world: &World, args: &[&str], answers: &[&str], why: &str| {
        let out = world.try_owner(args, answers);
        assert!(!out.status.success(), "{args:?} worked");
        assert!(stderr(&out).contains(why), "{}", stderr(&out));
    };
    fails(&world, &["login", "--here"], &[], "there is no vault");
    let made = world.owner(&["register", "--here"], &[]);
    let code = made.lines().last().unwrap().trim().to_owned();
    fails(&world, &["register", "--here"], &[], "already");
    world.owner(&["add", "GitHub"], &[SECRET]);

    // An agent works as with a server.
    let ticket = world.agent("claude");
    world.owner(&["share", "GitHub", "claude", "--auto"], &[]);
    let read = ["run", "--env", "X=hv://GitHub/password", "--", "sh", "-c"];
    let read = [&read[..], &["test $X = s3cret-of-github"]].concat();
    if cfg!(unix) {
        let out = world.run_as(&ticket, &read);
        assert!(out.status.success(), "{}", stderr(&out));
    }
    let elsewhere = ["agent", "add", "far", "--elsewhere"];
    fails(&world, &elsewhere, &[], "only on this computer");

    let saved = world.folder.join("saved.homevault");
    let saved = saved.to_str().unwrap();
    world.owner(&["backup", saved], &[]);
    // A second time to the same file.
    world.owner(&["backup", saved], &[]);
    world.owner(&["add", "Later"], &["x"]);

    // Moving the folder does not lose the vault.
    world.owner(&["broker", "--stop"], &[]);
    let moved = world.folder.with_extension("moved");
    fs::rename(&world.folder, &moved).unwrap();
    world.folder = moved;
    assert!(world.owner(&["list"], &[]).contains("Later"));
    assert!(world
        .as_agent(&ticket, &["find"])
        .status()
        .unwrap()
        .success());

    // Back to how it was, with what is here now kept.
    let saved = world.folder.join("saved.homevault");
    let saved = saved.to_str().unwrap();
    let broken = world.folder.join("broken");
    fs::write(&broken, "no database").unwrap();
    fails(
        &world,
        &["restore", broken.to_str().unwrap()],
        &[],
        "not a Home Vault backup",
    );
    assert!(world.owner(&["list"], &[]).contains("Later"));
    let out = world.owner(&["restore", saved], &[]);
    assert!(out.contains("before-"), "{out}");
    fails(&world, &["list"], &[], "not logged in");
    world.owner(&["login", "--here"], &[]);
    let list = world.owner(&["list"], &[]);
    assert!(list.contains("GitHub") && !list.contains("Later"), "{list}");

    // The password is forgotten.
    let run = |args: &[&str], input: &str| {
        let mut child = world.hv(args);
        let child = child.arg("--password-stdin").stdin(Stdio::piped());
        let child = child.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = child.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let new = "another long password\n";
    let other = vault_core::code::Code::generate().unwrap().to_text();
    let out = run(&["recover"], &format!("{}\n{new}", *other));
    assert!(
        stderr(&out).contains("the recovery code is wrong"),
        "{}",
        stderr(&out)
    );
    let out = run(&["recover"], &format!("{code}\n{new}"));
    assert!(out.status.success(), "{}", stderr(&out));
    let list = run(&["list"], new);
    assert!(stdout(&list).contains("GitHub"), "{}", stderr(&list));
    let old = run(&["login", "--here"], &format!("{PASSWORD}\n"));
    assert!(
        stderr(&old).contains("password is wrong"),
        "{}",
        stderr(&old)
    );
    // The old code went with the old password.
    let again = run(&["recover"], &format!("{code}\n{new}"));
    assert!(stderr(&again).contains("the recovery code is wrong"));
}

#[test]
fn a_new_device_asks_for_a_code_too() {
    let world = World::new();
    let session = Session::login(&world.server, "cino", PASSWORD, "test");
    let session = session.unwrap().done().unwrap();
    let setup = TotpSetup::new("cino").unwrap();
    // Each code works once, so this one leaves the current one for later.
    let code = |at: i64| Totp::parse(&setup.secret).unwrap().code(at as u64).0;
    let change = Change::SetTotp {
        secret: setup.secret.clone(),
        code: code(now() - 30),
    };
    let backup = session.change_second(PASSWORD, change).unwrap().codes;
    let args = ["login", "--name", "cino", "--server", &world.server];
    let login = |code: &str| world.try_owner(&args, &[code]);
    let out = login("not a code");
    assert!(stderr(&out).contains("the code is wrong or was used already"));
    let out = login(&code(now() + 30));
    assert!(out.status.success(), "{}", stderr(&out));
    let out = login(&backup[0]);
    assert!(out.status.success(), "{}", stderr(&out));
    let out = login(&backup[0]);
    assert!(stderr(&out).contains("the code is wrong or was used already"));
}

#[test]
fn passwords_move_in_and_out() {
    let world = World::new();
    let path = |name: &str| world.folder.join(name).to_str().unwrap().to_owned();
    let table = "name,url,username,password,note\nGitHub,https://github.com,cino,\"a,b\",\n";
    fs::write(path("in.csv"), table).unwrap();
    let out = world.owner(&["import", &path("in.csv")], &[]);
    assert!(out.contains("Imported 1."), "{out}");
    let out = world.owner(&["import", &path("in.csv")], &[]);
    assert!(
        out.contains("left out: 1.") && out.contains("Imported 0."),
        "{out}"
    );
    for (name, why) in [("out.txt", ".json or .csv"), ("in.csv", "exists already")] {
        let out = world.try_owner(&["export", &path(name)], &[]);
        assert!(
            !out.status.success() && stderr(&out).contains(why),
            "{}",
            stderr(&out)
        );
    }
    world.owner(&["export", &path("out.json")], &[]);
    let made = fs::read_to_string(path("out.json")).unwrap();
    assert!(
        made.contains("\"a,b\"") && !made.contains("encrypted\": true"),
        "{made}"
    );
}

#[test]
fn a_forgotten_password_on_a_server_takes_both_codes() {
    let world = World::new();
    let recover = ["recover", "--server", &world.server];
    let app = world.app.as_ref().unwrap();
    let reset = app.store.reset_code("cino", now()).unwrap();
    let new = "another long password";
    // `try_owner` types the password first, which is asked for later here.
    let run = |args: &[&str], answers: &[&str]| {
        let mut child = world.hv(args);
        let child = child.arg("--password-stdin").stdin(Stdio::piped());
        let child = child.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = child.spawn().unwrap();
        let input = answers.join("\n") + "\n";
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    };
    let named = [&recover[..], &["--name", "cino"]].concat();
    let out = run(&named, &[]);
    assert!(stderr(&out).contains("not set up to send mail"));
    let out = run(&recover, &["not the code", &world.recovery, new]);
    assert!(stderr(&out).contains("the reset code or the recovery code is wrong"));
    let out = run(&recover, &[&reset, &world.recovery, new]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stdout(&out).contains(&world.recovery));
    let list = run(&["list"], &[new]);
    assert!(stdout(&list).contains("GitHub"), "{}", stderr(&list));
}

/// The agent runs on this machine, and the owner sits at another one.
#[test]
fn an_owner_answers_from_another_machine() {
    let world = World::new();
    let claude = world.agent("claude");
    world.owner(&["share", "GitHub", "claude"], &[]);
    let elsewhere = world.folder.join("elsewhere");
    let there = |args: &[&str], answers: &str| {
        let mut child = world.hv(args);
        let child = child.arg("--password-stdin");
        let child = child.env("HOME_VAULT_HOME", &elsewhere);
        let child = child.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = child.stderr(Stdio::piped()).spawn().unwrap();
        let input = format!("{PASSWORD}\n{answers}\n");
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        out
    };
    there(&["login", "--name", "cino", "--server", &world.server], "");
    let approve = |answer: &str| loop {
        let out = there(&["approve"], answer);
        if !stdout(&out).contains("No agent") {
            return out;
        }
    };

    let wants = print_x("hv://GitHub/password");
    let ask = || {
        let mut agent = world.as_agent(&claude, &args(&wants));
        let agent = agent.stdout(Stdio::piped()).stderr(Stdio::piped());
        agent.spawn().unwrap()
    };
    let agent = ask();
    let asked = stderr(&approve("no"));
    assert!(asked.contains("GitHub"), "{asked}");
    let out = agent.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("the owner said no"),
        "{}",
        stderr(&out)
    );

    let agent = ask();
    assert!(stdout(&approve("30m")).contains("Allowed"));
    let out = agent.wait_with_output().unwrap();
    assert!(stdout(&out).contains("it is"), "{}", stderr(&out));
    // Neither machine is asked again.
    let out = ask().wait_with_output().unwrap();
    assert!(stdout(&out).contains("it is"), "{}", stderr(&out));

    // It is gone there once it was answered here.
    world.owner(&["plans", "--stop", "claude"], &[]);
    let agent = ask();
    world.approve("once");
    assert!(agent.wait_with_output().unwrap().status.success());
    let started = Instant::now();
    while !stdout(&there(&["approve"], "no")).contains("No agent") {
        assert!(started.elapsed() < Duration::from_secs(20), "still there");
    }
}

#[test]
fn an_agent_without_a_server_takes_its_items_from_a_file() {
    let world = World::new();
    let session = Session::login(&world.server, "cino", PASSWORD, "App").unwrap();
    let vault_client::second::LoginStep::Done(session) = session else {
        panic!("there is no second step");
    };
    let vault = session.unlock(PASSWORD).unwrap();
    vault.add_agent("muse").unwrap();
    let agent = vault.agents().unwrap().remove(0);
    let entries = vault.items().unwrap();
    let github = entries.iter().find(|entry| entry.item.name == "GitHub");
    vault
        .share(github.unwrap(), &agent, Use::Auto, false, None)
        .unwrap();
    let drive = world.folder.join("drive");
    fs::create_dir(&drive).unwrap();
    let mut parcels = vault_agents::parcels::Parcels::to(&drive);
    let code = parcels.add(&vault, &agent).unwrap();
    let mut deliver = || {
        let shares = vault.shares().unwrap();
        let agents = std::slice::from_ref(&agent);
        parcels.deliver(&vault, agents, &entries, &shares).unwrap();
    };
    deliver();
    let file = drive.join("Home Vault").join("Muse.txt");
    let file = file.to_str().unwrap();

    // Another machine, which cannot reach the server.
    let far = World {
        folder: world.folder.join("far"),
        server: String::new(),
        app: None,
        recovery: String::new(),
        runtime: None,
    };
    let mut join = far.hv(&["--password-stdin", "agent", "join", "--file", file]);
    let mut join = join
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = join.stdin.take().unwrap();
    writeln!(input, "{}", *code).unwrap();
    drop(input);
    let token = ticket(&stdout(&join.wait_with_output().unwrap()));
    assert!(stdout(&far.run_as(&token, &["find"])).contains("GitHub"));
    let print = print_x("hv://GitHub/password");
    let out = far.run_as(&token, &args(&print));
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stdout(&out).contains(SECRET), "it is hidden in the output");

    vault
        .share(github.unwrap(), &agent, Use::Ask, false, None)
        .unwrap();
    deliver();
    let out = far.run_as(&token, &["receive", file]);
    assert!(stderr(&out).contains("0 items"), "{}", stderr(&out));

    // After a day it has to fetch the file again.
    let kept = files(&far.folder.join("parcels")).remove(0);
    let old = std::time::SystemTime::now() - Duration::from_secs(25 * 3600);
    let kept = fs::File::options().append(true).open(kept).unwrap();
    kept.set_modified(old).unwrap();
    let _ = far.hv(&["broker", "--stop"]).output();
    let out = far.run_as(&token, &["find"]);
    assert!(stderr(&out).contains("hv receive"), "{}", stderr(&out));
    assert!(far.run_as(&token, &["receive", file]).status.success());
    assert!(far.run_as(&token, &["find"]).status.success());
}
