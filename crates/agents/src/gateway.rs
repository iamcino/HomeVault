//! Lets agents that run elsewhere use what the owner shared with them. They
//! speak MCP to this machine, where their keys and all secrets stay: the
//! gateway uses a secret for them, and never gives one out.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use data_encoding::{BASE64, BASE64URL_NOPAD};
use serde::Deserialize;
use serde_json::{json, Value};
use ureq::http::{Method, Request};
use url::Url;
use vault_client::Lasts;
use vault_core::{
    code::{Code, Purpose},
    passkey::{client_data, may_use},
};

use crate::{
    home::Home,
    jobs::{Jobs, Progress, OWNER_HAS},
    mask::Mask,
    now,
    reference::{Field, Reference},
    text::plain,
    wire::{self, Answer, Ask, FoundItem, PasskeyUse, What},
    Error, Result, TICKET,
};

/// Versions where each request stands alone.
const MODERN: [&str; 1] = ["2026-07-28"];
/// Versions that begin with `initialize`.
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

/// A plan is often made before the owner is awake.
const PLAN_WAITS: u64 = 12 * 60 * 60;

/// AIs give a local tool a minute or more.
const ANSWER_HERE: Duration = Duration::from_secs(20);

const SCRIPT: &str = include_str!("../../../skills/home-vault-gateway/hv.py");

const MAX_REQUEST: usize = 1024 * 1024;
const MAX_ANSWER: u64 = 200 * 1024;

/// What every agent hears. The rest depends on where it runs.
const INSTRUCTIONS: &str = "Uses the passwords, API keys and one-time codes that the owner shared \
with you, without showing them to you. Start with find. For work with several uses, ask once with plan. Every use needs a purpose, in words the \
owner understands, and a request_id: a new UUID for each thing you want done. If the answer says \
pending, call status with that request_id every 10 seconds, less often after a minute. After a timeout or error, also call \
status first, and never repeat a request under a new request_id unless you know that it did not \
happen. If two items fit, ask the owner which one to use. Never ask the owner for a password.";

const ELSEWHERE: &str =
    "To log in to a website, do not ask for a password: hv.py login does it in \
your own browser, as the home-vault-gateway skill says. With a shell, hv.py can do all of this.";

const HERE: &str =
    "To log in to a website, use a browser where the owner is logged in, or let the \
owner log in with the Home Vault extension. For a one-time code, use totp. The owner answers what \
needs approval in the Home Vault app, or with hv approve.";

/// Where to listen, and how long an agent waits for an answer.
pub struct Options {
    pub listen: SocketAddr,
    pub answer_after: Duration,
}

struct Gateway {
    home: Home,
    jobs: Arc<Jobs>,
    /// Apart from the others, so that no tool can show an agent a password.
    logins: Arc<Jobs>,
    instructions: String,
}

/// Where Home Vault's own app and `hv` listen, unless told otherwise.
pub const LISTEN: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8771);

pub fn run(home: Home, options: Options) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let (listener, router) = runtime.block_on(listen(home, options))?;
    println!("Listening on http://{}/mcp", listener.local_addr()?);
    runtime.block_on(async {
        tokio::select! {
            result = axum::serve(listener, router) => result?,
            _ = tokio::signal::ctrl_c() => {}
        }
        Ok(())
    })
}

/// A gateway inside another program. It stops when this is dropped.
pub struct Running {
    pub at: SocketAddr,
    runtime: Option<tokio::runtime::Runtime>,
}

pub fn start(home: Home, options: Options) -> Result<Running> {
    let runtime = tokio::runtime::Runtime::new()?;
    let (listener, router) = runtime.block_on(listen(home, options))?;
    let at = listener.local_addr()?;
    runtime.spawn(async move { axum::serve(listener, router).await });
    Ok(Running {
        at,
        runtime: Some(runtime),
    })
}

impl Drop for Running {
    fn drop(&mut self) {
        // An agent may wait for its owner. Nobody else waits for that.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

async fn listen(home: Home, options: Options) -> Result<(tokio::net::TcpListener, Router)> {
    if !options.listen.ip().is_loopback() {
        return Err(
            "the gateway only listens on this machine, such as 127.0.0.1:8771. \
                    Put something with HTTPS in front of it"
                .into(),
        );
    }
    let instructions = format!("{INSTRUCTIONS} {ELSEWHERE}");
    let gateway = Arc::new(Gateway::new(home, options.answer_after, instructions));
    let router = Router::new()
        .route("/mcp", post(serve))
        .route("/login", post(login))
        .route("/login/code", post(login_code))
        .route("/passkey/new", post(new_passkey))
        .route("/passkey/sign", post(sign_passkey))
        .route("/tool/{name}", post(tool))
        .route("/hv.py", get(script))
        .layer(DefaultBodyLimit::max(MAX_REQUEST))
        .with_state(gateway);
    let listener = tokio::net::TcpListener::bind(options.listen).await?;
    Ok((listener, router))
}

/// The same for one agent on this machine, over standard input and output:
/// one message on each line. The AI starts it, so it runs as long as the AI.
pub fn serve_here(home: Home) -> Result<()> {
    let ticket = std::env::var(TICKET).map_err(|_| format!("{TICKET} is not set"))?;
    let code = Code::parse(&ticket).map_err(|_| format!("{TICKET} is not a ticket"))?;
    let name = plain(home.agent(&code)?.name());
    let instructions = format!(
        "You are {name} in the owner's Home Vault, and see only what is shared with {name}. \
         {INSTRUCTIONS} {HERE}"
    );
    let caller = Caller {
        ticket,
        id: code.proof(Purpose::AgentTicket),
    };
    let gateway = Gateway::new(home, ANSWER_HERE, instructions);
    let answer = |line: &str| {
        let message = gateway.answer(&caller, None, line.as_bytes());
        if let Some((_, message)) = message {
            let mut out = std::io::stdout().lock();
            // When nobody reads any more, the input ends too.
            let _ = writeln!(out, "{message}").and_then(|()| out.flush());
        }
    };
    std::thread::scope(|scope| {
        for line in std::io::stdin().lines() {
            let line = line?;
            if !line.trim().is_empty() {
                // One that waits for the owner must not hold up the others.
                scope.spawn(move || answer(&line));
            }
        }
        Ok(())
    })
}

type Shared = State<Arc<Gateway>>;

async fn serve(State(gateway): Shared, headers: HeaderMap, body: Bytes) -> Response {
    for_agent(
        gateway,
        headers,
        move |gateway, caller, headers| match gateway.answer(caller, Some(headers), &body) {
            Some((status, message)) => json_reply(status, &message),
            None => StatusCode::ACCEPTED.into_response(),
        },
    )
    .await
}

/// The tools without MCP around them, for `hv.py` in an agent's shell.
async fn tool(
    State(gateway): Shared,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    for_agent(gateway, headers, move |gateway, caller, _| {
        let result = from_json(&body).map(|arguments| gateway.call(caller, &name, arguments));
        match result {
            Ok(Some(result)) => script_reply(result),
            Ok(None) => StatusCode::NOT_FOUND.into_response(),
            Err(why) => script_reply(Err(why)),
        }
    })
    .await
}

/// These are for the login in `hv.py` and not in the list of tools: what a tool
/// answers is shown to the agent, and recorded where the agent runs.
async fn login(State(gateway): Shared, headers: HeaderMap, body: Bytes) -> Response {
    for_agent(gateway, headers, move |gateway, caller, _| {
        script_reply(from_json(&body).and_then(|args| gateway.login(caller, args)))
    })
    .await
}

async fn login_code(State(gateway): Shared, headers: HeaderMap, body: Bytes) -> Response {
    for_agent(gateway, headers, move |gateway, caller, _| {
        script_reply(from_json(&body).and_then(|args| gateway.login_code(caller, args)))
    })
    .await
}

async fn new_passkey(State(gateway): Shared, headers: HeaderMap, body: Bytes) -> Response {
    for_agent(gateway, headers, move |gateway, caller, _| {
        script_reply(from_json(&body).and_then(|args| gateway.new_passkey(caller, args)))
    })
    .await
}

async fn sign_passkey(State(gateway): Shared, headers: HeaderMap, body: Bytes) -> Response {
    for_agent(gateway, headers, move |gateway, caller, _| {
        script_reply(from_json(&body).and_then(|args| gateway.sign_passkey(caller, args)))
    })
    .await
}

async fn script(State(gateway): Shared, headers: HeaderMap) -> Response {
    let kind = [(header::CONTENT_TYPE, "text/x-python; charset=utf-8")];
    for_agent(gateway, headers, move |_, _, _| {
        (kind, SCRIPT).into_response()
    })
    .await
}

/// Runs `work` for a known agent only.
async fn for_agent(
    gateway: Arc<Gateway>,
    headers: HeaderMap,
    work: impl FnOnce(&Gateway, &Caller, &HeaderMap) -> Response + Send + 'static,
) -> Response {
    // Agents are programs. A web page has no business here.
    if headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let work = move || match gateway.caller(&headers) {
        Some(caller) => work(&gateway, &caller, &headers),
        None => {
            let ask = [(header::WWW_AUTHENTICATE, "Bearer")];
            (StatusCode::UNAUTHORIZED, ask).into_response()
        }
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// A JSON-RPC error and the HTTP status that goes with it.
struct Refusal(StatusCode, i32, String, Value);

impl Refusal {
    fn new(status: StatusCode, code: i32, message: impl Into<String>) -> Self {
        Self(status, code, message.into(), Value::Null)
    }
}

struct Caller {
    ticket: String,
    id: [u8; 32],
}

impl Gateway {
    fn new(home: Home, answer_after: Duration, instructions: String) -> Self {
        let jobs = |once| Arc::new(Jobs::new(home.clone(), answer_after, once));
        Self {
            jobs: jobs(false),
            logins: jobs(true),
            home,
            instructions,
        }
    }

    /// Nothing for a notification. Over HTTP, the headers have to fit.
    fn answer(
        &self,
        caller: &Caller,
        headers: Option<&HeaderMap>,
        body: &[u8],
    ) -> Option<(StatusCode, Value)> {
        let Ok(message) = serde_json::from_slice::<Value>(body) else {
            let refusal = Refusal::new(StatusCode::BAD_REQUEST, -32700, "this is not JSON");
            return Some(reply(Value::Null, Err(refusal)));
        };
        let id = message["id"].clone();
        let Some(method) = message["method"].as_str() else {
            let why = "send one JSON-RPC request";
            let refusal = Refusal::new(StatusCode::BAD_REQUEST, -32600, why);
            return Some(reply(id, Err(refusal)));
        };
        if id.is_null() {
            // A notification. None of them needs anything done.
            return None;
        }
        let result = self.method(caller, headers, method, &message["params"]);
        Some(reply(id, result))
    }

    fn caller(&self, headers: &HeaderMap) -> Option<Caller> {
        let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
        let (scheme, ticket) = value.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return None;
        }
        let id = Code::parse(ticket).ok()?.proof(Purpose::AgentTicket);
        let ticket = ticket.to_string();
        let known = Ask::Known {
            ticket: ticket.clone(),
        };
        wire::ask(&self.home, known, || {}).ok()?;
        Some(Caller { ticket, id })
    }

    fn method(
        &self,
        caller: &Caller,
        headers: Option<&HeaderMap>,
        method: &str,
        params: &Value,
    ) -> std::result::Result<Value, Refusal> {
        let modern = is_modern(headers, method, params)?;
        let mut result = match method {
            "initialize" if !modern => {
                let wanted = params["protocolVersion"].as_str().unwrap_or_default();
                let version = LEGACY.iter().find(|known| **known == wanted);
                json!({
                    "protocolVersion": version.unwrap_or(&LEGACY[0]),
                    "capabilities": { "tools": {} },
                    "serverInfo": server_info(),
                    "instructions": self.instructions,
                })
            }
            "ping" if !modern => json!({}),
            "server/discover" if modern => json!({
                "supportedVersions": supported(),
                "capabilities": { "tools": {} },
                "instructions": self.instructions,
                "ttlMs": 3_600_000,
                "cacheScope": "private",
            }),
            "tools/list" => {
                let mut list = json!({ "tools": tools() });
                if modern {
                    list["ttlMs"] = 3_600_000.into();
                    list["cacheScope"] = "private".into();
                }
                list
            }
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                let arguments = match &params["arguments"] {
                    Value::Null => json!({}),
                    given => given.clone(),
                };
                let (value, failed) = match self.call(caller, name, arguments) {
                    Some(Ok(value)) => (value, false),
                    Some(Err(why)) => (failure(&why), true),
                    None => {
                        let why = format!("there is no tool named {}", plain(name));
                        return Err(Refusal::new(StatusCode::OK, -32602, why));
                    }
                };
                json!({
                    "content": [{ "type": "text", "text": value.to_string() }],
                    "structuredContent": value,
                    "isError": failed,
                })
            }
            _ => {
                // Older clients take a 404 to mean that their session ended.
                let status = match modern {
                    true => StatusCode::NOT_FOUND,
                    false => StatusCode::OK,
                };
                return Err(Refusal::new(status, -32601, "method not found"));
            }
        };
        if modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info() });
        }
        Ok(result)
    }

    /// `None` when there is no such tool.
    fn call(&self, caller: &Caller, name: &str, arguments: Value) -> Option<Result<Value>> {
        Some(match name {
            "find" => parse(arguments).and_then(|args| self.find(caller, args)),
            "totp" => parse(arguments.clone()).and_then(|args| self.totp(caller, args, arguments)),
            "call_api" => {
                parse(arguments.clone()).and_then(|args| self.call_api(caller, args, arguments))
            }
            "plan" => parse(arguments.clone()).and_then(|args| self.plan(caller, args, arguments)),
            "status" => parse(arguments)
                .and_then(|args: StatusArgs| self.jobs.status(caller.id, &args.request_id)),
            _ => return None,
        })
    }

    fn find(&self, caller: &Caller, args: FindArgs) -> Result<Value> {
        let ask = Ask::Find {
            ticket: caller.ticket.clone(),
            query: args.query,
            skip: args.skip,
            limit: 20,
        };
        match wire::ask(&self.home, ask, || {})? {
            Answer::Found(found) => {
                let mut value = serde_json::to_value(&found)?;
                value["status"] = "done".into();
                Ok(value)
            }
            _ => Err("unexpected answer from the broker".into()),
        }
    }

    fn item(&self, caller: &Caller, item: &str) -> Result<FoundItem> {
        let ask = Ask::Item {
            ticket: caller.ticket.clone(),
            item: item.into(),
        };
        match wire::ask(&self.home, ask, || {})? {
            Answer::Item(item) => Ok(item),
            _ => Err("unexpected answer from the broker".into()),
        }
    }

    fn totp(&self, caller: &Caller, args: TotpArgs, asked: Value) -> Result<Value> {
        need_purpose(&args.purpose)?;
        let item = self.item(caller, &args.item)?;
        let (home, ticket, id) = (self.home.clone(), caller.ticket.clone(), args.request_id);
        let command = "gives it a one-time code".to_string();
        let about = about(&item, &command, &args.purpose);
        let work = move |progress: &Progress| {
            let ask = Ask::Fill {
                ticket,
                references: references(&item, &[Field::Totp]),
                purpose: args.purpose,
                command,
                wait: OWNER_HAS,
                what: What::Use,
            };
            let filled = fill(&home, ask, progress)?;
            let code = filled.first().ok_or("no code came back")?;
            Ok(json!({
                "status": "done",
                "code": code.value,
                "works_for_seconds": code.seconds,
            }))
        };
        self.jobs.run(caller.id, &id, asked, about, work)
    }

    fn plan(&self, caller: &Caller, args: PlanArgs, asked: Value) -> Result<Value> {
        need_purpose(&args.purpose)?;
        if args.items.is_empty() || args.hours == Some(0) {
            return Err("name at least one item, and at least 1 hour".into());
        }
        let (lasts, time) = match args.hours {
            Some(hours) => (
                Lasts::Seconds(hours.saturating_mul(3600)),
                format!("for {hours} hours"),
            ),
            None => (Lasts::Always, "until the owner stops it".into()),
        };
        let found = args
            .items
            .iter()
            .map(|item| self.item(caller, item))
            .collect::<Result<Vec<_>>>()?;
        let names: Vec<_> = found.iter().map(|item| plain(&item.name)).collect();
        let about = json!({
            "items": names,
            "action": format!("use them as often as needed {time}"),
            "purpose": args.purpose,
        });
        let ask = Ask::Plan {
            ticket: caller.ticket.clone(),
            items: found.iter().map(|item| item.id.to_string()).collect(),
            lasts,
            purpose: args.purpose,
            wait: PLAN_WAITS,
        };
        let home = self.home.clone();
        let work = move |progress: &Progress| match wire::ask(&home, ask, || {
            progress.asking_owner(PLAN_WAITS)
        })? {
            Answer::Planned(until) => Ok(json!({
                "status": "done",
                "items": names,
                // Null when it lasts until the owner stops it.
                "lasts_for_seconds": until.map(|until| until.saturating_sub(now())),
            })),
            _ => Err("unexpected answer from the broker".into()),
        };
        self.jobs
            .run(caller.id, &args.request_id, asked, about, work)
    }

    fn call_api(&self, caller: &Caller, args: ApiArgs, asked: Value) -> Result<Value> {
        need_purpose(&args.purpose)?;
        let item = self.item(caller, &args.item)?;
        let call = ApiCall::new(&args, &item)?;
        let (home, ticket) = (self.home.clone(), caller.ticket.clone());
        let command = call.describe();
        let about = about(&item, &command, &args.purpose);
        let work = move |progress: &Progress| {
            let ask = Ask::Fill {
                ticket,
                references: references(&item, call.auth.fields()),
                purpose: args.purpose,
                command,
                wait: OWNER_HAS,
                // This agent reads things that other people wrote, and could be
                // talked into a change. A look does less harm.
                what: match call.changes() {
                    true => What::Change,
                    false => What::Use,
                },
            };
            let filled = fill(&home, ask, progress)?;
            let values: Vec<&str> = filled.iter().map(|one| one.value.as_str()).collect();
            if call.changes() {
                progress.sending()?;
            }
            call.send(&values)
        };
        self.jobs
            .run(caller.id, &args.request_id, asked, about, work)
    }

    /// What the login script types. Only for items that the owner shared for
    /// that, and only for a page of the item's own site.
    fn login(&self, caller: &Caller, args: LoginArgs) -> Result<Value> {
        need_purpose(&args.purpose)?;
        let item = self.item(caller, &args.item)?;
        let url = Url::parse(&args.url).map_err(|_| "url is not valid")?;
        check_origin(&item, &url)?;
        let place = url.origin().ascii_serialization();
        // The same login asked again is the same, wherever on the site it is.
        let asked = json!([item.id, place, args.purpose]);
        let command = format!("log in at {place}. The agent's own browser gets the password");
        let about = about(&item, &command, &args.purpose);
        let (home, ticket) = (self.home.clone(), caller.ticket.clone());
        let work = move |progress: &Progress| {
            let known = [Field::Password, Field::Username];
            let fields: Vec<Field> = known
                .into_iter()
                .filter(|field| item.fields.contains(field))
                .collect();
            if !fields.contains(&Field::Password) {
                return Err("the item has no password".into());
            }
            let ask = Ask::Fill {
                ticket,
                references: references(&item, &fields),
                purpose: args.purpose,
                command,
                wait: OWNER_HAS,
                what: What::Login,
            };
            let filled = fill(&home, ask, progress)?;
            let value = |at: usize| filled.get(at).map(|one| one.value.as_str());
            Ok(json!({
                "status": "done",
                "username": value(1).unwrap_or_default(),
                "password": value(0),
                "has_code": item.fields.contains(&Field::Totp),
                "origins": origins(&item),
            }))
        };
        self.logins
            .run(caller.id, &args.request_id, asked, about, work)
    }

    fn new_passkey(&self, caller: &Caller, args: NewPasskeyArgs) -> Result<Value> {
        let asked = json!(["new", args.page.item, args.page.challenge]);
        let (item, place) = self.check_page(caller, &args.page)?;
        let client_data = client_data("webauthn.create", &args.page.challenge, &place)
            .map_err(|_| "the challenge is not valid")?;
        let command = format!("make a passkey for {place}");
        self.use_passkey(caller, args.page, &item, command, asked, move |about| {
            let ask = Ask::NewPasskey {
                about,
                user_id: args.user_id,
                user_name: args.user_name,
                exclude: args.exclude,
            };
            (ask, client_data)
        })
    }

    fn sign_passkey(&self, caller: &Caller, args: SignPasskeyArgs) -> Result<Value> {
        let asked = json!(["sign", args.page.item, args.page.challenge]);
        let (item, place) = self.check_page(caller, &args.page)?;
        let client_data = client_data("webauthn.get", &args.page.challenge, &place)
            .map_err(|_| "the challenge is not valid")?;
        let command = format!("log in at {place} with the passkey");
        self.use_passkey(caller, args.page, &item, command, asked, move |about| {
            let ask = Ask::SignPasskey {
                about,
                client_data: client_data.clone(),
                allow: args.allow,
            };
            (ask, client_data)
        })
    }

    /// The item, and the page's origin.
    fn check_page(&self, caller: &Caller, page: &Page) -> Result<(FoundItem, String)> {
        need_purpose(&page.purpose)?;
        let item = self.item(caller, &page.item)?;
        let url = Url::parse(&page.url).map_err(|_| "url is not valid")?;
        check_origin(&item, &url)?;
        check_rp_id(&url, &page.rp_id)?;
        Ok((item, url.origin().ascii_serialization()))
    }

    fn use_passkey(
        &self,
        caller: &Caller,
        page: Page,
        item: &FoundItem,
        command: String,
        asked: Value,
        ask: impl FnOnce(PasskeyUse) -> (Ask, String),
    ) -> Result<Value> {
        let about = about(item, &command, &page.purpose);
        let (ask, client_data) = ask(PasskeyUse {
            ticket: caller.ticket.clone(),
            item: item.id.to_string(),
            rp_id: page.rp_id,
            purpose: page.purpose,
            command,
            wait: OWNER_HAS,
        });
        let home = self.home.clone();
        let work = move |progress: &Progress| {
            let answer = wire::ask(&home, ask, || progress.asking_owner(OWNER_HAS))?;
            let mut value = match answer {
                Answer::NewPasskey(registration) => serde_json::to_value(registration)?,
                Answer::Signed(signed) => serde_json::to_value(signed)?,
                _ => return Err("unexpected answer from the broker".into()),
            };
            value["status"] = "done".into();
            value["client_data"] = BASE64URL_NOPAD.encode(client_data.as_bytes()).into();
            Ok(value)
        };
        self.logins
            .run(caller.id, &page.request_id, asked, about, work)
    }

    /// The one-time code, for a login that was just allowed.
    fn login_code(&self, caller: &Caller, args: LoginCodeArgs) -> Result<Value> {
        let item = self.item(caller, &args.item)?;
        let url = Url::parse(&args.url).map_err(|_| "url is not valid")?;
        check_origin(&item, &url)?;
        let ask = Ask::Fill {
            ticket: caller.ticket.clone(),
            references: references(&item, &[Field::Totp]),
            purpose: String::new(),
            command: "gives its browser the one-time code".into(),
            wait: 0,
            what: What::LoginCode,
        };
        match wire::ask(&self.home, ask, || {})? {
            Answer::Filled(filled) => {
                let code = filled.first().ok_or("no code came back")?;
                Ok(json!({ "status": "done", "code": code.value }))
            }
            _ => Err("unexpected answer from the broker".into()),
        }
    }
}

/// A page may use passkeys of its own domain and of those above it.
fn check_rp_id(url: &Url, rp_id: &str) -> Result<()> {
    match may_use(url.domain().unwrap_or_default(), rp_id) {
        true => Ok(()),
        false => Err("the page asks for a passkey of another site".into()),
    }
}

/// What the agent or its script hears when something did not work.
fn failure(why: &Error) -> Value {
    let why = why.to_string();
    let status = match why.as_str() {
        wire::SAID_NO => "denied",
        wire::NO_ANSWER => "expired",
        _ => "failed",
    };
    json!({ "status": status, "reason": why })
}

fn script_reply(result: Result<Value>) -> Response {
    let value = result.unwrap_or_else(|why| failure(&why));
    json_reply(StatusCode::OK, &value)
}

/// By id, so it is the very item whose addresses were checked.
fn references(item: &FoundItem, fields: &[Field]) -> Vec<Reference> {
    let reference = |field: &Field| Reference {
        item: item.id.to_string(),
        field: *field,
    };
    fields.iter().map(reference).collect()
}

/// Gets values from the broker, which asks the owner when it has to.
fn fill(home: &Home, ask: Ask, progress: &Progress) -> Result<Vec<wire::Filled>> {
    let answer = wire::ask(home, ask, || progress.asking_owner(OWNER_HAS))?;
    progress.working();
    match answer {
        Answer::Filled(filled) => Ok(filled),
        _ => Err("unexpected answer from the broker".into()),
    }
}

/// What the owner is asked, so that the agent can tell them what to expect.
fn about(item: &FoundItem, command: &str, purpose: &str) -> Value {
    json!({
        "item": plain(&item.name),
        "username": plain(&item.username),
        "action": command.chars().take(200).collect::<String>(),
        "purpose": purpose,
    })
}

fn need_purpose(purpose: &str) -> Result<()> {
    match purpose.trim().is_empty() {
        true => Err("purpose is empty. Tell the owner why you need this".into()),
        false => Ok(()),
    }
}

// --- calling an API with a secret -----------------------------------------

enum Auth {
    Bearer,
    Basic,
    Header(String),
}

impl Auth {
    fn fields(&self) -> &'static [Field] {
        match self {
            Auth::Basic => &[Field::Password, Field::Username],
            _ => &[Field::Password],
        }
    }
}

struct ApiCall {
    method: Method,
    url: Url,
    headers: BTreeMap<String, String>,
    body: String,
    auth: Auth,
}

/// Headers that would change where the request goes, replace the login, or get
/// a secret past the check of the answer.
const REFUSED_HEADERS: [&str; 14] = [
    "accept-encoding",
    "authorization",
    "connection",
    "content-length",
    "cookie",
    "expect",
    "forwarded",
    "host",
    "if-range",
    "range",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn is_refused(header: &str) -> bool {
    let header = header.to_ascii_lowercase();
    REFUSED_HEADERS.contains(&header.as_str())
        || header.starts_with("proxy-")
        || header.starts_with("x-forwarded-")
        || header.starts_with("x-http-method")
}

impl ApiCall {
    fn new(args: &ApiArgs, item: &FoundItem) -> Result<Self> {
        let method = args.method.to_ascii_uppercase();
        let known = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];
        if !known.contains(&method.as_str()) {
            return Err(format!("method must be one of {}", known.join(", ")).into());
        }
        let url = Url::parse(&args.url).map_err(|_| "url must be complete, with https://")?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err("leave the login out of the url. The gateway adds it".into());
        }
        check_origin(item, &url)?;
        if let Some(name) = args.headers.keys().find(|name| is_refused(name)) {
            return Err(format!("the header {} cannot be set", plain(name)).into());
        }
        let auth = match args.auth.as_deref().unwrap_or("bearer") {
            "bearer" => Auth::Bearer,
            "basic" => Auth::Basic,
            other => match other.strip_prefix("header:") {
                Some(name) if !name.is_empty() && !is_refused(name) => Auth::Header(name.into()),
                _ => return Err("auth must be bearer, basic or header:NAME".into()),
            },
        };
        for field in auth.fields() {
            if !item.fields.contains(field) {
                return Err(format!("the item has no {}", field.name()).into());
            }
        }
        if matches!(method.as_str(), "GET" | "HEAD") && !args.body.is_empty() {
            return Err(format!("{method} cannot have a body").into());
        }
        Ok(Self {
            method: method.parse()?,
            url,
            headers: args.headers.clone(),
            body: args.body.clone(),
            auth,
        })
    }

    fn changes(&self) -> bool {
        !matches!(self.method, Method::GET | Method::HEAD)
    }

    /// What the owner sees when they are asked.
    fn describe(&self) -> String {
        let text = format!("{} {} {}", self.method, self.url, self.body);
        text.trim_end().into()
    }

    /// `values` belong to the fields of `auth`.
    fn send(&self, values: &[&str]) -> Result<Value> {
        let secret = *values.first().ok_or("no secret came back")?;
        let mut mask = Mask::default();
        let (name, value) = match &self.auth {
            Auth::Bearer => ("authorization", format!("Bearer {secret}")),
            Auth::Header(name) => (name.as_str(), secret.to_string()),
            Auth::Basic => {
                let username = values.get(1).copied().unwrap_or_default();
                let login = BASE64.encode(format!("{username}:{secret}").as_bytes());
                mask.add(&login);
                ("authorization", format!("Basic {login}"))
            }
        };
        // The ways in which a service may repeat it.
        mask.add(secret);
        mask.add(&BASE64.encode(secret.as_bytes()));
        mask.add(&url::form_urlencoded::byte_serialize(secret.as_bytes()).collect::<String>());
        mask.add(serde_json::to_string(secret)?.trim_matches('"'));

        let mut request = Request::builder()
            .method(self.method.clone())
            .uri(self.url.as_str());
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        // Says nothing about the value, which may be the problem.
        let request = request
            .header(name, value)
            .body(self.body.clone())
            .map_err(|_| "a header has characters that are not allowed, or the secret has")?;
        let mut response = vault_client::connections().run(request).map_err(|error| {
            let why = mask.text(error.to_string().as_bytes(), false);
            format!("no answer from the service, so it may or may not have worked: {why}")
        })?;

        let shown = ["content-type", "link", "location", "retry-after"];
        let headers: serde_json::Map<_, _> = response
            .headers()
            .iter()
            .filter(|(name, _)| {
                shown.contains(&name.as_str()) || name.as_str().contains("ratelimit")
            })
            .map(|(name, value)| {
                let value = mask.text(value.as_bytes(), false);
                (name.to_string(), value.into())
            })
            .collect();
        let status = response.status().as_u16();
        let mut body = Vec::new();
        let reader = response.body_mut().as_reader();
        let read = reader.take(MAX_ANSWER + 1).read_to_end(&mut body);
        let cut = read.is_err() || body.len() as u64 > MAX_ANSWER;
        let mut result = json!({
            "status": "done",
            "http_status": status,
            "headers": headers,
        });
        // A cut can go through the middle of a letter.
        let is_text = match std::str::from_utf8(&body) {
            Ok(_) => true,
            Err(error) => cut && error.error_len().is_none(),
        };
        match is_text {
            true => result["body"] = mask.text(&body, cut).into(),
            false => result["body_left_out"] = "it is not text".into(),
        }
        if cut {
            result["cut_off"] = true.into();
        }
        Ok(result)
    }
}

/// A secret only goes where the owner saved that it belongs.
fn check_origin(item: &FoundItem, url: &Url) -> Result<()> {
    let saved = origins(item);
    let here = url.origin().ascii_serialization();
    if saved.contains(&here) {
        return Ok(());
    }
    Err(match saved.is_empty() {
        true => "this item has no address, so its secret cannot be sent anywhere. Ask the \
                 owner to add the address"
            .into(),
        false => format!(
            "this item may only be used at {}, not at {here}. Ask the owner to add another \
             address if that is wrong",
            saved.join(", ")
        )
        .into(),
    })
}

fn origins(item: &FoundItem) -> Vec<String> {
    let saved = item.urls.iter().filter_map(|url| origin(url));
    saved
        .map(|url| url.origin().ascii_serialization())
        .collect()
}

/// People save `github.com` as well as `https://github.com/login`.
fn origin(saved: &str) -> Option<Url> {
    let url = match saved.contains("://") {
        true => Url::parse(saved),
        false => Url::parse(&format!("https://{saved}")),
    };
    url.ok()
        .filter(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
}

// --- MCP ------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindArgs {
    #[serde(default)]
    query: String,
    #[serde(default)]
    skip: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusArgs {
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TotpArgs {
    item: String,
    purpose: String,
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanArgs {
    items: Vec<String>,
    hours: Option<u64>,
    purpose: String,
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApiArgs {
    item: String,
    method: String,
    url: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: String,
    auth: Option<String>,
    purpose: String,
    request_id: String,
}

/// `url` is where the script's browser is now.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginArgs {
    item: String,
    url: String,
    purpose: String,
    request_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginCodeArgs {
    item: String,
    url: String,
}

/// The page that asks for a passkey, and what for.
#[derive(Deserialize)]
struct Page {
    item: String,
    url: String,
    rp_id: String,
    challenge: String,
    purpose: String,
    request_id: String,
}

#[derive(Deserialize)]
struct NewPasskeyArgs {
    #[serde(flatten)]
    page: Page,
    user_id: String,
    #[serde(default)]
    user_name: String,
    #[serde(default)]
    exclude: Vec<String>,
}

#[derive(Deserialize)]
struct SignPasskeyArgs {
    #[serde(flatten)]
    page: Page,
    #[serde(default)]
    allow: Vec<String>,
}

fn from_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    parse(serde_json::from_slice(body).map_err(|_| "this is not JSON")?)
}

fn parse<T: serde::de::DeserializeOwned>(arguments: Value) -> Result<T> {
    serde_json::from_value(arguments).map_err(|error| plain(&error.to_string()).into())
}

fn tools() -> Value {
    let item = json!({
        "type": "string",
        "description": "The ref that find gives, or a name or id",
    });
    let purpose = json!({
        "type": "string",
        "description": "Why you need this, in a few words. The owner reads it",
    });
    let request_id = json!({
        "type": "string",
        "description": "A new UUID for each thing you want done. Use the same one again only \
                        to ask about the same thing",
    });
    json!([
        {
            "name": "find",
            "description": "List the items that the owner shared with you: names, user names, \
                            addresses and fields. Never shows a secret. With \"asks\": true, the \
                            owner approves each use. Otherwise only calls that change \
                            something need approval. With \"browser\": true, the \
                            login script can use it",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Words that must be in the name, user name or address",
                    },
                    "skip": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "For the next page, how many items you have seen",
                    },
                },
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "call_api",
            "description": "Send one HTTP request to an address of the item, with its password \
                            or API key filled in by the gateway. Redirects are not followed, and \
                            the secret is hidden if the answer repeats it",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item": item,
                    "method": {
                        "type": "string",
                        "enum": ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"],
                    },
                    "url": {
                        "type": "string",
                        "description": "The complete address. Its host must be one of the item's",
                    },
                    "headers": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Other headers, such as Content-Type. Not the login",
                    },
                    "body": { "type": "string" },
                    "auth": {
                        "type": "string",
                        "description": "How the service wants the secret: bearer (default), \
                                        basic (user name and password), or header:NAME, such as \
                                        header:X-Api-Key",
                    },
                    "purpose": purpose,
                    "request_id": request_id,
                },
                "required": ["item", "method", "url", "purpose", "request_id"],
            },
        },
        {
            "name": "totp",
            "description": "Get a one-time (2FA) code to type. Each code goes to one agent only \
                            and works for less than a minute",
            "inputSchema": {
                "type": "object",
                "properties": { "item": item, "purpose": purpose, "request_id": request_id },
                "required": ["item", "purpose", "request_id"],
            },
        },
        {
            "name": "plan",
            "description": "Ask the owner once for a whole piece of work or for work that comes \
                            back, instead of at each use. Until the time is over you can look and \
                            log in with these items without asking. Changes through call_api \
                            still ask. The owner has 12 hours to answer",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "The refs that find gives. Only what the work needs",
                    },
                    "hours": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "As long as the work takes. Leave it out for work without \
                                        an end: then it lasts until the owner stops it",
                    },
                    "purpose": purpose,
                    "request_id": request_id,
                },
                "required": ["items", "purpose", "request_id"],
            },
        },
        {
            "name": "status",
            "description": "Ask how far a request is, and get its result. Use it when an answer \
                            was pending, and after any timeout or error before you try again",
            "inputSchema": {
                "type": "object",
                "properties": { "request_id": { "type": "string" } },
                "required": ["request_id"],
            },
            "annotations": { "readOnlyHint": true },
        },
    ])
}

fn supported() -> Vec<&'static str> {
    MODERN.iter().chain(&LEGACY).copied().collect()
}

fn server_info() -> Value {
    json!({ "name": "home-vault", "version": env!("CARGO_PKG_VERSION") })
}

/// Tells the two generations of MCP apart, and checks what the newer one
/// demands: that the headers say the same as the body.
fn is_modern(
    headers: Option<&HeaderMap>,
    method: &str,
    params: &Value,
) -> std::result::Result<bool, Refusal> {
    let header = |name: &str| headers?.get(name).and_then(|value| value.to_str().ok());
    let stated = header("mcp-protocol-version");
    let version = match (params["_meta"][VERSION_KEY].as_str(), stated) {
        (Some(version), _) => version,
        (None, Some(version)) if MODERN.contains(&version) => {
            return Err(mismatch("_meta has no protocol version"));
        }
        (None, stated) => match stated {
            Some(version) if method != "initialize" && !LEGACY.contains(&version) => version,
            _ => return Ok(false),
        },
    };
    if !MODERN.contains(&version) {
        let mut refusal = Refusal::new(
            StatusCode::BAD_REQUEST,
            -32022,
            "Unsupported protocol version",
        );
        refusal.3 = json!({ "supported": supported(), "requested": version });
        return Err(refusal);
    }
    if headers.is_none() {
        return Ok(true);
    }
    if stated != Some(version) {
        return Err(mismatch("MCP-Protocol-Version is missing or different"));
    }
    if header("mcp-method") != Some(method) {
        return Err(mismatch("Mcp-Method is missing or different"));
    }
    if method == "tools/call" {
        let name = header("mcp-name").map(|name| {
            name.strip_prefix("=?base64?")
                .and_then(|rest| rest.strip_suffix("?="))
                .and_then(|text| BASE64.decode(text.as_bytes()).ok())
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .unwrap_or_else(|| name.into())
        });
        if name.as_deref() != params["name"].as_str() {
            return Err(mismatch("Mcp-Name is missing or different"));
        }
    }
    Ok(true)
}

fn mismatch(why: &str) -> Refusal {
    Refusal::new(
        StatusCode::BAD_REQUEST,
        -32020,
        format!("Header mismatch: {why}"),
    )
}

fn json_reply(status: StatusCode, value: &Value) -> Response {
    let kind = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (status, kind, value.to_string()).into_response()
}

fn reply(id: Value, result: std::result::Result<Value, Refusal>) -> (StatusCode, Value) {
    match result {
        Ok(result) => (
            StatusCode::OK,
            json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        ),
        Err(Refusal(status, code, message, data)) => {
            let mut error = json!({ "code": code, "message": message });
            if !data.is_null() {
                error["data"] = data;
            }
            (
                status,
                json!({ "jsonrpc": "2.0", "id": id, "error": error }),
            )
        }
    }
}
