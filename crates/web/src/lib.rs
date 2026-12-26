//! The vault inside a browser extension, for people with a server and without
//! the desktop app. It runs in a worker of the extension, where pages cannot
//! reach it. All of it is the same code as in the app.

use serde::Serialize;
use vault_api::{Assertion, Changes, NewPasskey, PasskeyLogin};
use vault_client::{
    asks::Reply,
    exchange::{self, Format},
    leaks,
    manage::{self, Opened},
    second::{passkey_site, HalfLogin, LoginStep, TotpSetup},
    site::Call,
    Error, Result, Session,
};
use vault_core::code::Code;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct Keeper {
    session: Option<Session>,
    open: Option<Opened>,
    /// A login that waits for its second step, until `waiting` hands it out.
    half: Option<HalfLogin>,
}

const LEAKS: &str = "leaks";

/// What came of a call, for the extension to act on.
#[derive(Serialize)]
struct Answer {
    answer: serde_json::Value,
    /// The items are different now.
    changed: bool,
    in_use: bool,
    copy: Option<String>,
}

/// So that the extension can say it in the person's language.
#[derive(Serialize)]
struct Trouble {
    kind: &'static str,
    message: String,
}

fn trouble(error: Error) -> JsError {
    let kind = match &error {
        Error::WrongPassword => "password",
        Error::WrongCode => "code",
        Error::Network(_) => "network",
        Error::Refused { status: 401, .. } => "logged_out",
        _ => "other",
    };
    let message = error.to_string();
    JsError::new(&text(&Trouble { kind, message }).unwrap_or_default())
}

fn text(of: &impl Serialize) -> Result<String> {
    serde_json::to_string(of).map_err(|_| Error::Answer)
}

fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|_| Error::Answer)
}

/// The texts of the QR codes in a picture, given as the brightness of each
/// point. People photograph nothing: it is what their screen shows.
#[wasm_bindgen]
pub fn read_qr(points: &[u8], width: usize) -> Vec<String> {
    let height = points.len().checked_div(width).unwrap_or_default();
    let look = |dark: bool| {
        let point = |x: usize, y: usize| match dark {
            true => 255 - points[y * width + x],
            false => points[y * width + x],
        };
        let mut picture = rqrr::PreparedImage::prepare_from_greyscale(width, height, point);
        let codes = picture.detect_grids().into_iter();
        codes
            .filter_map(|code| Some(code.decode().ok()?.1))
            .collect::<Vec<_>>()
    };
    let found = look(false);
    match found.is_empty() {
        // Light on dark, as pages in dark mode have it.
        true => look(true),
        false => found,
    }
}

fn now() -> u64 {
    (js_sys::Date::now() / 1000.0) as u64
}

#[wasm_bindgen]
impl Keeper {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes an account and opens it. Gives the recovery code, which is shown
    /// once and stored nowhere.
    pub fn register(
        &mut self,
        server: &str,
        invite: &str,
        name: &str,
        password: &str,
        device: &str,
    ) -> std::result::Result<String, JsError> {
        let (session, code) =
            Session::register(server, invite, name, password, device).map_err(trouble)?;
        self.open(session, password).map_err(trouble)?;
        Ok(code.to_text().to_string())
    }

    pub fn login(
        &mut self,
        server: &str,
        name: &str,
        password: &str,
        device: &str,
    ) -> std::result::Result<(), JsError> {
        let step = Session::login(server, name, password, device).map_err(trouble)?;
        self.log_in(step, password).map_err(trouble)
    }

    /// What the login still waits for, when the password alone was not enough.
    /// The page that asks for it keeps this and the password, because a browser
    /// can put all else to rest while someone looks for their code.
    pub fn waiting(&mut self) -> std::result::Result<Option<String>, JsError> {
        let Some(mut half) = self.half.take() else {
            return Ok(None);
        };
        let site = passkey_site(half.server());
        let keys = &mut half.step.passkeys;
        keys.retain(|key| Some(&key.rp_id) == site.as_ref());
        Ok(Some(text(&half).map_err(trouble)?))
    }

    pub fn send_login_code(&self, half: &str) -> std::result::Result<(), JsError> {
        let half: HalfLogin = read(half).map_err(trouble)?;
        half.send_mail().map_err(trouble)
    }

    /// `proof` is a `vault_api::Proof`.
    pub fn finish_login(
        &mut self,
        half: &str,
        password: &str,
        proof: &str,
    ) -> std::result::Result<(), JsError> {
        let half: HalfLogin = read(half).map_err(trouble)?;
        let session = half
            .finish(read(proof).map_err(trouble)?)
            .map_err(trouble)?;
        self.open(session, password).map_err(trouble)
    }

    /// Two-step login as the server has it, and the domain for its passkeys.
    pub fn second(&self) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let second = session.second().map_err(trouble)?;
        let site = passkey_site(&session.server);
        let user = data_encoding::BASE64URL_NOPAD.encode(session.account.as_bytes());
        let all = serde_json::json!({ "second": second, "site": site, "user": user, "name": session.name });
        text(&all).map_err(trouble)
    }

    /// `change` is a `vault_api::Change`. Gives new backup codes, if any.
    pub fn change_second(
        &self,
        password: &str,
        change: &str,
    ) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let change = read(change).map_err(trouble)?;
        let codes = session.change_second(password, change).map_err(trouble)?;
        text(&codes).map_err(trouble)
    }

    /// `new` is a `vault_api::NewPasskey`. With the secret that the passkey
    /// gives, it opens the vault by itself.
    pub fn add_passkey(
        &self,
        password: &str,
        new: &str,
        secret: Option<Vec<u8>>,
    ) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let new: NewPasskey = read(new).map_err(trouble)?;
        let secret = secret.as_deref().map(exactly).transpose()?;
        let codes = session
            .add_passkey(password, new, secret)
            .map_err(trouble)?;
        text(&codes).map_err(trouble)
    }

    /// Something for a passkey to sign, for logging in with nothing else.
    pub fn start_passkey(&self, server: &str) -> std::result::Result<String, JsError> {
        Ok(Session::start_passkey(server).map_err(trouble)?.challenge)
    }

    /// `signed` is a `vault_api::Assertion`.
    pub fn login_passkey(
        &mut self,
        server: &str,
        challenge: &str,
        signed: &str,
        secret: &[u8],
        device: &str,
    ) -> std::result::Result<(), JsError> {
        let signed: Assertion = read(signed).map_err(trouble)?;
        let login = PasskeyLogin {
            challenge: challenge.into(),
            signed,
            device_name: device.into(),
        };
        let (session, vault) =
            Session::login_passkey(server, &login, exactly(secret)?).map_err(trouble)?;
        self.half = None;
        self.session = Some(session);
        self.open = Some(Opened::new(vault));
        Ok(())
    }

    pub fn unlock_with_passkey(
        &mut self,
        id: &str,
        secret: &[u8],
    ) -> std::result::Result<(), JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let vault = session
            .unlock_with_passkey(id, exactly(secret)?)
            .map_err(trouble)?;
        self.open = Some(Opened::new(vault));
        Ok(())
    }

    /// A secret for an authenticator app, with its QR code row by row.
    pub fn new_totp(&self) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let setup = TotpSetup::new(&session.name).map_err(trouble)?;
        let qr = setup.qr().map_err(trouble)?;
        text(&serde_json::json!({ "secret": setup.secret, "qr": qr })).map_err(trouble)
    }

    /// Has a reset code mailed to the person, if the account has an address.
    pub fn ask_reset(&self, server: &str, name: &str) -> std::result::Result<(), JsError> {
        Session::ask_reset(server, name).map_err(trouble)
    }

    /// Sets a new master password. Gives the new recovery code. The vault is
    /// open afterwards, unless logging in failed.
    pub fn recover(
        &mut self,
        server: &str,
        reset: &str,
        recovery: &str,
        password: &str,
        device: &str,
    ) -> std::result::Result<String, JsError> {
        let code = Code::parse(recovery).map_err(|_| trouble(Error::WrongCode))?;
        let (session, code) =
            Session::recover(server, reset, &code, password, device).map_err(trouble)?;
        // All devices are logged out now, so what was here is of no use.
        self.open = None;
        self.session = None;
        // The code has to be seen whatever happens here.
        let _ = session.and_then(|step| self.log_in(step, password));
        Ok(code.to_text().to_string())
    }

    /// What to keep between starts. It opens nothing by itself.
    pub fn session(&self) -> Option<String> {
        text(self.session.as_ref()?).ok()
    }

    pub fn set_session(&mut self, session: &str) -> std::result::Result<(), JsError> {
        self.session = Some(read(session).map_err(trouble)?);
        Ok(())
    }

    pub fn unlock(&mut self, password: &str) -> std::result::Result<(), JsError> {
        let session = self.session.clone().ok_or_else(locked).map_err(trouble)?;
        self.open(session, password).map_err(trouble)
    }

    /// The key of the open vault. Whoever has it does not need the master
    /// password, so it only goes where the person allowed it.
    pub fn key(&self) -> Option<Vec<u8>> {
        Some(self.open.as_ref()?.vault.key().to_vec())
    }

    pub fn unlock_with_key(&mut self, key: &[u8]) -> std::result::Result<(), JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let key = key.try_into().map_err(|_| trouble(Error::Answer))?;
        let vault = session.unlock_with_key(key).map_err(trouble)?;
        self.open = Some(Opened::new(vault));
        Ok(())
    }

    pub fn lock(&mut self) {
        self.open = None;
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Fetches the items. Gives them as the server has them, sealed, to keep
    /// for when it is out of reach.
    pub fn fetch(&mut self) -> std::result::Result<String, JsError> {
        let open = self.opened().map_err(trouble)?;
        let sealed = open.vault.sealed_items().map_err(trouble)?;
        open.read(&sealed).map_err(trouble)?;
        text(&sealed).map_err(trouble)
    }

    /// With what `fetch` gave.
    pub fn load(&mut self, sealed: &str) -> std::result::Result<(), JsError> {
        let open = self.opened().map_err(trouble)?;
        let sealed: Changes = read(sealed).map_err(trouble)?;
        open.read(&sealed).map_err(trouble)?;
        Ok(())
    }

    /// Answers one of the questions in `vault_client::site`.
    pub fn ask(&mut self, call: &str) -> std::result::Result<String, JsError> {
        let open = self.opened().map_err(trouble)?;
        let call: Call = read(call).map_err(trouble)?;
        let done = call
            .run(&open.vault, &mut open.entries, now())
            .map_err(trouble)?;
        let answer = Answer {
            answer: done.answer,
            changed: done.changed,
            in_use: done.in_use,
            copy: done.copy,
        };
        text(&answer).map_err(trouble)
    }

    /// Answers one of the questions in `vault_client::manage`.
    pub fn manage(&mut self, call: &str) -> std::result::Result<String, JsError> {
        let open = self.opened().map_err(trouble)?;
        let call: manage::Call = read(call).map_err(trouble)?;
        let done = call.run(open, now()).map_err(trouble)?;
        let answer = Answer {
            answer: done.answer,
            changed: done.changed,
            in_use: true,
            copy: None,
        };
        text(&answer).map_err(trouble)
    }

    /// `reply` is a `vault_client::asks::Reply`. Only a no needs no password.
    /// Gives whether an item is different now.
    pub fn answer(
        &mut self,
        password: &str,
        id: &str,
        reply: &str,
    ) -> std::result::Result<bool, JsError> {
        let reply: Reply = read(reply).map_err(trouble)?;
        if reply != Reply::No {
            let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
            session.unlock(password).map_err(trouble)?;
        }
        let id = id.parse().map_err(|_| trouble(Error::Answer))?;
        let open = self.opened().map_err(trouble)?;
        manage::answer(open, id, reply, now()).map_err(trouble)
    }

    /// The whole vault in a file for other apps, which everyone can read.
    pub fn export(&mut self, password: &str, table: bool) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        session.unlock(password).map_err(trouble)?;
        let open = self.opened().map_err(trouble)?;
        let format = match table {
            true => Format::Csv,
            false => Format::Json,
        };
        let sealed = open.vault.sealed_items().map_err(trouble)?;
        open.read(&sealed).map_err(trouble)?;
        let (file, _) = exchange::write(format, &open.entries, &open.streets).map_err(trouble)?;
        String::from_utf8(file.to_vec()).map_err(|_| trouble(Error::Answer))
    }

    /// Asks about some of the passwords that may have been stolen. Gives how
    /// many are left to ask about.
    pub fn check_leaks(&mut self, service: &str) -> std::result::Result<usize, JsError> {
        let open = self.opened().map_err(trouble)?;
        let due: Vec<_> = open.leaks.due(&open.entries, now()).into_iter().collect();
        let Some(some) = due
            .chunk_by(|one, next| one.shared() == next.shared())
            .next()
        else {
            return Ok(0);
        };
        let times = leaks::times(service, some).map_err(trouble)?;
        let learned = some.iter().cloned().zip(times).collect();
        open.leaks.learn(learned, now());
        Ok(due.len() - some.len())
    }

    /// What came of that, sealed, to keep on this device.
    pub fn leaks(&mut self) -> std::result::Result<Vec<u8>, JsError> {
        let open = self.opened().map_err(trouble)?;
        let known = text(&open.leaks).map_err(trouble)?;
        open.vault.seal(LEAKS, known.as_bytes()).map_err(trouble)
    }

    /// With what `leaks` gave, or nothing to forget it.
    pub fn set_leaks(&mut self, sealed: Option<Vec<u8>>) -> std::result::Result<(), JsError> {
        let open = self.opened().map_err(trouble)?;
        let plain = sealed.and_then(|sealed| open.vault.unseal(LEAKS, &sealed).ok());
        let known = plain.and_then(|plain| serde_json::from_slice(&plain).ok());
        open.leaks = known.unwrap_or_default();
        Ok(())
    }

    /// For what this device keeps to itself, such as when an item was used.
    pub fn seal(&mut self, name: &str, plain: &str) -> std::result::Result<Vec<u8>, JsError> {
        let open = self.opened().map_err(trouble)?;
        open.vault.seal(name, plain.as_bytes()).map_err(trouble)
    }

    pub fn unseal(&mut self, name: &str, sealed: &[u8]) -> std::result::Result<String, JsError> {
        let open = self.opened().map_err(trouble)?;
        let plain = open.vault.unseal(name, sealed).map_err(trouble)?;
        String::from_utf8(plain.to_vec()).map_err(|_| trouble(Error::Answer))
    }

    pub fn change_password(&mut self, old: &str, new: &str) -> std::result::Result<(), JsError> {
        let session = self.session.as_mut().ok_or_else(locked).map_err(trouble)?;
        session.change_password(old, new).map_err(trouble)
    }

    /// For a browser that the person does not want to be remembered in.
    pub fn make_brief(&self) -> std::result::Result<(), JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        session.make_brief().map_err(trouble)
    }

    /// Where the account is logged in.
    pub fn devices(&self) -> std::result::Result<String, JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        text(&session.devices().map_err(trouble)?).map_err(trouble)
    }

    pub fn log_out_device(&self, id: &str) -> std::result::Result<(), JsError> {
        let session = self.session.as_ref().ok_or_else(locked).map_err(trouble)?;
        let id = id.parse().map_err(|_| trouble(Error::Answer))?;
        session.remove_device(id).map_err(trouble)
    }

    /// Also when the server is out of reach: then only this device forgets.
    pub fn logout(&mut self) {
        self.open = None;
        if let Some(session) = self.session.take() {
            let _ = session.logout();
        }
    }
}

impl Keeper {
    fn log_in(&mut self, step: LoginStep, password: &str) -> Result<()> {
        self.half = None;
        match step {
            LoginStep::Done(session) => self.open(session, password),
            LoginStep::More(half) => {
                self.half = Some(half);
                Ok(())
            }
        }
    }

    fn open(&mut self, session: Session, password: &str) -> Result<()> {
        let vault = session.unlock(password)?;
        self.session = Some(session);
        self.open = Some(Opened::new(vault));
        Ok(())
    }

    fn opened(&mut self) -> Result<&mut Opened> {
        self.open.as_mut().ok_or_else(locked)
    }
}

fn exactly(secret: &[u8]) -> std::result::Result<&[u8; 32], JsError> {
    secret.try_into().map_err(|_| trouble(Error::Answer))
}

fn locked() -> Error {
    Error::Invalid("the vault is locked".into())
}
