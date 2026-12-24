//! The vault inside a browser extension, for people with a server and without
//! the desktop app. It runs in a worker of the extension, where pages cannot
//! reach it. All of it is the same code as in the app.

use serde::Serialize;
use vault_api::Changes;
use vault_client::{
    exchange::{self, Format},
    manage,
    second::{passkey_site, HalfLogin, LoginStep, TotpSetup},
    site::Call,
    streets, Entry, Error, Result, Session, Vault,
};
use vault_core::code::Code;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct Keeper {
    session: Option<Session>,
    open: Option<Open>,
    /// A login that waits for its second step, until `waiting` hands it out.
    half: Option<HalfLogin>,
}

struct Open {
    vault: Vault,
    entries: Vec<Entry>,
}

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
        self.open = Some(Open {
            vault,
            entries: Vec::new(),
        });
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
        open.entries = open.vault.read(&sealed).map_err(trouble)?;
        text(&sealed).map_err(trouble)
    }

    /// With what `fetch` gave.
    pub fn load(&mut self, sealed: &str) -> std::result::Result<(), JsError> {
        let open = self.opened().map_err(trouble)?;
        let sealed: Changes = read(sealed).map_err(trouble)?;
        open.entries = open.vault.read(&sealed).map_err(trouble)?;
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
        let done = call
            .run(&open.vault, &mut open.entries, now())
            .map_err(trouble)?;
        let answer = Answer {
            answer: done.answer,
            changed: done.changed,
            in_use: true,
            copy: None,
        };
        text(&answer).map_err(trouble)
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
        let streets = streets::of(&open.vault, &sealed).map_err(trouble)?;
        let (file, _) = exchange::write(format, &open.entries, &streets).map_err(trouble)?;
        String::from_utf8(file.to_vec()).map_err(|_| trouble(Error::Answer))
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
        self.open = Some(Open {
            vault,
            entries: Vec::new(),
        });
        Ok(())
    }

    fn opened(&mut self) -> Result<&mut Open> {
        self.open.as_mut().ok_or_else(locked)
    }
}

fn locked() -> Error {
    Error::Invalid("the vault is locked".into())
}
