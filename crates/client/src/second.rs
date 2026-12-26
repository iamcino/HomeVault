//! Logging in on a new device, which can take a second step after the master
//! password.

use data_encoding::{BASE32_NOPAD, BASE64URL_NOPAD};
use http::{Method, Uri};
use serde::{Deserialize, Serialize};
use vault_api::*;
use vault_core::keys::{self, KdfSettings, VaultKey, WrappingKey};

use crate::{Api, Error, Result, Session, Vault};

pub enum LoginStep {
    Done(Session),
    More(HalfLogin),
}

impl LoginStep {
    /// For accounts that have no second step.
    pub fn done(self) -> Result<Session> {
        match self {
            Self::Done(session) => Ok(session),
            Self::More(_) => Err(Error::Invalid("this login needs a second step".into())),
        }
    }
}

/// The password was right. The server waits for the second step.
#[derive(Serialize, Deserialize)]
pub struct HalfLogin {
    pub step: SecondStep,
    pub(crate) server: String,
    pub(crate) name: String,
    pub(crate) kdf: KdfSettings,
}

impl HalfLogin {
    pub fn server(&self) -> &str {
        &self.server
    }

    /// Has a code sent to the address that `step.mail` hints at.
    pub fn send_mail(&self) -> Result<()> {
        let ticket = self.step.ticket.clone();
        let api = Api::new(&self.server, None)?;
        api.tell(Method::POST, "/api/login/mail", &LoginMail { ticket })
    }

    pub fn finish(&self, proof: Proof) -> Result<Session> {
        let ticket = self.step.ticket.clone();
        let finish = FinishLogin { ticket, proof };
        let api = Api::new(&self.server, None)?;
        let done = api.call(Method::POST, "/api/login/second", &finish)?;
        Ok(Session::logged_in(
            &self.server,
            &self.name,
            self.kdf.clone(),
            done,
        ))
    }
}

impl Session {
    /// What this account asks for besides the password.
    pub fn second(&self) -> Result<SecondSettings> {
        self.api()?.get("/api/second")
    }

    /// Gives new backup codes when the account had none.
    pub fn change_second(&self, password: &str, change: Change) -> Result<BackupCodes> {
        self.unlock(password)?;
        let (login_key, _) = keys::derive(password, self.kdf())?;
        let login_key = Blob(login_key.as_bytes().to_vec());
        let change = ChangeSecond { login_key, change };
        self.api()?.call(Method::POST, "/api/second", &change)
    }

    /// `secret` is what the passkey gives for our salt. Without it, the passkey
    /// only comes after the password.
    pub fn add_passkey(
        &self,
        password: &str,
        mut new: NewPasskey,
        secret: Option<&[u8; 32]>,
    ) -> Result<BackupCodes> {
        if let Some(secret) = secret {
            let vault = VaultKey::from_bytes(*self.unlock(password)?.key());
            let sealed = vault.wrap(&WrappingKey::from_passkey(secret)?, self.account)?;
            new.vault_key = Some(Blob(sealed));
        }
        self.change_second(password, Change::AddPasskey(new))
    }

    /// Something for a passkey to sign.
    pub fn start_passkey(server: &str) -> Result<PasskeyStart> {
        Api::new(server, None)?.call(Method::POST, "/api/login/passkey", &())
    }

    /// Logs in with nothing but a passkey, which opens the vault too.
    pub fn login_passkey(
        server: &str,
        login: &PasskeyLogin,
        secret: &[u8; 32],
    ) -> Result<(Self, Vault)> {
        let api = Api::new(server, None)?;
        let found = api.call(Method::POST, "/api/login/passkey/finish", login)?;
        let PasskeyLoggedIn {
            name,
            kdf,
            vault_key,
            done,
        } = found;
        let session = Self::logged_in(api.server(), &name, kdf, done);
        let vault = session.open_sealed(&vault_key, secret)?;
        Ok((session, vault))
    }

    /// Opens the vault of this device with one of the passkeys of the account.
    pub fn unlock_with_passkey(&self, id: &str, secret: &[u8; 32]) -> Result<Vault> {
        let known = self.second()?.passkeys.into_iter();
        let mut keys = known.filter(|key| key.id == id);
        let sealed = keys.find_map(|key| key.vault_key).ok_or(Error::Answer)?;
        self.open_sealed(&sealed, secret)
    }

    fn open_sealed(&self, sealed: &Blob, secret: &[u8; 32]) -> Result<Vault> {
        let wrapping = WrappingKey::from_passkey(secret)?;
        let key = VaultKey::unwrap(&sealed.0, &wrapping, self.account)?;
        self.unlock_with_key(*key.as_bytes())
    }
}

/// A secret for an authenticator app.
pub struct TotpSetup {
    pub secret: String,
    /// What the QR code says.
    pub address: String,
}

impl TotpSetup {
    pub fn new(name: &str) -> Result<Self> {
        let mut secret = [0; 20];
        getrandom::fill(&mut secret).map_err(|_| Error::Answer)?;
        let secret = BASE32_NOPAD.encode(&secret);
        // Names are only letters, digits and a few signs that need no escape.
        let name: String = name.chars().filter(|c| !" ?&#%/:".contains(*c)).collect();
        let address =
            format!("otpauth://totp/Home%20Vault:{name}?secret={secret}&issuer=Home%20Vault");
        Ok(Self { secret, address })
    }

    /// The QR code, row by row. True is dark.
    pub fn qr(&self) -> Result<Vec<Vec<bool>>> {
        crate::asks::qr(&self.address)
    }
}

/// The domain that passkeys for this server belong to. None for a bare number,
/// or without encryption, where browsers refuse them.
pub fn passkey_site(server: &str) -> Option<String> {
    let uri: Uri = server.parse().ok()?;
    let host = uri.host()?.to_lowercase();
    let safe = uri.scheme_str() == Some("https") || host == "localhost";
    let number = host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok();
    (safe && !number).then_some(host)
}

/// The page of the server where the person's browser asks for a passkey, for
/// programs that are no browser. The answer comes back to `port` on this
/// computer, with `state`.
pub enum PasskeyPage<'a> {
    Make { session: &'a Session },
    Use { half: &'a HalfLogin },
}

impl PasskeyPage<'_> {
    pub fn address(&self, port: u16, state: &str) -> String {
        let (server, rest) = match self {
            Self::Make { session } => {
                let user = BASE64URL_NOPAD.encode(session.account.as_bytes());
                let name = session.name.replace(['&', '#', '%', '+'], "");
                (&session.server, format!("make=1&user={user}&name={name}"))
            }
            Self::Use { half } => {
                let site = passkey_site(&half.server);
                let ids = half.step.passkeys.iter();
                let ids = ids.filter(|key| Some(&key.rp_id) == site.as_ref());
                let ids: String = ids.map(|key| format!("&id={}", key.id)).collect();
                let challenge = &half.step.challenge;
                (&half.server, format!("challenge={challenge}{ids}"))
            }
        };
        format!("{server}/passkey#port={port}&state={state}&{rest}")
    }
}

/// What came back from that page.
pub fn passkey_answer<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let bytes = BASE64URL_NOPAD.decode(text.as_bytes()).ok();
    let read = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    read.ok_or(Error::Answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault_core::totp::Totp;

    #[test]
    fn passkeys_need_a_name_and_encryption() {
        let site = |server| passkey_site(server);
        assert_eq!(
            site("https://Vault.example.com:8443"),
            Some("vault.example.com".into())
        );
        assert_eq!(site("http://localhost:8770"), Some("localhost".into()));
        for none in [
            "https://192.168.1.2",
            "http://127.0.0.1:8770",
            "https://[::1]",
        ] {
            assert_eq!(site(none), None, "{none}");
        }
    }

    #[test]
    fn the_setup_can_be_read_again() {
        let setup = TotpSetup::new("cino").unwrap();
        let by_address = Totp::parse(&setup.address).unwrap();
        assert!(by_address == Totp::parse(&setup.secret).unwrap());
        let qr = setup.qr().unwrap();
        assert!(qr.iter().all(|row| row.len() == qr.len()));
    }
}
