//! Items that are there more than once, and what the person wants with them.

use vault_client::twice::{self, Group};

use super::*;

const APART: &str = "apart";

/// What to do with the group that is looked at. `keep` is one of its items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tidy {
    Open,
    Close,
    /// Shows the passwords, or hides them.
    Reveal,
    /// One item with what all of them have. A second value for the same thing
    /// becomes a hidden field, whose name is in the language of the person.
    Merge {
        keep: String,
        english: bool,
    },
    /// The same for every group in which no two items disagree.
    MergeAll {
        english: bool,
    },
    /// Only this one stays.
    Keep(String),
    /// They only look the same. They are not shown together again.
    Apart,
    /// Goes to the next group.
    Later,
    /// Takes the last step back.
    Undo,
}

#[derive(Default)]
pub(super) struct Twice {
    groups: Vec<Group>,
    /// Those that the person wants apart. This stays on this computer, and
    /// only the open vault can read it.
    apart: Vec<Vec<Uuid>>,
    at: usize,
    open: bool,
    seen: bool,
    undo: Vec<Before>,
}

/// How one group was.
struct Before {
    /// The one that changed, and its revision after that.
    kept: Option<(Uuid, Item, u64)>,
    gone: Vec<(Uuid, Item, Vec<GivenShare>)>,
    /// Agents that could not use the kept one before.
    new: Vec<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TwiceView {
    pub open: bool,
    pub groups: usize,
    /// How many of them can become one item without a question.
    pub plain: usize,
    /// Which one is looked at, from 0.
    pub at: usize,
    /// No two of its items disagree.
    pub same: bool,
    pub seen: bool,
    pub copies: Vec<CopyRow>,
    /// Who may use the item that all of them become.
    pub agents: String,
    pub can_undo: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CopyRow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub sites: String,
    /// Empty while it is hidden.
    pub password: String,
    pub has_password: bool,
    /// What else is in it, and when it was used here.
    pub more: Text,
    pub agents: String,
}

impl Twice {
    pub fn load(home: &Home, vault: &Vault) -> Self {
        let sealed = std::fs::read(home.path(APART)).unwrap_or_default();
        let plain = vault.unseal(APART, &sealed);
        let apart = plain.map(|plain| serde_json::from_slice(&plain).unwrap_or_default());
        Self {
            apart: apart.unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn forget(home: &Home) {
        let _ = std::fs::remove_file(home.path(APART));
    }

    pub fn look(&mut self, entries: &[Entry]) {
        self.groups = twice::find(entries);
        let apart = &self.apart;
        self.groups.retain(|group| {
            let wanted = |known: &Vec<Uuid>| group.ids.iter().all(|id| known.contains(id));
            !apart.iter().any(wanted)
        });
        if self.at >= self.groups.len() {
            self.at = 0;
        }
    }
}

impl Desk {
    pub(super) fn tidy(&mut self, what: Tidy) -> Result<Vec<Update>> {
        let home = self.home.clone();
        let open = self.opened()?;
        let group = open.twice.groups.get(open.twice.at).cloned();
        let seen = std::mem::take(&mut open.twice.seen);
        let said = match what {
            Tidy::Open => {
                open.fetch()?;
                open.twice.open = true;
                open.twice.at = 0;
                return Ok(Vec::new());
            }
            Tidy::Close => {
                open.twice.open = false;
                open.twice.undo.clear();
                return Ok(Vec::new());
            }
            Tidy::Reveal => {
                open.twice.seen = !seen;
                return Ok(Vec::new());
            }
            Tidy::Later => {
                open.twice.at = (open.twice.at + 1) % open.twice.groups.len().max(1);
                return Ok(Vec::new());
            }
            Tidy::Apart => {
                let group = group.ok_or("the item is gone")?;
                open.twice.apart.push(group.ids);
                let plain = serde_json::to_vec(&open.twice.apart)?;
                let sealed = open.vault.seal(APART, &plain)?;
                vault_agents::home::write_private(&home.path(APART), &sealed)?;
                open.twice.look(&open.entries);
                return Ok(vec![Update::Said(text("Đã để riêng", "Kept apart"))]);
            }
            Tidy::Merge { keep, english } => {
                let group = group.ok_or("the item is gone")?;
                open.twice.undo.clear();
                let done = open.make_one(&group, keep.parse()?, Some(english));
                open.fetch()?;
                done?;
                text("Đã gộp", "Merged")
            }
            Tidy::MergeAll { english } => {
                open.twice.undo.clear();
                let plain: Vec<_> = open.plain_groups().cloned().collect();
                let done = plain.iter().try_for_each(|group| {
                    let keep = open.ranked(group).first().map(|entry| entry.id);
                    open.make_one(group, keep.ok_or("the item is gone")?, Some(english))
                });
                open.fetch()?;
                done?;
                let count = plain.len();
                Text(
                    format!("Đã gộp {count} nhóm"),
                    format!("{count} groups merged"),
                )
            }
            Tidy::Keep(keep) => {
                let group = group.ok_or("the item is gone")?;
                open.twice.undo.clear();
                let done = open.make_one(&group, keep.parse()?, None);
                open.fetch()?;
                done?;
                text(
                    "Đã giữ một bản, xóa các bản kia",
                    "Kept one, deleted the others",
                )
            }
            Tidy::Undo => {
                let done = open.take_back_tidy(&home);
                open.fetch()?;
                done?;
                text("Đã hoàn tác", "Undone")
            }
        };
        Ok(vec![Update::Said(said)])
    }
}

impl Open {
    fn entry(&self, id: Uuid) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Those that need no question, also not about who may use them.
    fn plain_groups(&self) -> impl Iterator<Item = &Group> {
        let shared = |id: &Uuid| self.shares.iter().any(|share| share.item == *id);
        let plain = move |group: &&Group| group.same && !group.ids.iter().any(shared);
        self.twice.groups.iter().filter(plain)
    }

    /// The items of a group, the one that is most likely the right one first.
    fn ranked(&self, group: &Group) -> Vec<&Entry> {
        let mut all: Vec<_> = group.ids.iter().filter_map(|id| self.entry(*id)).collect();
        all.sort_by_key(|entry| {
            let shared = self.shares.iter().any(|share| share.item == entry.id);
            let rank = (self.uses.last(entry.id), shared, entry.revision());
            std::cmp::Reverse(rank)
        });
        all
    }

    /// Leaves one item of a group. With a language, it gets what the others
    /// have, and whoever may use one of them may use it.
    fn make_one(&mut self, group: &Group, keep: Uuid, english: Option<bool>) -> Result<()> {
        if !group.ids.contains(&keep) {
            return Err("the item is gone".into());
        }
        let others: Vec<_> = group.ids.iter().copied().filter(|id| *id != keep).collect();
        let kept = self.entry(keep).ok_or("the item is gone")?;
        let before = kept.item.clone();
        let mut undo = Before {
            kept: None,
            gone: Vec::new(),
            new: Vec::new(),
        };
        let mut done = Ok(());
        if let Some(english) = english {
            let mut item = before.clone();
            let items = others.iter().filter_map(|id| Some(&self.entry(*id)?.item));
            let shared = |share: &GivenShare| group.ids.contains(&share.item);
            twice::merge(
                &mut item,
                &items.collect::<Vec<_>>(),
                self.shares.iter().any(shared),
                |field| match english {
                    true => format!("{} (other copy)", label(field).1),
                    false => format!("{} (bản trùng)", label(field).0),
                },
            );
            let entry = self.entries.iter_mut().find(|one| one.id == keep);
            let entry = entry.ok_or("the item is gone")?;
            if item != before {
                entry.item = item;
                if let Err(error) = self.vault.update(entry) {
                    entry.item = before;
                    return Err(error.into());
                }
            }
            undo.kept = Some((keep, before, entry.revision()));
            done = self.share_like(&others, keep, &mut undo.new);
        }
        // Only now, when everything they had is safe.
        if done.is_ok() {
            done = self.delete_all(&others, &mut undo.gone);
        }
        // Also when it stopped halfway.
        self.twice.undo.push(undo);
        done
    }

    fn delete_all(
        &self,
        ids: &[Uuid],
        gone: &mut Vec<(Uuid, Item, Vec<GivenShare>)>,
    ) -> Result<()> {
        for id in ids {
            let entry = self.entry(*id).ok_or("the item is gone")?;
            self.vault.delete(entry)?;
            let shares = self.shares.iter().filter(|share| share.item == *id);
            gone.push((*id, entry.item.clone(), shares.cloned().collect()));
        }
        Ok(())
    }

    /// Lets everyone who may use one of `others` use `keep` in the same way.
    fn share_like(&self, others: &[Uuid], keep: Uuid, new: &mut Vec<Uuid>) -> Result<()> {
        for share in self.shares.iter().filter(|one| others.contains(&one.item)) {
            if self.given(keep, share.to).is_none() && !new.contains(&share.to) {
                self.share_again(keep, share)?;
                new.push(share.to);
            }
        }
        Ok(())
    }

    fn share_again(&self, item: Uuid, share: &GivenShare) -> Result<()> {
        let entry = self.entry(item).ok_or("the item is gone")?;
        let agent = self.agents.iter().find(|one| one.account == share.to);
        if let Some(agent) = agent {
            let (usage, browser, expires) = (share.usage, share.browser, share.expires);
            self.vault.share(entry, agent, usage, browser, expires)?;
        }
        Ok(())
    }

    fn take_back_tidy(&mut self, home: &Home) -> Result<()> {
        while let Some(before) = self.twice.undo.pop() {
            let all = self.vault.sealed_items()?;
            for (id, item, _) in &before.gone {
                self.vault.put(*id, Some(item.clone()), &all)?;
            }
            self.fetch()?;
            for (id, _, shares) in &before.gone {
                for share in shares {
                    self.share_again(*id, share)?;
                }
            }
            let Some((id, item, revision)) = before.kept else {
                continue;
            };
            let Some(entry) = self.entries.iter_mut().find(|one| one.id == id) else {
                continue;
            };
            // What was changed since then stays.
            if entry.revision() == revision && entry.item != item {
                entry.item = item;
                self.vault.update(entry)?;
            }
            for account in before.new {
                let agent = self.agents.iter().find(|one| one.account == account);
                if let Some(agent) = agent {
                    approve::unshare(home, &self.vault, entry, agent)?;
                }
            }
        }
        Ok(())
    }

    fn agents_of(&self, items: &[Uuid]) -> String {
        let may = |agent: &&Agent| {
            items
                .iter()
                .any(|id| self.given(*id, agent.account).is_some())
        };
        let names = self.agents.iter().filter(may);
        names
            .map(|agent| called(&agent.name))
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn twice_view(&self) -> TwiceView {
        let twice = &self.twice;
        let mut view = TwiceView {
            open: twice.open,
            groups: twice.groups.len(),
            plain: self.plain_groups().count(),
            at: twice.at,
            seen: twice.seen,
            can_undo: !twice.undo.is_empty(),
            ..TwiceView::default()
        };
        let group = twice.groups.get(twice.at).filter(|_| twice.open);
        if let Some(group) = group {
            view.same = group.same;
            view.agents = self.agents_of(&group.ids);
            let copies = self.ranked(group).into_iter();
            view.copies = copies.map(|entry| self.copy_row(entry)).collect();
        }
        view
    }

    fn copy_row(&self, entry: &Entry) -> CopyRow {
        let item = &entry.item;
        let secret = Field::Password.of(item).or(Field::Number.of(item));
        let secret = secret.unwrap_or_default();
        let mut more = Vec::new();
        if Field::Totp.of(item).is_some() {
            more.push(label(Field::Totp));
        }
        if let Kind::Login(login) = &item.kind {
            if !login.passkeys.is_empty() {
                more.push(text("Passkey", "Passkey"));
            }
        }
        if !item.own.codes.is_empty() {
            more.push(text("Recovery codes", "Recovery codes"));
        }
        if !item.own.hidden.is_empty() {
            more.push(text("Trường ẩn", "Hidden fields"));
        }
        if Field::Notes.of(item).is_some() {
            more.push(label(Field::Notes));
        }
        match self.uses.last(entry.id) {
            0 => {}
            last => more.push(ago(last)),
        }
        let (vi, en): (Vec<_>, Vec<_>) = more.into_iter().map(|one| (one.0, one.1)).unzip();
        CopyRow {
            id: entry.id.to_string(),
            name: plain(&item.name),
            about: plain(about(item)),
            sites: plain(&item.urls.join(", ")),
            password: match self.twice.seen {
                true => plain(secret),
                false => String::new(),
            },
            has_password: !secret.is_empty(),
            more: Text(vi.join(" · "), en.join(" · ")),
            agents: self.agents_of(&[entry.id]),
        }
    }
}
