//! Makes one item out of several that are the same, and takes that back.

use uuid::Uuid;
use vault_api::GivenShare;
use vault_core::item::Item;

use crate::{twice, Agent, Entry, Error, Field, Result, Vault};

/// What the vault has now.
pub struct Now<'a> {
    pub vault: &'a Vault,
    pub entries: &'a mut Vec<Entry>,
    pub shares: &'a mut Vec<GivenShare>,
    pub agents: &'a [Agent],
}

/// The names for the second values of one thing, in the person's language.
pub type Called<'a> = &'a dyn Fn(Field) -> String;

/// The steps of one tidying, the last one at the end.
#[derive(Default)]
pub struct Undo(Vec<Before>);

/// How one group was.
struct Before {
    /// The one that changed, and its revision after that.
    kept: Option<(Uuid, Item, u64)>,
    gone: Vec<(Uuid, Item, Vec<GivenShare>)>,
    /// Agents that could not use the kept one before.
    new: Vec<Uuid>,
}

fn gone() -> Error {
    Error::Invalid("the item is gone".into())
}

fn find(entries: &[Entry], id: Uuid) -> Result<&Entry> {
    entries.iter().find(|entry| entry.id == id).ok_or_else(gone)
}

impl Undo {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Leaves one item of a group. With names it gets what the others have,
    /// and whoever may use one of them may use it.
    pub fn make_one(
        &mut self,
        now: &mut Now,
        group: &[Uuid],
        keep: Uuid,
        called: Option<Called>,
    ) -> Result<()> {
        if !group.contains(&keep) {
            return Err(gone());
        }
        let others: Vec<_> = group.iter().copied().filter(|id| *id != keep).collect();
        let before = find(now.entries, keep)?.item.clone();
        let mut undo = Before {
            kept: None,
            gone: Vec::new(),
            new: Vec::new(),
        };
        let mut done = Ok(());
        if let Some(called) = called {
            let mut item = before.clone();
            let items = others.iter().map(|id| Ok(&find(now.entries, *id)?.item));
            let shared = now.shares.iter().any(|one| group.contains(&one.item));
            twice::merge(
                &mut item,
                &items.collect::<Result<Vec<_>>>()?,
                shared,
                called,
            );
            let entry = now.entries.iter_mut().find(|one| one.id == keep);
            let entry = entry.ok_or_else(gone)?;
            if item != before {
                entry.item = item;
                if let Err(error) = now.vault.update(entry) {
                    entry.item = before;
                    return Err(error);
                }
            }
            undo.kept = Some((keep, before, entry.revision()));
            done = now.share_like(&others, keep, &mut undo.new);
        }
        // Only now, when everything they had is safe.
        if done.is_ok() {
            done = now.delete_all(&others, &mut undo.gone);
        }
        // Also when it stopped halfway.
        self.0.push(undo);
        done
    }

    /// `unshare` takes an item back from an agent.
    pub fn take_back(
        &mut self,
        now: &mut Now,
        unshare: &dyn Fn(&mut Entry, &Agent) -> Result<()>,
    ) -> Result<()> {
        while let Some(before) = self.0.pop() {
            let all = now.vault.sealed_items()?;
            for (id, item, _) in &before.gone {
                now.vault.put(*id, Some(item.clone()), &all)?;
            }
            *now.entries = now.vault.items()?;
            *now.shares = now.vault.shares()?;
            for (id, _, shares) in &before.gone {
                for share in shares {
                    now.share_again(*id, share)?;
                }
            }
            let Some((id, item, revision)) = before.kept else {
                continue;
            };
            let Some(entry) = now.entries.iter_mut().find(|one| one.id == id) else {
                continue;
            };
            // What was changed since then stays.
            if entry.revision() == revision && entry.item != item {
                entry.item = item;
                now.vault.update(entry)?;
            }
            for account in before.new {
                let agent = now.agents.iter().find(|one| one.account == account);
                if let Some(agent) = agent {
                    unshare(entry, agent)?;
                }
            }
        }
        Ok(())
    }
}

impl Now<'_> {
    fn delete_all(
        &self,
        ids: &[Uuid],
        gone: &mut Vec<(Uuid, Item, Vec<GivenShare>)>,
    ) -> Result<()> {
        for id in ids {
            let entry = find(self.entries, *id)?;
            self.vault.delete(entry)?;
            let shares = self.shares.iter().filter(|share| share.item == *id);
            gone.push((*id, entry.item.clone(), shares.cloned().collect()));
        }
        Ok(())
    }

    /// Lets everyone who may use one of `others` use `keep` in the same way.
    fn share_like(&self, others: &[Uuid], keep: Uuid, new: &mut Vec<Uuid>) -> Result<()> {
        let given = |to: Uuid| {
            let mut shares = self.shares.iter();
            shares.any(|share| share.item == keep && share.to == to)
        };
        for share in self.shares.iter().filter(|one| others.contains(&one.item)) {
            if !given(share.to) && !new.contains(&share.to) {
                self.share_again(keep, share)?;
                new.push(share.to);
            }
        }
        Ok(())
    }

    fn share_again(&self, item: Uuid, share: &GivenShare) -> Result<()> {
        let entry = find(self.entries, item)?;
        let agent = self.agents.iter().find(|one| one.account == share.to);
        if let Some(agent) = agent {
            let (usage, browser, expires) = (share.usage, share.browser, share.expires);
            self.vault.share(entry, agent, usage, browser, expires)?;
        }
        Ok(())
    }
}

/// The items of a group, the one that is most likely the right one first.
/// `last` says when one was used, or 0.
pub fn ranked<'a>(
    group: &[Uuid],
    entries: &'a [Entry],
    shares: &[GivenShare],
    last: impl Fn(Uuid) -> u64,
) -> Vec<&'a Entry> {
    let all = group.iter().filter_map(|id| find(entries, *id).ok());
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|entry| {
        let shared = shares.iter().any(|share| share.item == entry.id);
        std::cmp::Reverse((last(entry.id), shared, entry.revision()))
    });
    all
}
