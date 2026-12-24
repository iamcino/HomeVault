//! Items that are in the vault more than once, and making one out of them.

use std::collections::{BTreeMap, HashMap, HashSet};

use url::Url;
use uuid::Uuid;
use vault_core::{
    item::{Item, Kind, Rule},
    own::Hidden,
};

use crate::{Entry, Field};

/// Items that seem to be the same account, card or note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub ids: Vec<Uuid>,
    /// No two of them say different things, so one can be made of them
    /// without asking.
    pub same: bool,
}

/// Fields of which an item has one, so the one of another item is in its way.
const SINGLE: [Field; 8] = [
    Field::Username,
    Field::Password,
    Field::Totp,
    Field::Holder,
    Field::Number,
    Field::ExpiryMonth,
    Field::ExpiryYear,
    Field::Code,
];

/// Every group, in the order of the entries. An item is in one at most.
pub fn find(entries: &[Entry]) -> Vec<Group> {
    let mut sets = Sets((0..entries.len()).collect());
    let mut keys: HashMap<(String, String), usize> = HashMap::new();
    let mut join = |sets: &mut Sets, at: usize, who: &str, place: String| {
        let first = *keys.entry((who.to_owned(), place)).or_insert(at);
        sets.join(first, at);
    };
    // Where a login with a user name is, by its password.
    let mut named: HashMap<(&str, String), usize> = HashMap::new();
    let mut alone = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let item = &entry.item;
        let name = item.name.trim().to_lowercase();
        match &item.kind {
            Kind::Login(login) => {
                let who = login.username.trim().to_lowercase();
                let password = login.password.as_str();
                let places = places(item);
                if who.is_empty() || places.is_empty() {
                    alone.push((at, who, name, places));
                    continue;
                }
                for place in places {
                    if !password.is_empty() {
                        named.entry((password, place.clone())).or_insert(at);
                    }
                    join(&mut sets, at, &who, place);
                }
                if !password.is_empty() {
                    let named_so = format!("name {who} {name}");
                    named.entry((password, named_so)).or_insert(at);
                    named
                        .entry((password, format!("name {name}")))
                        .or_insert(at);
                }
            }
            Kind::Card(_) => {
                let number = digits(Field::Number.of(item).unwrap_or_default());
                if !number.is_empty() {
                    join(&mut sets, at, "", format!("card {number}"));
                }
            }
            Kind::Note if !item.notes.trim().is_empty() => {
                join(
                    &mut sets,
                    at,
                    "",
                    format!("note {name}\n{}", item.notes.trim()),
                );
            }
            _ => {}
        }
    }
    // Those that say less belong to one with the same password. Only what is
    // left is compared among itself, so that they never tie two people.
    for (at, who, name, places) in alone {
        let password = Field::Password.of(&entries[at].item).unwrap_or_default();
        let by_name = match who.is_empty() {
            true => format!("name {name}"),
            false => format!("name {who} {name}"),
        };
        let mut wanted = match places.is_empty() {
            true => vec![by_name],
            false => places.clone(),
        };
        let known = wanted
            .drain(..)
            .find_map(|place| named.get(&(password, place)));
        if let Some(known) = known {
            sets.join(*known, at);
        } else if places.is_empty() {
            join(&mut sets, at, &who, format!("name {name}"));
        } else {
            for place in places {
                join(&mut sets, at, &who, place);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for at in 0..entries.len() {
        groups.entry(sets.first(at)).or_default().push(at);
    }
    let groups = groups.into_values().filter(|group| group.len() > 1);
    groups
        .map(|group| Group {
            same: SINGLE.iter().all(|field| {
                let values = group.iter().filter_map(|at| field.of(&entries[*at].item));
                let values: HashSet<_> = values.map(|value| plain(*field, value)).collect();
                values.len() < 2
            }),
            ids: group.into_iter().map(|at| entries[at].id).collect(),
        })
        .collect()
}

/// Which of them belong together, each pointing to one before it.
struct Sets(Vec<usize>);

impl Sets {
    fn first(&self, mut at: usize) -> usize {
        while self.0[at] != at {
            at = self.0[at];
        }
        at
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.first(one), self.first(other));
        self.0[one.max(other)] = one.min(other);
    }
}

/// The hosts of an item. Two parts of one domain can be two programs that have
/// nothing to do with each other, so they count as two places.
fn places(item: &Item) -> Vec<String> {
    let place = |saved: &String| {
        let url = match saved.contains("://") {
            true => Url::parse(saved),
            false => Url::parse(&format!("https://{saved}")),
        };
        let url = url.ok()?;
        let host = url.host_str()?;
        let host = host.strip_prefix("www.").unwrap_or(host);
        let port = url.port().map(|port| format!(":{port}"));
        let mut place = host.to_lowercase() + &port.unwrap_or_default();
        if matches!(item.rule(saved), Rule::Path | Rule::Exact) {
            place += url.path().trim_end_matches('/');
        }
        Some(place)
    };
    item.urls.iter().filter_map(place).collect()
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The value without what makes no difference.
fn plain(field: Field, value: &str) -> String {
    match field {
        Field::Username | Field::Holder => value.trim().to_lowercase(),
        Field::Number => digits(value),
        Field::ExpiryMonth => value.trim().trim_start_matches('0').into(),
        Field::Totp => value.trim().replace(' ', ""),
        _ => value.into(),
    }
}

/// Puts what the others have into `item`. Where both say something, that of
/// `item` stays, and the other becomes a hidden field, named by `called`.
/// So nothing gets lost. When the item is shared, the notes of the others are
/// hidden too, because agents read notes.
pub fn merge(item: &mut Item, others: &[&Item], shared: bool, called: impl Fn(Field) -> String) {
    for other in others {
        let mut hide = Vec::new();
        for field in SINGLE {
            let Some(new) = field.of(other) else {
                continue;
            };
            match field
                .of(item)
                .map(|old| plain(field, old) == plain(field, new))
            {
                Some(true) => {}
                None if field.set(item, new).is_ok() => {}
                _ => hide.push((field, new)),
            }
        }
        let notes = other.notes.trim();
        if !notes.is_empty() && !item.notes.contains(notes) {
            match (shared, item.notes.trim_end()) {
                (true, _) => hide.push((Field::Notes, notes)),
                (false, "") => item.notes = notes.into(),
                (false, old) => item.notes = format!("{old}\n\n{notes}"),
            }
        }
        for (field, value) in hide {
            add_hidden(item, called(field), value.to_owned());
        }
        for url in &other.urls {
            if item.urls.contains(url) {
                continue;
            }
            item.urls.push(url.clone());
            if let Some(rule) = other.rules.get(url) {
                item.rules.insert(url.clone(), *rule);
            }
        }
        if let (Kind::Login(login), Kind::Login(more)) = (&mut item.kind, &other.kind) {
            for passkey in &more.passkeys {
                if login.passkeys.iter().all(|one| one.id != passkey.id) {
                    login.passkeys.push(passkey.clone());
                }
            }
        }
        let own = &other.own;
        item.own.street = item.own.street.or(own.street);
        item.own.logo = item.own.logo.take().or_else(|| own.logo.clone());
        for code in &own.codes {
            let known = item.own.codes.iter_mut().find(|one| one.code == code.code);
            match known {
                // Each works once, whichever copy says that it was used.
                Some(known) => known.used = known.used.or(code.used),
                None => item.own.codes.push(code.clone()),
            }
        }
        for hidden in &own.hidden {
            add_hidden(item, hidden.name.clone(), hidden.value.as_str().to_owned());
        }
        for (name, value) in &other.other {
            item.other.entry(name).or_insert_with(|| value.clone());
        }
        for (name, value) in &own.other {
            item.own.other.entry(name).or_insert_with(|| value.clone());
        }
    }
}

fn add_hidden(item: &mut Item, name: String, value: String) {
    let hidden = Hidden {
        name,
        value: value.into(),
    };
    if !item.own.hidden.contains(&hidden) {
        item.own.hidden.push(hidden);
    }
}

#[cfg(test)]
mod tests {
    use vault_core::{
        item::{Card, Login},
        keys::ItemKey,
        own::Recovery,
    };

    use super::*;

    fn login(name: &str, url: &str, username: &str, password: &str) -> Entry {
        let item = Item {
            name: name.into(),
            kind: Kind::Login(Login {
                username: username.into(),
                password: password.to_owned().into(),
                ..Login::default()
            }),
            urls: url.split_whitespace().map(str::to_owned).collect(),
            ..Item::default()
        };
        entry(item)
    }

    fn entry(item: Item) -> Entry {
        Entry::new(item, ItemKey::generate().unwrap())
    }

    /// The groups by where their items are, and whether they are the same.
    fn found(entries: &[Entry]) -> Vec<(Vec<usize>, bool)> {
        let at = |id: &Uuid| entries.iter().position(|one| one.id == *id).unwrap();
        let groups = find(entries).into_iter();
        groups
            .map(|group| (group.ids.iter().map(at).collect(), group.same))
            .collect()
    }

    #[test]
    fn finds_the_same_account_twice() {
        let entries = [
            login("GitHub", "https://www.github.com/login", "Cino", "a"),
            login("github.com", "github.com", "cino", "a"),
            login("GitHub work", "https://github.com", "work", "a"),
            login("Shop", "https://shop.vn", "cino", "old"),
            login("Shop", "https://shop.vn https://m.shop.vn", "cino", "new"),
            login("Shop app", "https://m.shop.vn/x", "cino", "new"),
        ];
        assert_eq!(
            found(&entries),
            [(vec![0, 1], true), (vec![3, 4, 5], false)]
        );
    }

    #[test]
    fn leaves_alone_what_only_looks_alike() {
        let mut below = login("Photos", "https://nas.lan/photos", "cino", "a");
        let url = below.item.urls[0].clone();
        below.item.rules.insert(url, Rule::Path);
        let entries = [
            below,
            // One name and password for every program at home.
            login("NAS", "https://nas.lan", "cino", "a"),
            login("NAS", "https://nas.lan:8443", "cino", "a"),
            login("Films", "https://films.cino.dev", "cino", "a"),
            login("Music", "https://music.cino.dev", "cino", "a"),
            entry(Item::default()),
            entry(Item::default()),
        ];
        assert_eq!(found(&entries), []);
    }

    #[test]
    fn one_that_says_less_never_ties_two_people() {
        let entries = [
            login("Mail", "https://mail.vn", "", "a"),
            login("Mail", "https://mail.vn", "", "b"),
            login("Mail", "https://mail.vn", "an", "a"),
            login("Mail", "https://mail.vn", "binh", "b"),
            login("mail", "", "an", "a"),
            login("Wifi", "", "", "one"),
            login("wifi", "", "", "two"),
        ];
        let groups = [
            (vec![0, 2, 4], true),
            (vec![1, 3], true),
            (vec![5, 6], false),
        ];
        assert_eq!(found(&entries), groups);
    }

    #[test]
    fn finds_cards_and_notes_too() {
        let card = |number: &str, code: &str| {
            entry(Item {
                kind: Kind::Card(Card {
                    number: number.to_owned().into(),
                    code: code.to_owned().into(),
                    ..Card::default()
                }),
                ..Item::default()
            })
        };
        let note = |notes: &str| {
            entry(Item {
                name: "Door".into(),
                notes: notes.into(),
                ..Item::default()
            })
        };
        let entries = [
            card("4111 1111", "1"),
            card("41111111", "2"),
            note("12"),
            note("12\n"),
            note("34"),
        ];
        assert_eq!(found(&entries), [(vec![0, 1], false), (vec![2, 3], true)]);
    }

    #[test]
    fn merging_loses_nothing() {
        let mut kept = login("Shop", "https://shop.vn", "cino", "new").item;
        kept.notes = "mine".into();
        kept.own.codes = vec![Recovery::new("aaaa"), Recovery::new("bbbb")];
        let mut other = login(
            "shop.vn",
            "https://shop.vn https://m.shop.vn",
            "Cino",
            "old",
        )
        .item;
        Field::Totp.set(&mut other, "JBSWY3DPEHPK3PXP").unwrap();
        other.notes = "a PIN".into();
        other.rules.insert("https://m.shop.vn".into(), Rule::Host);
        other.own.codes = vec![Recovery::new("bbbb"), Recovery::new("cccc")];
        other.own.codes[0].used = Some(5);
        let called = |field: Field| format!("Old {}", field.name());

        let mut item = kept.clone();
        merge(&mut item, &[&other, &other], false, called);
        assert_eq!(Field::Password.of(&item), Some("new"));
        assert_eq!(Field::Totp.of(&item), Some("JBSWY3DPEHPK3PXP"));
        assert_eq!((item.name.as_str(), item.urls.len()), ("Shop", 2));
        assert_eq!(item.rule("https://m.shop.vn"), Rule::Host);
        assert_eq!(item.notes, "mine\n\na PIN");
        let used: Vec<_> = item.own.codes.iter().map(|one| one.used).collect();
        assert_eq!(used, [None, Some(5), None]);
        let hidden = |item: &Item| -> Vec<_> {
            let all = item.own.hidden.iter();
            all.map(|one| (one.name.clone(), one.value.as_str().to_owned()))
                .collect()
        };
        assert_eq!(hidden(&item), [("Old password".into(), "old".into())]);

        // What agents read does not grow by the notes of another item.
        let mut item = kept;
        merge(&mut item, &[&other], true, called);
        assert_eq!(item.notes, "mine");
        assert!(hidden(&item).contains(&("Old notes".into(), "a PIN".into())));
    }
}
