//! The items in groups, as Classic shows them: what each one is, and the way of
//! the arrow keys through them. A group is a street of the town.

use super::*;

/// The look without a material. The materials count from 0 to 6.
pub const CLASSIC: i32 = 9;

/// What an item is about, as far as its name tells. It only chooses a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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

pub(super) fn sort(item: &Item) -> Sort {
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

impl Open {
    /// The place of its group: as the streets are, and at the end without one.
    pub(super) fn group_of(&self, entry: &Entry) -> usize {
        let street = self.street_of(entry).map(|one| one.id);
        let at = self.streets.iter().position(|one| Some(one.id) == street);
        at.unwrap_or(self.streets.len())
    }

    /// One line up or down, where each group fills lines of so many.
    pub(super) fn leap(&mut self, down: bool, columns: usize) {
        let found = self.found();
        let mut groups: Vec<Vec<Uuid>> = Vec::new();
        let mut last = None;
        for entry in found {
            let group = self.group_of(entry);
            if last != Some(group) {
                groups.push(Vec::new());
                last = Some(group);
            }
            groups.last_mut().expect("just made").push(entry.id);
        }
        let columns = columns.max(1);
        let lines = groups.iter().flat_map(|group| group.chunks(columns));
        let lines: Vec<_> = lines.collect();
        let here = lines.iter().enumerate().find_map(|(line, all)| {
            let at = all.iter().position(|id| Some(*id) == self.chosen)?;
            Some((line, at))
        });
        let next = match here {
            None => lines.first().and_then(|line| line.first()),
            Some((line, at)) => {
                let line = line.saturating_add_signed(if down { 1 } else { -1 });
                let line = lines[line.min(lines.len() - 1)];
                line.get(at).or(line.last())
            }
        };
        self.chosen = next.copied();
        self.revealed.clear();
    }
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
