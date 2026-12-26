//! Files for agents elsewhere, in a folder that the person shares with them,
//! such as one in their own Google Drive. See `vault_agents::parcels`.

use vault_agents::parcels::Parcels;

use super::*;

/// How soon it tries again after a folder could not be written.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Post {
    why: Text,
    failed: Option<Instant>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostView {
    /// Empty when there is none.
    pub folder: String,
    pub why: Text,
}

impl Desk {
    /// Makes an agent that gets files. None when the person chose no folder.
    pub(super) fn add_by_post(&mut self, name: &str) -> Result<Option<Update>> {
        if self.settings.parcels.is_none() {
            let Some(folder) = self.computer.folder_to_share() else {
                return Ok(None);
            };
            self.settings.parcels = Some(Parcels::to(&folder));
        }
        let open = self.open.as_mut().ok_or("the vault is locked")?;
        open.vault.add_agent(name)?;
        open.fetch()?;
        // The server keeps names in small letters.
        let known = |agent: &&Agent| agent.name.eq_ignore_ascii_case(name);
        let agent = open.agents.iter().find(known);
        let agent = agent.ok_or("the agent was not made")?;
        let parcels = self.settings.parcels.as_mut().ok_or("no folder")?;
        let code = parcels.add(&open.vault, agent)?.to_string();
        let file = parcels.file(agent.account).unwrap_or_default().to_owned();
        let letter = Update::Letter {
            agent: called(name),
            server: String::new(),
            code,
            file,
        };
        self.save_settings()?;
        self.post.failed = None;
        Ok(Some(letter))
    }

    /// Brings the files up to date. What fails is shown and tried again later.
    pub(super) fn deliver(&mut self) {
        let (Some(parcels), Some(open)) = (&mut self.settings.parcels, &self.open) else {
            return;
        };
        if self.post.failed.is_some_and(|at| at.elapsed() < AGAIN) {
            return;
        }
        let done = parcels.deliver(&open.vault, &open.agents, &open.entries, &open.shares);
        let done = done.and_then(|changed| match changed {
            true => self.save_settings(),
            false => Ok(()),
        });
        self.post = match done {
            Ok(()) => Post::default(),
            Err(why) => Post {
                why: explain(&*why),
                failed: Some(Instant::now()),
            },
        };
    }

    /// Takes the files away. The agents stay, and get nothing more.
    pub(super) fn stop_post(&mut self) -> Result<()> {
        if let Some(parcels) = &mut self.settings.parcels {
            parcels.stop()?;
        }
        self.settings.parcels = None;
        self.post = Post::default();
        self.save_settings()
    }

    pub(super) fn post_view(&self) -> PostView {
        let parcels = self.settings.parcels.as_ref();
        let folder = parcels.map(|parcels| vault_agents::home::shown(&parcels.place()));
        PostView {
            folder: folder.unwrap_or_default(),
            why: self.post.why.clone(),
        }
    }
}
