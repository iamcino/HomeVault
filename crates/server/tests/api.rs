//! Real clients' crypto against the real HTTP interface.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, Response, StatusCode},
    Extension, Router,
};
use http_body_util::BodyExt;
use serde::{de::DeserializeOwned, Serialize};
use tokio::sync::mpsc::Receiver;
use tower::ServiceExt;
use uuid::Uuid;
use vault_api::*;
use vault_core::{
    code::{Code, Purpose},
    item::{Item, Place},
    keys::{self, ItemKey, KdfSettings, VaultKey, WrappingKey},
    passkey::{client_data, Passkey},
    share::{Identity, Share},
    totp::Totp,
};
use vault_server::{
    http::{now, router, App},
    mail::{Letter, Outbox},
    store::Store,
    web::File,
};

struct Server {
    app: Arc<App>,
    router: Router,
    letters: Receiver<(String, Letter)>,
}

fn server_with(store: Store, behind_proxy: bool) -> Server {
    server_and_web(store, behind_proxy, &[])
}

fn server_and_web(store: Store, behind_proxy: bool, web: &'static [File]) -> Server {
    let (mail, letters) = Outbox::new();
    let app = Arc::new(App {
        store,
        limit: Default::default(),
        mail,
        behind_proxy,
        web,
    });
    let peer: SocketAddr = ([127, 0, 0, 1], 5000).into();
    Server {
        router: router(app.clone()).layer(Extension(ConnectInfo(peer))),
        app,
        letters,
    }
}

fn server() -> Server {
    server_with(Store::in_memory().unwrap(), false)
}

impl Server {
    async fn send<T: Serialize>(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: T,
    ) -> (StatusCode, Vec<u8>) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let request = request
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, body.to_vec())
    }

    async fn ok<T: Serialize, R: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: T,
    ) -> R {
        let (status, body) = self.send(method, path, Some(token), body).await;
        assert!(
            status.is_success(),
            "{method} {path}: {status} {}",
            String::from_utf8_lossy(&body)
        );
        if body.is_empty() {
            serde_json::from_str("null").unwrap()
        } else {
            serde_json::from_slice(&body).unwrap()
        }
    }

    async fn status<T: Serialize>(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: T,
    ) -> StatusCode {
        self.send(method, path, Some(token), body).await.0
    }
}

struct Person {
    account: Uuid,
    token: String,
    vault: VaultKey,
    identity: Identity,
    recovery: Code,
}

fn password(text: &str, vault: &VaultKey, account: Uuid) -> Password {
    let kdf = KdfSettings::generate().unwrap();
    let (login, wrapping) = keys::derive(text, &kdf).unwrap();
    Password {
        kdf,
        login_key: Blob(login.as_bytes().to_vec()),
        vault_key: Blob(vault.wrap(&wrapping, account).unwrap()),
    }
}

fn recovery(code: &Code, vault: &VaultKey, account: Uuid) -> Recovery {
    let sealed = code
        .seal(Purpose::Recovery, account.as_bytes(), vault.as_bytes())
        .unwrap();
    Recovery {
        proof: Blob(code.proof(Purpose::Recovery).to_vec()),
        vault_key: Blob(sealed),
    }
}

async fn register_with(server: &Server, name: &str, invite: String) -> Person {
    let account = Uuid::new_v4();
    let vault = VaultKey::generate().unwrap();
    let identity = Identity::generate().unwrap();
    let code = Code::generate().unwrap();
    let new = Register {
        invite,
        account,
        name: name.into(),
        device_name: "PC".into(),
        password: password("correct horse", &vault, account),
        recovery: recovery(&code, &vault, account),
        public_key: identity.public(),
        identity: Blob(identity.wrap(&vault, account).unwrap()),
    };
    let Token { token } = server.ok("POST", "/api/register", "", new).await;
    Person {
        account,
        token,
        vault,
        identity,
        recovery: code,
    }
}

async fn register(server: &Server, name: &str) -> Person {
    let invite = server.app.store.invite(None, vault_server::http::now());
    register_with(server, name, invite.unwrap().code).await
}

async fn login(server: &Server, name: &str, text: &str) -> (StatusCode, Option<LoggedIn>) {
    let kdf: KdfSettings = server
        .ok(
            "POST",
            "/api/login/start",
            "",
            LoginStart { name: name.into() },
        )
        .await;
    let (key, _) = keys::derive(text, &kdf).unwrap();
    let login = Login {
        name: name.into(),
        login_key: Blob(key.as_bytes().to_vec()),
        device_name: "Laptop".into(),
    };
    let (status, body) = server.send("POST", "/api/login", None, login).await;
    (status, serde_json::from_slice(&body).ok())
}

fn note(name: &str) -> Item {
    Item {
        name: name.into(),
        ..Item::default()
    }
}

fn sealed(item: &Item, key: &ItemKey, vault: &VaultKey, place: Place) -> PutItem {
    PutItem {
        base: place.revision - 1,
        key: Blob(key.wrap(vault, place.account, place.item).unwrap()),
        content: Blob(item.seal(key, place, vault).unwrap()),
        shares: None,
    }
}

impl Person {
    /// Saves a new item and gives back its id and key.
    async fn save(&self, server: &Server, item: &Item) -> (Uuid, ItemKey) {
        let (id, key) = (Uuid::new_v4(), ItemKey::generate().unwrap());
        let place = Place {
            account: self.account,
            item: id,
            revision: 1,
        };
        let put = sealed(item, &key, &self.vault, place);
        let _: Saved = server
            .ok("PUT", &format!("/api/items/{id}"), &self.token, put)
            .await;
        (id, key)
    }

    fn sealed_for(&self, key: &ItemKey, item: Uuid, to: &Agent) -> Blob {
        let share = Share {
            from: self.account,
            to: to.account,
            item,
        };
        Blob(
            self.identity
                .share(key, &to.identity.public(), share)
                .unwrap(),
        )
    }

    async fn share(&self, server: &Server, key: &ItemKey, item: Uuid, to: &Agent) {
        let new = NewShare {
            item,
            to: to.account,
            sealed: self.sealed_for(key, item, to),
            usage: Use::Auto,
            browser: false,
            expires: None,
        };
        let _: () = server.ok("PUT", "/api/shares", &self.token, new).await;
    }
}

struct Agent {
    account: Uuid,
    token: String,
    identity: Identity,
}

/// The whole way: the owner makes the account and a code, the agent's machine
/// turns the code into its keys.
async fn add_agent(server: &Server, owner: &Person, name: &str) -> Agent {
    let account = Uuid::new_v4();
    let code = Code::generate().unwrap();
    let setup = agent_setup(&code, account, &Identity::generate().unwrap());
    let identity = Identity::from_bytes(&open_setup(&code, account, &setup.keys)).unwrap();
    let new = NewAgent {
        account,
        name: name.into(),
        public_key: identity.public(),
        owner_copy: Blob(vec![1]),
        setup,
    };
    let _: () = server.ok("POST", "/api/agents", &owner.token, new).await;

    let typed = Code::parse(&code.to_text()).unwrap();
    let ready: AgentReady = server
        .ok("POST", "/api/agents/setup", "", redeem(&typed))
        .await;
    assert_eq!((ready.account, ready.owner), (account, owner.account));
    let bytes = open_setup(&typed, account, &ready.keys);
    Agent {
        account,
        token: ready.token,
        identity: Identity::from_bytes(&bytes).unwrap(),
    }
}

fn agent_setup(code: &Code, account: Uuid, identity: &Identity) -> AgentSetup {
    let keys = code.seal(
        Purpose::AgentSetup,
        account.as_bytes(),
        &*identity.to_bytes(),
    );
    AgentSetup {
        proof: Blob(code.proof(Purpose::AgentSetup).to_vec()),
        keys: Blob(keys.unwrap()),
    }
}

fn open_setup(code: &Code, account: Uuid, keys: &Blob) -> [u8; 32] {
    let plain = code.open(Purpose::AgentSetup, account.as_bytes(), &keys.0);
    plain.unwrap().as_slice().try_into().unwrap()
}

fn redeem(code: &Code) -> AgentRedeem {
    AgentRedeem {
        proof: Blob(code.proof(Purpose::AgentSetup).to_vec()),
        device_name: "box".into(),
    }
}

async fn changes(server: &Server, token: &str, after: u64) -> Changes {
    server
        .ok("GET", &format!("/api/items?after={after}"), token, ())
        .await
}

async fn shared(server: &Server, token: &str) -> Vec<SharedItem> {
    let all: SharedItems = server.ok("GET", "/api/shared", token, ()).await;
    all.items.unwrap()
}

// --- accounts -------------------------------------------------------------

#[tokio::test]
async fn an_invite_makes_one_account() {
    let server = server();
    let invite = server.app.store.invite(None, vault_server::http::now());
    let code = invite.unwrap().code;
    register_with(&server, "cino", code.clone()).await;

    let vault = VaultKey::generate().unwrap();
    let account = Uuid::new_v4();
    let mut again = Register {
        invite: code,
        account,
        name: "other".into(),
        device_name: "PC".into(),
        password: password("x", &vault, account),
        recovery: recovery(&Code::generate().unwrap(), &vault, account),
        public_key: Identity::generate().unwrap().public(),
        identity: Blob(vec![1]),
    };
    let (status, _) = server.send("POST", "/api/register", None, &again).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A failed attempt, here with a name in use, does not use the invite up.
    let invite = server.app.store.invite(None, vault_server::http::now());
    again.invite = invite.unwrap().code;
    again.name = "CINO ".into();
    let (status, _) = server.send("POST", "/api/register", None, &again).await;
    assert_eq!(status, StatusCode::CONFLICT);
    again.name = "other".into();
    let (status, _) = server.send("POST", "/api/register", None, &again).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_second_device_logs_in_and_opens_the_vault() {
    let server = server();
    let person = register(&server, "cino").await;
    let (_, done) = login(&server, "Cino", "correct horse").await;
    let done = done.unwrap();
    assert_eq!(done.account, person.account);
    assert_eq!(login(&server, "cino", "wrong").await.0, 401);

    let devices: Vec<Device> = server.ok("GET", "/api/devices", &done.token, ()).await;
    assert_eq!(devices.len(), 2);
    let first = devices.iter().find(|d| !d.current).unwrap();
    let path = format!("/api/devices/{}", first.id);
    let _: () = server.ok("DELETE", &path, &done.token, ()).await;
    assert_eq!(
        server.status("GET", "/api/items", &person.token, ()).await,
        401
    );
}

#[tokio::test]
async fn unknown_names_look_like_real_ones() {
    let server = server();
    let ask = |name: &str| {
        let start = LoginStart { name: name.into() };
        server.ok::<_, KdfSettings>("POST", "/api/login/start", "", start)
    };
    let (a, again, b) = (ask("ghost").await, ask("Ghost").await, ask("other").await);
    assert_eq!(a, again);
    assert_ne!(a.salt, b.salt);
    assert_eq!(login(&server, "ghost", "x").await.0, 401);
    let reset = ResetStart {
        name_or_email: "ghost".into(),
    };
    let (status, _) = server.send("POST", "/api/reset/start", None, reset).await;
    assert_eq!(status, 204);
}

#[tokio::test]
async fn guessing_is_stopped() {
    let server = server();
    register(&server, "cino").await;
    let guess = Login {
        name: "cino".into(),
        login_key: Blob(vec![0; 32]),
        device_name: String::new(),
    };
    for _ in 0..10 {
        let (status, _) = server.send("POST", "/api/login", None, &guess).await;
        assert_eq!(status, 401);
    }
    let (status, _) = server.send("POST", "/api/login", None, &guess).await;
    assert_eq!(status, 429);
}

#[tokio::test]
async fn a_new_password_logs_other_devices_out() {
    let server = server();
    let person = register(&server, "cino").await;
    let (_, other) = login(&server, "cino", "correct horse").await;
    let kdf: KdfSettings = server
        .ok(
            "POST",
            "/api/login/start",
            "",
            LoginStart {
                name: "cino".into(),
            },
        )
        .await;
    let (old, _) = keys::derive("correct horse", &kdf).unwrap();
    let mut change = ChangePassword {
        old_login_key: Blob(vec![0; 32]),
        new: password("new one", &person.vault, person.account),
    };
    let wrong = server.status("PUT", "/api/password", &person.token, &change);
    assert_eq!(wrong.await, 401);
    change.old_login_key = Blob(old.as_bytes().to_vec());
    let _: () = server
        .ok("PUT", "/api/password", &person.token, change)
        .await;

    let other = other.unwrap().token;
    assert_eq!(server.status("GET", "/api/items", &other, ()).await, 401);
    assert_eq!(
        server.status("GET", "/api/items", &person.token, ()).await,
        200
    );
    assert_eq!(login(&server, "cino", "correct horse").await.0, 401);
    assert_eq!(login(&server, "cino", "new one").await.0, 200);
}

// --- mail -----------------------------------------------------------------

#[tokio::test]
async fn a_lost_password_takes_the_mail_and_the_recovery_code() {
    let mut server = server();
    let owner = register(&server, "owner").await;
    let invite = NewInvite {
        email: Some("Cino@Example.com".into()),
    };
    let _: Invite = server
        .ok("POST", "/api/invites", &owner.token, invite)
        .await;
    let (_, Letter::Invite { code }) = server.letters.try_recv().unwrap() else {
        panic!("no invite");
    };
    let person = register_with(&server, "cino", code).await;

    let ask = ResetStart {
        name_or_email: "cino@example.com".into(),
    };
    for _ in 0..2 {
        let (status, _) = server.send("POST", "/api/reset/start", None, &ask).await;
        assert_eq!(status, 204);
    }
    let (to, Letter::Reset { code }) = server.letters.try_recv().unwrap() else {
        panic!("no reset code");
    };
    assert_eq!(to, "cino@example.com");
    assert!(server.letters.try_recv().is_err(), "only one mail goes out");

    let mut open = ResetOpen {
        mail_code: code,
        recovery_proof: Blob(vec![0; 32]),
    };
    let (status, _) = server.send("POST", "/api/reset/open", None, &open).await;
    assert_eq!(status, 401, "the mail alone is not enough");
    open.recovery_proof = Blob(person.recovery.proof(Purpose::Recovery).to_vec());
    let found: ResetVault = server.ok("POST", "/api/reset/open", "", &open).await;
    let vault = person
        .recovery
        .open(
            Purpose::Recovery,
            found.account.as_bytes(),
            &found.vault_key.0,
        )
        .unwrap();
    assert_eq!(vault.as_slice(), person.vault.as_bytes());
    assert_eq!(found.name, "cino");

    let finish = ResetFinish {
        open,
        password: password("new one", &person.vault, person.account),
        recovery: recovery(&Code::generate().unwrap(), &person.vault, person.account),
    };
    let _: () = server.ok("POST", "/api/reset/finish", "", &finish).await;
    let (status, _) = server
        .send("POST", "/api/reset/finish", None, &finish)
        .await;
    assert_eq!(status, 401, "a code works once");
    assert_eq!(
        server.status("GET", "/api/items", &person.token, ()).await,
        401
    );
    assert_eq!(login(&server, "cino", "new one").await.0, 200);

    let sent: Vec<Letter> = std::iter::from_fn(|| server.letters.try_recv().ok())
        .map(|(_, letter)| letter)
        .collect();
    assert_eq!(sent[0], Letter::PasswordChanged);
    assert!(matches!(&sent[1], Letter::NewLogin { device, .. } if device == "Laptop"));
}

#[tokio::test]
async fn an_address_counts_once_its_code_comes_back() {
    let mut server = server();
    let (a, b) = (register(&server, "a").await, register(&server, "b").await);
    let email = Email {
        email: "a@example.com".into(),
    };
    let _: () = server.ok("POST", "/api/email", &a.token, email).await;
    let (_, Letter::ConfirmEmail { code }) = server.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    assert_eq!(server.app.store.start_reset("a", 0).unwrap(), None);
    let code = MailCode { mail_code: code };
    let other = server.status("POST", "/api/email/confirm", &b.token, &code);
    assert_eq!(other.await, 400);
    let _: () = server
        .ok("POST", "/api/email/confirm", &a.token, &code)
        .await;
    assert!(server.app.store.start_reset("a", 0).unwrap().is_some());
    let mail: MailSettings = server.ok("GET", "/api/email", &a.token, ()).await;
    let email = Some("a@example.com".into());
    assert_eq!(mail, MailSettings { on: true, email });
}

// --- the second step ------------------------------------------------------

async fn half(server: &Server) -> SecondStep {
    let kdf = LoginStart {
        name: "cino".into(),
    };
    let kdf: KdfSettings = server.ok("POST", "/api/login/start", "", kdf).await;
    let (key, _) = keys::derive("correct horse", &kdf).unwrap();
    let login = Login {
        name: "cino".into(),
        login_key: Blob(key.as_bytes().to_vec()),
        device_name: "Laptop".into(),
    };
    match server.ok("POST", "/api/login", "", login).await {
        LoginAnswer::More(step) => step,
        LoginAnswer::Done(_) => panic!("no second step"),
    }
}

async fn finish(server: &Server, step: &SecondStep, proof: Proof) -> StatusCode {
    let finish = FinishLogin {
        ticket: step.ticket.clone(),
        proof,
    };
    let sent = server.send("POST", "/api/login/second", None, finish);
    sent.await.0
}

#[tokio::test]
async fn a_second_step_comes_after_the_password() {
    let mut server = server();
    let person = register(&server, "cino").await;
    let kdf = LoginStart {
        name: "cino".into(),
    };
    let kdf: KdfSettings = server.ok("POST", "/api/login/start", "", kdf).await;
    let (key, _) = keys::derive("correct horse", &kdf).unwrap();
    let change = |change| ChangeSecond {
        login_key: Blob(key.as_bytes().to_vec()),
        change,
    };
    let secret = "JBSWY3DPEHPK3PXP".to_owned();
    let totp = Totp::parse(&secret).unwrap();
    let code = |ahead: i64| totp.code((now() + ahead) as u64).0;

    // The token of a device is not enough to change it.
    let mut stolen = change(Change::SetTotp {
        secret: secret.clone(),
        code: code(0),
    });
    stolen.login_key = Blob(vec![0; 32]);
    let status = server.status("POST", "/api/second", &person.token, &stolen);
    assert_eq!(status.await, 401);
    let wrong = change(Change::SetTotp {
        secret: secret.clone(),
        code: "000000".into(),
    });
    let status = server.status("POST", "/api/second", &person.token, &wrong);
    assert_eq!(status.await, 400);
    assert_eq!(login(&server, "cino", "correct horse").await.0, 200);

    let set = change(Change::SetTotp {
        secret,
        code: code(-30),
    });
    let made: BackupCodes = server.ok("POST", "/api/second", &person.token, set).await;
    assert_eq!(made.codes.len(), 10);

    // The password alone gives no token now.
    let step = half(&server).await;
    assert!(step.totp && step.backup && step.mail.is_none());
    let bad = Proof::Totp {
        code: "000000".into(),
    };
    assert_eq!(finish(&server, &step, bad).await, 400);
    let used = Proof::Totp { code: code(-30) };
    assert_eq!(finish(&server, &step, used).await, 400, "used already");
    let right = || Proof::Totp { code: code(0) };
    assert_eq!(finish(&server, &step, right()).await, 200);
    assert_eq!(finish(&server, &step, right()).await, 400, "one login");
    let step = half(&server).await;
    let backup = || Proof::Backup {
        code: made.codes[3].to_lowercase().replace('-', " "),
    };
    assert_eq!(finish(&server, &step, backup()).await, 200);
    let step = half(&server).await;
    assert_eq!(finish(&server, &step, backup()).await, 400, "works once");

    // Codes by mail, once there is an address.
    let mail = change(Change::SetMail { on: true });
    let status = server.status("POST", "/api/second", &person.token, &mail);
    assert_eq!(status.await, 400);
    let email = Email {
        email: "cino@example.com".into(),
    };
    let _: () = server.ok("POST", "/api/email", &person.token, email).await;
    let (_, Letter::ConfirmEmail { code: sent }) = server.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    let sent = MailCode { mail_code: sent };
    let _: () = server
        .ok("POST", "/api/email/confirm", &person.token, sent)
        .await;
    let more: BackupCodes = server.ok("POST", "/api/second", &person.token, mail).await;
    assert!(more.codes.is_empty(), "the old ones still work");
    while server.letters.try_recv().is_ok() {}
    let step = half(&server).await;
    assert_eq!(step.mail.as_deref(), Some("c***@example.com"));
    let ask = LoginMail {
        ticket: step.ticket.clone(),
    };
    let _: () = server.ok("POST", "/api/login/mail", "", &ask).await;
    let (status, _) = server.send("POST", "/api/login/mail", None, &ask).await;
    assert_eq!(status, 400, "not so soon");
    let (_, Letter::LoginCode { code: sent }) = server.letters.try_recv().unwrap() else {
        panic!("no code");
    };
    let other = half(&server).await;
    let proof = || Proof::Mail { code: sent.clone() };
    assert_eq!(finish(&server, &other, proof()).await, 400, "another login");
    assert_eq!(finish(&server, &step, proof()).await, 200);

    // A passkey.
    let passkey = Passkey::generate("vault.example.com", "dXNlcg", "cino").unwrap();
    let add = change(Change::AddPasskey(NewPasskey {
        id: passkey.id.clone(),
        name: "Phone".into(),
        rp_id: passkey.rp_id.clone(),
        key: passkey.register().unwrap().public_key,
        vault_key: None,
    }));
    let _: BackupCodes = server.ok("POST", "/api/second", &person.token, add).await;
    let step = half(&server).await;
    assert_eq!(step.passkeys[0].id, passkey.id);
    let sign = |challenge: &str| {
        let origin = "https://vault.example.com";
        let client = client_data("webauthn.get", challenge, origin).unwrap();
        let signed = passkey.sign(client.as_bytes()).unwrap();
        Proof::Passkey(Assertion {
            id: signed.id,
            client_data: data_encoding::BASE64URL_NOPAD.encode(client.as_bytes()),
            authenticator_data: signed.authenticator_data,
            signature: signed.signature,
        })
    };
    let old = sign(&other.challenge);
    assert_eq!(finish(&server, &step, old).await, 400, "of another login");
    assert_eq!(finish(&server, &step, sign(&step.challenge)).await, 200);

    // Short codes cannot be tried without end, from wherever.
    let step = half(&server).await;
    let mut tries = Vec::new();
    for _ in 0..11 {
        let code = "000000".into();
        tries.push(finish(&server, &step, Proof::Totp { code }).await);
    }
    assert_eq!(tries[9], 400);
    assert_eq!(tries[10], 429);

    // Whoever runs the server can turn it off, and then nothing is left.
    server.app.store.remove_second("cino", now()).unwrap();
    assert_eq!(login(&server, "cino", "correct horse").await.0, 200);
    let none: SecondSettings = server.ok("GET", "/api/second", &person.token, ()).await;
    assert_eq!(none, SecondSettings::default());
}

#[tokio::test]
async fn a_browser_that_is_not_remembered_logs_out_by_itself() {
    let server = server();
    let ann = register(&server, "ann").await;
    let brief = login(&server, "ann", "correct horse").await.1.unwrap();
    let _: () = server
        .ok("POST", "/api/devices/brief", &brief.token, ())
        .await;
    let store = &server.app.store;
    let hours = |hours: i64| now() + hours * 60 * 60;
    // Each use counts.
    store.caller(&brief.token, hours(20)).unwrap();
    store.caller(&brief.token, hours(40)).unwrap();
    assert!(store.caller(&brief.token, hours(65)).is_err());
    let caller = store.caller(&ann.token, hours(65)).unwrap();
    assert_eq!(store.devices(caller).unwrap().len(), 2);
    // Nobody has to clean up.
    let start = LoginStart { name: "ann".into() };
    let kdf: KdfSettings = server.ok("POST", "/api/login/start", "", start).await;
    let again = Login {
        name: "ann".into(),
        login_key: Blob(
            keys::derive("correct horse", &kdf)
                .unwrap()
                .0
                .as_bytes()
                .to_vec(),
        ),
        device_name: "Web".into(),
    };
    store.login(&again, false, hours(65)).unwrap();
    assert_eq!(store.devices(caller).unwrap().len(), 2);
}

#[tokio::test]
async fn a_passkey_logs_in_by_itself() {
    let server = server();
    let ann = register(&server, "ann").await;
    let bob = register(&server, "bob").await;
    let passkey = Passkey::generate("vault.example.com", "dXNlcg", "ann").unwrap();
    let wrapping = WrappingKey::from_passkey(&[7; 32]).unwrap();
    let add = async |name: &str, token: &str, id: &str, key: &Passkey, sealed| {
        let start = LoginStart { name: name.into() };
        let kdf: KdfSettings = server.ok("POST", "/api/login/start", "", start).await;
        let (login_key, _) = keys::derive("correct horse", &kdf).unwrap();
        let change = Change::AddPasskey(NewPasskey {
            id: id.into(),
            name: "Phone".into(),
            rp_id: key.rp_id.clone(),
            key: key.register().unwrap().public_key,
            vault_key: sealed,
        });
        let login_key = Blob(login_key.as_bytes().to_vec());
        let change = ChangeSecond { login_key, change };
        let _: BackupCodes = server.ok("POST", "/api/second", token, change).await;
    };
    let login = async |by: &Passkey, challenge: &str| {
        let client = client_data("webauthn.get", challenge, "https://vault.example.com").unwrap();
        let signed = by.sign(client.as_bytes()).unwrap();
        let login = PasskeyLogin {
            challenge: challenge.into(),
            signed: Assertion {
                id: passkey.id.clone(),
                client_data: data_encoding::BASE64URL_NOPAD.encode(client.as_bytes()),
                authenticator_data: signed.authenticator_data,
                signature: signed.signature,
            },
            device_name: "Phone".into(),
        };
        server
            .send("POST", "/api/login/passkey/finish", None, login)
            .await
    };
    let start = async || {
        let start: PasskeyStart = server.ok("POST", "/api/login/passkey", "", ()).await;
        start.challenge
    };

    // One that only comes after the password opens nothing.
    add("ann", &ann.token, &passkey.id, &passkey, None).await;
    assert_eq!(login(&passkey, &start().await).await.0, 400);

    let sealed = Blob(ann.vault.wrap(&wrapping, ann.account).unwrap());
    add("ann", &ann.token, &passkey.id, &passkey, Some(sealed)).await;
    // Someone else says that this is their passkey.
    let other = Passkey::generate("vault.example.com", "dXNlcg", "bob").unwrap();
    let sealed = Blob(bob.vault.wrap(&wrapping, bob.account).unwrap());
    add("bob", &bob.token, &passkey.id, &other, Some(sealed)).await;

    let challenge = start().await;
    let (status, body) = login(&passkey, &challenge).await;
    assert_eq!(status, 200);
    let done: PasskeyLoggedIn = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        (done.name.as_str(), done.done.account),
        ("ann", ann.account)
    );
    let key = VaultKey::unwrap(&done.vault_key.0, &wrapping, ann.account).unwrap();
    assert_eq!(key.as_bytes(), ann.vault.as_bytes());
    let _: SecondSettings = server.ok("GET", "/api/second", &done.done.token, ()).await;

    assert_eq!(login(&passkey, &challenge).await.0, 400, "used already");
    assert_eq!(login(&passkey, "bWFkZXVw").await.0, 400);
    let mut tries = Vec::new();
    for _ in 0..11 {
        let sent = server.send("POST", "/api/login/passkey", None, ()).await;
        tries.push(sent.0);
    }
    assert_eq!((tries[9].as_u16(), tries[10].as_u16()), (200, 429));
}

// --- items ----------------------------------------------------------------

#[tokio::test]
async fn two_devices_sync_and_neither_overwrites_the_other() {
    let server = server();
    let person = register(&server, "cino").await;
    let second = login(&server, "cino", "correct horse").await.1.unwrap();
    let (id, key) = person.save(&server, &note("first")).await;

    let seen = changes(&server, &second.token, 0).await;
    assert_eq!(seen.items.len(), 1);
    let place = |revision| Place {
        account: person.account,
        item: id,
        revision,
    };
    let open = |stored: &StoredItem| {
        let key = ItemKey::unwrap(&stored.key.0, &person.vault, person.account, id).unwrap();
        Item::open(&stored.content.0, &key, place(stored.revision)).unwrap()
    };
    assert!(open(&seen.items[0]) == note("first"));

    // Both edit revision 1. The second to arrive is told what is there now.
    let path = format!("/api/items/{id}");
    let mine = sealed(&note("mine"), &key, &person.vault, place(2));
    let theirs = sealed(&note("theirs"), &key, &person.vault, place(2));
    let _: Saved = server.ok("PUT", &path, &person.token, mine).await;
    let (status, body) = server
        .send("PUT", &path, Some(&second.token), &theirs)
        .await;
    assert_eq!(status, 409);
    let current: StoredItem = serde_json::from_slice(&body).unwrap();
    assert!(open(&current) == note("mine"));

    let news = changes(&server, &second.token, seen.seq).await;
    assert_eq!(news.items, [current]);
    assert!(changes(&server, &second.token, news.seq)
        .await
        .items
        .is_empty());

    let stale = format!("{path}?base=1");
    let status = server.status("DELETE", &stale, &person.token, ()).await;
    assert_eq!(status, 409);
    let _: Saved = server
        .ok("DELETE", &format!("{path}?base=2"), &person.token, ())
        .await;
    let gone = changes(&server, &second.token, news.seq).await;
    assert!(gone.items[0].deleted && gone.items[0].content.0.is_empty());
}

#[tokio::test]
async fn people_cannot_reach_each_other() {
    let server = server();
    let (a, b) = (register(&server, "a").await, register(&server, "b").await);
    let (id, _) = a.save(&server, &note("private")).await;
    assert!(changes(&server, &b.token, 0).await.items.is_empty());
    let path = format!("/api/items?vault={}", a.account);
    assert_eq!(server.status("GET", &path, &b.token, ()).await, 404);
    let path = format!("/api/items/{id}?base=1&vault={}", a.account);
    assert_eq!(server.status("DELETE", &path, &b.token, ()).await, 404);
    for path in ["/api/items", "/api/devices", "/api/members", "/api/log"] {
        assert_eq!(server.send("GET", path, None, ()).await.0, 401, "{path}");
    }
}

// --- agents ---------------------------------------------------------------

#[tokio::test]
async fn an_agent_gets_what_was_shared_until_it_is_taken_back() {
    let server = server();
    let owner = register(&server, "cino").await;
    let claude = add_agent(&server, &owner, "Claude").await;
    let other = add_agent(&server, &owner, "OpenCode").await;
    let (id, key) = owner.save(&server, &note("API")).await;
    owner.save(&server, &note("bank")).await;
    owner.share(&server, &key, id, &claude).await;
    owner.share(&server, &key, id, &other).await;

    let got = shared(&server, &claude.token).await;
    assert_eq!(got.len(), 1);
    let members: Vec<Member> = server.ok("GET", "/api/members", &claude.token, ()).await;
    let sender = members.iter().find(|m| m.account == got[0].from).unwrap();
    let accept = |got: &SharedItem| {
        let share = Share {
            from: got.from,
            to: claude.account,
            item: got.item,
        };
        let key = claude
            .identity
            .accept(&got.sealed.0, &sender.public_key, share);
        let place = Place {
            account: got.from,
            item: got.item,
            revision: got.revision,
        };
        Item::open(&got.content.0, &key.unwrap(), place)
    };
    assert!(accept(&got[0]).unwrap() == note("API"));

    // Taking one member out replaces the key for those who stay.
    let new_key = ItemKey::generate().unwrap();
    let place = Place {
        account: owner.account,
        item: id,
        revision: 2,
    };
    let mut put = sealed(&note("API 2"), &new_key, &owner.vault, place);
    put.shares = Some(vec![ShareKey {
        to: claude.account,
        sealed: owner.sealed_for(&new_key, id, &claude),
    }]);
    let _: Saved = server
        .ok("PUT", &format!("/api/items/{id}"), &owner.token, put)
        .await;
    assert!(shared(&server, &other.token).await.is_empty());
    let got = shared(&server, &claude.token).await;
    assert!(accept(&got[0]).unwrap() == note("API 2"));

    let path = format!("/api/shares/{id}/{}", claude.account);
    let _: () = server.ok("DELETE", &path, &owner.token, ()).await;
    assert!(shared(&server, &claude.token).await.is_empty());
}

#[tokio::test]
async fn a_share_ends_on_time_and_quiet_polls_are_empty() {
    let server = server();
    let owner = register(&server, "cino").await;
    let agent = add_agent(&server, &owner, "Claude").await;
    let (id, key) = owner.save(&server, &note("API")).await;
    let now = vault_server::http::now();
    let token = |t: &str| server.app.store.caller(t, now).unwrap();
    let share = |expires| NewShare {
        item: id,
        to: agent.account,
        sealed: owner.sealed_for(&key, id, &agent),
        usage: Use::Ask,
        browser: false,
        expires: Some(expires),
    };
    let store = &server.app.store;
    assert!(store.share(token(&owner.token), &share(now), now).is_err());
    store
        .share(token(&owner.token), &share(now + 60), now)
        .unwrap();

    let caller = token(&agent.token);
    let first = store.shared_with(caller, None, now).unwrap();
    assert_eq!(first.items.unwrap().len(), 1);
    let quiet = store.shared_with(caller, Some(first.seq), now + 59);
    assert!(quiet.unwrap().items.is_none());
    let ended = store.shared_with(caller, Some(first.seq), now + 60);
    assert!(ended.unwrap().items.unwrap().is_empty());
}

#[tokio::test]
async fn agents_only_use_what_they_were_given() {
    let server = server();
    let owner = register(&server, "cino").await;
    let agent = add_agent(&server, &owner, "Claude").await;
    let stranger = register(&server, "stranger").await;

    let invite = server.status(
        "POST",
        "/api/invites",
        &agent.token,
        NewInvite { email: None },
    );
    assert_eq!(invite.await, 403);
    assert_eq!(
        server
            .status("POST", "/api/agents/stop", &agent.token, ())
            .await,
        403
    );
    let members: Vec<Member> = server.ok("GET", "/api/members", &agent.token, ()).await;
    assert!(members.iter().all(|m| m.account != stranger.account));
    assert!(members.iter().all(|m| m.owner_copy.is_none()));

    // The owner can look into the agent's vault, a stranger cannot.
    let path = format!("/api/items?vault={}", agent.account);
    assert_eq!(server.status("GET", &path, &owner.token, ()).await, 200);
    assert_eq!(server.status("GET", &path, &stranger.token, ()).await, 404);
    let path = format!("/api/agents/{}", agent.account);
    assert_eq!(
        server.status("DELETE", &path, &stranger.token, ()).await,
        404
    );
}

#[tokio::test]
async fn a_setup_code_works_once_and_the_owner_can_stop_everything() {
    let server = server();
    let owner = register(&server, "cino").await;
    let agent = add_agent(&server, &owner, "Claude").await;

    let code = Code::generate().unwrap();
    let setup = agent_setup(&code, agent.account, &agent.identity);
    let path = format!("/api/agents/{}/setup", agent.account);
    let _: () = server.ok("POST", &path, &owner.token, setup).await;
    assert_eq!(
        server.status("GET", "/api/shared", &agent.token, ()).await,
        401
    );
    let ready: AgentReady = server
        .ok("POST", "/api/agents/setup", "", redeem(&code))
        .await;
    let (status, _) = server
        .send("POST", "/api/agents/setup", None, redeem(&code))
        .await;
    assert_eq!(status, 400);

    let _: () = server
        .ok("POST", "/api/agents/stop", &owner.token, ())
        .await;
    assert_eq!(
        server.status("GET", "/api/shared", &ready.token, ()).await,
        401
    );
    assert_eq!(
        server.status("GET", "/api/items", &owner.token, ()).await,
        200
    );
}

// --- the server itself ----------------------------------------------------

#[tokio::test]
async fn plain_http_from_the_network_is_refused() {
    let ask = |behind_proxy, peer: [u8; 4], proto: Option<&'static str>| async move {
        let server = server_with(Store::in_memory().unwrap(), behind_proxy);
        let peer: SocketAddr = (peer, 5000).into();
        let mut request = Request::builder().uri("/api/items");
        if let Some(proto) = proto {
            request = request.header("x-forwarded-proto", proto);
        }
        let router = router(server.app.clone()).layer(Extension(ConnectInfo(peer)));
        let request = request.body(Body::empty()).unwrap();
        router.oneshot(request).await.unwrap().status()
    };
    // 401 means it got as far as asking for a token.
    assert_eq!(ask(false, [127, 0, 0, 1], None).await, 401);
    assert_eq!(ask(false, [192, 168, 1, 5], None).await, 403);
    assert_eq!(ask(false, [192, 168, 1, 5], Some("https")).await, 403);
    assert_eq!(ask(true, [172, 17, 0, 1], Some("https")).await, 401);
    assert_eq!(ask(true, [172, 17, 0, 1], Some("http")).await, 403);
    assert_eq!(ask(true, [127, 0, 0, 1], None).await, 403);
}

#[tokio::test]
async fn the_files_on_disk_hold_no_readable_secrets() {
    let dir = std::env::temp_dir().join(format!("home-vault-{}", Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let server = server_with(Store::open(&dir.join("vault.db")).unwrap(), false);
    let owner = register(&server, "cino").await;
    let agent = add_agent(&server, &owner, "Claude").await;
    let item = note("Needle in the haystack");
    let (id, key) = owner.save(&server, &item).await;
    owner.share(&server, &key, id, &agent).await;
    server.app.store.backup(&dir.join("copy.db")).unwrap();

    let secrets: [&[u8]; 6] = [
        item.name.as_bytes(),
        b"correct horse",
        owner.vault.as_bytes(),
        &*agent.identity.to_bytes(),
        owner.token.as_bytes(),
        agent.token.as_bytes(),
    ];
    let mut files = 0;
    for file in std::fs::read_dir(&dir).unwrap() {
        let path = file.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        files += 1;
        for (n, secret) in secrets.iter().enumerate() {
            let found = bytes.windows(secret.len()).any(|part| part == *secret);
            assert!(!found, "secret {n} is in {}", path.display());
        }
    }
    assert!(files >= 2);

    // The copy is a working database.
    let copy = Store::open(&dir.join("copy.db")).unwrap();
    let caller = copy.caller(&owner.token, 0).unwrap();
    assert_eq!(copy.changes(caller, None, 0).unwrap().items.len(), 1);

    // A database of the first version is brought up to date.
    let old = dir.join("old.db");
    copy.backup(&old).unwrap();
    let db = rusqlite::Connection::open(&old).unwrap();
    db.execute_batch(
        "ALTER TABLE devices DROP COLUMN brief; ALTER TABLE shares DROP COLUMN browser; DROP TABLE second; DROP TABLE passkeys;
         DROP TABLE backup_codes; DROP TABLE logins; DROP TABLE ask_phones;
         DROP TABLE asks; DROP TABLE phone_agents; DROP TABLE phones; DROP TABLE challenges;
         PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(db);
    let updated = Store::open(&old).unwrap();
    let caller = updated.caller(&owner.token, 0).unwrap();
    assert!(!updated.given_shares(caller).unwrap()[0].browser);
    drop(updated);

    // And one of 0.1.0, from before a passkey could open a vault.
    let db = rusqlite::Connection::open(&old).unwrap();
    db.execute_batch(
        "ALTER TABLE devices DROP COLUMN brief; ALTER TABLE passkeys DROP COLUMN vault_key; DROP TABLE challenges;
         PRAGMA user_version = 4;",
    )
    .unwrap();
    drop(db);
    let updated = Store::open(&old).unwrap();
    updated.start_passkey(0).unwrap();
    drop(updated);

    // And one of 0.2.0.
    let db = rusqlite::Connection::open(&old).unwrap();
    db.execute_batch("ALTER TABLE devices DROP COLUMN brief; PRAGMA user_version = 5;")
        .unwrap();
    drop(db);
    let updated = Store::open(&old).unwrap();
    updated.caller(&owner.token, 0).unwrap();

    // Windows does not delete files that are open.
    drop((copy, server, updated));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn an_agent_is_answered_from_a_phone_or_by_the_owner() {
    let server = server();
    let ann = register(&server, "ann").await;
    let bob = register(&server, "bob").await;
    let claude = add_agent(&server, &ann, "claude").await;
    let other = add_agent(&server, &bob, "other").await;

    let (id, code) = (Uuid::new_v4(), Code::generate().unwrap());
    let proof = || Blob(code.proof(Purpose::Phone).to_vec());
    let word = |text: &str| Blob(text.as_bytes().to_vec());
    let give = |agent: Uuid| PhoneAgent {
        agent,
        sealed: word("key"),
    };
    let new = |agents| NewPhone {
        id,
        proof: proof(),
        owner_copy: word("code"),
        agents,
    };
    // Nobody lets a phone answer for the agent of someone else.
    let foreign = new(vec![give(other.account)]);
    let status = server
        .status("POST", "/api/phones", &ann.token, foreign)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let _: () = server
        .ok(
            "POST",
            "/api/phones",
            &ann.token,
            new(vec![give(claude.account)]),
        )
        .await;
    let known: Vec<ForPhone> = server
        .ok("GET", "/api/asks/phones", &claude.token, ())
        .await;
    assert!(known.is_empty(), "nobody scanned the code yet");

    let pair = PairPhone {
        proof: proof(),
        name: "Pixel".into(),
    };
    let phone: Token = server.ok("POST", "/api/phone/pair", "", &pair).await;
    let status = server.status("POST", "/api/phone/pair", "", &pair).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a code works once");
    let known: Vec<ForPhone> = server
        .ok("GET", "/api/asks/phones", &claude.token, ())
        .await;
    assert_eq!(known.len(), 1);

    let ask = |id: Uuid, phone: Uuid| NewAsk {
        id,
        wait: 60,
        sealed: word("question"),
        phones: vec![ForPhone {
            phone,
            sealed: word("in short"),
        }],
    };
    let first = Uuid::new_v4();
    let path = format!("/api/asks/{first}");
    let on_phone = format!("/api/phone/asks/{first}");
    let _: () = server
        .ok("POST", "/api/asks", &claude.token, ask(first, id))
        .await;
    let none: Option<AskAnswer> = server.ok("GET", &path, &claude.token, ()).await;
    assert_eq!(none, None);
    let open: Vec<OpenAsk> = server.ok("GET", "/api/phone/asks", &phone.token, ()).await;
    assert_eq!((open[0].id, open[0].agent), (first, claude.account));
    assert_eq!(open[0].sealed, word("in short"));
    let open: Vec<OpenAsk> = server.ok("GET", "/api/asks", &ann.token, ()).await;
    assert_eq!(open[0].sealed, word("question"));

    // Not for anyone else, and a phone's token is good for nothing else.
    let open: Vec<OpenAsk> = server.ok("GET", "/api/asks", &bob.token, ()).await;
    assert!(open.is_empty());
    for (method, path, token) in [
        ("POST", path.as_str(), &bob.token),
        ("GET", &path, &other.token),
        ("GET", "/api/asks", &claude.token),
        ("GET", "/api/items", &phone.token),
        ("GET", "/api/asks", &phone.token),
        ("GET", "/api/phone/asks", &ann.token),
    ] {
        let status = server.status(method, path, token, word("yes")).await;
        assert!(status.is_client_error(), "{method} {path}: {status}");
    }

    let _: () = server
        .ok("POST", &on_phone, &phone.token, word("yes"))
        .await;
    let status = server.status("POST", &path, &ann.token, word("no")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the first answer counts");
    let answer: Option<AskAnswer> = server.ok("GET", &path, &claude.token, ()).await;
    let expected = AskAnswer {
        phone: Some(id),
        sealed: word("yes"),
    };
    assert_eq!(answer, Some(expected));
    let _: () = server.ok("DELETE", &path, &claude.token, ()).await;
    let status = server.status("GET", &path, &claude.token, ()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A phone only hears what is meant for it.
    let second = Uuid::new_v4();
    let _: () = server
        .ok("POST", "/api/asks", &other.token, ask(second, id))
        .await;
    let open: Vec<OpenAsk> = server.ok("GET", "/api/phone/asks", &phone.token, ()).await;
    assert!(open.is_empty());

    let state: PhoneState = server.ok("GET", "/api/phone", &phone.token, ()).await;
    assert!(!state.push && state.push_key.len() == 87);
    let push = |endpoint: &str| Push {
        endpoint: Some(endpoint.into()),
    };
    let inside = push("https://192.168.1.1/admin");
    let status = server
        .status("PUT", "/api/phone/push", &phone.token, inside)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let maker = push("https://web.push.apple.com/abc");
    let _: () = server
        .ok("PUT", "/api/phone/push", &phone.token, maker)
        .await;
    let again: PhoneState = server.ok("GET", "/api/phone", &phone.token, ()).await;
    assert_eq!((again.push, again.push_key), (true, state.push_key));

    let phones: Vec<Phone> = server.ok("GET", "/api/phones", &ann.token, ()).await;
    assert_eq!(phones[0].name, "Pixel");
    assert_eq!(phones[0].agents, [claude.account]);
    let path = format!("/api/phones/{id}");
    let status = server.status("DELETE", &path, &bob.token, ()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let _: () = server.ok("DELETE", &path, &ann.token, ()).await;
    let status = server
        .status("GET", "/api/phone/asks", &phone.token, ())
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_pages_for_browsers_can_be_turned_off() {
    const PAGES: &[File] = &[
        File {
            name: "index.html",
            zipped: true,
            print: "\"1\"",
            body: b"packed",
        },
        File {
            name: "look/a.webp",
            zipped: false,
            print: "\"2\"",
            body: b"picture",
        },
    ];
    let ask = async |web, behind_proxy, path: &str, known: &str| {
        let server = server_and_web(Store::in_memory().unwrap(), behind_proxy, web);
        let request = Request::get(path).header("if-none-match", known);
        let request = request.body(Body::empty()).unwrap();
        server.router.oneshot(request).await.unwrap()
    };
    let has = |answer: &Response<Body>, name: &str, value: &str| {
        answer.headers().get(name).is_some_and(|one| one == value)
    };

    let start = ask(PAGES, false, "/", "").await;
    assert_eq!(start.status(), 303);
    assert!(has(&start, "location", "/web/"));
    let index = ask(PAGES, false, "/web/", "").await;
    assert_eq!(index.status(), 200);
    assert!(has(&index, "content-encoding", "gzip"));
    assert!(has(&index, "cache-control", "no-cache"));
    let picture = ask(PAGES, false, "/web/look/a.webp", "").await;
    assert!(has(&picture, "content-type", "image/webp"));
    assert!(!picture.headers().contains_key("content-encoding"));
    assert_eq!(ask(PAGES, false, "/web/", "W/\"1\"").await.status(), 304);
    assert_eq!(ask(PAGES, false, "/web/../x", "").await.status(), 404);

    // Turned off, the server only says that it is there.
    assert_eq!(ask(&[], false, "/", "").await.status(), 200);
    assert_eq!(ask(&[], false, "/web/", "").await.status(), 404);
    // Without HTTPS people read why, instead of a word for programs.
    let refused = ask(PAGES, true, "/", "").await;
    assert_eq!(refused.status(), 403);
    assert!(has(&refused, "content-type", "text/html; charset=utf-8"));
}
