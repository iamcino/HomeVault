//! The HTTP side: who is asking, and which store call answers.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde::Deserialize;
use uuid::Uuid;
use vault_api::*;

use crate::{
    limit::LoginLimit,
    mail::{Letter, Outbox},
    store::{Caller, Store},
    Error, Result,
};

const MAX_BODY: usize = 2 * 1024 * 1024;

pub struct App {
    pub store: Store,
    pub limit: LoginLimit,
    pub mail: Outbox,
    /// Set when a reverse proxy in front handles HTTPS. Its headers then say
    /// where a request came from, so nothing else may reach this port.
    pub behind_proxy: bool,
}

type Shared = State<Arc<App>>;

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/register", post(register))
        .route("/api/login/start", post(login_start))
        .route("/api/login", post(login))
        .route("/api/password", put(change_password))
        .route("/api/recovery", put(change_recovery))
        .route("/api/reset/start", post(start_reset))
        .route("/api/reset/open", post(open_reset))
        .route("/api/reset/finish", post(finish_reset))
        .route("/api/email", get(email).post(start_email))
        .route("/api/email/confirm", post(confirm_email))
        .route("/api/invites", post(invite))
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}", delete(remove_device))
        .route("/api/members", get(members))
        .route("/api/agents", post(add_agent))
        .route("/api/agents/setup", post(redeem_agent))
        .route("/api/agents/stop", post(stop_agents))
        .route("/api/agents/{id}", delete(remove_agent))
        .route("/api/agents/{id}/setup", post(renew_agent))
        .route("/api/items", get(changes))
        .route("/api/items/{id}", put(put_item).delete(delete_item))
        .route("/api/shares", get(given_shares).put(share))
        .route("/api/shares/{item}/{member}", delete(unshare))
        .route("/api/shared", get(shared_with))
        .route("/api/log", get(log))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

/// Refuses requests that crossed a network without encryption, and keeps
/// answers out of caches.
async fn guard(State(app): Shared, request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    let local = peer.is_some_and(|peer| peer.0.ip().to_canonical().is_loopback());
    let https = request
        .headers()
        .get("x-forwarded-proto")
        .is_some_and(|proto| proto == "https");
    let health = request.uri().path() == "/api/health";
    let allowed = if app.behind_proxy { https } else { local };
    let mut response = if allowed || health {
        next.run(request).await
    } else {
        Error::InsecureConnection.into_response()
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The address to count login attempts for.
fn address(app: &App, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    // The last entry is the one our own proxy added. Earlier ones can be made up.
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()
        .and_then(|value| value.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
    match forwarded {
        Some(address) if app.behind_proxy => address,
        _ => peer.ip(),
    }
}

impl FromRequestParts<Arc<App>> for Auth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "))
            .ok_or(Error::Unauthorized)?
            .to_owned();
        run(app, move |store| store.caller(&token, now()))
            .await
            .map(Auth)
    }
}

/// A request with a valid token, from a person or an agent.
struct Auth(Caller);

/// SQLite waits for the disk, so it runs off the async threads.
async fn run<T: Send + 'static>(
    app: &Arc<App>,
    work: impl FnOnce(&Store) -> Result<T> + Send + 'static,
) -> Result<T> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || work(&app.store))
        .await
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic.into_panic()))
}

/// Tells the person about something that touches their account. The request
/// itself already succeeded, so a failure here only goes to the server's log.
async fn notify(app: &Arc<App>, account: Uuid, letter: Letter) {
    if !app.mail.is_on() {
        return;
    }
    match run(app, move |s| s.email(account)).await {
        Ok(Some(to)) => app.mail.send(to, letter),
        Ok(None) => {}
        Err(error) => eprintln!("error: {error}"),
    }
}

fn mail_on(app: &App) -> Result<()> {
    if app.mail.is_on() {
        Ok(())
    } else {
        Err(Error::Invalid("this server is not set up to send mail"))
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

type Answer<T> = Result<Json<T>>;
const DONE: StatusCode = StatusCode::NO_CONTENT;

async fn register(State(app): Shared, Json(new): Json<Register>) -> Answer<Token> {
    run(&app, move |s| s.register(&new, now())).await.map(Json)
}

async fn login_start(
    State(app): Shared,
    Json(start): Json<LoginStart>,
) -> Answer<vault_core::keys::KdfSettings> {
    run(&app, move |s| s.login_start(&start.name))
        .await
        .map(Json)
}

async fn login(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(login): Json<Login>,
) -> Answer<LoggedIn> {
    let from = address(&app, peer, &headers);
    let name = login.name.trim().to_lowercase();
    if !app.limit.attempt(&name, from, now()) {
        return Err(Error::TooManyAttempts);
    }
    let device = login.device_name.clone();
    let done = run(&app, move |s| s.login(&login, now())).await?;
    app.limit.succeeded(&name, from);
    notify(&app, done.account, Letter::NewLogin { device, from }).await;
    Ok(Json(done))
}

async fn change_password(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Auth(caller): Auth,
    Json(new): Json<ChangePassword>,
) -> Result<StatusCode> {
    // A stolen token must not allow guessing the password without limit.
    let from = address(&app, peer, &headers);
    let name = caller.account.to_string();
    if !app.limit.attempt(&name, from, now()) {
        return Err(Error::TooManyAttempts);
    }
    run(&app, move |s| s.change_password(caller, &new, now())).await?;
    app.limit.succeeded(&name, from);
    notify(&app, caller.account, Letter::PasswordChanged).await;
    Ok(DONE)
}

async fn change_recovery(
    State(app): Shared,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Auth(caller): Auth,
    Json(new): Json<ChangeRecovery>,
) -> Result<StatusCode> {
    let from = address(&app, peer, &headers);
    let name = caller.account.to_string();
    if !app.limit.attempt(&name, from, now()) {
        return Err(Error::TooManyAttempts);
    }
    run(&app, move |s| s.change_recovery(caller, &new, now())).await?;
    app.limit.succeeded(&name, from);
    notify(&app, caller.account, Letter::RecoveryChanged).await;
    Ok(DONE)
}

/// Answers the same whether or not the account exists.
async fn start_reset(State(app): Shared, Json(start): Json<ResetStart>) -> Result<StatusCode> {
    mail_on(&app)?;
    let mail = run(&app, move |s| s.start_reset(&start.name_or_email, now())).await?;
    if let Some((to, code)) = mail {
        app.mail.send(to, Letter::Reset { code });
    }
    Ok(DONE)
}

async fn open_reset(State(app): Shared, Json(open): Json<ResetOpen>) -> Answer<ResetVault> {
    run(&app, move |s| s.open_reset(&open, now()))
        .await
        .map(Json)
}

async fn finish_reset(State(app): Shared, Json(reset): Json<ResetFinish>) -> Result<StatusCode> {
    let account = run(&app, move |s| s.finish_reset(&reset, now())).await?;
    notify(&app, account, Letter::PasswordChanged).await;
    Ok(DONE)
}

async fn email(State(app): Shared, Auth(caller): Auth) -> Answer<MailSettings> {
    let caller = caller.person()?;
    let on = app.mail.is_on();
    let email = run(&app, move |s| s.email(caller.account)).await?;
    Ok(Json(MailSettings { on, email }))
}

async fn start_email(
    State(app): Shared,
    Auth(caller): Auth,
    Json(new): Json<Email>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    mail_on(&app)?;
    let to = new.email.trim().to_owned();
    let code = run(&app, move |s| s.start_email(caller, &new.email, now())).await?;
    let code = code.ok_or(Error::TooManyAttempts)?;
    app.mail.send(to, Letter::ConfirmEmail { code });
    Ok(DONE)
}

async fn confirm_email(
    State(app): Shared,
    Auth(caller): Auth,
    Json(code): Json<MailCode>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    let old = run(&app, move |s| s.email(caller.account)).await?;
    run(&app, move |s| {
        s.confirm_email(caller, &code.mail_code, now())
    })
    .await?;
    // The old address hears of it, in case someone else made the change.
    if let Some(old) = old {
        app.mail.send(old, Letter::EmailChanged);
    }
    Ok(DONE)
}

async fn invite(
    State(app): Shared,
    Auth(caller): Auth,
    Json(new): Json<NewInvite>,
) -> Answer<Invite> {
    caller.person()?;
    let to = new.email.clone();
    if to.is_some() {
        mail_on(&app)?;
    }
    let invite = run(&app, move |s| s.invite(new.email.as_deref(), now())).await?;
    if let Some(to) = to {
        let code = invite.code.clone();
        app.mail.send(to, Letter::Invite { code });
    }
    Ok(Json(invite))
}

async fn devices(State(app): Shared, Auth(caller): Auth) -> Answer<Vec<Device>> {
    run(&app, move |s| s.devices(caller)).await.map(Json)
}

async fn remove_device(
    State(app): Shared,
    Auth(caller): Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode> {
    run(&app, move |s| s.remove_device(caller, id, now())).await?;
    Ok(DONE)
}

async fn members(State(app): Shared, Auth(caller): Auth) -> Answer<Vec<Member>> {
    run(&app, move |s| s.members(caller)).await.map(Json)
}

async fn add_agent(
    State(app): Shared,
    Auth(caller): Auth,
    Json(new): Json<NewAgent>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    let agent = new.name.clone();
    run(&app, move |s| s.add_agent(caller, &new, now())).await?;
    notify(&app, caller.account, Letter::NewAgent { agent }).await;
    Ok(DONE)
}

async fn redeem_agent(State(app): Shared, Json(redeem): Json<AgentRedeem>) -> Answer<AgentReady> {
    run(&app, move |s| s.redeem_agent(&redeem, now()))
        .await
        .map(Json)
}

async fn stop_agents(State(app): Shared, Auth(caller): Auth) -> Result<StatusCode> {
    let caller = caller.person()?;
    run(&app, move |s| s.stop_agents(caller, now())).await?;
    Ok(DONE)
}

async fn remove_agent(
    State(app): Shared,
    Auth(caller): Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    run(&app, move |s| s.remove_agent(caller, id, now())).await?;
    Ok(DONE)
}

async fn renew_agent(
    State(app): Shared,
    Auth(caller): Auth,
    Path(id): Path<Uuid>,
    Json(setup): Json<AgentSetup>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    run(&app, move |s| s.renew_agent(caller, id, &setup, now())).await?;
    Ok(DONE)
}

#[derive(Deserialize)]
struct ChangesQuery {
    #[serde(default)]
    after: u64,
    vault: Option<Uuid>,
}

async fn changes(
    State(app): Shared,
    Auth(caller): Auth,
    Query(q): Query<ChangesQuery>,
) -> Answer<Changes> {
    run(&app, move |s| s.changes(caller, q.vault, q.after))
        .await
        .map(Json)
}

#[derive(Deserialize)]
struct VaultQuery {
    vault: Option<Uuid>,
}

async fn put_item(
    State(app): Shared,
    Auth(caller): Auth,
    Path(id): Path<Uuid>,
    Query(q): Query<VaultQuery>,
    Json(item): Json<PutItem>,
) -> Answer<Saved> {
    run(&app, move |s| s.put_item(caller, q.vault, id, &item, now()))
        .await
        .map(Json)
}

#[derive(Deserialize)]
struct DeleteQuery {
    base: u64,
    vault: Option<Uuid>,
}

async fn delete_item(
    State(app): Shared,
    Auth(caller): Auth,
    Path(id): Path<Uuid>,
    Query(q): Query<DeleteQuery>,
) -> Answer<Saved> {
    run(&app, move |s| {
        s.delete_item(caller, q.vault, id, q.base, now())
    })
    .await
    .map(Json)
}

async fn given_shares(State(app): Shared, Auth(caller): Auth) -> Answer<Vec<GivenShare>> {
    run(&app, move |s| s.given_shares(caller)).await.map(Json)
}

async fn share(
    State(app): Shared,
    Auth(caller): Auth,
    Json(new): Json<NewShare>,
) -> Result<StatusCode> {
    let caller = caller.person()?;
    run(&app, move |s| s.share(caller, &new, now())).await?;
    Ok(DONE)
}

async fn unshare(
    State(app): Shared,
    Auth(caller): Auth,
    Path((item, member)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode> {
    run(&app, move |s| s.unshare(caller, item, member, now())).await?;
    Ok(DONE)
}

#[derive(Deserialize)]
struct SharedQuery {
    after: Option<u64>,
}

async fn shared_with(
    State(app): Shared,
    Auth(caller): Auth,
    Query(q): Query<SharedQuery>,
) -> Answer<SharedItems> {
    run(&app, move |s| s.shared_with(caller, q.after, now()))
        .await
        .map(Json)
}

async fn log(State(app): Shared, Auth(caller): Auth) -> Answer<Vec<LogEntry>> {
    run(&app, move |s| s.log(caller)).await.map(Json)
}
