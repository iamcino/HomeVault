//! The streets on which a person puts their items. They are kept like an item,
//! so they reach every device the same way.

use uuid::Uuid;
use vault_api::Changes;
use vault_core::{
    item::{Item, Kind},
    own::Street,
};

use crate::{Entry, Result, Vault};

/// The streets in the person's order. Two devices that each made the first one
/// leave two lists, which are read as one.
pub fn of(vault: &Vault, all: &Changes) -> Result<Vec<Street>> {
    Ok(join(lists(vault, all)?))
}

pub(crate) fn join(mut lists: Vec<Entry>) -> Vec<Street> {
    lists.sort_by_key(|entry| entry.id);
    let mut streets: Vec<Street> = Vec::new();
    for entry in lists {
        if let Kind::Streets(list) = entry.item.kind {
            for street in list {
                if streets.iter().all(|one| one.id != street.id) {
                    streets.push(street);
                }
            }
        }
    }
    streets
}

pub fn save(vault: &Vault, streets: Vec<Street>) -> Result<()> {
    let mut lists = lists(vault, &vault.sealed_items()?)?.into_iter();
    let kind = Kind::Streets(streets);
    match lists.next() {
        Some(mut first) => {
            first.item.kind = kind;
            vault.update(&mut first)?;
        }
        None => {
            vault.add(Item {
                kind,
                ..Item::default()
            })?;
        }
    }
    lists.try_for_each(|other| vault.delete(&other))
}

fn lists(vault: &Vault, all: &Changes) -> Result<Vec<Entry>> {
    let mut lists = vault.read_all(all)?;
    lists.retain(|entry| matches!(entry.item.kind, Kind::Streets(_)));
    lists.sort_by_key(|entry| entry.id);
    Ok(lists)
}

/// Puts an item on a street, or on none.
pub fn put(vault: &Vault, entry: &mut Entry, street: Option<Uuid>) -> Result<()> {
    let before = std::mem::replace(&mut entry.item.own.street, street);
    if before != street {
        if let Err(error) = vault.update(entry) {
            entry.item.own.street = before;
            return Err(error);
        }
    }
    Ok(())
}
