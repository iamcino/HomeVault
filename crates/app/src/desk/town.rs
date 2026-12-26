//! The town: where the houses stand, and what is seen of a login from the
//! street.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use vault_core::{own::Street, strength::Strength};
use vault_town::{
    plan::{self, Place as Spot, Plan, Tree},
    House,
};

use super::*;

/// What was used in these seconds has its lights on: a week.
const LATELY: u64 = 7 * 86_400;

/// What was used on this computer, for the lights and the height of the
/// houses. It stays here, and only the open vault can read it.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Uses(BTreeMap<Uuid, Used>);

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Used {
    times: u32,
    last: u64,
}

impl Uses {
    const FILE: &str = "uses";

    pub fn load(home: &Home, vault: &Vault) -> Self {
        let sealed = std::fs::read(home.path(Self::FILE)).unwrap_or_default();
        let plain = vault.unseal(Self::FILE, &sealed);
        let uses = plain.map(|plain| serde_json::from_slice(&plain).unwrap_or_default());
        uses.unwrap_or_default()
    }

    /// Losing this only turns off a light, so trouble is not worth a word.
    pub fn note(&mut self, home: &Home, vault: &Vault, item: Uuid) {
        let used = self.0.entry(item).or_default();
        used.times = used.times.saturating_add(1);
        used.last = now();
        let plain = serde_json::to_vec(&self).unwrap_or_default();
        if let Ok(sealed) = vault.seal(Self::FILE, &plain) {
            let _ = vault_agents::home::write_private(&home.path(Self::FILE), &sealed);
        }
    }

    pub fn forget(home: &Home) {
        let _ = std::fs::remove_file(home.path(Self::FILE));
    }

    /// From 1 to 10.
    fn grown(&self, item: Uuid) -> u8 {
        let times = self.0.get(&item).map_or(0, |used| used.times);
        plan::grown(times)
    }

    /// When, or 0.
    pub fn last(&self, item: Uuid) -> u64 {
        self.0.get(&item).map_or(0, |used| used.last)
    }

    fn is_lately(&self, item: Uuid) -> bool {
        self.last(item) + LATELY > now()
    }
}

/// What the person looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Everywhere,
    /// None is where the houses stand that are on no street yet.
    Street(Option<Uuid>),
    /// Where an agent may go in.
    Agent(Uuid),
    /// Whose password was stolen somewhere.
    Leaked,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Town {
    pub width: f32,
    pub height: f32,
    /// Where the houses of each row stand.
    pub rows: Vec<f32>,
    /// Where the large tree of a season stands.
    pub square: f32,
    pub houses: Vec<HouseRow>,
    pub trees: Vec<Tree>,
    pub signs: Vec<SignRow>,
    /// Two houses with the same password are tied together. Commands of a path.
    pub threads: String,
    /// What to look at: its middle, its width and height. None is everything.
    pub focus: Option<[f32; 4]>,
    pub streets: Vec<StreetRow>,
    /// The houses with a stolen password are looked at.
    pub leaked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HouseRow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub house: House,
    /// The middle of its foot.
    pub x: f32,
    pub y: f32,
    pub row: usize,
    pub room: f32,
    /// How many agents may go in.
    pub agents: usize,
    /// Not what is looked for.
    pub away: bool,
    pub chosen: bool,
    pub logo: Option<Png>,
    pub weak: bool,
    pub leaked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignRow {
    pub name: Text,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StreetRow {
    /// Empty for the houses that are on none.
    pub id: String,
    pub name: Text,
    pub count: usize,
    pub on: bool,
}

struct Block<'a> {
    street: Option<&'a Street>,
    list: Vec<&'a Entry>,
}

fn nowhere() -> Text {
    text("Chưa xếp phố", "No street yet")
}

fn seed(id: Uuid) -> u32 {
    // The id is random and says nothing about the item.
    id.as_u128() as u32
}

impl Open {
    pub(super) fn street_of(&self, entry: &Entry) -> Option<&Street> {
        let street = entry.item.own.street?;
        self.streets.iter().find(|one| one.id == street)
    }

    pub(super) fn is_at(&self, entry: &Entry) -> bool {
        match self.place {
            Place::Everywhere => true,
            Place::Street(street) => self.street_of(entry).map(|one| one.id) == street,
            Place::Agent(agent) => self.given(entry.id, agent).is_some(),
            Place::Leaked => self.leaks.times(entry).is_some(),
        }
    }

    pub(super) fn is_weak(entry: &Entry) -> bool {
        Field::Password
            .of(&entry.item)
            .is_some_and(|password| Strength::of(password) == Strength::Weak)
    }

    /// The other items with the same password.
    pub(super) fn twins(&self, entry: &Entry) -> Vec<&Entry> {
        let Some(password) = Field::Password.of(&entry.item) else {
            return Vec::new();
        };
        let same =
            |one: &&Entry| one.id != entry.id && Field::Password.of(&one.item) == Some(password);
        self.entries.iter().filter(same).collect()
    }

    pub(super) fn town(&self) -> Town {
        let blocks = self.blocks();
        let houses = |block: &Block| {
            let list = block.list.iter();
            list.map(|entry| self.house(entry, block.street)).collect()
        };
        let houses: Vec<Vec<_>> = blocks.iter().map(houses).collect();
        let plan = Plan::new(&houses);
        let found: Vec<_> = self.found().into_iter().map(|entry| entry.id).collect();
        let seeks = !self.query.trim().is_empty() || self.place != Place::Everywhere;
        let is_away = |id| seeks && !found.contains(&id);
        let spots = plan.places.iter();
        let spots: Vec<_> = spots
            .map(|spot| (spot, blocks[spot.street].list[spot.house]))
            .collect();
        let signs = blocks.iter().zip(&plan.streets).enumerate();
        let signs = signs
            .filter(|_| blocks.len() > 1)
            .map(|(at, (block, part))| SignRow {
                name: block.street.map_or_else(nowhere, called_street),
                x: part.x,
                y: plan.sign(at),
            });
        Town {
            width: plan.width,
            height: plan.height,
            rows: plan.rows.clone(),
            square: plan.square,
            streets: self.street_rows(),
            leaked: self.place == Place::Leaked,
            signs: signs.collect(),
            threads: self.threads(&spots, &is_away),
            focus: self.focus(&plan, &blocks, &spots, &is_away),
            houses: spots
                .iter()
                .map(|(spot, entry)| self.house_row(spot, entry, is_away(entry.id)))
                .collect(),
            trees: plan.trees,
        }
    }

    fn house_row(&self, spot: &Spot, entry: &Entry, away: bool) -> HouseRow {
        let shares = self.shares.iter().filter(|share| share.item == entry.id);
        HouseRow {
            id: entry.id.to_string(),
            name: plain(&entry.item.name),
            about: plain(about(&entry.item)),
            house: spot.looks,
            x: spot.x,
            y: spot.y,
            row: spot.row,
            room: spot.room,
            agents: shares.count(),
            away,
            chosen: self.chosen == Some(entry.id),
            logo: self.logo(entry),
            weak: Self::is_weak(entry),
            leaked: self.leaks.times(entry).is_some(),
        }
    }

    fn house(&self, entry: &Entry, street: Option<&Street>) -> House {
        let seed = seed(entry.id);
        House {
            style: street.map_or_else(|| plan::style_alone(seed), |street| street.style),
            seed,
            grown: self.uses.grown(entry.id),
            lit: self.uses.is_lately(entry.id),
            ajar: Self::is_weak(entry) || self.leaks.times(entry).is_some(),
        }
    }

    fn street_rows(&self) -> Vec<StreetRow> {
        let count = |street: Option<Uuid>| {
            let at = |entry: &&Entry| self.street_of(entry).map(|one| one.id) == street;
            self.entries.iter().filter(at).count()
        };
        let mut rows: Vec<_> = self
            .streets
            .iter()
            .map(|street| StreetRow {
                id: street.id.to_string(),
                name: called_street(street),
                count: count(Some(street.id)),
                on: self.place == Place::Street(Some(street.id)),
            })
            .collect();
        let left = count(None);
        if left > 0 && !rows.is_empty() {
            rows.push(StreetRow {
                id: String::new(),
                name: nowhere(),
                count: left,
                on: self.place == Place::Street(None),
            });
        }
        rows
    }

    fn blocks(&self) -> Vec<Block<'_>> {
        let mut blocks: Vec<Block> = Vec::new();
        for street in self.streets.iter().map(Some).chain([None]) {
            let lives = |entry: &&Entry| self.street_of(entry) == street;
            let list: Vec<_> = self.entries.iter().filter(lives).collect();
            if street.is_some() || !list.is_empty() || blocks.is_empty() {
                blocks.push(Block { street, list });
            }
        }
        blocks
    }

    /// Between houses with the same password.
    fn threads(&self, spots: &[(&Spot, &Entry)], is_away: &dyn Fn(Uuid) -> bool) -> String {
        let mut same: HashMap<&str, Vec<Uuid>> = HashMap::new();
        for entry in &self.entries {
            if let Some(password) = Field::Password.of(&entry.item) {
                same.entry(password).or_default().push(entry.id);
            }
        }
        let pairs = same.values().flat_map(|all| all.windows(2));
        let mut pairs: Vec<_> = pairs.map(|pair| (pair[0], pair[1])).collect();
        pairs.sort();
        // Not between two that nobody looks for.
        pairs.retain(|(one, other)| !is_away(*one) || !is_away(*other));
        let spot_of = |id: Uuid| {
            let spot = spots.iter().find(|(_, entry)| entry.id == id);
            spot.map(|(spot, _)| *spot)
        };
        let mut path = String::new();
        for (one, other) in pairs {
            if let (Some(one), Some(other)) = (spot_of(one), spot_of(other)) {
                plan::thread(&mut path, one, other);
            }
        }
        path
    }

    /// The street that was chosen, or what the search found.
    fn focus(
        &self,
        plan: &Plan,
        blocks: &[Block],
        spots: &[(&Spot, &Entry)],
        is_away: &dyn Fn(Uuid) -> bool,
    ) -> Option<[f32; 4]> {
        if !self.query.trim().is_empty() {
            let here = spots.iter().filter(|(_, entry)| !is_away(entry.id));
            return plan::around(here.map(|(spot, _)| *spot));
        }
        let Place::Street(street) = self.place else {
            return None;
        };
        plan.street(
            blocks
                .iter()
                .position(|block| block.street.map(|one| one.id) == street)?,
        )
    }
}

fn called_street(street: &Street) -> Text {
    let name = plain(&street.name);
    Text(name.clone(), name)
}
