use vault_core::{item::Rule, keys::ItemKey, own::Recovery};

use super::*;

const TOTP: &str = "JBSWY3DPEHPK3PXP";

fn entry(moved: Moved) -> Entry {
    Entry::new(moved.item, ItemKey::generate().unwrap())
}

fn login(item: &Item) -> (&str, &str, &str) {
    let of = |field: Field| field.of(item).unwrap_or_default();
    (of(Field::Username), of(Field::Password), of(Field::Totp))
}

/// The first line of each is what the app writes.
#[test]
fn reads_the_tables_of_many_apps() {
    let tables = [
        ("Chrome", "name,url,username,password,note\nGitHub,https://github.com/login,cino,\"a,\"\"b\",mine\n"),
        ("Firefox", "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\n\"https://www.github.com\",\"cino\",\"a,\"\"b\",,\"https://github.com\",\"{1}\",\"1\",\"2\",\"3\"\n\"chrome://FirefoxAccounts\",\"x\",\"y\",,,\"{2}\",\"1\",\"2\",\"3\"\n"),
        ("Safari", "Title,URL,Username,Password,Notes,OTPAuth\nGitHub,https://github.com/,cino,\"a,\"\"b\",,\n"),
        ("Bitwarden", "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\nWork,,login,GitHub,,PIN: 12,0,\"https://github.com,https://gist.github.com\",cino,\"a,\"\"b\",\n"),
        ("LastPass", "url,username,password,totp,extra,name,grouping,fav\nhttps://github.com,cino,\"a,\"\"b\",,,GitHub,Work,0\nhttp://sn,,,,the note,A note,,0\n"),
        ("KeePassXC", "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\"\n\"Root/Work\",\"GitHub\",\"cino\",\"a,\"\"b\",\"https://github.com\",\"\",\"\",\"0\",\"2026-01-01T00:00:00Z\",\"2026-01-01T00:00:00Z\"\n"),
        ("KeePass", "\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\n\"GitHub\",\"cino\",\"a,\"\"b\",\"https://github.com\",\"\"\n"),
        ("1Password", "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nGitHub,https://github.com,cino,\"a,\"\"b\",,false,false,Work;Code,\n"),
        ("Proton Pass", "type,name,url,email,username,password,note,totp,createTime,modifyTime,vault\nlogin,GitHub,https://github.com,cino,,\"a,\"\"b\",,,1,2,Personal\n"),
        ("Dashlane", "username;username2;username3;title;password;note;url;category;otpUrl\ncino;;;GitHub;\"a,\"\"b\";;https://github.com;Work;\n"),
    ];
    for (app, table) in tables {
        let found = read(table.as_bytes()).unwrap();
        let first = &found.items[0];
        assert_eq!(login(&first.item), ("cino", "a,\"b", ""), "{app}");
        assert!(
            first.item.name.eq_ignore_ascii_case("github") || first.item.name == "github.com",
            "{app}"
        );
        assert!(first.item.urls[0].contains("github.com"), "{app}");
        let has_folder = [
            "Bitwarden",
            "LastPass",
            "KeePassXC",
            "1Password",
            "Dashlane",
        ];
        assert_eq!(
            first.folder,
            if has_folder.contains(&app) {
                "Work"
            } else {
                ""
            },
            "{app}"
        );
        assert_eq!(
            found.items.len(),
            if app == "LastPass" { 2 } else { 1 },
            "{app}"
        );
        match app {
            "Bitwarden" => {
                assert_eq!(first.item.urls.len(), 2);
                assert_eq!(first.item.own.hidden[0].name, "PIN");
            }
            "LastPass" => assert!(found.items[1].item.kind == Kind::Note),
            _ => assert!(first.item.own.is_empty(), "{app}"),
        }
    }
}

#[test]
fn nothing_that_people_wrote_is_lost() {
    let table = format!(
        "title,username,password,otp,Door,email\nA,cino,x,{TOTP},482913,c@example.com\nB,,y,steam://abc,,b@example.com\n,,,,,\n"
    );
    let found = read(table.as_bytes()).unwrap();
    assert_eq!(found.items.len(), 2);
    let hidden = |at: usize| -> Vec<_> {
        let hidden = found.items[at].item.own.hidden.iter();
        hidden
            .map(|one| (one.name.as_str(), one.value.as_str()))
            .collect()
    };
    assert_eq!(login(&found.items[0].item), ("cino", "x", TOTP));
    assert_eq!(hidden(0), [("Door", "482913"), ("Email", "c@example.com")]);
    assert_eq!(login(&found.items[1].item), ("b@example.com", "y", ""));
    assert_eq!(hidden(1), [("TOTP", "steam://abc")]);

    let card = "name,url,username,password,note,cardholdername,cardnumber,cvc,expirydate\nVisa,,,,,CINO,4111,123,09/2030\n";
    let found = read(card.as_bytes()).unwrap();
    let of = |field: Field| field.of(&found.items[0].item);
    assert_eq!(of(Field::Number), Some("4111"));
    assert_eq!(of(Field::ExpiryYear), Some("2030"));
}

#[test]
fn says_what_it_cannot_read() {
    for bad in [
        "",
        "hello",
        "a,b\n1,2",
        "{}",
        "{\"items\":[]}",
        "name,url,username,password\n",
    ] {
        assert!(read(bad.as_bytes()).is_err(), "{bad}");
    }
    assert!(read(&[0, 159, 146, 150]).is_err());
    let closed = read(br#"{"encrypted":true,"items":[]}"#).err().unwrap();
    assert!(closed.to_string().contains("encrypted"));
}

#[test]
fn what_goes_out_comes_back() {
    let street = Street {
        id: Uuid::from_u128(5),
        name: "Work".into(),
        style: 0,
    };
    let mut item = Item {
        name: "GitHub".into(),
        kind: Kind::Login(Login {
            username: "cino".into(),
            password: " p\"w,\n".to_owned().into(),
            totp: TOTP.to_owned().into(),
            passkeys: Vec::new(),
        }),
        urls: vec!["https://github.com".into(), "https://a.example/x,y".into()],
        notes: "two\nlines".into(),
        ..Item::default()
    };
    item.rules
        .insert("https://a.example/x,y".into(), Rule::Exact);
    item.own.street = Some(street.id);
    item.own.hidden.push(Hidden {
        name: "PIN".into(),
        value: "482913".to_owned().into(),
    });
    item.own.codes = vec![Recovery::new("aaaa-1111"), Recovery::new("bbbb-2222")];
    item.own.codes[1].used = Some(7);
    let moved = |item: &Item| Moved {
        item: item.clone(),
        folder: String::new(),
    };
    let entries = [entry(moved(&item))];

    let (file, left) = write(Format::Json, &entries, std::slice::from_ref(&street)).unwrap();
    let mut found = read(&file).unwrap();
    assert_eq!((left, found.items[0].folder.as_str()), (0, "Work"));
    let back = &found.items[0].item;
    assert!(back.kind == item.kind && back.urls == item.urls && back.rules == item.rules);
    assert_eq!(
        (&back.notes, &back.own.hidden),
        (&item.notes, &item.own.hidden)
    );
    let codes: Vec<_> = back
        .own
        .codes
        .iter()
        .map(|one| (one.code.as_str(), one.used.is_some()))
        .collect();
    assert_eq!(codes, [("aaaa-1111", false), ("bbbb-2222", true)]);
    // It is there already.
    assert_eq!((found.leave_known(&entries), found.items.len()), (1, 0));

    let (file, _) = write(Format::Csv, &entries, &[street]).unwrap();
    let found = read(&file).unwrap();
    assert_eq!(login(&found.items[0].item), ("cino", " p\"w,\n", TOTP));
    assert_eq!(
        (
            found.items[0].folder.as_str(),
            found.items[0].item.notes.as_str()
        ),
        ("Work", "two\nlines")
    );
}
