use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
    thread,
};

use vault_client::{streets, Session};
use vault_core::{code::Code, item::Item, own::Street};
use vault_server::local::Local;

use super::*;

const PASSWORD: &str = "correct horse battery";

/// A storage in memory. The tag is the number of the change.
#[derive(Default)]
struct Shelf {
    files: BTreeMap<String, (u64, Vec<u8>)>,
    changes: u64,
    gets: u64,
}

impl Cloud for Shelf {
    fn list(&mut self) -> Result<Vec<Found>> {
        let files = self.files.iter().map(|(name, (tag, _))| Found {
            id: name.clone(),
            name: name.clone(),
            tag: tag.to_string(),
        });
        Ok(files.collect())
    }
    fn get(&mut self, file: &Found) -> Result<Vec<u8>> {
        self.gets += 1;
        Ok(self.files[&file.name].1.clone())
    }
    fn put(&mut self, name: &str, old: Option<&Found>, bytes: &[u8]) -> Result<()> {
        assert_eq!(old.is_some(), self.files.contains_key(name));
        self.changes += 1;
        self.files.insert(name.into(), (self.changes, bytes.into()));
        Ok(())
    }
}

struct Device {
    folder: PathBuf,
    local: Arc<Local>,
    session: Session,
    vault: Vault,
    state: State,
    now: u64,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn place() -> (PathBuf, String, Arc<Local>) {
    let folder = std::env::temp_dir().join(format!("hv-sync-{}", Uuid::new_v4().simple()));
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("vault.db");
    let address = format!("local:{}", file.to_str().unwrap());
    let local = Local::at(&file).unwrap();
    (folder, address, local)
}

impl Device {
    fn first() -> (Self, Code) {
        let (folder, address, local) = place();
        let invite = local.store().invite(None, now_real()).unwrap().code;
        let made = Session::register(&address, &invite, "cino", PASSWORD, "one").unwrap();
        (Self::with(folder, local, made.0), made.1)
    }

    fn joins(cloud: &mut dyn Cloud) -> Self {
        let (folder, address, local) = place();
        let remote = Remote::find(cloud).unwrap();
        assert!(matches!(
            remote.open("not the password"),
            Err(Error::Vault(vault_client::Error::WrongPassword))
        ));
        let person = remote.open(PASSWORD).unwrap();
        local.store().save_person(&person).unwrap();
        let session = Session::login(&address, &person.name, PASSWORD, "two")
            .unwrap()
            .done()
            .unwrap();
        Self::with(folder, local, session)
    }

    fn with(folder: PathBuf, local: Arc<Local>, session: Session) -> Self {
        Self {
            folder,
            local,
            vault: session.unlock(PASSWORD).unwrap(),
            session,
            state: State::new(Provider::Google, "r".into()),
            now: 10,
        }
    }

    fn sync(&mut self, cloud: &mut dyn Cloud) -> Result<Outcome> {
        self.now += 1;
        let (vault, session) = (&self.vault, &self.session);
        let store = self.local.store();
        let state = &mut self.state;
        run(
            vault,
            session.account,
            store,
            state,
            cloud,
            self.now,
            |_| Ok(()),
        )
    }

    fn add(&self, name: &str) {
        let item = Item {
            name: name.into(),
            ..Item::default()
        };
        self.vault.add(item).unwrap();
    }

    fn change(&self, name: &str, notes: &str) {
        let mut entries = self.vault.items().unwrap();
        let entry = entries.iter_mut().find(|one| one.item.name == name);
        let entry = entry.unwrap();
        entry.item.notes = notes.into();
        self.vault.update(entry).unwrap();
    }

    fn delete(&self, name: &str) {
        let entries = self.vault.items().unwrap();
        let entry = entries.iter().find(|one| one.item.name == name);
        self.vault.delete(entry.unwrap()).unwrap();
    }

    fn has(&self) -> Vec<String> {
        let entries = self.vault.items().unwrap();
        let mut all: Vec<_> = entries
            .iter()
            .map(|one| format!("{}:{}", one.item.name, one.item.notes))
            .collect();
        all.sort();
        all
    }
}

#[test]
fn streets_and_recovery_codes_reach_the_other_device() {
    let mut cloud = Shelf::default();
    let (mut one, _) = Device::first();
    one.add("GitHub");
    let street = Street {
        id: uuid::Uuid::from_u128(4),
        name: "Work".into(),
        style: 1,
    };
    streets::save(&one.vault, vec![street.clone()]).unwrap();
    let mut entry = one.vault.items().unwrap().remove(0);
    entry.item.own.set_codes("aaaa-1111 bbbb-2222", 5);
    streets::put(&one.vault, &mut entry, Some(street.id)).unwrap();
    one.sync(&mut cloud).unwrap();

    let mut two = Device::joins(&mut cloud);
    two.sync(&mut cloud).unwrap();
    let there = |device: &Device| {
        let all = device.vault.sealed_items().unwrap();
        streets::of(&device.vault, &all).unwrap()
    };
    assert_eq!(there(&two), std::slice::from_ref(&street));
    // The list of streets is no item of its own.
    let mut entry = two.vault.items().unwrap();
    assert_eq!(entry.len(), 1);
    let own = &mut entry[0].item.own;
    assert_eq!((own.street, own.codes.len()), (Some(street.id), 2));

    streets::save(&two.vault, Vec::new()).unwrap();
    two.sync(&mut cloud).unwrap();
    assert!(one.sync(&mut cloud).unwrap().changed);
    assert_eq!(there(&one), []);
}

#[test]
fn two_devices_become_the_same_and_lose_nothing() {
    let mut cloud = Shelf::default();
    assert!(matches!(Remote::find(&mut cloud), Err(Error::NoVault)));
    let (mut one, _) = Device::first();
    one.add("GitHub");
    one.add("Router");
    one.sync(&mut cloud).unwrap();
    let mut two = Device::joins(&mut cloud);
    assert!(two.sync(&mut cloud).unwrap().changed);
    assert_eq!(two.has(), ["GitHub:", "Router:"]);

    // Nothing new is neither read nor written again.
    one.sync(&mut cloud).unwrap();
    two.sync(&mut cloud).unwrap();
    one.sync(&mut cloud).unwrap();
    let (gets, changes) = (cloud.gets, cloud.changes);
    assert!(!one.sync(&mut cloud).unwrap().changed);
    assert!(!two.sync(&mut cloud).unwrap().changed);
    assert_eq!((cloud.gets, cloud.changes), (gets, changes));

    // One after the other, and a deletion.
    two.change("GitHub", "from two");
    two.delete("Router");
    two.sync(&mut cloud).unwrap();
    one.sync(&mut cloud).unwrap();
    assert_eq!(one.has(), ["GitHub:from two"]);

    // Both at once, without knowing of each other.
    one.change("GitHub", "A");
    two.change("GitHub", "B");
    one.add("Only one");
    for _ in 0..2 {
        one.sync(&mut cloud).unwrap();
        two.sync(&mut cloud).unwrap();
    }
    assert_eq!(one.has(), two.has());
    assert_eq!(one.has().len(), 3, "{:?}", one.has());
    for notes in [":A", ":B"] {
        assert!(one.has().iter().any(|item| item.ends_with(notes)));
    }

    // Deleted here and changed there: it stays, also here.
    one.delete("Only one");
    two.change("Only one", "still needed");
    for _ in 0..2 {
        one.sync(&mut cloud).unwrap();
        two.sync(&mut cloud).unwrap();
    }
    assert!(one.has().contains(&"Only one:still needed".into()));
    assert_eq!(one.has(), two.has());

    // Half a file of another device stops nobody.
    let name = two.state.file();
    cloud.files.get_mut(&name).unwrap().1.truncate(100);
    cloud.files.get_mut(&name).unwrap().0 = 999;
    one.add("Later");
    one.sync(&mut cloud).unwrap();
    two.sync(&mut cloud).unwrap();
    assert_eq!(one.has(), two.has());

    // Nothing in the files can be read.
    for (_, bytes) in cloud.files.values() {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("GitHub") && !text.contains("cino"));
    }
}

#[test]
fn a_new_master_password_reaches_the_other_device() {
    let mut cloud = Shelf::default();
    let (mut one, code) = Device::first();
    one.sync(&mut cloud).unwrap();
    let mut two = Device::joins(&mut cloud);
    two.sync(&mut cloud).unwrap();
    one.sync(&mut cloud).unwrap();

    let reset = one.local.store().reset_code("cino", now_real()).unwrap();
    let address = one.session.server.clone();
    let new = "a new long password";
    let (session, _) = Session::recover(&address, &reset, &code, new, "one").unwrap();
    one.vault = session.unwrap().done().unwrap().unlock(new).unwrap();
    assert!(one.sync(&mut cloud).unwrap().password.is_none());
    let person = two.sync(&mut cloud).unwrap().password.unwrap();
    two.session.set_password(person.kdf, person.vault_key);
    assert!(two.session.unlock(PASSWORD).is_err());
    two.session.unlock(new).unwrap();
    let address = two.session.server.clone();
    Session::login(&address, "cino", new, "again").unwrap();
    // And it does not come back.
    assert!(one.sync(&mut cloud).unwrap().password.is_none());
    assert!(two.sync(&mut cloud).unwrap().password.is_none());
    assert!(Remote::find(&mut cloud).unwrap().open(new).is_ok());
}

fn now_real() -> i64 {
    vault_server::http::now()
}

#[test]
fn another_vault_is_left_alone() {
    let mut cloud = Shelf::default();
    let (mut one, _) = Device::first();
    one.sync(&mut cloud).unwrap();
    let (mut other, _) = Device::first();
    let refused = other.sync(&mut cloud);
    assert!(matches!(refused, Err(Error::OtherVault)));
    assert_eq!(cloud.files.len(), 1);
}

#[test]
fn files_go_to_both_services_and_come_back() {
    for provider in Provider::ALL {
        let (service, _runtime) = fake::start(provider);
        let mut drive = Drive::new(service.clone(), "lasting".into());
        assert_eq!(drive.list().unwrap(), []);
        drive.put("a.x", None, b"one").unwrap();
        drive.put("b.x", None, b"two").unwrap();
        let before = drive.list().unwrap();
        assert_eq!(before.len(), 2, "{provider:?}");
        assert_eq!(drive.get(&before[1]).unwrap(), b"two");
        drive.put("a.x", Some(&before[0]), b"three").unwrap();
        let after = drive.list().unwrap();
        assert_eq!(drive.get(&after[0]).unwrap(), b"three");
        assert_ne!(before[0].tag, after[0].tag);
        assert_eq!(before[1], after[1]);

        let mut ended = Drive::new(service, "taken back".into());
        assert!(matches!(ended.list(), Err(Error::SignedOut)));
    }
}

#[test]
fn signing_in_comes_back_from_the_browser() {
    let (service, _runtime) = fake::start(Provider::Google);
    let sign_in = SignIn::start(service).unwrap();
    let page = sign_in.page().unwrap();
    let asked = url::Url::parse(&page).unwrap();
    let asked: BTreeMap<_, _> = asked.query_pairs().into_owned().collect();
    assert_eq!(asked["code_challenge_method"], "S256");
    let back = asked["redirect_uri"].clone();
    let browser = thread::spawn(move || {
        assert!(fake::visit(&back, "/favicon.ico").contains("404"));
        assert!(fake::visit(&back, "/?state=made-up&code=1").contains("404"));
        assert!(fake::agree(&page).contains("All done"));
    });
    let token = sign_in.wait(&AtomicBool::new(false), "All done").unwrap();
    assert_eq!(token, "lasting");
    browser.join().unwrap();

    let (service, _runtime) = fake::start(Provider::Google);
    let stopped = SignIn::start(service)
        .unwrap()
        .wait(&AtomicBool::new(true), "");
    assert!(matches!(stopped, Err(Error::Cancelled)));
}
