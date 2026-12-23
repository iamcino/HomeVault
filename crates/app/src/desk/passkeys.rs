//! Windows asks for a passkey: whom it is for, and whether that person is here.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::mpsc::Sender;

use uuid::Uuid;
use vault_client::{
    plain,
    site::{self, NewPasskey},
};
use vault_core::ctap;

use super::{text, Desk, Result, Update};

/// What Windows passes on from a site.
pub struct PasskeyQuestion {
    pub wish: Wish,
    pub place: Place,
    pub answer: Sender<Outcome>,
}

pub enum Wish {
    New(ctap::New),
    Get(ctap::Get),
}

impl Wish {
    fn rp_id(&self) -> &str {
        match self {
            Wish::New(new) => &new.rp_id,
            Wish::Get(get) => &get.rp_id,
        }
    }
}

/// Where the person is: the window that asked, and what Windows calls the
/// question.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub window: isize,
    pub transaction: u128,
}

pub type Outcome = std::result::Result<Vec<u8>, Refusal>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Cancelled,
    Busy,
    /// The vault has none for the site.
    Missing,
    /// The vault has one for the account already.
    Exists,
    Failed,
}

/// What came of asking the person to show that they are here.
pub enum Verified {
    Yes,
    No,
    /// This computer has no other way than the master password.
    Cannot,
}

/// Whether Windows offers this app as a place for passkeys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offered {
    /// This Windows or this kind of installation does not know how.
    #[default]
    Cannot,
    No,
    /// People still have to allow it in the settings of Windows.
    Waiting,
    Yes,
}

/// What Windows may show in its own list. Nothing in it is secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub rp_id: String,
    pub name: String,
    pub user_id: String,
    pub user_name: String,
}

/// The question, until it is answered.
pub(super) struct Asked {
    question: PasskeyQuestion,
    /// The master password or Windows Hello opened the vault for this.
    pub verified: bool,
    tried_hello: bool,
    choices: Vec<Choice>,
    /// Which one, when only the password is missing.
    chosen: Option<String>,
    password: bool,
    shown: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub username: String,
}

/// What the window shows about the question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PasskeyView {
    pub site: String,
    pub username: String,
    pub new: bool,
    pub choices: Vec<Choice>,
    pub password: bool,
}

impl Asked {
    pub fn view(&self) -> PasskeyView {
        let (new, username) = match &self.question.wish {
            Wish::New(new) => (true, plain(&new.user_name)),
            Wish::Get(_) => (false, String::new()),
        };
        PasskeyView {
            site: plain(self.question.wish.rp_id()),
            username,
            new,
            choices: self.choices.clone(),
            password: self.password,
        }
    }
}

impl Desk {
    pub(super) fn passkey_asked(&mut self, question: PasskeyQuestion) -> Vec<Update> {
        if self.asked.is_some() {
            let _ = question.answer.send(Err(Refusal::Busy));
            return Vec::new();
        }
        self.asked = Some(Asked {
            question,
            verified: false,
            tried_hello: false,
            choices: Vec::new(),
            chosen: None,
            password: false,
            shown: false,
        });
        self.passkey_go_on()
    }

    /// Does all that can be done without asking the person anything more.
    pub(super) fn passkey_go_on(&mut self) -> Vec<Update> {
        let Some(asked) = &mut self.asked else {
            return Vec::new();
        };
        if self.open.is_none() {
            if !std::mem::replace(&mut asked.tried_hello, true) && self.unlock_with_hello().is_ok()
            {
                return self.passkey_unlocked();
            }
            return self.show_passkey();
        }
        match self.passkey_answer() {
            Ok(Some(answer)) => self.passkey_done(Ok(answer)),
            Ok(None) => self.show_passkey(),
            Err(refusal) => self.passkey_done(Err(refusal)),
        }
    }

    /// Opening the vault showed that the person is here.
    pub(super) fn passkey_unlocked(&mut self) -> Vec<Update> {
        if let Some(asked) = &mut self.asked {
            asked.verified = true;
        }
        self.passkey_go_on()
    }

    pub(super) fn use_passkey(&mut self, id: String, password: &str) -> Result<Vec<Update>> {
        let needs = self.asked.as_ref().is_some_and(|asked| asked.password);
        if needs {
            self.check_password(password)?;
        }
        if let Some(asked) = &mut self.asked {
            asked.verified |= needs;
            if !id.is_empty() {
                asked.chosen = Some(id);
            }
        }
        Ok(self.passkey_go_on())
    }

    pub(super) fn refuse_passkey(&mut self, transaction: Option<u128>) -> Vec<Update> {
        let asked = self.asked.as_ref();
        let same = |place: Place| transaction.is_none_or(|one| one == place.transaction);
        match asked.is_some_and(|asked| same(asked.question.place)) {
            true => self.passkey_done(Err(Refusal::Cancelled)),
            false => Vec::new(),
        }
    }

    fn show_passkey(&mut self) -> Vec<Update> {
        if let Some(asked) = &mut self.asked {
            asked.shown = true;
        }
        vec![Update::Asked]
    }

    fn passkey_done(&mut self, outcome: Outcome) -> Vec<Update> {
        let Some(asked) = self.asked.take() else {
            return Vec::new();
        };
        let mut updates = Vec::new();
        if asked.shown {
            updates.push(Update::Back);
        }
        if outcome.is_ok() && matches!(asked.question.wish, Wish::New(_)) {
            let saved = text("Đã lưu passkey", "Passkey saved");
            updates.push(Update::Done(saved));
        }
        // Failing means that Windows stopped waiting.
        let _ = asked.question.answer.send(outcome);
        updates
    }

    /// `None` when the person has to choose or type something first.
    fn passkey_answer(&mut self) -> std::result::Result<Option<Vec<u8>>, Refusal> {
        let (Some(asked), Some(open)) = (&mut self.asked, &mut self.open) else {
            return Err(Refusal::Failed);
        };
        let site = asked.question.wish.rp_id().to_owned();
        let (user, hint) = match &asked.question.wish {
            Wish::New(new) => (plain(&new.user_name), format!("Home Vault: {site}")),
            Wish::Get(get) => {
                // Another device may have made one a moment ago.
                let any =
                    |entries: &[_]| site::passkeys(entries, &site, &get.allow).next().is_some();
                if !any(&open.entries) {
                    let _ = open.fetch();
                }
                let found = site::passkeys(&open.entries, &site, &get.allow);
                asked.choices = found
                    .map(|(entry, one)| Choice {
                        id: one.id.clone(),
                        name: plain(&entry.item.name),
                        username: plain(&one.user_name),
                    })
                    .collect();
                let chosen = match &asked.choices[..] {
                    [] => return Err(Refusal::Missing),
                    [only] => only,
                    several => {
                        let known = |one: &&Choice| Some(&one.id) == asked.chosen.as_ref();
                        match several.iter().find(known) {
                            Some(chosen) => chosen,
                            None => return Ok(None),
                        }
                    }
                };
                let found = (chosen.id.clone(), chosen.username.clone());
                asked.chosen = Some(found.0);
                (found.1, format!("Home Vault: {site}"))
            }
        };
        if !asked.verified {
            let mut place = asked.question.place;
            if asked.shown {
                // The person looks at the window of the app, not at the browser.
                place.window = 0;
            }
            match self.computer.verify(&place, &user, &hint) {
                Verified::Yes => asked.verified = true,
                Verified::No => return Err(Refusal::Cancelled),
                Verified::Cannot => {
                    asked.password = true;
                    return Ok(None);
                }
            }
        }
        self.last_use = std::time::Instant::now();
        let failed = |_| Refusal::Failed;
        match &asked.question.wish {
            Wish::Get(get) => {
                let mut found = site::passkeys(&open.entries, &site, &get.allow);
                let found = found.find(|(_, one)| Some(&one.id) == asked.chosen.as_ref());
                let (_, passkey) = found.ok_or(Refusal::Missing)?;
                let signed = passkey.sign_hash(&get.client_data_hash);
                let answer = signed.and_then(|signed| ctap::signed(&signed));
                answer.map(Some).map_err(failed)
            }
            Wish::New(new) => {
                let known: Vec<_> = site::passkeys(&open.entries, &site, &[])
                    .map(|(_, one)| &one.id)
                    .collect();
                if new.exclude.iter().any(|one| known.contains(&one)) {
                    return Err(Refusal::Exists);
                }
                let url = format!("https://{site}").parse();
                let url = url.map_err(|_| Refusal::Failed)?;
                // The login of the same account is where people look for it.
                let logins = site::logins(&open.entries, &url);
                let same = |login: &str| login.eq_ignore_ascii_case(&new.user_name);
                let item: Option<Uuid> = logins
                    .iter()
                    .find(|(_, login)| same(&login.username))
                    .map(|(entry, _)| entry.id);
                let made = NewPasskey {
                    url,
                    rp_id: site,
                    rp_name: new.rp_name.clone(),
                    user_id: new.user_id.clone(),
                    user_name: new.user_name.clone(),
                    exclude: new.exclude.clone(),
                }
                .make(&open.vault, &mut open.entries, item);
                let made = made.map_err(|_| Refusal::Failed)?;
                // It was saved. Seeing it can wait for the next try.
                let _ = open.fetch();
                ctap::registered(&made).map(Some).map_err(failed)
            }
        }
    }

    /// Keeps the list in Windows the same as the vault.
    pub(super) fn list_passkeys(&mut self) {
        let Some(open) = &self.open else { return };
        if !matches!(self.offered, Offered::Waiting | Offered::Yes) {
            return;
        }
        let all = open.entries.iter().flat_map(|entry| {
            let login = site::login(&entry.item);
            let passkeys = login.map_or(&[][..], |login| &login.passkeys);
            passkeys.iter().map(|one| Listed {
                id: one.id.clone(),
                rp_id: one.rp_id.clone(),
                name: plain(&entry.item.name),
                user_id: one.user_id.clone(),
                user_name: plain(&one.user_name),
            })
        });
        let all: Vec<_> = all.collect();
        if self.listed.as_ref() != Some(&all) && self.computer.list_passkeys(&all).is_ok() {
            self.listed = Some(all);
        }
    }
}
