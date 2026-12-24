//! The town: where the houses stand, and what is seen of a login from the
//! street.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use vault_core::{own::Street, strength::Strength};
use vault_town::{hash, House, ROOM};

use super::*;

/// How high the town is. Its width depends on how many live there.
const HEIGHT: f32 = 640.0;
const NARROWEST: f32 = 1100.0;
/// The three rows of a street: where the houses stand, and how much larger the
/// near ones are.
const ROWS: [(f32, f32); 3] = [(232.0, 1.0), (384.0, 1.12), (540.0, 1.22)];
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
        (1.0 + 2.0 * f64::from(times + 1).log2()).min(10.0) as u8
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
    pub houses: Vec<HouseRow>,
    pub trees: Vec<TreeRow>,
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
pub struct TreeRow {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub row: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignRow {
    pub name: Text,
    pub x: f32,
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
    list: Vec<(&'a Entry, House)>,
    columns: usize,
    width: f32,
    x: f32,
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
        let width = blocks
            .last()
            .map_or(NARROWEST, |last| last.x + last.width / 2.0);
        let mut town = Town {
            width,
            streets: self.street_rows(),
            leaked: self.place == Place::Leaked,
            ..Town::default()
        };
        let found: Vec<_> = self.found().into_iter().map(|entry| entry.id).collect();
        let seeks = !self.query.trim().is_empty() || self.place != Place::Everywhere;
        for (at, block) in blocks.iter().enumerate() {
            self.build(&mut town, block, at, &|id| seeks && !found.contains(&id));
        }
        // A few on the far hill.
        for (at, (part, y)) in [(0.5, 208.0), (0.7, 206.0), (0.3, 212.0)]
            .iter()
            .enumerate()
        {
            town.trees.push(tree(at as i32, width * part, *y, 0));
        }
        if blocks.len() > 1 {
            town.signs = blocks
                .iter()
                .map(|block| SignRow {
                    name: block.street.map_or_else(nowhere, called_street),
                    x: block.x,
                })
                .collect();
        }
        town.threads = self.threads(&town);
        town.focus = self.focus(&town, &blocks);
        town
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

    /// Each street is as wide as it has houses, and the town as its streets.
    fn blocks(&self) -> Vec<Block<'_>> {
        let mut blocks: Vec<Block> = Vec::new();
        for street in self.streets.iter().map(Some).chain([None]) {
            let lives = |entry: &&Entry| self.street_of(entry) == street;
            let house = |entry: &Entry| House {
                // Without streets there is one house of every kind.
                style: street.map_or((seed(entry.id) / 7 % 5) as u8, |street| street.style),
                seed: seed(entry.id),
                grown: self.uses.grown(entry.id),
                lit: self.uses.is_lately(entry.id),
                ajar: Self::is_weak(entry) || self.leaks.times(entry).is_some(),
            };
            let lives = self.entries.iter().filter(lives);
            let mut list: Vec<_> = lives.map(|entry| (entry, house(entry))).collect();
            if street.is_none() && list.is_empty() && !blocks.is_empty() {
                continue;
            }
            // The high ones stand behind.
            list.sort_by(|a, b| b.1.size().height().total_cmp(&a.1.size().height()));
            let fewest = if self.streets.is_empty() {
                list.len().clamp(2, 4)
            } else {
                2
            };
            let columns = list.len().div_ceil(ROWS.len()).max(fewest);
            blocks.push(Block {
                street,
                list,
                columns,
                width: (columns as f32 * 128.0 + 24.0).max(262.0),
                x: 0.0,
            });
        }
        let whole: f32 = blocks.iter().map(|block| block.width).sum();
        let room = (NARROWEST - whole).max(0.0) / blocks.len().max(1) as f32;
        let mut x = 0.0;
        for block in &mut blocks {
            block.width += room;
            block.x = x + block.width / 2.0;
            x += block.width;
        }
        blocks
    }

    fn build(&self, town: &mut Town, block: &Block, at: usize, is_away: &dyn Fn(Uuid) -> bool) {
        let step = ((block.width - 24.0) / block.columns as f32).min(210.0);
        let nudge = [-8.0, 6.0, -4.0, 8.0, -6.0][at % 5];
        let turn = if at % 2 == 1 { 1.0 } else { -1.0 };
        // Few houses stand in the middle, not on the far hill.
        let first = usize::from(block.list.len() <= block.columns);
        for (row, (base, _)) in ROWS.into_iter().enumerate() {
            let start = row.checked_sub(first).map(|row| row * block.columns);
            let here = start
                .and_then(|start| block.list.get(start..))
                .unwrap_or(&[]);
            let here = &here[..here.len().min(block.columns)];
            let shift = [14.0, -12.0, 4.0][row] * turn;
            let base = base + nudge;
            for (n, (entry, house)) in here.iter().enumerate() {
                let shares = self.shares.iter().filter(|share| share.item == entry.id);
                town.houses.push(HouseRow {
                    id: entry.id.to_string(),
                    name: plain(&entry.item.name),
                    about: plain(about(&entry.item)),
                    house: *house,
                    x: block.x + shift + (n as f32 - (here.len() as f32 - 1.0) / 2.0) * step,
                    y: base + if n % 2 == 1 { 6.0 } else { -6.0 },
                    row,
                    agents: shares.count(),
                    away: is_away(entry.id),
                    chosen: self.chosen == Some(entry.id),
                    logo: self.logo(entry),
                    weak: Self::is_weak(entry),
                    leaked: self.leaks.times(entry).is_some(),
                });
            }
            // Something grows where nobody lives.
            let free = if here.is_empty() {
                0
            } else {
                block.columns - 1
            };
            if here.len() < block.columns {
                for n in free..block.columns {
                    let wide = if here.is_empty() { 1.0 } else { 1.25 };
                    let aside = if n > 0 { -14.0 } else { 14.0 };
                    let x = (n as f32 - (block.columns as f32 - 1.0) / 2.0) * step * wide;
                    let which = town.trees.len() as i32;
                    let tree = tree(which, block.x + x + aside, base + 12.0, row as i32 + 1);
                    town.trees.push(tree);
                }
            }
            let which = town.trees.len() as i32;
            let edge = block.x - block.width / 2.0 + 4.0;
            town.trees
                .push(tree(which, edge, base + 14.0, row as i32 + 1));
        }
    }

    /// From door to door, in short stitches.
    fn threads(&self, town: &Town) -> String {
        use std::fmt::Write;
        let foot: HashMap<_, _> = town
            .houses
            .iter()
            .map(|house| (house.id.as_str(), (house.x, house.y - 4.0, house.away)))
            .collect();
        let mut same: HashMap<&str, Vec<&Entry>> = HashMap::new();
        for entry in &self.entries {
            if let Some(password) = Field::Password.of(&entry.item) {
                same.entry(password).or_default().push(entry);
            }
        }
        let mut path = String::new();
        let mut pairs: Vec<_> = same
            .values()
            .flat_map(|all| all.windows(2).map(|pair| (pair[0].id, pair[1].id)))
            .collect();
        pairs.sort();
        for (one, other) in pairs {
            let ends = (foot.get(&*one.to_string()), foot.get(&*other.to_string()));
            let (Some(a), Some(b)) = ends else { continue };
            // Not between two that nobody looks for.
            if a.2 && b.2 {
                continue;
            }
            let low = (a.1 + b.1) / 2.0;
            let points = [
                (a.0, a.1),
                (a.0 + 20.0, low + 40.0),
                (b.0 - 10.0, low + 50.0),
                (b.0, b.1),
            ];
            let on = |t: f32| {
                let part = |p: [f32; 4]| {
                    let u = 1.0 - t;
                    p[0] * u * u * u
                        + 3.0 * p[1] * u * u * t
                        + 3.0 * p[2] * u * t * t
                        + p[3] * t * t * t
                };
                (part(points.map(|p| p.0)), part(points.map(|p| p.1)))
            };
            let far = (a.0 - b.0).hypot(a.1 - b.1);
            let steps = (far / 10.0).max(4.0) as usize;
            for step in 0..steps {
                let (from, to) = (step as f32, step as f32 + 0.35);
                let (from, to) = (on(from / steps as f32), on(to / steps as f32));
                let _ = write!(path, "M{:.1} {:.1}L{:.1} {:.1}", from.0, from.1, to.0, to.1);
            }
        }
        path
    }

    /// The street that was chosen, or what the search found.
    fn focus(&self, town: &Town, blocks: &[Block]) -> Option<[f32; 4]> {
        if !self.query.trim().is_empty() {
            let here: Vec<_> = town.houses.iter().filter(|house| !house.away).collect();
            if here.is_empty() {
                return None;
            }
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            let (mut top, mut low) = (f32::MAX, f32::MIN);
            for one in here {
                let size = one.house.size();
                let large = ROWS[one.row].1;
                let half = (size.width / 2.0 + ROOM) * large;
                left = left.min(one.x - half);
                right = right.max(one.x + half);
                top = top.min(one.y - size.height() * large);
                low = low.max(one.y + 30.0);
            }
            let wide = (right - left + 120.0).max(420.0);
            return Some([
                (left + right) / 2.0,
                (top + low) / 2.0,
                wide,
                low - top + 60.0,
            ]);
        }
        let Place::Street(street) = self.place else {
            return None;
        };
        let block = blocks
            .iter()
            .find(|block| block.street.map(|one| one.id) == street)?;
        Some([block.x, 372.0, block.width.min(HEIGHT * 1.6), 560.0])
    }
}

fn called_street(street: &Street) -> Text {
    let name = plain(&street.name);
    Text(name.clone(), name)
}

fn tree(which: i32, x: f32, y: f32, row: i32) -> TreeRow {
    let large = [0.7, 0.9, 1.0, 1.15][row.clamp(0, 3) as usize];
    TreeRow {
        kind: which % vault_town::TREES,
        x,
        y,
        size: large * (0.85 + hash(which, 8) * 0.35),
        row,
    }
}

/// How the houses of a new street are built: each one another way.
pub(super) fn next_style(streets: &[Street]) -> u8 {
    let used = |style: &u8| streets.iter().filter(|one| one.style % 5 == *style).count();
    (0..5).min_by_key(used).unwrap_or_default()
}
