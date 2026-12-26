//! The second step of logging in: a one-time code, a passkey, a code sent by
//! mail, or a backup code. The master password comes first, because the vault
//! opens with it. Only a passkey that can keep a secret opens it by itself.

use data_encoding::{BASE32_NOPAD, BASE64URL_NOPAD};
use ring::signature::{self, UnparsedPublicKey};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use vault_api::*;
use vault_core::{passkey::may_use, totp::Totp};

use crate::{
    store::{add_device, blob, from_json, hash, log, login_hash, random, secret_text, short_text},
    store::{Caller, Store},
    Error, Result,
};

pub const TABLES: &str = "
-- What a person needs besides the master password. No row, no passkey: nothing.
CREATE TABLE second (
    account BLOB PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    totp TEXT,
    -- When the last code was from, so that none works twice.
    totp_step INTEGER NOT NULL DEFAULT 0,
    mail INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE passkeys (
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    rp_id TEXT NOT NULL,
    key BLOB NOT NULL,
    created INTEGER NOT NULL,
    -- Sealed with the secret of the passkey, when it opens the vault by itself.
    vault_key BLOB,
    PRIMARY KEY (account, id)
) STRICT, WITHOUT ROWID;
-- What was given out for logging in with nothing but a passkey.
CREATE TABLE challenges (
    challenge TEXT PRIMARY KEY,
    expires INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE backup_codes (
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    code_hash BLOB NOT NULL,
    PRIMARY KEY (account, code_hash)
) STRICT, WITHOUT ROWID;
-- Logins where the password was right and the second step is still to come.
CREATE TABLE logins (
    ticket_hash BLOB PRIMARY KEY,
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    device TEXT NOT NULL,
    challenge TEXT NOT NULL,
    mail_hash BLOB,
    mailed INTEGER NOT NULL DEFAULT 0,
    expires INTEGER NOT NULL
) STRICT;
CREATE INDEX logins_account ON logins(account);
";

/// For databases from before passkeys could open a vault.
pub const PASSKEYS_OPEN: &str = "
ALTER TABLE passkeys ADD COLUMN vault_key BLOB;
CREATE TABLE challenges (
    challenge TEXT PRIMARY KEY,
    expires INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
";

const LOGIN_SECS: i64 = 10 * 60;
const MAIL_PAUSE_SECS: i64 = 60;
const BACKUP_CODES: usize = 10;
const MAX_PASSKEYS: i64 = 20;
const LATE: Error = Error::Invalid("this login took too long, start again");
const WRONG: Error = Error::Invalid("the code is wrong or was used already");

/// How the second step can be done, or nothing when the account has none.
pub(crate) fn start(
    tx: &Transaction,
    account: Uuid,
    device: &str,
    mail_on: bool,
    now: i64,
) -> Result<Option<SecondStep>> {
    if !is_on(tx, account)? {
        return Ok(None);
    }
    let settings = settings(tx, account)?;
    let email: Option<String> =
        tx.query_row("SELECT email FROM accounts WHERE id = ?1", [account], |r| {
            r.get(0)
        })?;
    let mut keys = tx.prepare("SELECT id, rp_id FROM passkeys WHERE account = ?1")?;
    let keys = keys.query_map([account], |r| {
        Ok(PasskeyId {
            id: r.get(0)?,
            rp_id: r.get(1)?,
        })
    })?;
    let step = SecondStep {
        ticket: secret_text()?,
        challenge: secret_text()?,
        totp: settings.totp,
        backup: settings.backup_left > 0,
        mail: email.filter(|_| settings.mail && mail_on).map(masked),
        passkeys: keys.collect::<rusqlite::Result<_>>()?,
    };
    tx.execute("DELETE FROM logins WHERE expires <= ?1", [now])?;
    tx.execute(
        "INSERT INTO logins (ticket_hash, account, device, challenge, expires)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            hash(b"login", step.ticket.as_bytes()),
            account,
            short_text(device),
            step.challenge,
            now + LOGIN_SECS
        ],
    )?;
    Ok(Some(step))
}

impl Store {
    /// Whose login this is, to count its attempts.
    pub fn login_of(&self, ticket: &str, now: i64) -> Result<Uuid> {
        let found = self.lock().query_row(
            "SELECT account FROM logins WHERE ticket_hash = ?1 AND expires > ?2",
            params![hash(b"login", ticket.as_bytes()), now],
            |r| r.get(0),
        );
        found.optional()?.ok_or(LATE)
    }

    /// The address and the code to mail there.
    pub fn login_mail(&self, ticket: &str, now: i64) -> Result<(String, String)> {
        let account = self.login_of(ticket, now)?;
        self.write(|tx| {
            let recent: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM logins WHERE account = ?1 AND mailed > ?2)",
                params![account, now - MAIL_PAUSE_SECS],
                |r| r.get(0),
            )?;
            if recent {
                return Err(Error::Invalid("a code was sent a moment ago"));
            }
            let email: Option<String> = tx
                .query_row(
                    "SELECT a.email FROM accounts a JOIN second s ON s.account = a.id
                     WHERE a.id = ?1 AND s.mail = 1",
                    [account],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let email = email.ok_or(Error::Invalid("codes by mail are not turned on"))?;
            // Below a million times the largest multiple, so that every code
            // is as likely as the others.
            let number = loop {
                let number = u32::from_be_bytes(random()?);
                if number < u32::MAX / 1_000_000 * 1_000_000 {
                    break number % 1_000_000;
                }
            };
            let code = format!("{number:06}");
            tx.execute(
                "UPDATE logins SET mail_hash = ?1, mailed = ?2 WHERE ticket_hash = ?3",
                params![
                    hash(b"login-mail", code.as_bytes()),
                    now,
                    hash(b"login", ticket.as_bytes())
                ],
            )?;
            Ok((email, code))
        })
    }

    /// Logs in. Gives the name of the device too, for the notice.
    pub fn finish_login(&self, finish: &FinishLogin, now: i64) -> Result<(LoggedIn, String)> {
        let ticket = hash(b"login", finish.ticket.as_bytes());
        self.write(|tx| {
            let (account, device, challenge, mailed) = tx
                .query_row(
                    "SELECT account, device, challenge, mail_hash FROM logins
                     WHERE ticket_hash = ?1 AND expires > ?2",
                    params![ticket, now],
                    |r| {
                        let mailed: Option<Vec<u8>> = r.get(3)?;
                        Ok((
                            r.get::<_, Uuid>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            mailed,
                        ))
                    },
                )
                .optional()?
                .ok_or(LATE)?;
            let right = match &finish.proof {
                Proof::Totp { code } => use_totp(tx, account, code, now)?,
                Proof::Mail { code } => {
                    mailed.is_some_and(|sent| sent == hash(b"login-mail", digits(code).as_bytes()))
                }
                Proof::Backup { code } => {
                    let used = tx.execute(
                        "DELETE FROM backup_codes WHERE account = ?1 AND code_hash = ?2",
                        params![account, backup_hash(code)],
                    )?;
                    if used > 0 {
                        log(tx, account, "use_backup_code", None, now)?;
                    }
                    used > 0
                }
                Proof::Passkey(signed) => {
                    let known: Option<(String, Vec<u8>)> = tx
                        .query_row(
                            "SELECT rp_id, key FROM passkeys WHERE account = ?1 AND id = ?2",
                            params![account, signed.id],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    known.is_some_and(|(site, key)| {
                        is_signed(signed, &site, &key, &challenge, false)
                    })
                }
            };
            if !right {
                return Err(WRONG);
            }
            tx.execute("DELETE FROM logins WHERE ticket_hash = ?1", [ticket])?;
            log(tx, account, "login", None, now)?;
            let Token { token } = add_device(tx, account, &device, now)?;
            let done = tx.query_row(
                "SELECT vault_key, identity FROM accounts WHERE id = ?1",
                [account],
                |r| {
                    Ok(LoggedIn {
                        account,
                        token,
                        vault_key: blob(r, 0)?,
                        identity: blob(r, 1)?,
                    })
                },
            )?;
            Ok((done, device))
        })
    }

    /// Something for a passkey to sign, before anyone knows whose it is.
    pub fn start_passkey(&self, now: i64) -> Result<PasskeyStart> {
        let challenge = secret_text()?;
        self.write(|tx| {
            tx.execute("DELETE FROM challenges WHERE expires <= ?1", [now])?;
            tx.execute(
                "INSERT INTO challenges VALUES (?1, ?2)",
                params![challenge, now + LOGIN_SECS],
            )?;
            Ok(())
        })?;
        Ok(PasskeyStart { challenge })
    }

    /// Logs in with nothing but a passkey. It has to have checked the person,
    /// with a PIN or a finger, so it is two steps in one.
    pub fn login_passkey(&self, login: &PasskeyLogin, now: i64) -> Result<PasskeyLoggedIn> {
        let known = self.write(|tx| {
            // Also when the rest goes wrong: each works once.
            Ok(tx.execute(
                "DELETE FROM challenges WHERE challenge = ?1 AND expires > ?2",
                params![login.challenge, now],
            )?)
        })?;
        if known == 0 {
            return Err(LATE);
        }
        let signed = &login.signed;
        self.write(|tx| {
            // Anyone can add a passkey with the id of another, so only the
            // signature says which it is.
            let mut keys = tx.prepare(
                "SELECT account, rp_id, key, vault_key FROM passkeys
                 WHERE id = ?1 AND vault_key IS NOT NULL",
            )?;
            let keys = keys.query_map([&signed.id], |r| {
                Ok((
                    r.get::<_, Uuid>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    blob(r, 3)?,
                ))
            })?;
            let keys = keys.collect::<rusqlite::Result<Vec<_>>>()?;
            let (account, _, _, opens) = keys
                .into_iter()
                .find(|(_, site, key, _)| is_signed(signed, site, key, &login.challenge, true))
                .ok_or(Error::Invalid("this passkey does not open a vault here"))?;
            log(tx, account, "login", None, now)?;
            let Token { token } = add_device(tx, account, &login.device_name, now)?;
            let (name, kdf, vault_key, identity) = tx.query_row(
                "SELECT name, kdf, vault_key, identity FROM accounts WHERE id = ?1",
                [account],
                |r| Ok((r.get(0)?, r.get::<_, String>(1)?, blob(r, 2)?, blob(r, 3)?)),
            )?;
            Ok(PasskeyLoggedIn {
                name,
                kdf: from_json(&kdf)?,
                vault_key: opens,
                done: LoggedIn {
                    account,
                    token,
                    vault_key,
                    identity,
                },
            })
        })
    }

    pub fn second(&self, caller: Caller) -> Result<SecondSettings> {
        settings(&self.lock(), caller.account)
    }

    /// Takes the password again, because whoever has only the token of a
    /// device must not be able to change how others get in.
    pub fn change_second(
        &self,
        caller: Caller,
        new: &ChangeSecond,
        now: i64,
    ) -> Result<BackupCodes> {
        let account = caller.account;
        let password = login_hash(&new.login_key)?;
        self.write(|tx| {
            let right: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM accounts WHERE id = ?1 AND login_hash = ?2)",
                params![account, password],
                |r| r.get(0),
            )?;
            if !right {
                return Err(Error::Unauthorized);
            }
            tx.execute(
                "INSERT INTO second (account) VALUES (?1) ON CONFLICT DO NOTHING",
                [account],
            )?;
            match &new.change {
                Change::SetTotp { secret, code } => {
                    let bad = Error::Invalid("this is not a one-time code setup");
                    let totp = Totp::parse(secret).map_err(|_| bad)?;
                    let step = matching_step(&totp, code, 0, now).ok_or(WRONG)?;
                    tx.execute(
                        "UPDATE second SET totp = ?1, totp_step = ?2 WHERE account = ?3",
                        params![secret, step, account],
                    )?;
                }
                Change::RemoveTotp => {
                    tx.execute(
                        "UPDATE second SET totp = NULL WHERE account = ?1",
                        [account],
                    )?;
                }
                Change::SetMail { on } => {
                    let changed = tx.execute(
                        "UPDATE second SET mail = ?1 WHERE account = ?2 AND (?1 = 0 OR EXISTS
                            (SELECT 1 FROM accounts WHERE id = ?2 AND email IS NOT NULL))",
                        params![on, account],
                    )?;
                    if changed == 0 {
                        return Err(Error::Invalid("add a mail address first"));
                    }
                }
                Change::AddPasskey(new) => add_passkey(tx, account, new, now)?,
                Change::RemovePasskey { id } => {
                    tx.execute(
                        "DELETE FROM passkeys WHERE account = ?1 AND id = ?2",
                        params![account, id],
                    )?;
                }
                Change::NewBackupCodes => {
                    tx.execute("DELETE FROM backup_codes WHERE account = ?1", [account])?;
                }
            }
            log(tx, account, "change_second_step", None, now)?;
            if !is_on(tx, account)? {
                tx.execute("DELETE FROM backup_codes WHERE account = ?1", [account])?;
                return Ok(BackupCodes::default());
            }
            // Those who used up all of them did not ask for new ones.
            let first = matches!(
                new.change,
                Change::SetTotp { .. }
                    | Change::SetMail { on: true }
                    | Change::AddPasskey(_)
                    | Change::NewBackupCodes
            );
            match first && settings(tx, account)?.backup_left == 0 {
                true => new_backup_codes(tx, account),
                false => Ok(BackupCodes::default()),
            }
        })
    }

    /// For people who lost everything but their password. Only whoever runs
    /// the server can do this.
    pub fn remove_second(&self, name: &str, now: i64) -> Result<()> {
        self.write(|tx| {
            let account: Uuid = tx
                .query_row(
                    "SELECT id FROM accounts WHERE name = ?1 AND owner IS NULL",
                    [name.trim().to_lowercase()],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound)?;
            for table in ["second", "passkeys", "backup_codes", "logins"] {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE account = ?1"),
                    [account],
                )?;
            }
            log(tx, account, "change_second_step", None, now)
        })
    }
}

fn is_on(db: &Connection, account: Uuid) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM second
                        WHERE account = ?1 AND (totp IS NOT NULL OR mail = 1))
             OR EXISTS (SELECT 1 FROM passkeys WHERE account = ?1)",
        [account],
        |r| r.get(0),
    )?)
}

fn settings(db: &Connection, account: Uuid) -> Result<SecondSettings> {
    let (totp, mail) = db
        .query_row(
            "SELECT totp IS NOT NULL, mail FROM second WHERE account = ?1",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    let mut keys = db.prepare(
        "SELECT id, name, created, vault_key FROM passkeys WHERE account = ?1 ORDER BY created",
    )?;
    let keys = keys.query_map([account], |r| {
        Ok(PasskeyInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            created: r.get(2)?,
            vault_key: r.get::<_, Option<_>>(3)?.map(Blob),
        })
    })?;
    Ok(SecondSettings {
        totp,
        mail,
        passkeys: keys.collect::<rusqlite::Result<_>>()?,
        backup_left: db.query_row(
            "SELECT count(*) FROM backup_codes WHERE account = ?1",
            [account],
            |r| r.get(0),
        )?,
    })
}

// --- codes ----------------------------------------------------------------

/// People type codes in groups.
fn digits(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// The period that the code is from, when it is later than `after`. Clocks may
/// be off by one period.
fn matching_step(totp: &Totp, code: &str, after: i64, now: i64) -> Option<i64> {
    let period = totp.period() as i64;
    let step = now / period;
    let code = digits(code);
    [step - 1, step, step + 1]
        .into_iter()
        .filter(|step| *step > after)
        // How long this takes tells nothing worth knowing about a code that is
        // gone within a minute, and only a few tries are allowed.
        .find(|step| totp.code((step * period) as u64).0 == code)
}

fn use_totp(tx: &Transaction, account: Uuid, code: &str, now: i64) -> Result<bool> {
    let found: Option<(String, i64)> = tx
        .query_row(
            "SELECT totp, totp_step FROM second WHERE account = ?1 AND totp IS NOT NULL",
            [account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((secret, last)) = found else {
        return Ok(false);
    };
    let totp = Totp::parse(&secret).map_err(|error| Error::Internal(error.to_string()))?;
    let Some(step) = matching_step(&totp, code, last, now) else {
        return Ok(false);
    };
    tx.execute(
        "UPDATE second SET totp_step = ?1 WHERE account = ?2",
        params![step, account],
    )?;
    Ok(true)
}

fn backup_hash(code: &str) -> [u8; 32] {
    let clean: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| match c.to_ascii_uppercase() {
            '0' => 'O',
            '1' => 'I',
            '8' => 'B',
            other => other,
        })
        .collect();
    hash(b"backup-code", clean.as_bytes())
}

fn new_backup_codes(tx: &Transaction, account: Uuid) -> Result<BackupCodes> {
    let mut codes = Vec::new();
    for _ in 0..BACKUP_CODES {
        let code = BASE32_NOPAD.encode(&random::<10>()?);
        tx.execute(
            "INSERT INTO backup_codes VALUES (?1, ?2)",
            params![account, backup_hash(&code)],
        )?;
        let groups: Vec<&str> = (0..4).map(|at| &code[at * 4..at * 4 + 4]).collect();
        codes.push(groups.join("-"));
    }
    Ok(BackupCodes { codes })
}

/// So that whoever only has the password does not learn the address.
fn masked(email: String) -> String {
    let (name, domain) = email.split_once('@').unwrap_or((&email, ""));
    let first: String = name.chars().take(1).collect();
    format!("{first}***@{domain}")
}

// --- passkeys -------------------------------------------------------------

fn add_passkey(tx: &Transaction, account: Uuid, new: &NewPasskey, now: i64) -> Result<()> {
    let bad = || Error::Invalid("this passkey cannot be used here");
    let key = BASE64URL_NOPAD
        .decode(new.key.as_bytes())
        .map_err(|_| bad())?;
    let too_long = new.vault_key.as_ref().is_some_and(|key| key.0.len() > 200);
    if public_key(&key).is_none() || new.id.is_empty() || new.id.len() > 1400 || too_long {
        return Err(bad());
    }
    let full: bool = tx.query_row(
        "SELECT count(*) >= ?2 FROM passkeys WHERE account = ?1",
        params![account, MAX_PASSKEYS],
        |r| r.get(0),
    )?;
    if full {
        return Err(Error::Invalid("there are too many passkeys"));
    }
    tx.execute(
        "INSERT OR REPLACE INTO passkeys VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            account,
            new.id,
            short_text(&new.name),
            new.rp_id.to_lowercase(),
            key,
            now,
            new.vault_key.as_ref().map(|key| &key.0)
        ],
    )?;
    Ok(())
}

/// What stands before the key itself in the two kinds that devices make: P-256,
/// and RSA with 2048 bits, which Windows Hello uses on some computers.
const P256: &[u8] = &[
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];
const RSA: &[u8] = &[
    0x30, 0x82, 0x01, 0x22, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01,
    0x01, 0x05, 0x00, 0x03, 0x82, 0x01, 0x0f, 0x00,
];

fn public_key(spki: &[u8]) -> Option<UnparsedPublicKey<&[u8]>> {
    if let Some(point) = spki.strip_prefix(P256) {
        let whole = point.len() == 65 && point[0] == 4;
        return whole.then(|| UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point));
    }
    let key = spki.strip_prefix(RSA).filter(|key| key.len() == 270)?;
    Some(UnparsedPublicKey::new(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        key,
    ))
}

/// See <https://www.w3.org/TR/webauthn-3/#sctn-verifying-assertion>. `alone`
/// when no password came before: then the passkey must have checked the person.
fn is_signed(signed: &Assertion, site: &str, key: &[u8], challenge: &str, alone: bool) -> bool {
    #[derive(Deserialize)]
    struct ClientData {
        #[serde(rename = "type")]
        kind: String,
        challenge: String,
        origin: String,
    }
    const PRESENT: u8 = 1;
    const CHECKED: u8 = 4;
    let wanted = if alone { PRESENT | CHECKED } else { PRESENT };
    let decode = |text: &str| BASE64URL_NOPAD.decode(text.as_bytes()).ok();
    let checked = || {
        let client = decode(&signed.client_data)?;
        let said: ClientData = serde_json::from_slice(&client).ok()?;
        let data = decode(&signed.authenticator_data)?;
        let fits = said.kind == "webauthn.get"
            && said.challenge == challenge
            && is_ours(&said.origin, site)
            && data.len() >= 37
            && data[..32] == *Sha256::digest(site.as_bytes())
            && data[32] & wanted == wanted;
        let message = [data.as_slice(), &Sha256::digest(&client)].concat();
        let signature = decode(&signed.signature)?;
        let right = public_key(key)?.verify(&message, &signature).is_ok();
        Some(fits && right)
    };
    checked().unwrap_or(false)
}

/// The page of this server, or an extension. Browsers let an extension use a
/// site's passkeys only when it may read the site anyway.
fn is_ours(origin: &str, site: &str) -> bool {
    if origin.starts_with("chrome-extension://") || origin.starts_with("moz-extension://") {
        return true;
    }
    let host = |rest: &str| {
        let host = rest.split(':').next().unwrap_or_default();
        may_use(host, site)
    };
    match origin.strip_prefix("https://") {
        Some(rest) => host(rest),
        None => origin
            .strip_prefix("http://")
            .is_some_and(|rest| site == "localhost" && host(rest)),
    }
}

#[cfg(test)]
mod tests {
    use vault_core::passkey::{client_data, Passkey};

    use super::*;

    #[test]
    fn only_the_right_signature_counts() {
        let passkey = Passkey::generate("example.com", "dXNlcg", "cino").unwrap();
        let key = passkey.register().unwrap().public_key;
        let key = BASE64URL_NOPAD.decode(key.as_bytes()).unwrap();
        let sign = |kind: &str, challenge: &str, origin: &str| {
            let client = client_data(kind, challenge, origin).unwrap();
            let signed = passkey.sign(client.as_bytes()).unwrap();
            Assertion {
                id: signed.id,
                client_data: BASE64URL_NOPAD.encode(client.as_bytes()),
                authenticator_data: signed.authenticator_data,
                signature: signed.signature,
            }
        };
        let get = "webauthn.get";
        let right = sign(get, "YWJj", "https://example.com");
        assert!(is_signed(&right, "example.com", &key, "YWJj", true));
        let extension = sign(get, "YWJj", "chrome-extension://abc");
        assert!(is_signed(&extension, "example.com", &key, "YWJj", true));

        assert!(!is_signed(&right, "example.com", &key, "ZGVm", true));
        assert!(!is_signed(&right, "example.org", &key, "YWJj", true));
        for (kind, origin) in [
            ("webauthn.create", "https://example.com"),
            (get, "https://badexample.com"),
            (get, "http://example.com"),
            (get, "https://example.com.evil.org"),
        ] {
            let wrong = sign(kind, "YWJj", origin);
            assert!(
                !is_signed(&wrong, "example.com", &key, "YWJj", true),
                "{origin}"
            );
        }
        let mut changed = sign(get, "YWJj", "https://example.com");
        changed.client_data = extension.client_data;
        assert!(!is_signed(&changed, "example.com", &key, "YWJj", true));
        let other = Passkey::generate("example.com", "dXNlcg", "cino").unwrap();
        let other = other.register().unwrap().public_key;
        let other = BASE64URL_NOPAD.decode(other.as_bytes()).unwrap();
        assert!(!is_signed(&right, "example.com", &other, "YWJj", true));
    }

    #[test]
    fn a_code_is_good_for_a_moment_and_only_once() {
        let totp = Totp::parse("JBSWY3DPEHPK3PXP").unwrap();
        let code = totp.code(3000).0;
        assert_eq!(matching_step(&totp, &code, 0, 3000), Some(100));
        let spaced = format!("{} {}", &code[..3], &code[3..]);
        assert_eq!(matching_step(&totp, &spaced, 0, 3035), Some(100));
        assert_eq!(matching_step(&totp, &code, 0, 3060), None);
        assert_eq!(matching_step(&totp, &code, 100, 3010), None);
    }

    #[test]
    fn an_address_is_only_hinted_at() {
        assert_eq!(masked("cino@example.com".into()), "c***@example.com");
    }
}
