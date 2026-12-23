//! Brings what several devices did to one vault together, without a server
//! that puts the changes in order. Every device comes to the same result, in
//! whatever order it hears of the others.

use std::{cmp::Ordering, collections::BTreeMap};

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use vault_core::item::Item;

/// One item as one device knows it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// How many changes of each device are in it.
    pub seen: BTreeMap<Uuid, u64>,
    /// When it was last changed. Only decides between changes that did not
    /// know of each other.
    pub at: u64,
    /// None once it is deleted.
    pub item: Option<Item>,
}

pub type Items = BTreeMap<Uuid, Version>;

pub fn hash(item: &Item) -> String {
    let text = serde_json::to_vec(item).unwrap_or_default();
    HEXLOWER.encode(&Sha256::digest(text))
}

/// How the changes in `one` relate to those in `other`. None when each has
/// some that the other lacks.
pub fn compare(one: &BTreeMap<Uuid, u64>, other: &BTreeMap<Uuid, u64>) -> Option<Ordering> {
    let has_more = |a: &BTreeMap<Uuid, u64>, b: &BTreeMap<Uuid, u64>| {
        a.iter()
            .any(|(device, count)| *count > b.get(device).copied().unwrap_or(0))
    };
    match (has_more(one, other), has_more(other, one)) {
        (true, true) => None,
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (false, false) => Some(Ordering::Equal),
    }
}

/// Takes over what another device has.
pub fn merge(mine: &mut Items, theirs: Items) {
    for (id, other) in theirs {
        let Some(own) = mine.get(&id) else {
            mine.insert(id, other);
            continue;
        };
        match compare(&own.seen, &other.seen) {
            Some(Ordering::Greater | Ordering::Equal) => {}
            Some(Ordering::Less) => drop(mine.insert(id, other)),
            None => {
                let (winner, lost) = both(own.clone(), other);
                mine.insert(id, winner);
                if let Some(item) = lost {
                    let (id, copy) = copy(id, item);
                    // A device that made the same copy may have changed it.
                    mine.entry(id).or_insert(copy);
                }
            }
        }
    }
}

/// Two changes that did not know of each other: which one stays, and what
/// would be lost.
fn both(one: Version, other: Version) -> (Version, Option<Item>) {
    let mut seen = one.seen;
    for (device, count) in other.seen {
        let known = seen.entry(device).or_default();
        *known = count.max(*known);
    }
    let at = one.at.max(other.at);
    let (item, lost) = match (one.item, other.item) {
        // A change counts more than a deletion, so that nothing is lost.
        (item, None) | (None, item) => (item, None),
        (Some(a), Some(b)) if a == b => (Some(a), None),
        (Some(a), Some(b)) => match (one.at, hash(&a)) > (other.at, hash(&b)) {
            true => (Some(a), Some(b)),
            false => (Some(b), Some(a)),
        },
    };
    (Version { seen, at, item }, lost)
}

/// The same on every device, down to its id.
fn copy(of: Uuid, item: Item) -> (Uuid, Version) {
    let digest = Sha256::digest([of.as_bytes().as_slice(), hash(&item).as_bytes()].concat());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    let version = Version {
        seen: BTreeMap::from([(id, 1)]),
        at: 0,
        item: Some(Item {
            name: format!("{} (2)", item.name),
            ..item
        }),
    };
    (id, version)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const ID: Uuid = Uuid::from_u128(9);

    fn version(seen: &[(Uuid, u64)], at: u64, name: Option<&str>) -> Items {
        let item = name.map(|name| Item {
            name: name.into(),
            ..Item::default()
        });
        let seen = seen.iter().copied().collect();
        Items::from([(ID, Version { seen, at, item })])
    }

    fn names(items: &Items) -> Vec<&str> {
        let items = items.values().filter_map(|one| one.item.as_ref());
        let mut names: Vec<_> = items.map(|item| item.name.as_str()).collect();
        names.sort();
        names
    }

    /// In both orders, and heard of twice.
    fn merged(one: &Items, other: &Items) -> Items {
        let (mut a, mut b) = (one.clone(), other.clone());
        merge(&mut a, other.clone());
        merge(&mut b, one.clone());
        assert!(a == b);
        merge(&mut a, b.clone());
        assert!(a == b);
        a
    }

    #[test]
    fn a_later_change_replaces_what_it_knew() {
        let old = version(&[(A, 1)], 5, Some("old"));
        // The clock of the other device is wrong, which does not matter.
        let new = version(&[(A, 1), (B, 1)], 2, Some("new"));
        assert_eq!(names(&merged(&old, &new)), ["new"]);
        let gone = version(&[(A, 2)], 6, None);
        assert_eq!(names(&merged(&old, &gone)), [""; 0]);
    }

    #[test]
    fn changes_that_did_not_know_of_each_other_both_stay() {
        let one = version(&[(A, 2)], 5, Some("one"));
        let other = version(&[(A, 1), (B, 1)], 6, Some("other"));
        assert_eq!(names(&merged(&one, &other)), ["one (2)", "other"]);
        let same = version(&[(A, 1), (B, 1)], 6, Some("one"));
        assert_eq!(names(&merged(&one, &same)), ["one"]);
        let gone = version(&[(A, 1), (B, 1)], 6, None);
        assert_eq!(names(&merged(&one, &gone)), ["one"]);
    }

    #[test]
    fn a_copy_that_was_deleted_stays_deleted() {
        let one = version(&[(A, 2)], 5, Some("one"));
        let other = version(&[(A, 1), (B, 1)], 6, Some("other"));
        let mut all = merged(&one, &other);
        let copy = all.iter_mut().find(|(id, _)| **id != ID).unwrap().1;
        copy.item = None;
        copy.seen.insert(A, 1);
        merge(&mut all, one);
        assert_eq!(names(&all), ["other"]);
        let mut late = merged(&version(&[(A, 2)], 5, Some("one")), &other);
        merge(&mut late, all);
        assert_eq!(names(&late), ["other"]);
    }
}
