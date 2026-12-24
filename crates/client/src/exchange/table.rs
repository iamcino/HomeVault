//! Tables, as browsers and most password managers write them. The columns are
//! known by their names, so one reader does for all of them.

use super::*;
use vault_core::item::Card;

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Name,
    Folder,
    Url,
    Username,
    Email,
    Password,
    Totp,
    Notes,
    /// Lines of names and values.
    Fields,
    Holder,
    Number,
    Expiry,
    Code,
    /// About the row, and nothing that people wrote.
    Nothing,
    Other,
}

fn column(name: &str) -> Column {
    let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    match name.to_lowercase().as_str() {
        "name" | "title" | "account" | "itemname" => Column::Name,
        "folder" | "group" | "grouping" | "category" | "tags" => Column::Folder,
        "url" | "urls" | "uri" | "loginuri" | "website" => Column::Url,
        "username" | "login" | "loginname" | "loginusername" => Column::Username,
        "email" => Column::Email,
        "password" | "loginpassword" => Column::Password,
        "totp" | "otp" | "otpauth" | "otpurl" | "logintotp" | "onetimepassword" => Column::Totp,
        "note" | "notes" | "comments" | "extra" => Column::Notes,
        "fields" => Column::Fields,
        "cardholdername" => Column::Holder,
        "cardnumber" => Column::Number,
        "expirydate" => Column::Expiry,
        "cvc" => Column::Code,
        "favorite"
        | "fav"
        | "archived"
        | "type"
        | "reprompt"
        | "icon"
        | "vault"
        | "guid"
        | "httprealm"
        | "formactionorigin"
        | "timecreated"
        | "timelastused"
        | "timepasswordchanged"
        | "created"
        | "createtime"
        | "modifytime"
        | "lastmodified" => Column::Nothing,
        _ => Column::Other,
    }
}

pub fn read(text: &str) -> Result<Found> {
    let first = text.lines().next().unwrap_or_default();
    let count = |mark: u8| first.bytes().filter(|byte| *byte == mark).count();
    let between = b",;\t"
        .iter()
        .copied()
        .rev()
        .max_by_key(|mark| count(*mark));
    let mut table = csv::ReaderBuilder::new()
        .delimiter(between.unwrap_or(b','))
        .flexible(true)
        .from_reader(text.as_bytes());
    let names = table.headers().map_err(|_| unknown())?.clone();
    let columns: Vec<_> = names.iter().map(column).collect();
    let has = |one: Column| columns.contains(&one);
    if !has(Column::Password) || !(has(Column::Name) || has(Column::Url)) {
        return Err(unknown());
    }
    let mut found = Found::default();
    for row in table.records() {
        let row = row.map_err(|_| unknown())?;
        let mut parts = Parts::default();
        let (mut card, mut expiry, mut email) = (Card::default(), "", "");
        for ((value, column), name) in row.iter().zip(&columns).zip(&names) {
            let is_new = |old: &str| old.is_empty() && !value.is_empty();
            match column {
                Column::Name if is_new(&parts.name) => parts.name = value.into(),
                Column::Folder if is_new(&parts.folder) => parts.folder = value.into(),
                Column::Url => parts.urls.extend(addresses(value)),
                Column::Username if is_new(&parts.username) => parts.username = value.into(),
                Column::Email => email = value,
                Column::Password if is_new(&parts.password) => parts.password = value.into(),
                Column::Totp if is_new(&parts.totp) => parts.totp = value.into(),
                Column::Notes if is_new(&parts.notes) => parts.notes = value.into(),
                Column::Fields => parts.others.extend(value.lines().map(|line| {
                    let (name, value) = line.split_once(": ").unwrap_or(("", line));
                    (name.into(), value.into())
                })),
                Column::Holder => card.holder = value.into(),
                Column::Number => card.number = value.to_owned().into(),
                Column::Expiry => expiry = value,
                Column::Code => card.code = value.to_owned().into(),
                Column::Nothing => {}
                _ => parts.others.push((name.into(), value.into())),
            }
        }
        if parts.username.is_empty() {
            parts.username = email.into();
        } else if email != parts.username {
            parts.others.push(("Email".into(), email.into()));
        }
        // LastPass says this of a note, and Firefox keeps its own login so.
        parts.urls.retain(|url| url != "http://sn");
        if parts.urls.iter().any(|url| url.starts_with("chrome://")) {
            continue;
        }
        // Everything that KeePass has is in one group, and 1Password has a
        // list of words.
        let folder = parts.folder.trim_start_matches('/');
        let folder = match folder.split_once('/') {
            Some(("Root", rest)) => rest,
            None if folder == "Root" => "",
            _ => folder.split(';').next().unwrap_or_default(),
        };
        parts.folder = folder.into();
        let is_card = !card.number.as_str().is_empty();
        if is_card {
            let (month, year) = expiry.split_once(['/', '-']).unwrap_or((expiry, ""));
            card.expiry_month = month.trim().into();
            card.expiry_year = year.trim().into();
        }
        found
            .items
            .extend(parts.finish(is_card.then_some(Kind::Card(card))));
    }
    match found.items.is_empty() {
        true => Err(unknown()),
        false => Ok(found),
    }
}

/// Some apps put several into one cell. A comma alone may be part of one.
fn addresses(cell: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for part in cell.split([',', '\n']) {
        let starts = part.contains("://") || all.is_empty();
        match all.last_mut().filter(|_| !starts) {
            Some(last) => *last = format!("{last},{part}"),
            None => all.push(part.trim().into()),
        }
    }
    all
}

pub fn write(entries: &[Entry], streets: &[Street]) -> Result<(Zeroizing<Vec<u8>>, usize)> {
    let failed = |_| Error::Invalid("the file cannot be made".into());
    let mut table = csv::Writer::from_writer(Vec::new());
    let head = [
        "name", "url", "username", "password", "note", "totp", "folder",
    ];
    table.write_record(head).map_err(failed)?;
    let mut left = 0;
    for Entry { item, .. } in entries {
        let of = |field: Field| field.of(item).unwrap_or_default();
        if matches!(item.kind, Kind::Card(_)) {
            left += 1;
            continue;
        }
        let row = [
            item.name.as_str(),
            of(Field::Url),
            of(Field::Username),
            of(Field::Password),
            of(Field::Notes),
            of(Field::Totp),
            folder(item, streets).map_or("", |street| street.name.as_str()),
        ];
        table.write_record(row).map_err(failed)?;
    }
    let file = table.into_inner().map_err(|_| unknown())?;
    Ok((Zeroizing::new(file), left))
}
