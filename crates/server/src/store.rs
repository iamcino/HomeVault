//! Everything the server remembers, in one SQLite file.

use std::{path::Path, sync::Mutex};

use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use vault_api::*;
use vault_core::{keys::KdfSettings, share::PublicKey};

use crate::{asks, second, Error, Result};

const SCHEMA_VERSION: i64 = 6;
const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT;
CREATE TABLE accounts (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    public_key TEXT NOT NULL,
    -- For a person.
    email TEXT UNIQUE,
    kdf TEXT,
    login_hash BLOB,
    vault_key BLOB,
    identity BLOB,
    recovery_hash BLOB,
    recovery_vault_key BLOB,
    -- For an agent.
    owner BLOB REFERENCES accounts(id) ON DELETE CASCADE,
    owner_copy BLOB,
    -- Go up with every change to the vault, and to what is shared with it.
    seq INTEGER NOT NULL DEFAULT 0,
    shared_seq INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE devices (
    id BLOB PRIMARY KEY,
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    -- A browser that was asked not to remember. It ends by itself.
    brief INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX devices_account ON devices(account);
CREATE TABLE invites (
    code_hash BLOB PRIMARY KEY,
    email TEXT,
    expires INTEGER NOT NULL
) STRICT;
-- Codes sent by mail. With an email it confirms that address, without one it
-- allows a password reset. One of each kind per account.
CREATE TABLE mail_codes (
    code_hash BLOB PRIMARY KEY,
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    email TEXT,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE agent_setups (
    agent BLOB PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    proof_hash BLOB NOT NULL UNIQUE,
    keys BLOB NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE items (
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    id BLOB NOT NULL,
    revision INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    key BLOB NOT NULL,
    content BLOB NOT NULL,
    deleted INTEGER NOT NULL,
    PRIMARY KEY (account, id)
) STRICT, WITHOUT ROWID;
CREATE INDEX items_seq ON items(account, seq);
CREATE TABLE shares (
    owner BLOB NOT NULL,
    item BLOB NOT NULL,
    member BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL,
    auto INTEGER NOT NULL,
    browser INTEGER NOT NULL DEFAULT 0,
    expires INTEGER,
    PRIMARY KEY (owner, item, member),
    FOREIGN KEY (owner, item) REFERENCES items(account, id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX shares_member ON shares(member);
CREATE TABLE log (
    at INTEGER NOT NULL,
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    action TEXT NOT NULL,
    subject BLOB
) STRICT;
CREATE INDEX log_account ON log(account, at);
";

const INVITE_SECS: i64 = 7 * 24 * 60 * 60;
const MAIL_CODE_SECS: i64 = 30 * 60;
/// No second mail of the same kind to one account within this time.
const MAIL_PAUSE_SECS: i64 = 2 * 60;
const SETUP_SECS: i64 = 60 * 60;
const LOG_SECS: i64 = 90 * 24 * 60 * 60;
/// How exact `last_seen` is. Saves a write on most requests.
const SEEN_SECS: i64 = 60 * 60;
/// How long a browser that is not remembered stays logged in without use.
const BRIEF_SECS: i64 = 24 * 60 * 60;
const MAX_NAME: usize = 64;
const MAX_LOG: u32 = 500;

pub struct Store {
    db: Mutex<Connection>,
}

/// Everything about a person that another device needs to have the same
/// account. For devices that have no server in common.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Person {
    pub account: Uuid,
    pub name: String,
    pub public_key: PublicKey,
    pub kdf: KdfSettings,
    pub login_hash: Blob,
    pub vault_key: Blob,
    pub identity: Blob,
    pub recovery_hash: Blob,
    pub recovery_vault_key: Blob,
}

/// Who a request comes from.
#[derive(Clone, Copy, Debug)]
pub struct Caller {
    pub account: Uuid,
    pub device: Uuid,
    pub is_agent: bool,
}

impl Caller {
    /// Agents use what they were given. Only people hand things out.
    pub fn person(self) -> Result<Self> {
        if self.is_agent {
            Err(Error::Forbidden)
        } else {
            Ok(self)
        }
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::with(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(mut db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        // `secure_delete` overwrites what is removed, so a revoked share does
        // not linger in free pages of the file.
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON;",
        )?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(SCHEMA)?;
                tx.execute_batch(second::TABLES)?;
                tx.execute_batch(asks::TABLES)?;
                tx.execute(
                    "INSERT INTO meta VALUES ('secret', ?1)",
                    [random::<32>()?.as_slice()],
                )?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            from @ 1..SCHEMA_VERSION => {
                if from < 2 {
                    tx.execute_batch(
                        "ALTER TABLE shares ADD COLUMN browser INTEGER NOT NULL DEFAULT 0",
                    )?;
                }
                if from < 3 {
                    tx.execute_batch(second::TABLES)?;
                } else if from < 5 {
                    tx.execute_batch(second::PASSKEYS_OPEN)?;
                }
                if from < 4 {
                    tx.execute_batch(asks::TABLES)?;
                }
                tx.execute_batch(
                    "ALTER TABLE devices ADD COLUMN brief INTEGER NOT NULL DEFAULT 0",
                )?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {}
            _ => {
                return Err(Error::Invalid(
                    "the database was made by a newer version of Home Vault",
                ))
            }
        }
        tx.commit()?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub(crate) fn write<T>(&self, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut db = self.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = work(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic rolls its transaction back, so the connection stays usable.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A consistent copy, while the server keeps running.
    pub fn backup(&self, to: &Path) -> Result<()> {
        // Made here first, empty, so that only the server's user can read it.
        let mut file = std::fs::OpenOptions::new();
        file.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
        file.open(to)
            .map_err(|_| Error::Invalid("the backup file exists or cannot be made"))?;
        let to = to
            .to_str()
            .ok_or(Error::Invalid("the backup path is not valid text"))?;
        self.lock().execute("VACUUM INTO ?1", [to])?;
        Ok(())
    }

    /// Whether a file is a whole copy of a database like ours. Looks before
    /// [`Store::open`] would change it.
    pub fn check_backup(file: &Path) -> Result<()> {
        let db = Connection::open(file)?;
        db.pragma_update(None, "trusted_schema", false)?;
        let known: bool = db.query_row(
            "SELECT count(*) = 2 AND (SELECT count(*) FROM sqlite_schema
                                      WHERE type IN ('trigger', 'view')) = 0
             FROM sqlite_schema WHERE type = 'table' AND name IN ('accounts', 'items')",
            [],
            |r| r.get(0),
        )?;
        let state: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        match known && state == "ok" {
            true => Ok(()),
            false => Err(Error::Invalid("this is not a database of Home Vault")),
        }
    }

    /// Takes over everything from another database, all at once. Others may
    /// have this one open.
    pub fn replace_with(&self, other: &Store) -> Result<()> {
        let from = other.lock();
        let mut to = self.lock();
        let copy = rusqlite::backup::Backup::new(&from, &mut to)?;
        Ok(copy.run_to_completion(1000, std::time::Duration::from_millis(20), None)?)
    }

    // --- accounts ---------------------------------------------------------

    pub fn has_accounts(&self) -> Result<bool> {
        Ok(self
            .lock()
            .query_row("SELECT EXISTS (SELECT 1 FROM accounts)", [], |r| r.get(0))?)
    }

    /// The names of everyone who is not an agent.
    pub fn people(&self) -> Result<Vec<String>> {
        let db = self.lock();
        let mut found = db.prepare("SELECT name FROM accounts WHERE owner IS NULL")?;
        let names = found.query_map([], |r| r.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    pub fn person(&self, account: Uuid) -> Result<Person> {
        let db = self.lock();
        let found = db
            .query_row(
                "SELECT name, public_key, kdf, login_hash, vault_key, identity, recovery_hash,
                    recovery_vault_key
                 FROM accounts WHERE id = ?1 AND owner IS NULL",
                [account],
                |r| {
                    let keys: (String, String) = (r.get(1)?, r.get(2)?);
                    let person = Person {
                        account,
                        name: r.get(0)?,
                        public_key: from_json(&keys.0)
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                        kdf: from_json(&keys.1).map_err(|_| rusqlite::Error::InvalidQuery)?,
                        login_hash: blob(r, 3)?,
                        vault_key: blob(r, 4)?,
                        identity: blob(r, 5)?,
                        recovery_hash: blob(r, 6)?,
                        recovery_vault_key: blob(r, 7)?,
                    };
                    Ok(person)
                },
            )
            .optional()?;
        found.ok_or(Error::NotFound)
    }

    /// Makes the account from another device, or brings it up to date with it.
    pub fn save_person(&self, person: &Person) -> Result<()> {
        let name = clean_name(&person.name)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO accounts (id, name, public_key, kdf, login_hash, vault_key, identity,
                    recovery_hash, recovery_vault_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET kdf = ?4, login_hash = ?5, vault_key = ?6,
                    recovery_hash = ?8, recovery_vault_key = ?9",
                params![
                    person.account,
                    name,
                    to_json(&person.public_key)?,
                    to_json(&person.kdf)?,
                    person.login_hash.0,
                    person.vault_key.0,
                    person.identity.0,
                    person.recovery_hash.0,
                    person.recovery_vault_key.0,
                ],
            )
            .map_err(taken)?;
            Ok(())
        })
    }

    pub fn invite(&self, email: Option<&str>, now: i64) -> Result<Invite> {
        let email = email.map(clean_email).transpose()?;
        let code = secret_text()?;
        let expires = now + INVITE_SECS;
        self.write(|tx| {
            tx.execute("DELETE FROM invites WHERE expires <= ?1", [now])?;
            tx.execute(
                "INSERT INTO invites VALUES (?1, ?2, ?3)",
                params![hash(b"invite", code.as_bytes()), email, expires],
            )?;
            Ok(())
        })?;
        Ok(Invite { code, expires })
    }

    pub fn register(&self, new: &Register, now: i64) -> Result<Token> {
        let name = clean_name(&new.name)?;
        let login_hash = login_hash(&new.password.login_key)?;
        let recovery_hash = proof_hash(b"recovery", &new.recovery.proof)?;
        self.write(|tx| {
            let email: Option<String> = tx
                .query_row(
                    "DELETE FROM invites WHERE code_hash = ?1 AND expires > ?2 RETURNING email",
                    params![hash(b"invite", new.invite.trim().as_bytes()), now],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::Invalid("the invite is not valid or has expired"))?;
            tx.execute(
                "INSERT INTO accounts (id, name, public_key, kdf, login_hash, vault_key, identity,
                    recovery_hash, recovery_vault_key, email)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    new.account,
                    name,
                    to_json(&new.public_key)?,
                    to_json(&new.password.kdf)?,
                    login_hash,
                    new.password.vault_key.0,
                    new.identity.0,
                    recovery_hash,
                    new.recovery.vault_key.0,
                    email,
                ],
            )
            .map_err(taken)?;
            log(tx, new.account, "register", None, now)?;
            add_device(tx, new.account, &new.device_name, now)
        })
    }

    /// Answers for names that do not exist too, always with the same salt, so
    /// that nobody can find out which names do.
    pub fn login_start(&self, name: &str) -> Result<KdfSettings> {
        let name = name.trim().to_lowercase();
        let db = self.lock();
        let known: Option<String> = db
            .query_row(
                "SELECT kdf FROM accounts WHERE name = ?1 AND kdf IS NOT NULL",
                [&name],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(kdf) = known {
            return from_json(&kdf);
        }
        let secret: Vec<u8> =
            db.query_row("SELECT value FROM meta WHERE key = 'secret'", [], |r| {
                r.get(0)
            })?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&secret).expect("any length works");
        mac.update(name.as_bytes());
        let mut kdf = KdfSettings::generate().map_err(|_| Error::Random)?;
        kdf.salt.copy_from_slice(&mac.finalize().into_bytes()[..16]);
        Ok(kdf)
    }

    /// `mail_on` says whether a code can be mailed for the second step.
    pub fn login(&self, login: &Login, mail_on: bool, now: i64) -> Result<LoginAnswer> {
        let given = login_hash(&login.login_key)?;
        self.write(|tx| {
            let (account, vault_key, identity) = tx
                .query_row(
                    "SELECT id, vault_key, identity FROM accounts
                     WHERE name = ?1 AND login_hash = ?2",
                    params![login.name.trim().to_lowercase(), given],
                    |r| Ok((r.get(0)?, blob(r, 1)?, blob(r, 2)?)),
                )
                .optional()?
                .ok_or(Error::Unauthorized)?;
            if let Some(step) = second::start(tx, account, &login.device_name, mail_on, now)? {
                return Ok(LoginAnswer::More(step));
            }
            log(tx, account, "login", None, now)?;
            let Token { token } = add_device(tx, account, &login.device_name, now)?;
            Ok(LoginAnswer::Done(LoggedIn {
                account,
                token,
                vault_key,
                identity,
            }))
        })
    }

    pub fn change_password(&self, caller: Caller, new: &ChangePassword, now: i64) -> Result<()> {
        let old = login_hash(&new.old_login_key)?;
        let login_hash = login_hash(&new.new.login_key)?;
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE accounts SET kdf = ?1, login_hash = ?2, vault_key = ?3
                 WHERE id = ?4 AND login_hash = ?5",
                params![
                    to_json(&new.new.kdf)?,
                    login_hash,
                    new.new.vault_key.0,
                    caller.account,
                    old
                ],
            )?;
            if changed == 0 {
                return Err(Error::Unauthorized);
            }
            tx.execute(
                "DELETE FROM devices WHERE account = ?1 AND id != ?2",
                params![caller.account, caller.device],
            )?;
            tx.execute("DELETE FROM logins WHERE account = ?1", [caller.account])?;
            log(tx, caller.account, "change_password", None, now)
        })
    }

    pub fn change_recovery(&self, caller: Caller, new: &ChangeRecovery, now: i64) -> Result<()> {
        let login_hash = login_hash(&new.login_key)?;
        let recovery_hash = proof_hash(b"recovery", &new.new.proof)?;
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE accounts SET recovery_hash = ?1, recovery_vault_key = ?2
                 WHERE id = ?3 AND login_hash = ?4",
                params![
                    recovery_hash,
                    new.new.vault_key.0,
                    caller.account,
                    login_hash
                ],
            )?;
            if changed == 0 {
                return Err(Error::Unauthorized);
            }
            log(tx, caller.account, "change_recovery", None, now)
        })
    }

    // --- mail and reset ---------------------------------------------------

    /// Where to send notices about this account, if anywhere.
    pub fn email(&self, account: Uuid) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT email FROM accounts WHERE id = ?1", [account], |r| {
                r.get(0)
            })?)
    }

    /// A code to send to the new address. Nothing changes until it comes back.
    pub fn start_email(&self, caller: Caller, email: &str, now: i64) -> Result<Option<String>> {
        let email = clean_email(email)?;
        self.write(|tx| mail_code(tx, caller.account, Some(&email), now))
    }

    pub fn confirm_email(&self, caller: Caller, code: &str, now: i64) -> Result<()> {
        self.write(|tx| {
            let email: String = tx
                .query_row(
                    "DELETE FROM mail_codes WHERE code_hash = ?1 AND account = ?2
                        AND expires > ?3 AND email IS NOT NULL RETURNING email",
                    params![hash(b"mail", code.trim().as_bytes()), caller.account, now],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::Invalid("the code is not valid or has expired"))?;
            tx.execute(
                "UPDATE accounts SET email = ?1 WHERE id = ?2",
                params![email, caller.account],
            )
            .map_err(taken)?;
            log(tx, caller.account, "change_email", None, now)
        })
    }

    /// The address and code to mail, or nothing when there is no such account,
    /// no address, or a mail went out a moment ago. Callers must not tell the
    /// person asking which of these it was.
    pub fn start_reset(&self, name_or_email: &str, now: i64) -> Result<Option<(String, String)>> {
        self.write(|tx| {
            let found: Option<(Uuid, String)> = tx
                .query_row(
                    "SELECT id, email FROM accounts
                     WHERE (name = ?1 OR email = ?1) AND email IS NOT NULL",
                    [name_or_email.trim().to_lowercase()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((account, email)) = found else {
                return Ok(None);
            };
            Ok(mail_code(tx, account, None, now)?.map(|code| (email, code)))
        })
    }

    /// For a server without mail: whoever runs it hands the code over.
    pub fn reset_code(&self, name: &str, now: i64) -> Result<String> {
        self.write(|tx| {
            let account: Uuid = tx
                .query_row(
                    "SELECT id FROM accounts WHERE name = ?1 AND owner IS NULL",
                    [name.trim().to_lowercase()],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound)?;
            tx.execute(
                "DELETE FROM mail_codes WHERE account = ?1 AND email IS NULL",
                [account],
            )?;
            mail_code(tx, account, None, now)?.ok_or(Error::NotFound)
        })
    }

    pub fn open_reset(&self, open: &ResetOpen, now: i64) -> Result<ResetVault> {
        reset_vault(&self.lock(), open, now)
    }

    pub fn finish_reset(&self, reset: &ResetFinish, now: i64) -> Result<Uuid> {
        let login_hash = login_hash(&reset.password.login_key)?;
        let recovery_hash = proof_hash(b"recovery", &reset.recovery.proof)?;
        self.write(|tx| {
            let account = reset_vault(tx, &reset.open, now)?.account;
            tx.execute(
                "UPDATE accounts SET kdf = ?1, login_hash = ?2, vault_key = ?3,
                    recovery_hash = ?4, recovery_vault_key = ?5 WHERE id = ?6",
                params![
                    to_json(&reset.password.kdf)?,
                    login_hash,
                    reset.password.vault_key.0,
                    recovery_hash,
                    reset.recovery.vault_key.0,
                    account
                ],
            )?;
            tx.execute("DELETE FROM mail_codes WHERE account = ?1", [account])?;
            tx.execute("DELETE FROM devices WHERE account = ?1", [account])?;
            tx.execute("DELETE FROM logins WHERE account = ?1", [account])?;
            log(tx, account, "reset_password", None, now)?;
            Ok(account)
        })
    }

    pub fn caller(&self, token: &str, now: i64) -> Result<Caller> {
        let db = self.lock();
        let (caller, seen) = db
            .prepare_cached(
                "SELECT d.account, d.id, a.owner IS NOT NULL, d.last_seen
                 FROM devices d JOIN accounts a ON a.id = d.account
                 WHERE d.token_hash = ?1 AND (d.brief = 0 OR d.last_seen > ?2)",
            )?
            .query_row(
                params![hash(b"token", token.as_bytes()), now - BRIEF_SECS],
                |r| {
                    let caller = Caller {
                        account: r.get(0)?,
                        device: r.get(1)?,
                        is_agent: r.get(2)?,
                    };
                    Ok((caller, r.get::<_, i64>(3)?))
                },
            )
            .optional()?
            .ok_or(Error::Unauthorized)?;
        if now - seen >= SEEN_SECS {
            db.execute(
                "UPDATE devices SET last_seen = ?1 WHERE id = ?2",
                params![now, caller.device],
            )?;
        }
        Ok(caller)
    }

    /// The device logs out by itself after a day without use.
    pub fn make_brief(&self, caller: Caller) -> Result<()> {
        self.lock().execute(
            "UPDATE devices SET brief = 1 WHERE id = ?1",
            [caller.device],
        )?;
        Ok(())
    }

    pub fn devices(&self, caller: Caller) -> Result<Vec<Device>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT id, name, created, last_seen FROM devices WHERE account = ?1 ORDER BY created",
        )?;
        let rows = query.query_map([caller.account], |r| {
            let id = r.get(0)?;
            Ok(Device {
                id,
                name: r.get(1)?,
                created: r.get(2)?,
                last_seen: r.get(3)?,
                current: id == caller.device,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn remove_device(&self, caller: Caller, device: Uuid, now: i64) -> Result<()> {
        self.write(|tx| {
            let removed = tx.execute(
                "DELETE FROM devices WHERE id = ?1 AND account = ?2",
                params![device, caller.account],
            )?;
            found(removed)?;
            log(tx, caller.account, "remove_device", Some(device), now)
        })
    }

    // --- members and agents -----------------------------------------------

    pub fn members(&self, caller: Caller) -> Result<Vec<Member>> {
        let db = self.lock();
        // An agent sees itself and whoever shares with it, nobody else.
        let mut query = db.prepare_cached(
            "SELECT id, name, public_key, owner, CASE WHEN owner = ?1 THEN owner_copy END
             FROM accounts
             WHERE NOT ?2 OR id = ?1 OR id = (SELECT owner FROM accounts WHERE id = ?1)
                OR id IN (SELECT owner FROM shares WHERE member = ?1)
             ORDER BY name",
        )?;
        let rows = query.query_map(params![caller.account, caller.is_agent], |r| {
            Ok(Member {
                account: r.get(0)?,
                name: r.get(1)?,
                public_key: public_key(r, 2)?,
                owner: r.get(3)?,
                owner_copy: r.get::<_, Option<Vec<u8>>>(4)?.map(Blob),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_agent(&self, caller: Caller, new: &NewAgent, now: i64) -> Result<()> {
        let name = clean_name(&new.name)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO accounts (id, name, public_key, owner, owner_copy)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    new.account,
                    name,
                    to_json(&new.public_key)?,
                    caller.account,
                    new.owner_copy.0
                ],
            )
            .map_err(taken)?;
            store_setup(tx, new.account, &new.setup, now)?;
            log(tx, caller.account, "add_agent", Some(new.account), now)
        })
    }

    /// For a new machine. The token in use stops working at once.
    pub fn renew_agent(
        &self,
        caller: Caller,
        agent: Uuid,
        setup: &AgentSetup,
        now: i64,
    ) -> Result<()> {
        self.write(|tx| {
            if agent == caller.account {
                return Err(Error::NotFound);
            }
            let agent = Self::vault(tx, caller, Some(agent))?;
            tx.execute("DELETE FROM devices WHERE account = ?1", [agent])?;
            store_setup(tx, agent, setup, now)?;
            log(tx, caller.account, "renew_agent", Some(agent), now)
        })
    }

    pub fn redeem_agent(&self, redeem: &AgentRedeem, now: i64) -> Result<AgentReady> {
        let proof = proof_hash(b"agent-setup", &redeem.proof)?;
        self.write(|tx| {
            let (account, keys): (Uuid, Blob) = tx
                .query_row(
                    "DELETE FROM agent_setups WHERE proof_hash = ?1 AND expires > ?2
                     RETURNING agent, keys",
                    params![proof, now],
                    |r| Ok((r.get(0)?, blob(r, 1)?)),
                )
                .optional()?
                .ok_or(Error::Invalid("the setup code was used or has expired"))?;
            let owner =
                tx.query_row("SELECT owner FROM accounts WHERE id = ?1", [account], |r| {
                    r.get(0)
                })?;
            let Token { token } = add_device(tx, account, &redeem.device_name, now)?;
            log(tx, account, "agent_setup", None, now)?;
            Ok(AgentReady {
                account,
                owner,
                token,
                keys,
            })
        })
    }

    /// Logs every agent of this owner out at once. Their vaults stay.
    pub fn stop_agents(&self, caller: Caller, now: i64) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM devices WHERE account IN (SELECT id FROM accounts WHERE owner = ?1)",
                [caller.account],
            )?;
            tx.execute(
                "DELETE FROM agent_setups
                 WHERE agent IN (SELECT id FROM accounts WHERE owner = ?1)",
                [caller.account],
            )?;
            log(tx, caller.account, "stop_agents", None, now)
        })
    }

    /// Deletes the agent along with its own vault.
    pub fn remove_agent(&self, caller: Caller, agent: Uuid, now: i64) -> Result<()> {
        self.write(|tx| {
            let removed = tx.execute(
                "DELETE FROM accounts WHERE id = ?1 AND owner = ?2",
                params![agent, caller.account],
            )?;
            found(removed)?;
            log(tx, caller.account, "remove_agent", Some(agent), now)
        })
    }

    // --- items ------------------------------------------------------------

    /// The vault a request is about: the caller's own, or that of an agent
    /// the caller owns.
    fn vault(db: &Connection, caller: Caller, of: Option<Uuid>) -> Result<Uuid> {
        let Some(of) = of.filter(|of| *of != caller.account) else {
            return Ok(caller.account);
        };
        db.query_row(
            "SELECT id FROM accounts WHERE id = ?1 AND owner = ?2",
            params![of, caller.account],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Error::NotFound)
    }

    pub fn changes(&self, caller: Caller, of: Option<Uuid>, after: u64) -> Result<Changes> {
        let mut db = self.lock();
        // One transaction, so `seq` matches the items.
        let tx = db.transaction()?;
        let vault = Self::vault(&tx, caller, of)?;
        let seq = tx.query_row("SELECT seq FROM accounts WHERE id = ?1", [vault], |r| {
            r.get(0)
        })?;
        let items = tx
            .prepare_cached(
                "SELECT id, revision, key, content, deleted FROM items
                 WHERE account = ?1 AND seq > ?2 ORDER BY seq",
            )?
            .query_map(params![vault, number(after)?], stored_item)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Changes { items, seq })
    }

    pub fn put_item(
        &self,
        caller: Caller,
        of: Option<Uuid>,
        id: Uuid,
        put: &PutItem,
        now: i64,
    ) -> Result<Saved> {
        self.write(|tx| {
            let vault = Self::vault(tx, caller, of)?;
            let revision = next_revision(tx, vault, id, put.base)?;
            if let Some(keep) = &put.shares {
                replace_share_keys(tx, vault, id, keep)?;
            }
            store_item(
                tx,
                vault,
                &StoredItem {
                    id,
                    revision,
                    key: put.key.clone(),
                    content: put.content.clone(),
                    deleted: false,
                },
            )?;
            log(tx, vault, "put_item", Some(id), now)?;
            Ok(Saved { revision })
        })
    }

    pub fn delete_item(
        &self,
        caller: Caller,
        of: Option<Uuid>,
        id: Uuid,
        base: u64,
        now: i64,
    ) -> Result<Saved> {
        self.write(|tx| {
            let vault = Self::vault(tx, caller, of)?;
            if base == 0 {
                return Err(Error::NotFound);
            }
            let revision = next_revision(tx, vault, id, base)?;
            replace_share_keys(tx, vault, id, &[])?;
            store_item(
                tx,
                vault,
                &StoredItem {
                    id,
                    revision,
                    key: Blob::default(),
                    content: Blob::default(),
                    deleted: true,
                },
            )?;
            log(tx, vault, "delete_item", Some(id), now)?;
            Ok(Saved { revision })
        })
    }

    // --- shares -----------------------------------------------------------

    pub fn share(&self, caller: Caller, new: &NewShare, now: i64) -> Result<()> {
        if new.to == caller.account {
            return Err(Error::Invalid("an item cannot be shared with its owner"));
        }
        if new.expires.is_some_and(|at| at <= now) {
            return Err(Error::Invalid("the share would already have expired"));
        }
        self.write(|tx| {
            let ready: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM items WHERE account = ?1 AND id = ?2 AND NOT deleted)
                    AND EXISTS (SELECT 1 FROM accounts WHERE id = ?3)",
                params![caller.account, new.item, new.to],
                |r| r.get(0),
            )?;
            if !ready {
                return Err(Error::NotFound);
            }
            tx.execute(
                "INSERT OR REPLACE INTO shares (owner, item, member, sealed, auto, browser, expires)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    caller.account,
                    new.item,
                    new.to,
                    new.sealed.0,
                    new.usage == Use::Auto,
                    new.browser,
                    new.expires
                ],
            )?;
            bump_shared(tx, new.to)?;
            log(tx, caller.account, "share", Some(new.item), now)
        })
    }

    pub fn unshare(&self, caller: Caller, item: Uuid, from: Uuid, now: i64) -> Result<()> {
        self.write(|tx| {
            let removed = tx.execute(
                "DELETE FROM shares WHERE owner = ?1 AND item = ?2 AND member = ?3",
                params![caller.account, item, from],
            )?;
            found(removed)?;
            bump_shared(tx, from)?;
            log(tx, caller.account, "unshare", Some(item), now)
        })
    }

    pub fn given_shares(&self, caller: Caller) -> Result<Vec<GivenShare>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT item, member, auto, browser, expires FROM shares
             WHERE owner = ?1 ORDER BY item, member",
        )?;
        let rows = query.query_map([caller.account], |r| {
            Ok(GivenShare {
                item: r.get(0)?,
                to: r.get(1)?,
                usage: usage(r, 2)?,
                browser: r.get(3)?,
                expires: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn shared_with(&self, caller: Caller, after: Option<u64>, now: i64) -> Result<SharedItems> {
        self.write(|tx| {
            // Expired shares are removed here, so they count as a change.
            let expired = tx.execute(
                "DELETE FROM shares WHERE member = ?1 AND expires <= ?2",
                params![caller.account, now],
            )?;
            if expired > 0 {
                bump_shared(tx, caller.account)?;
            }
            let seq = tx.query_row(
                "SELECT shared_seq FROM accounts WHERE id = ?1",
                [caller.account],
                |r| r.get(0),
            )?;
            if after == Some(seq) {
                return Ok(SharedItems { items: None, seq });
            }
            let items: Vec<SharedItem> = tx
                .prepare_cached(
                    "SELECT s.owner, s.item, i.revision, s.sealed, i.content, s.auto, s.browser,
                            s.expires
                     FROM shares s JOIN items i ON i.account = s.owner AND i.id = s.item
                     WHERE s.member = ?1",
                )?
                .query_map([caller.account], |r| {
                    Ok(SharedItem {
                        from: r.get(0)?,
                        item: r.get(1)?,
                        revision: r.get(2)?,
                        sealed: blob(r, 3)?,
                        content: blob(r, 4)?,
                        usage: usage(r, 5)?,
                        browser: r.get(6)?,
                        expires: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            log(tx, caller.account, "fetch_shared", None, now)?;
            Ok(SharedItems {
                items: Some(items),
                seq,
            })
        })
    }

    /// The caller's own entries and those of the caller's agents, newest first.
    pub fn log(&self, caller: Caller) -> Result<Vec<LogEntry>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT at, account, action, subject FROM log
             WHERE account = ?1 OR account IN (SELECT id FROM accounts WHERE owner = ?1)
             ORDER BY rowid DESC LIMIT ?2",
        )?;
        let rows = query.query_map(params![caller.account, MAX_LOG], |r| {
            Ok(LogEntry {
                at: r.get(0)?,
                account: r.get(1)?,
                action: r.get(2)?,
                subject: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Checks that an edit started from what is stored, and says which revision it
/// makes.
fn next_revision(tx: &Transaction, vault: Uuid, id: Uuid, base: u64) -> Result<u64> {
    let current = tx
        .query_row(
            "SELECT id, revision, key, content, deleted FROM items WHERE account = ?1 AND id = ?2",
            params![vault, id],
            stored_item,
        )
        .optional()?;
    match current {
        Some(current) if current.revision != base => Err(Error::Conflict(Box::new(current))),
        None if base != 0 => Err(Error::NotFound),
        _ => Ok(base + 1),
    }
}

fn store_item(tx: &Transaction, vault: Uuid, item: &StoredItem) -> Result<()> {
    let seq: u64 = tx.query_row(
        "UPDATE accounts SET seq = seq + 1 WHERE id = ?1 RETURNING seq",
        [vault],
        |r| r.get(0),
    )?;
    // Not INSERT OR REPLACE: replacing the row would delete its shares.
    tx.execute(
        "INSERT INTO items (account, id, revision, seq, key, content, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (account, id) DO UPDATE SET revision = excluded.revision,
            seq = excluded.seq, key = excluded.key, content = excluded.content,
            deleted = excluded.deleted",
        params![
            vault,
            item.id,
            number(item.revision)?,
            number(seq)?,
            item.key.0,
            item.content.0,
            item.deleted
        ],
    )?;
    tx.execute(
        "UPDATE accounts SET shared_seq = shared_seq + 1
         WHERE id IN (SELECT member FROM shares WHERE owner = ?1 AND item = ?2)",
        params![vault, item.id],
    )?;
    Ok(())
}

/// Members in `keep` get the new sealed key, all others lose the item.
fn replace_share_keys(tx: &Transaction, vault: Uuid, item: Uuid, keep: &[ShareKey]) -> Result<()> {
    let members: Vec<Uuid> = tx
        .prepare_cached("SELECT member FROM shares WHERE owner = ?1 AND item = ?2")?
        .query_map(params![vault, item], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if keep.iter().any(|share| !members.contains(&share.to)) {
        return Err(Error::Invalid(
            "a key was given for a member without a share",
        ));
    }
    for member in members {
        match keep.iter().find(|share| share.to == member) {
            Some(share) => tx.execute(
                "UPDATE shares SET sealed = ?1 WHERE owner = ?2 AND item = ?3 AND member = ?4",
                params![share.sealed.0, vault, item, member],
            )?,
            None => tx.execute(
                "DELETE FROM shares WHERE owner = ?1 AND item = ?2 AND member = ?3",
                params![vault, item, member],
            )?,
        };
        bump_shared(tx, member)?;
    }
    Ok(())
}

/// Makes a code to send by mail, unless one was sent a moment ago.
fn mail_code(
    tx: &Transaction,
    account: Uuid,
    email: Option<&str>,
    now: i64,
) -> Result<Option<String>> {
    let recent: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM mail_codes
         WHERE account = ?1 AND (email IS NULL) = ?2 AND expires > ?3)",
        params![
            account,
            email.is_none(),
            now + MAIL_CODE_SECS - MAIL_PAUSE_SECS
        ],
        |r| r.get(0),
    )?;
    if recent {
        return Ok(None);
    }
    tx.execute(
        "DELETE FROM mail_codes WHERE account = ?1 AND (email IS NULL) = ?2",
        params![account, email.is_none()],
    )?;
    let code = secret_text()?;
    tx.execute(
        "INSERT INTO mail_codes VALUES (?1, ?2, ?3, ?4)",
        params![
            hash(b"mail", code.as_bytes()),
            account,
            email,
            now + MAIL_CODE_SECS
        ],
    )?;
    Ok(Some(code))
}

fn reset_vault(db: &Connection, open: &ResetOpen, now: i64) -> Result<ResetVault> {
    let proof = proof_hash(b"recovery", &open.recovery_proof)?;
    db.query_row(
        "SELECT a.id, a.recovery_vault_key, a.name FROM mail_codes c JOIN accounts a ON a.id = c.account
         WHERE c.code_hash = ?1 AND c.email IS NULL AND c.expires > ?2 AND a.recovery_hash = ?3",
        params![hash(b"mail", open.mail_code.trim().as_bytes()), now, proof],
        |r| {
            Ok(ResetVault {
                account: r.get(0)?,
                vault_key: blob(r, 1)?,
                name: r.get(2)?,
            })
        },
    )
    .optional()?
    .ok_or(Error::Unauthorized)
}

fn store_setup(tx: &Transaction, agent: Uuid, setup: &AgentSetup, now: i64) -> Result<()> {
    tx.execute(
        "INSERT OR REPLACE INTO agent_setups VALUES (?1, ?2, ?3, ?4)",
        params![
            agent,
            proof_hash(b"agent-setup", &setup.proof)?,
            setup.keys.0,
            now + SETUP_SECS
        ],
    )?;
    Ok(())
}

fn bump_shared(tx: &Transaction, member: Uuid) -> Result<()> {
    tx.execute(
        "UPDATE accounts SET shared_seq = shared_seq + 1 WHERE id = ?1",
        [member],
    )?;
    Ok(())
}

pub(crate) fn add_device(tx: &Transaction, account: Uuid, name: &str, now: i64) -> Result<Token> {
    let token = secret_text()?;
    let name = short_text(name);
    tx.execute(
        "DELETE FROM devices WHERE brief = 1 AND last_seen <= ?1",
        [now - BRIEF_SECS],
    )?;
    tx.execute(
        "INSERT INTO devices VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0)",
        params![
            Uuid::new_v4(),
            account,
            name,
            hash(b"token", token.as_bytes()),
            now
        ],
    )?;
    Ok(Token { token })
}

pub(crate) fn log(
    tx: &Transaction,
    account: Uuid,
    action: &str,
    subject: Option<Uuid>,
    now: i64,
) -> Result<()> {
    tx.execute(
        "DELETE FROM log WHERE account = ?1 AND at < ?2",
        params![account, now - LOG_SECS],
    )?;
    tx.execute(
        "INSERT INTO log VALUES (?1, ?2, ?3, ?4)",
        params![now, account, action, subject],
    )?;
    Ok(())
}

fn stored_item(r: &Row) -> rusqlite::Result<StoredItem> {
    Ok(StoredItem {
        id: r.get(0)?,
        revision: r.get(1)?,
        key: blob(r, 2)?,
        content: blob(r, 3)?,
        deleted: r.get(4)?,
    })
}

pub(crate) fn blob(r: &Row, column: usize) -> rusqlite::Result<Blob> {
    r.get(column).map(Blob)
}

fn usage(r: &Row, column: usize) -> rusqlite::Result<Use> {
    Ok(if r.get(column)? { Use::Auto } else { Use::Ask })
}

fn public_key(r: &Row, column: usize) -> rusqlite::Result<PublicKey> {
    let text: String = r.get(column)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn found(rows: usize) -> Result<()> {
    if rows == 0 {
        Err(Error::NotFound)
    } else {
        Ok(())
    }
}

fn taken(error: rusqlite::Error) -> Error {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => Error::Taken,
        _ => Error::Database(error),
    }
}

fn number(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(|_| Error::Invalid("the number is too large"))
}

/// No `@`, so that a name can never pass for someone's email address.
/// For what people call their devices and keys.
pub(crate) fn short_text(name: &str) -> String {
    let shown = name.trim().chars().filter(|c| !c.is_control());
    shown.take(MAX_NAME).collect()
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim().to_lowercase();
    let bad = |c: char| c.is_control() || c == '@';
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(bad) {
        return Err(Error::Invalid(
            "the name must have 1 to 64 characters and no @",
        ));
    }
    Ok(name)
}

fn clean_email(email: &str) -> Result<String> {
    let email = email.trim().to_lowercase();
    match email.parse::<lettre::Address>() {
        Ok(_) => Ok(email),
        Err(_) => Err(Error::Invalid("the email address is not valid")),
    }
}

/// A plain hash is enough: the login key already went through Argon2id, so
/// guessing passwords from it costs just as much per guess.
pub(crate) fn login_hash(key: &Blob) -> Result<[u8; 32]> {
    proof_hash(b"login", key)
}

pub(crate) fn proof_hash(purpose: &[u8], proof: &Blob) -> Result<[u8; 32]> {
    if proof.0.len() != 32 {
        return Err(Error::Invalid("a key or proof must have 32 bytes"));
    }
    Ok(hash(purpose, &proof.0))
}

pub(crate) fn hash(purpose: &[u8], value: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(purpose)
        .chain_update([0])
        .chain_update(value)
        .finalize()
        .into()
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

pub(crate) fn secret_text() -> Result<String> {
    Ok(data_encoding::BASE64URL_NOPAD.encode(&random::<32>()?))
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|_| Error::Invalid("the value cannot be stored"))
}

pub(crate) fn from_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|_| Error::Invalid("the stored value cannot be read"))
}
