//! One item that was changed on two devices at the same time.

use serde_json::{Map, Value};

use crate::{item::Item, Error, Result};

impl Item {
    /// What both changed since `base`. Where both changed the same thing, it is
    /// as this device has it.
    pub fn merged(base: &Self, mine: &Self, theirs: &Self) -> Result<Self> {
        let (base, mine, theirs) = (written(base)?, written(mine)?, written(theirs)?);
        let all = both(Some(&base), Some(&mine), Some(&theirs)).ok_or(Error::Format)?;
        let mut item: Self = serde_json::from_value(all).map_err(|_| Error::Format)?;
        item.own.old.sort_by_key(|one| std::cmp::Reverse(one.until));
        Ok(item)
    }
}

fn written(item: &Item) -> Result<Value> {
    let mut all = serde_json::to_value(item).map_err(|_| Error::Format)?;
    // Left out when it is empty, which would look as if someone took it away.
    all["own"] = serde_json::to_value(&item.own).map_err(|_| Error::Format)?;
    Ok(all)
}

/// `None` is what is not there.
fn both(base: Option<&Value>, mine: Option<&Value>, theirs: Option<&Value>) -> Option<Value> {
    if mine == base {
        return theirs.cloned();
    }
    if theirs == base {
        return mine.cloned();
    }
    match (base, mine, theirs) {
        (_, Some(Value::Object(mine)), Some(Value::Object(theirs))) => {
            let nothing = Map::new();
            let base = base.and_then(Value::as_object).unwrap_or(&nothing);
            let mut keys: Vec<_> = mine.keys().collect();
            keys.extend(theirs.keys().filter(|key| !mine.contains_key(*key)));
            let one = |key: &String| {
                let value = both(base.get(key), mine.get(key), theirs.get(key))?;
                Some((key.clone(), value))
            };
            Some(Value::Object(keys.into_iter().filter_map(one).collect()))
        }
        // An empty list is not written down.
        (_, Some(Value::Array(_)), Some(Value::Array(_)))
        | (Some(Value::Array(_)), None, Some(Value::Array(_)))
        | (Some(Value::Array(_)), Some(Value::Array(_)), None) => {
            let list = |one: Option<&Value>| match one {
                Some(Value::Array(list)) => list.clone(),
                _ => Vec::new(),
            };
            let all = lists(&list(base), list(mine), list(theirs));
            Some(Value::Array(all))
        }
        _ => mine.cloned(),
    }
}

/// What one of them took away is gone, and what one of them added is there.
fn lists(base: &[Value], mine: Vec<Value>, theirs: Vec<Value>) -> Vec<Value> {
    let stays = |one: &Value| !base.contains(one) || theirs.contains(one);
    let mut all: Vec<_> = mine.iter().filter(|one| stays(one)).cloned().collect();
    for one in theirs {
        let known =
            |other: &Value| *other == one || name(other).is_some_and(|it| Some(it) == name(&one));
        if !base.contains(&one) && !all.iter().any(known) {
            all.push(one);
        }
    }
    all
}

/// What tells that two are the same thing, one of them changed.
fn name(one: &Value) -> Option<&Value> {
    ["id", "code", "password"]
        .into_iter()
        .find_map(|key| one.get(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        item::{Kind, Login},
        own::{Hidden, Recovery},
    };

    fn login() -> Item {
        let mut item = Item {
            name: "GitHub".into(),
            kind: Kind::Login(Login {
                username: "cino".into(),
                password: "one".to_owned().into(),
                ..Login::default()
            }),
            urls: vec!["https://github.com".into()],
            ..Item::default()
        };
        item.own.codes = ["aaaa", "bbbb", "cccc"].map(Recovery::new).into();
        item
    }

    fn login_of(item: &mut Item) -> &mut Login {
        match &mut item.kind {
            Kind::Login(login) => login,
            _ => unreachable!(),
        }
    }

    #[test]
    fn changes_of_two_devices_come_together() {
        let base = login();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mine.notes = "of the office".into();
        login_of(&mut mine).password = "two".to_owned().into();
        mine.own.codes[0].used = Some(7);
        mine.urls.push("https://gist.github.com".into());
        theirs.name = "GitHub, work".into();
        login_of(&mut theirs).totp = "JBSWY3DPEHPK3PXP".to_owned().into();
        theirs.own.codes[2].used = Some(9);
        theirs.own.hidden.push(Hidden {
            name: "PIN".into(),
            value: "4829".to_owned().into(),
        });
        theirs.urls[0] = "https://github.com/login".into();
        theirs.other.insert("colour".into(), "red".into());

        let mut all = Item::merged(&base, &mine, &theirs).unwrap();
        assert_eq!(
            (all.name.as_str(), all.notes.as_str()),
            ("GitHub, work", "of the office")
        );
        assert_eq!(
            all.urls,
            ["https://gist.github.com", "https://github.com/login"]
        );
        assert_eq!((all.own.codes.len(), all.own.left()), (3, 1));
        assert_eq!(all.own.hidden.len(), 1);
        assert_eq!(all.other["colour"], "red");
        let login = login_of(&mut all);
        assert_eq!(login.password.as_str(), "two");
        assert_eq!(login.totp.as_str(), "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn the_same_change_twice_is_one() {
        let base = login();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        login_of(&mut mine).username = "me".into();
        login_of(&mut theirs).username = "them".into();
        mine.own.codes[1].used = Some(7);
        theirs.own.codes[1].used = Some(8);
        let mut all = Item::merged(&base, &mine, &theirs).unwrap();
        assert_eq!(login_of(&mut all).username, "me");
        assert_eq!((all.own.codes.len(), all.own.left()), (3, 2));
    }

    #[test]
    fn what_one_device_took_away_is_gone() {
        let base = login();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mine.own.codes.clear();
        theirs.own.codes.push(Recovery::new("dddd"));
        theirs.urls.clear();
        mine.notes = "x".into();
        let all = Item::merged(&base, &mine, &theirs).unwrap();
        let codes: Vec<_> = all.own.codes.iter().map(|one| one.code.as_str()).collect();
        assert_eq!(codes, ["dddd"]);
        assert!(all.urls.is_empty());
    }
}
