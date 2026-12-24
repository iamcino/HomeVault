//! Passwords from another app, and for one.

use std::{
    collections::BTreeSet,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
};

use vault_client::exchange::{self, Format, Found};
use zeroize::Zeroizing;

use super::*;

/// A file that the person chose, and what becomes of it.
pub(super) struct Coming {
    file: PathBuf,
    found: Option<Found>,
    job: Option<Job>,
    view: ComingView,
}

struct Job {
    /// Says when one more is in the vault.
    news: Receiver<vault_client::Result<()>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Nothing,
    Asking,
    Running,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComingView {
    pub step: Step,
    pub file: String,
    /// Those that are not in the vault yet.
    pub new: usize,
    pub known: usize,
    pub folders: usize,
    pub passkeys: usize,
    pub done: usize,
}

impl Desk {
    /// Looks into a file that the person chooses. Nothing is added yet.
    pub(super) fn read_file(&mut self) -> Result<()> {
        self.opened()?;
        let Some(file) = self.computer.file_to_open(Files::Passwords) else {
            return Ok(());
        };
        let text = std::fs::read(&file).map(Zeroizing::new);
        let mut found = exchange::read(&text.map_err(|_| "the file cannot be read")?)?;
        let open = self.opened()?;
        let known = found.leave_known(&open.entries);
        let folders = found.items.iter().map(|one| one.folder.to_lowercase());
        let folders: BTreeSet<_> = folders.filter(|one| !one.is_empty()).collect();
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        open.coming = Some(Coming {
            view: ComingView {
                step: Step::Asking,
                file: plain(&name),
                new: found.items.len(),
                known,
                folders: folders.len(),
                passkeys: found.passkeys,
                done: 0,
            },
            file,
            found: Some(found),
            job: None,
        });
        Ok(())
    }

    /// Adds what was found. It happens beside everything else, because a
    /// server may be far away.
    pub(super) fn bring(&mut self) -> Result<()> {
        let session = self.session.clone().ok_or("this device is not logged in")?;
        let open = self.opened()?;
        let coming = open.coming.as_mut().ok_or("choose a file first")?;
        let Some(mut found) = coming.found.take() else {
            return Ok(());
        };
        let vault = session.unlock_with_key(*open.vault.key())?;
        let streets = open.streets.clone();
        let (sender, news) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            if let Err(error) = found.build_streets(&vault, streets) {
                let _ = sender.send(Err(error));
                return;
            }
            for one in found.items {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let added = vault.add(one.item).map(drop);
                let failed = added.is_err();
                if sender.send(added).is_err() || failed {
                    return;
                }
            }
        });
        coming.view.step = Step::Running;
        coming.job = Some(Job { news, stop });
        Ok(())
    }

    /// Closes the question. The file has every password in it for everyone to
    /// read, so the person can have it deleted.
    pub(super) fn leave_file(&mut self, delete: bool) -> Result<Vec<Update>> {
        let Some(coming) = self.opened()?.coming.take() else {
            return Ok(Vec::new());
        };
        // What was not added yet stays out.
        drop(coming.job);
        self.opened()?.fetch()?;
        if !delete || coming.view.step != Step::Done {
            return Ok(Vec::new());
        }
        std::fs::remove_file(&coming.file).map_err(|_| "the file cannot be deleted")?;
        Ok(vec![Update::Done(text("Đã xóa tệp", "File deleted"))])
    }

    /// Once a second. What there is to say, when something is new.
    pub(super) fn tick_coming(&mut self) -> Option<Vec<Update>> {
        let open = self.open.as_mut()?;
        let coming = open.coming.as_mut()?;
        let job = coming.job.as_ref()?;
        // It takes as long as it takes, and is not a time without anyone.
        self.last_use = Instant::now();
        let mut new = false;
        loop {
            match job.news.try_recv() {
                Ok(Ok(())) => {
                    coming.view.done += 1;
                    new = true;
                }
                Ok(Err(error)) => {
                    // A second try leaves out what is there by now.
                    open.coming = None;
                    let _ = open.fetch();
                    return Some(vec![Update::Failed(explain(&error))]);
                }
                Err(TryRecvError::Empty) => return new.then(Vec::new),
                Err(TryRecvError::Disconnected) => break,
            }
        }
        coming.job = None;
        coming.view.step = Step::Done;
        // Without it, they are there a minute later.
        let _ = open.fetch();
        Some(Vec::new())
    }

    /// Writes everything into a file that other apps can read, and everyone.
    pub(super) fn export(&mut self, password: &str) -> Result<Vec<Update>> {
        self.check_password(password)?;
        self.opened()?.fetch()?;
        let name = "Home Vault.json";
        let Some(file) = self.computer.file_to_save(Files::Passwords, name) else {
            return Ok(Vec::new());
        };
        let open = self.opened()?;
        let is_table = |file: &Path| {
            let ending = file.extension();
            ending.is_some_and(|ending| ending.eq_ignore_ascii_case("csv"))
        };
        let format = match is_table(&file) {
            true => Format::Csv,
            false => Format::Json,
        };
        let (content, left) = exchange::write(format, &open.entries, &open.streets)?;
        vault_agents::home::write_private(&file, &content)
            .map_err(|_| "the file cannot be saved")?;
        let count = open.entries.len() - left;
        let mut said = Text(
            format!("Đã xuất {count} mục. Hãy xóa tệp khi dùng xong"),
            format!("{count} items exported. Delete the file after use"),
        );
        if left > 0 {
            said.0 += &format!(". CSV không chứa được {left} thẻ");
            said.1 += &format!(". CSV has no place for {left} cards");
        }
        Ok(vec![Update::Done(said)])
    }
}

impl Open {
    pub(super) fn coming_view(&self) -> ComingView {
        let coming = self.coming.as_ref();
        coming.map(|one| one.view.clone()).unwrap_or_default()
    }
}
