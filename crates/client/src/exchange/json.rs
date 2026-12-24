//! The open export of Bitwarden, which other apps write and read too.

use serde_json::{json, Map, Value};

use super::*;
use vault_core::item::{Card, Rule};

fn text(of: &Value, name: &str) -> String {
    match &of[name] {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(yes) => yes.to_string(),
        _ => String::new(),
    }
}

fn list<'a>(of: &'a Value, name: &str) -> &'a [Value] {
    of[name].as_array().map_or(&[], Vec::as_slice)
}

pub fn read(file: &str) -> Result<Found> {
    let file: Value = serde_json::from_str(file).map_err(|_| unknown())?;
    if file["encrypted"] == true {
        return Err(Error::Invalid(
            "this file is encrypted: export it again as JSON without encryption".into(),
        ));
    }
    if !file["items"].is_array() {
        return Err(unknown());
    }
    // An organisation has collections where a person has folders.
    let folders = list(&file, "folders")
        .iter()
        .chain(list(&file, "collections"));
    let folders: BTreeMap<_, _> = folders
        .map(|one| (text(one, "id"), text(one, "name")))
        .collect();
    let mut found = Found::default();
    for one in list(&file, "items") {
        let login = &one["login"];
        let collection = one["collectionIds"][0].as_str().map(str::to_owned);
        let folder = Some(text(one, "folderId"))
            .filter(|id| !id.is_empty())
            .or(collection);
        let mut parts = Parts {
            name: text(one, "name"),
            folder: folder
                .and_then(|id| folders.get(&id).cloned())
                .unwrap_or_default(),
            urls: list(login, "uris")
                .iter()
                .map(|uri| text(uri, "uri"))
                .collect(),
            username: text(login, "username"),
            password: text(login, "password"),
            totp: text(login, "totp"),
            notes: text(one, "notes"),
            others: Vec::new(),
        };
        let fields = list(one, "fields").iter();
        parts.others = fields
            .map(|field| (text(field, "name"), text(field, "value")))
            .collect();
        // Kinds that there are no items for: every value is kept.
        for other in ["identity", "sshKey"] {
            let values = one[other].as_object().into_iter().flatten();
            let values = values.map(|(name, _)| (name.clone(), text(&one[other], name)));
            parts.others.extend(values);
        }
        let card = one["card"].is_object().then(|| {
            let card = &one["card"];
            parts.others.push(("brand".into(), text(card, "brand")));
            Kind::Card(Card {
                holder: text(card, "cardholderName"),
                number: text(card, "number").into(),
                expiry_month: text(card, "expMonth"),
                expiry_year: text(card, "expYear"),
                code: text(card, "code").into(),
            })
        });
        found.passkeys += list(login, "fido2Credentials").len();
        let Some(mut moved) = parts.finish(card) else {
            continue;
        };
        for uri in list(login, "uris") {
            let rule = match uri["match"].as_u64() {
                Some(1) => Rule::Host,
                Some(2) => Rule::Path,
                Some(3) => Rule::Exact,
                // A pattern, which is not known here, must not fit too much.
                Some(4 | 5) => Rule::Never,
                _ => continue,
            };
            let url = text(uri, "uri").trim().to_owned();
            if moved.item.urls.contains(&url) {
                moved.item.rules.insert(url, rule);
            }
        }
        found.items.push(moved);
    }
    match found.items.is_empty() {
        true => Err(unknown()),
        false => Ok(found),
    }
}

pub fn write(entries: &[Entry], streets: &[Street]) -> Result<(Zeroizing<Vec<u8>>, usize)> {
    let or_null = |text: &str| match text.is_empty() {
        true => Value::Null,
        false => text.into(),
    };
    let items = entries.iter().map(|Entry { id, item, .. }| {
        let mut one = Map::new();
        one.insert("id".into(), id.to_string().into());
        one.insert("name".into(), item.name.as_str().into());
        one.insert("notes".into(), or_null(&item.notes));
        one.insert("favorite".into(), false.into());
        one.insert("reprompt".into(), 0.into());
        let street = folder(item, streets).map(|street| street.id.to_string());
        one.insert("folderId".into(), street.map_or(Value::Null, Value::from));
        let hidden = item.own.hidden.iter();
        let mut fields: Vec<_> = hidden
            .map(|one| json!({ "name": one.name, "value": one.value.as_str(), "type": 1 }))
            .collect();
        if !item.own.codes.is_empty() {
            fields.push(json!({ "name": CODES, "value": codes(&item.own), "type": 1 }));
        }
        one.insert("fields".into(), fields.into());
        match &item.kind {
            Kind::Login(login) => {
                let uris = item.urls.iter().map(|url| {
                    let rule = match item.rule(url) {
                        Rule::Site => Value::Null,
                        Rule::Host => 1.into(),
                        Rule::Path => 2.into(),
                        Rule::Exact => 3.into(),
                        Rule::Never => 5.into(),
                    };
                    json!({ "match": rule, "uri": url })
                });
                one.insert("type".into(), 1.into());
                one.insert(
                    "login".into(),
                    json!({
                        "uris": uris.collect::<Vec<_>>(),
                        "username": or_null(&login.username),
                        "password": or_null(login.password.as_str()),
                        "totp": or_null(login.totp.as_str()),
                    }),
                );
            }
            Kind::Card(card) => {
                one.insert("type".into(), 3.into());
                one.insert(
                    "card".into(),
                    json!({
                        "cardholderName": card.holder,
                        "brand": null,
                        "number": card.number.as_str(),
                        "expMonth": card.expiry_month,
                        "expYear": card.expiry_year,
                        "code": card.code.as_str(),
                    }),
                );
            }
            _ => {
                one.insert("type".into(), 2.into());
                one.insert("secureNote".into(), json!({ "type": 0 }));
            }
        }
        Value::Object(one)
    });
    let folders = streets
        .iter()
        .map(|one| json!({ "id": one.id.to_string(), "name": one.name }));
    let file = json!({
        "encrypted": false,
        "folders": folders.collect::<Vec<_>>(),
        "items": items.collect::<Vec<_>>(),
    });
    let file = serde_json::to_vec_pretty(&file).map_err(|_| unknown())?;
    let file = Zeroizing::new(file);
    Ok((file, 0))
}
