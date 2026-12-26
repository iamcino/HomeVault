//! Puts a file for each agent elsewhere into a folder that the owner chose,
//! such as one in their own Google Drive, and keeps it up to date.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_api::{Blob, GivenShare};
use vault_client::{
    parcel::{addressee, in_parcel},
    plain, Agent, Entry, Vault,
};
use zeroize::Zeroizing;

use crate::{home::write_private, now, Result};

const FOLDER: &str = "Home Vault";
/// How long the setup code works. The folder needs time to reach the agent.
const SETUP: u64 = 24 * 60 * 60;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Parcels {
    /// The one that the owner chose. Ours is inside it.
    pub folder: PathBuf,
    agents: BTreeMap<Uuid, Sent>,
    /// What each file had in it when it was written.
    #[serde(skip)]
    written: HashMap<Uuid, String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Sent {
    file: String,
    /// The agent's keys under its setup code, and until when they are there.
    setup: Option<(Blob, u64)>,
}

impl Parcels {
    pub fn to(folder: &Path) -> Self {
        Self {
            folder: folder.into(),
            ..Self::default()
        }
    }

    pub fn place(&self) -> PathBuf {
        self.folder.join(FOLDER)
    }

    /// The name of this agent's file.
    pub fn file(&self, agent: Uuid) -> Option<&str> {
        self.agents.get(&agent).map(|sent| sent.file.as_str())
    }

    /// Sends this agent files from now on. The code is for the agent.
    pub fn add(&mut self, vault: &Vault, agent: &Agent) -> Result<Zeroizing<String>> {
        let (code, setup) = vault.parcel_setup(agent.account)?;
        let name = file_name(&agent.name, |name| {
            let same = |(id, sent): (&Uuid, &Sent)| *id != agent.account && sent.file == name;
            self.agents.iter().any(same)
        });
        let sent = Sent {
            file: name,
            setup: Some((setup, now() + SETUP)),
        };
        self.written.remove(&agent.account);
        self.agents.insert(agent.account, sent);
        Ok(code.to_text())
    }

    /// Writes what changed since the last time. Says whether what is remembered
    /// here changed too.
    pub fn deliver(
        &mut self,
        vault: &Vault,
        agents: &[Agent],
        entries: &[Entry],
        shares: &[GivenShare],
    ) -> Result<bool> {
        if !self.folder.is_dir() {
            return Err("the folder is not there. Open Google Drive on this computer".into());
        }
        let place = self.place();
        let gone = |id: &Uuid| agents.iter().all(|agent| agent.account != *id);
        let gone: Vec<_> = self.agents.keys().copied().filter(gone).collect();
        for id in &gone {
            self.take_away(*id)?;
        }
        let mut changed = !gone.is_empty();
        for agent in agents {
            let Some(sent) = self.agents.get_mut(&agent.account) else {
                continue;
            };
            if sent.setup.as_ref().is_some_and(|(_, until)| *until < now()) {
                sent.setup = None;
                changed = true;
            }
            let setup = sent.setup.as_ref().map(|(setup, _)| setup.clone());
            let what = summary(agent, entries, shares, setup.is_some());
            let path = place.join(&sent.file);
            if self.written.get(&agent.account) == Some(&what) && path.exists() {
                continue;
            }
            let text = vault.parcel(agent, entries, shares, setup)?;
            fs::create_dir_all(&place)
                .and_then(|()| check_free(&path, agent.account))
                .map_err(|error| format!("the folder cannot be written: {error}"))?;
            write_private(&path, text.as_bytes())
                .map_err(|error| format!("the folder cannot be written: {error}"))?;
            self.written.insert(agent.account, what);
        }
        Ok(changed)
    }

    /// Deletes the files that this app wrote, and nothing else.
    pub fn stop(&mut self) -> Result<()> {
        for id in self.agents.keys().copied().collect::<Vec<_>>() {
            self.take_away(id)?;
        }
        Ok(())
    }

    fn take_away(&mut self, id: Uuid) -> Result<()> {
        if let Some(sent) = self.agents.get(&id) {
            let path = self.place().join(&sent.file);
            let ours = fs::read_to_string(&path).is_ok_and(|text| {
                let whose = addressee(&text);
                whose.is_ok_and(|whose| whose == id)
            });
            if ours {
                fs::remove_file(&path)
                    .map_err(|error| format!("cannot delete {}: {error}", path.display()))?;
            }
        }
        self.agents.remove(&id);
        self.written.remove(&id);
        Ok(())
    }
}

/// Never writes over a file that is not ours.
fn check_free(path: &Path, agent: Uuid) -> std::io::Result<()> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(text) if addressee(&text).is_ok_and(|whose| whose == agent) => Ok(()),
        _ => Err(std::io::Error::other(
            "another file has the name of this one",
        )),
    }
}

/// `Muse.txt`: text, because every connector can read that.
fn file_name(agent: &str, taken: impl Fn(&str) -> bool) -> String {
    let fits = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    let name: String = plain(agent).chars().filter(|c| fits(*c)).take(40).collect();
    // The server keeps names in small letters.
    let mut letters = name.trim().chars();
    let name = match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::from("Agent"),
    };
    let numbers = (2..).map(|number| format!("{name} {number}.txt"));
    let mut names = std::iter::once(format!("{name}.txt")).chain(numbers);
    names.find(|name| !taken(name)).unwrap_or_default()
}

fn summary(agent: &Agent, entries: &[Entry], shares: &[GivenShare], setup: bool) -> String {
    let given = in_parcel(agent.account, shares).map(|share| {
        let entry = entries.iter().find(|entry| entry.id == share.item);
        let revision = entry.map(Entry::revision);
        format!(
            "{} {revision:?} {} {:?}",
            share.item, share.browser, share.expires
        )
    });
    let mut given: Vec<_> = given.collect();
    given.sort();
    given.push(setup.to_string());
    given.join("\n")
}

#[cfg(test)]
mod tests {
    use std::thread;

    use vault_api::Use;
    use vault_client::Draft;
    use vault_core::code::Code;

    use super::*;
    use crate::{
        approve, broker, here,
        home::Home,
        reference::{Field, Reference},
        wire::{self, Answer, Ask, What},
    };

    struct Folders(PathBuf);

    impl Folders {
        fn new() -> Self {
            let name = format!("hv-parcels-{}", &Uuid::new_v4().simple().to_string()[..8]);
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(path.join("drive")).unwrap();
            Self(path)
        }

        fn home(&self, name: &str) -> Home {
            Home::at(self.0.join(name)).unwrap()
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_agent_elsewhere_uses_items_from_a_file() {
        let folders = Folders::new();
        let (owner, far) = (folders.home("owner"), folders.home("far"));
        let (session, _) = here::create(&owner, "correct horse battery").unwrap();
        let vault = session.unlock("correct horse battery").unwrap();
        for (name, password) in [("GitHub", "secret-one"), ("Bank", "secret-two")] {
            let draft = Draft {
                login: true,
                name: name.into(),
                password: password.into(),
                ..Draft::default()
            };
            draft.save(&vault, &mut []).unwrap();
        }
        let mut entries = vault.items().unwrap();
        vault.add_agent("Muse").unwrap();
        let agent = vault.agents().unwrap().remove(0);
        let at = |entries: &[Entry], name: &str| {
            let at = entries.iter().position(|entry| entry.item.name == name);
            at.unwrap()
        };
        let share = |entry: &Entry, usage| vault.share(entry, &agent, usage, true, None).unwrap();
        share(&entries[at(&entries, "GitHub")], Use::Auto);
        share(&entries[at(&entries, "Bank")], Use::Ask);

        let mut parcels = Parcels::to(&folders.0.join("drive"));
        let code = parcels.add(&vault, &agent).unwrap();
        let deliver = |parcels: &mut Parcels, entries: &[Entry]| {
            let agents = vault.agents().unwrap();
            parcels.deliver(&vault, &agents, entries, &vault.shares().unwrap())
        };
        deliver(&mut parcels, &entries).unwrap();
        let file = parcels.place().join("Muse.txt");
        let first = fs::read_to_string(&file).unwrap();
        assert!(!first.contains("GitHub") && !first.contains("secret"));
        deliver(&mut parcels, &entries).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), first);

        // The agent's machine has only the file and the code.
        let wrong = Code::generate().unwrap();
        assert!(approve::set_up_from_file(&far, &first, &wrong).is_err());
        let cut = &first[..first.len() / 2];
        let code = Code::parse(&code).unwrap();
        let why = approve::set_up_from_file(&far, cut, &code).unwrap_err();
        assert!(why.to_string().contains("did not arrive whole"));
        let (name, ticket) = approve::set_up_from_file(&far, &first, &code).unwrap();
        assert_eq!(name, "Muse");
        let ticket = ticket.to_string();
        let running = far.clone();
        thread::spawn(move || broker::run(running, false).map_err(|error| error.to_string()));
        // It takes a moment to start.
        while wire::ask_running(&far, Ask::Waiting).unwrap().is_none() {
            thread::yield_now();
        }
        let ask = |ask| match wire::ask_running(&far, ask) {
            Ok(answer) => Ok(answer.unwrap()),
            Err(why) => Err(why.to_string()),
        };
        let fill = |what| {
            ask(Ask::Fill {
                ticket: ticket.clone(),
                references: vec![Reference {
                    item: "GitHub".into(),
                    field: Field::Password,
                }],
                purpose: "test".into(),
                command: "test".into(),
                wait: 60,
                what,
            })
        };
        let found = ask(Ask::Find {
            ticket: ticket.clone(),
            query: String::new(),
            skip: 0,
            limit: 9,
        });
        let Answer::Found(found) = found.unwrap() else {
            panic!("no list");
        };
        let names: Vec<_> = found.items.into_iter().map(|item| item.name).collect();
        assert_eq!(names, ["GitHub"]);
        match fill(What::Login).unwrap() {
            Answer::Filled(filled) => assert_eq!(&*filled[0].value, "secret-one"),
            _ => panic!("no password"),
        }
        // Nobody could answer, so it does not wait.
        assert_eq!(fill(What::Change).err().unwrap(), wire::CANNOT_ASK);

        // Taken back: the next file is without it, and nobody else's fits.
        let position = at(&entries, "GitHub");
        vault.unshare(&mut entries[position], &agent).unwrap();
        deliver(&mut parcels, &entries).unwrap();
        let login = far.agent(&Code::parse(&ticket).unwrap()).unwrap();
        let second = fs::read_to_string(&file).unwrap();
        assert_eq!(login.check_parcel(&second).unwrap(), 0);
        let other = Uuid::new_v4().to_string();
        let other = first.replace(&agent.account.to_string(), &other);
        assert!(login.check_parcel(&other).is_err());

        // Only our own files are written over or deleted.
        parcels.stop().unwrap();
        assert!(!file.exists());
        fs::write(&file, "my own notes").unwrap();
        parcels.add(&vault, &agent).unwrap();
        assert!(deliver(&mut parcels, &entries).is_err());
        parcels.stop().unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "my own notes");
    }

    #[test]
    fn a_file_has_the_name_of_its_agent() {
        assert_eq!(file_name("muse", |_| false), "Muse.txt");
        assert_eq!(file_name("muse", |name| name == "Muse.txt"), "Muse 2.txt");
        assert_eq!(file_name("../../x:y", |_| false), "Xy.txt");
        assert_eq!(file_name("//", |_| false), "Agent.txt");
    }
}
