//! What an item is about, for the picture that stands for it where it has no
//! logo.

use serde::Serialize;
use vault_core::item::{Item, Kind};

/// What an item is about, as far as its name tells. It only chooses a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Its first letter stands for it.
    #[default]
    Letter,
    Card,
    Note,
    Mail,
    Calendar,
    Code,
    Server,
    Wifi,
    Bank,
    Wallet,
    Safety,
    Book,
    Shop,
    Travel,
    Camera,
    Media,
    Power,
}

const WORDS: [(Sort, &str); 14] = [
    (Sort::Wifi, "wifi wi-fi router modem"),
    (
        Sort::Mail,
        "mail email gmail outlook hotmail protonmail thu",
    ),
    (Sort::Calendar, "calendar lich"),
    (Sort::Code, "code git github gitlab bitbucket codeberg"),
    (Sort::Server, "server nas vps ssh synology portainer"),
    (Sort::Bank, "bank banking"),
    (Sort::Wallet, "wallet paypal momo zalopay wise revolut"),
    (Sort::Safety, "insurance"),
    (Sort::Book, "book books kindle library sach"),
    (Sort::Shop, "shop store shopee lazada tiki amazon ebay"),
    (Sort::Travel, "train flight airline airlines booking airbnb"),
    (Sort::Camera, "camera cam cctv"),
    (Sort::Media, "netflix youtube spotify music video phim nhac"),
    (Sort::Power, "electricity evn"),
];
const PHRASES: [(Sort, &str); 7] = [
    (Sort::Server, "may chu"),
    (Sort::Bank, "ngan hang"),
    (Sort::Wallet, "vi dien tu"),
    (Sort::Safety, "bao hiem"),
    (Sort::Shop, "di cho"),
    (Sort::Travel, "ve tau"),
    (Sort::Power, "dien luc"),
];

pub fn sort(item: &Item) -> Sort {
    match item.kind {
        Kind::Login(_) => sort_of(&item.name),
        Kind::Card(_) => Sort::Card,
        _ => Sort::Note,
    }
}

fn sort_of(name: &str) -> Sort {
    let name = fold(name);
    let mut words = name.split(|one: char| !one.is_alphanumeric() && one != '-');
    let is_word = words.find_map(|word| {
        let known = |(_, all): &&(Sort, &str)| all.split(' ').any(|one| one == word);
        // Banks are often called so: Techcombank, VPBank.
        let bank = (word.len() > 4 && word.ends_with("bank")).then_some(Sort::Bank);
        bank.or(WORDS.iter().find(known).map(|(sort, _)| *sort))
    });
    let phrase = || PHRASES.iter().find(|(_, one)| name.contains(one));
    is_word
        .or_else(|| phrase().map(|(sort, _)| *sort))
        .unwrap_or_default()
}

const TONES: [u32; 8] = [
    0x2f6fd6, 0xc43d3d, 0x5a63c8, 0xa04ac0, 0x1c7a4d, 0x9a5a14, 0x1d7480, 0xb83280,
];

impl Sort {
    /// The colour of its tile. White can be read on all of them.
    pub fn tone(self, id: &str) -> u32 {
        match self {
            // The id is random and says nothing about the item.
            Sort::Letter => {
                let sum = id
                    .bytes()
                    .fold(7_u32, |sum, one| sum.wrapping_mul(31) + u32::from(one));
                TONES[(sum % 8) as usize]
            }
            Sort::Mail | Sort::Wifi => 0x2f6fd6,
            Sort::Calendar | Sort::Media => 0xc43d3d,
            Sort::Code | Sort::Camera => 0x3b3b46,
            Sort::Server => 0x1d7480,
            Sort::Bank | Sort::Shop => 0x1c7a4d,
            Sort::Wallet => 0xb83280,
            Sort::Card => 0x38496e,
            Sort::Safety => 0x1f6fd0,
            Sort::Note | Sort::Book | Sort::Power => 0x9a5a14,
            Sort::Travel => 0xb34a24,
        }
    }
}

/// Without capitals and accents, so that "ngan hang" finds "Ngân hàng".
pub fn fold(text: &str) -> String {
    const PLAIN: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('d', "đ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
    ];
    // Some systems write an accent as a letter of its own.
    let letters = text.chars().flat_map(char::to_lowercase);
    let letters = letters.filter(|letter| !('\u{300}'..='\u{36f}').contains(letter));
    let plain = |letter| PLAIN.iter().find(|(_, all)| all.contains(letter));
    letters
        .map(|letter| plain(letter).map_or(letter, |(plain, _)| *plain))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_what_it_is() {
        assert_eq!(sort_of("Ngân hàng"), Sort::Bank);
        assert_eq!(sort_of("Techcombank"), Sort::Bank);
        assert_eq!(sort_of("Wi-Fi ở nhà"), Sort::Wifi);
        assert_eq!(sort_of("GitHub (work)"), Sort::Code);
        // Only whole words count.
        assert_eq!(sort_of("Facebook"), Sort::Letter);
        assert_eq!(sort_of("Mailchimp"), Sort::Letter);
        assert_eq!(sort_of(""), Sort::Letter);
    }
}
