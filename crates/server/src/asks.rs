//! Questions of agents that wait for their owner, and the phones that may
//! answer them. Both the questions and the answers are sealed: whether an
//! answer counts is up to the agent's machine, not to this server.

use rusqlite::{params, OptionalExtension, Transaction};
use uuid::Uuid;
use vault_api::*;

use crate::{
    push,
    store::{blob, found, hash, log, proof_hash, secret_text, short_text, Caller, Store},
    Error, Result,
};

pub const TABLES: &str = "
CREATE TABLE phones (
    id BLOB PRIMARY KEY,
    account BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    last_seen INTEGER,
    owner_copy BLOB NOT NULL,
    -- Until it is paired, the proof of its code. Then its own token.
    proof_hash BLOB UNIQUE,
    token_hash BLOB UNIQUE,
    push TEXT
) STRICT;
CREATE INDEX phones_account ON phones(account);
CREATE TABLE phone_agents (
    phone BLOB NOT NULL REFERENCES phones(id) ON DELETE CASCADE,
    agent BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL,
    PRIMARY KEY (phone, agent)
) STRICT, WITHOUT ROWID;
CREATE INDEX phone_agents_agent ON phone_agents(agent);
CREATE TABLE asks (
    id BLOB PRIMARY KEY,
    agent BLOB NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL,
    expires INTEGER NOT NULL,
    answer BLOB,
    answered_by BLOB
) STRICT;
CREATE INDEX asks_agent ON asks(agent);
CREATE TABLE ask_phones (
    ask BLOB NOT NULL REFERENCES asks(id) ON DELETE CASCADE,
    phone BLOB NOT NULL REFERENCES phones(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL,
    PRIMARY KEY (ask, phone)
) STRICT, WITHOUT ROWID;
";

const PAIR_SECS: i64 = 15 * 60;
const MAX_PHONES: i64 = 10;
const MAX_ASKS: i64 = 20;
const MAX_WAIT: u64 = 60 * 60;
const MAX_SEALED: usize = 64 * 1024;
/// How exact `last_seen` is.
const SEEN_SECS: i64 = 60;

fn short(sealed: &Blob) -> Result<&[u8]> {
    match sealed.0.len() <= MAX_SEALED {
        true => Ok(&sealed.0),
        false => Err(Error::Invalid("this is too long")),
    }
}

impl Store {
    // --- the agent's side ---------------------------------------------------

    /// The phones that can answer this agent now.
    pub fn agent_phones(&self, caller: Caller) -> Result<Vec<ForPhone>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT k.phone, k.sealed FROM phone_agents k JOIN phones p ON p.id = k.phone
             WHERE k.agent = ?1 AND p.token_hash IS NOT NULL",
        )?;
        let rows = query.query_map([caller.account], |r| {
            Ok(ForPhone {
                phone: r.get(0)?,
                sealed: blob(r, 1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Returns where the owner's phones want to be woken.
    pub fn ask(&self, caller: Caller, new: &NewAsk, now: i64) -> Result<Vec<String>> {
        if !caller.is_agent {
            return Err(Error::Forbidden);
        }
        let expires = now + new.wait.min(MAX_WAIT) as i64;
        self.write(|tx| {
            tx.execute("DELETE FROM asks WHERE expires <= ?1", [now])?;
            let open: i64 = tx.query_row(
                "SELECT count(*) FROM asks WHERE agent = ?1",
                [caller.account],
                |r| r.get(0),
            )?;
            if open >= MAX_ASKS {
                return Err(Error::TooManyAttempts);
            }
            tx.execute(
                "INSERT INTO asks (id, agent, sealed, expires) VALUES (?1, ?2, ?3, ?4)",
                params![new.id, caller.account, short(&new.sealed)?, expires],
            )?;
            let mut wake = Vec::new();
            for one in &new.phones {
                // Only phones that the owner gave to this agent.
                let push: Option<Option<String>> = tx
                    .query_row(
                        "SELECT p.push FROM phones p JOIN phone_agents k ON k.phone = p.id
                         WHERE p.id = ?1 AND k.agent = ?2",
                        [one.phone, caller.account],
                        |r| r.get(0),
                    )
                    .optional()?;
                let Some(push) = push else { continue };
                tx.execute(
                    "INSERT OR IGNORE INTO ask_phones VALUES (?1, ?2, ?3)",
                    params![new.id, one.phone, short(&one.sealed)?],
                )?;
                wake.extend(push);
            }
            Ok(wake)
        })
    }

    pub fn ask_answer(&self, caller: Caller, id: Uuid) -> Result<Option<AskAnswer>> {
        let db = self.lock();
        let answer: Option<(Option<Vec<u8>>, Option<Uuid>)> = db
            .prepare_cached("SELECT answer, answered_by FROM asks WHERE id = ?1 AND agent = ?2")?
            .query_row([id, caller.account], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (sealed, phone) = answer.ok_or(Error::NotFound)?;
        Ok(sealed.map(|sealed| AskAnswer {
            phone,
            sealed: Blob(sealed),
        }))
    }

    /// The agent waits no longer.
    pub fn end_ask(&self, caller: Caller, id: Uuid) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM asks WHERE id = ?1 AND agent = ?2",
                [id, caller.account],
            )?;
            Ok(())
        })
    }

    // --- the owner's side ---------------------------------------------------

    pub fn asks(&self, caller: Caller, now: i64) -> Result<Vec<OpenAsk>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT q.id, q.agent, q.sealed, q.expires FROM asks q
             JOIN accounts a ON a.id = q.agent
             WHERE a.owner = ?1 AND q.answer IS NULL AND q.expires > ?2 ORDER BY q.expires",
        )?;
        let rows = query.query_map(params![caller.account, now], open_ask)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn answer_ask(&self, caller: Caller, id: Uuid, answer: &Blob, now: i64) -> Result<()> {
        self.write(|tx| {
            found(tx.execute(
                "UPDATE asks SET answer = ?1 WHERE id = ?2 AND answer IS NULL AND expires > ?3
                 AND agent IN (SELECT id FROM accounts WHERE owner = ?4)",
                params![short(answer)?, id, now, caller.account],
            )?)
        })
    }

    pub fn phones(&self, caller: Caller, now: i64) -> Result<Vec<Phone>> {
        let mut phones = self.write(|tx| {
            tx.execute(
                "DELETE FROM phones WHERE token_hash IS NULL AND created <= ?1",
                [now - PAIR_SECS],
            )?;
            let mut query = tx.prepare_cached(
                "SELECT id, name, created, last_seen, owner_copy FROM phones
                 WHERE account = ?1 ORDER BY created",
            )?;
            let rows = query.query_map([caller.account], |r| {
                Ok(Phone {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created: r.get(2)?,
                    last_seen: r.get(3)?,
                    owner_copy: blob(r, 4)?,
                    agents: Vec::new(),
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        let db = self.lock();
        let mut query = db.prepare_cached("SELECT agent FROM phone_agents WHERE phone = ?1")?;
        for phone in &mut phones {
            let rows = query.query_map([phone.id], |r| r.get(0))?;
            phone.agents = rows.collect::<rusqlite::Result<_>>()?;
        }
        Ok(phones)
    }

    pub fn add_phone(&self, caller: Caller, new: &NewPhone, now: i64) -> Result<()> {
        let proof = proof_hash(b"phone", &new.proof)?;
        self.write(|tx| {
            let many: i64 = tx.query_row(
                "SELECT count(*) FROM phones WHERE account = ?1",
                [caller.account],
                |r| r.get(0),
            )?;
            if many >= MAX_PHONES {
                return Err(Error::Invalid("there are too many phones"));
            }
            tx.execute(
                "INSERT INTO phones (id, account, created, owner_copy, proof_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new.id, caller.account, now, short(&new.owner_copy)?, proof],
            )?;
            give_agents(tx, caller, new.id, &new.agents)?;
            log(tx, caller.account, "add_phone", Some(new.id), now)
        })
    }

    /// For agents that came after the phone.
    pub fn add_phone_agents(&self, caller: Caller, phone: Uuid, new: &[PhoneAgent]) -> Result<()> {
        self.write(|tx| {
            tx.query_row(
                "SELECT 1 FROM phones WHERE id = ?1 AND account = ?2",
                [phone, caller.account],
                |_| Ok(()),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
            give_agents(tx, caller, phone, new)
        })
    }

    pub fn remove_phone(&self, caller: Caller, phone: Uuid, now: i64) -> Result<()> {
        self.write(|tx| {
            found(tx.execute(
                "DELETE FROM phones WHERE id = ?1 AND account = ?2",
                [phone, caller.account],
            )?)?;
            log(tx, caller.account, "remove_phone", Some(phone), now)
        })
    }

    // --- the phone's side ---------------------------------------------------

    /// Works once, so that a picture of the code is worth nothing afterwards.
    pub fn pair_phone(&self, pair: &PairPhone, now: i64) -> Result<Token> {
        let proof = proof_hash(b"phone", &pair.proof)?;
        let token = secret_text()?;
        let mut name = short_text(&pair.name);
        if name.is_empty() {
            name = "phone".into();
        }
        self.write(|tx| {
            let phone: Option<(Uuid, Uuid)> = tx
                .query_row(
                    "UPDATE phones SET name = ?1, token_hash = ?2, proof_hash = NULL,
                     last_seen = ?3 WHERE proof_hash = ?4 AND created > ?5
                     RETURNING account, id",
                    params![
                        name,
                        hash(b"phone-token", token.as_bytes()),
                        now,
                        proof,
                        now - PAIR_SECS
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (account, id) = phone.ok_or(Error::Invalid("the code was used or has expired"))?;
            log(tx, account, "pair_phone", Some(id), now)
        })?;
        Ok(Token { token })
    }

    pub fn phone(&self, token: &str, now: i64) -> Result<Uuid> {
        let db = self.lock();
        let (phone, seen): (Uuid, i64) = db
            .prepare_cached("SELECT id, last_seen FROM phones WHERE token_hash = ?1")?
            .query_row([hash(b"phone-token", token.as_bytes())], |r| {
                Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or_default()))
            })
            .optional()?
            .ok_or(Error::Unauthorized)?;
        if now - seen >= SEEN_SECS {
            db.execute(
                "UPDATE phones SET last_seen = ?1 WHERE id = ?2",
                params![now, phone],
            )?;
        }
        Ok(phone)
    }

    pub fn phone_state(&self, phone: Uuid) -> Result<PhoneState> {
        let push_key = push::public_key(&self.push_key()?)?;
        let push: Option<String> =
            self.lock()
                .query_row("SELECT push FROM phones WHERE id = ?1", [phone], |r| {
                    r.get(0)
                })?;
        Ok(PhoneState {
            push_key,
            push: push.is_some(),
        })
    }

    pub fn set_push(&self, phone: Uuid, endpoint: Option<&str>) -> Result<()> {
        if let Some(endpoint) = endpoint {
            push::check(endpoint)?;
        }
        self.write(|tx| {
            tx.execute(
                "UPDATE phones SET push = ?1 WHERE id = ?2",
                params![endpoint, phone],
            )?;
            Ok(())
        })
    }

    /// The browser says that nobody can be reached there any more.
    pub fn forget_push(&self, endpoint: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE phones SET push = NULL WHERE push = ?1", [endpoint])?;
            Ok(())
        })
    }

    pub fn leave_phone(&self, phone: Uuid) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM phones WHERE id = ?1", [phone])?;
            Ok(())
        })
    }

    pub fn phone_asks(&self, phone: Uuid, now: i64) -> Result<Vec<OpenAsk>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT q.id, q.agent, f.sealed, q.expires FROM ask_phones f
             JOIN asks q ON q.id = f.ask
             WHERE f.phone = ?1 AND q.answer IS NULL AND q.expires > ?2 ORDER BY q.expires",
        )?;
        let rows = query.query_map(params![phone, now], open_ask)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn phone_answer(&self, phone: Uuid, id: Uuid, answer: &Blob, now: i64) -> Result<()> {
        self.write(|tx| {
            found(tx.execute(
                "UPDATE asks SET answer = ?1, answered_by = ?2
                 WHERE id = ?3 AND answer IS NULL AND expires > ?4
                 AND id IN (SELECT ask FROM ask_phones WHERE phone = ?2)",
                params![short(answer)?, phone, id, now],
            )?)
        })
    }

    /// Made the first time that a phone asks for it.
    pub fn push_key(&self) -> Result<Vec<u8>> {
        self.write(|tx| {
            let known = tx
                .query_row("SELECT value FROM meta WHERE key = 'push'", [], |r| {
                    r.get(0)
                })
                .optional()?;
            if let Some(key) = known {
                return Ok(key);
            }
            let key = push::new_key()?;
            tx.execute("INSERT INTO meta VALUES ('push', ?1)", [&key])?;
            Ok(key)
        })
    }
}

fn give_agents(tx: &Transaction, caller: Caller, phone: Uuid, new: &[PhoneAgent]) -> Result<()> {
    for one in new {
        found(tx.execute(
            "INSERT OR REPLACE INTO phone_agents
             SELECT ?1, id, ?2 FROM accounts WHERE id = ?3 AND owner = ?4",
            params![phone, short(&one.sealed)?, one.agent, caller.account],
        )?)?;
    }
    Ok(())
}

fn open_ask(r: &rusqlite::Row) -> rusqlite::Result<OpenAsk> {
    Ok(OpenAsk {
        id: r.get(0)?,
        agent: r.get(1)?,
        sealed: blob(r, 2)?,
        expires: r.get(3)?,
    })
}
