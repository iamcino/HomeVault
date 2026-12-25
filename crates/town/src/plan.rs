//! Where the houses of a town stand, the same in the app and in the browser.

use std::fmt::Write;

use crate::{hash, House, ROOM, TREES};

/// How high the town is. Its width depends on how many live there.
pub const HEIGHT: f32 = 640.0;
const NARROWEST: f32 = 1100.0;
/// The three rows of a street: where the houses stand, and how much larger the
/// near ones are.
const ROWS: [(f32, f32); 3] = [(232.0, 1.0), (384.0, 1.12), (540.0, 1.22)];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub width: f32,
    pub streets: Vec<Part>,
    /// Those behind come first.
    pub places: Vec<Place>,
    pub trees: Vec<Tree>,
}

/// The part of the town that is one street.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    /// Its middle.
    pub x: f32,
    pub width: f32,
}

/// Where a house stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub street: usize,
    /// Which one of that street it is, as they were given.
    pub house: usize,
    pub looks: House,
    /// The middle of its foot.
    pub x: f32,
    pub y: f32,
    pub row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// From 0, on the far hill, to 3.
    pub row: i32,
}

/// What to look at: its middle, its width and height.
pub type View = [f32; 4];

impl Place {
    /// How much larger it is than its picture.
    pub fn large(&self) -> f32 {
        ROWS[self.row].1
    }
}

impl Plan {
    /// `streets` has the houses of each. A town that has only one part, because
    /// nobody made streets, is `undivided`.
    pub fn new(streets: &[Vec<House>], undivided: bool) -> Self {
        let mut plan = Self::default();
        let mut columns = Vec::new();
        for list in streets {
            let fewest = match undivided {
                true => list.len().clamp(2, 4),
                false => 2,
            };
            let count = list.len().div_ceil(ROWS.len()).max(fewest);
            columns.push(count);
            plan.streets.push(Part {
                x: 0.0,
                width: (count as f32 * 128.0 + 24.0).max(262.0),
            });
        }
        // Each street is as wide as it has houses, and the town as its streets.
        let whole: f32 = plan.streets.iter().map(|part| part.width).sum();
        let room = (NARROWEST - whole).max(0.0) / streets.len().max(1) as f32;
        for part in &mut plan.streets {
            part.width += room;
            part.x = plan.width + part.width / 2.0;
            plan.width += part.width;
        }
        plan.width = plan.width.max(NARROWEST);
        for (at, list) in streets.iter().enumerate() {
            plan.build(at, list, columns[at]);
        }
        // A few on the far hill.
        for (at, (part, y)) in [(0.5, 208.0), (0.7, 206.0), (0.3, 212.0)]
            .into_iter()
            .enumerate()
        {
            plan.trees.push(tree(at as i32, plan.width * part, y, 0));
        }
        plan
    }

    fn build(&mut self, at: usize, houses: &[House], columns: usize) {
        let part = self.streets[at];
        let mut list: Vec<_> = houses.iter().copied().enumerate().collect();
        // The high ones stand behind.
        list.sort_by(|a, b| b.1.size().height().total_cmp(&a.1.size().height()));
        let step = ((part.width - 24.0) / columns as f32).min(210.0);
        let nudge = [-8.0, 6.0, -4.0, 8.0, -6.0][at % 5];
        let turn = if at % 2 == 1 { 1.0 } else { -1.0 };
        // Few houses stand in the middle, not on the far hill.
        let first = usize::from(list.len() <= columns);
        for (row, (base, _)) in ROWS.into_iter().enumerate() {
            let start = row.checked_sub(first).map(|row| row * columns);
            let here = start.and_then(|start| list.get(start..)).unwrap_or(&[]);
            let here = &here[..here.len().min(columns)];
            let shift = [14.0, -12.0, 4.0][row] * turn;
            let base = base + nudge;
            for (n, (house, looks)) in here.iter().enumerate() {
                self.places.push(Place {
                    street: at,
                    house: *house,
                    looks: *looks,
                    x: part.x + shift + (n as f32 - (here.len() as f32 - 1.0) / 2.0) * step,
                    y: base + if n % 2 == 1 { 6.0 } else { -6.0 },
                    row,
                });
            }
            let mut grow = |x, y| {
                let which = self.trees.len() as i32;
                self.trees.push(tree(which, x, y, row as i32 + 1));
            };
            // Something grows where nobody lives.
            if here.len() < columns {
                let free = if here.is_empty() { 0 } else { columns - 1 };
                for n in free..columns {
                    let wide = if here.is_empty() { 1.0 } else { 1.25 };
                    let aside = if n > 0 { -14.0 } else { 14.0 };
                    let x = (n as f32 - (columns as f32 - 1.0) / 2.0) * step * wide;
                    grow(part.x + x + aside, base + 12.0);
                }
            }
            grow(part.x - part.width / 2.0 + 4.0, base + 14.0);
        }
    }

    /// The whole of one street.
    pub fn street(&self, at: usize) -> Option<View> {
        let part = self.streets.get(at)?;
        Some([part.x, 372.0, part.width.min(HEIGHT * 1.6), 560.0])
    }
}

/// All of these houses.
pub fn around<'a>(places: impl IntoIterator<Item = &'a Place>) -> Option<View> {
    let (mut left, mut right) = (f32::MAX, f32::MIN);
    let (mut top, mut low) = (f32::MAX, f32::MIN);
    for one in places {
        let size = one.looks.size();
        let half = (size.width / 2.0 + ROOM) * one.large();
        left = left.min(one.x - half);
        right = right.max(one.x + half);
        top = top.min(one.y - size.height() * one.large());
        low = low.max(one.y + 30.0);
    }
    (left < right).then(|| {
        [
            (left + right) / 2.0,
            (top + low) / 2.0,
            (right - left + 120.0).max(420.0),
            low - top + 60.0,
        ]
    })
}

/// From door to door, in short stitches. Adds to the commands of a path.
pub fn thread(path: &mut String, from: &Place, to: &Place) {
    let (a, b) = ((from.x, from.y - 4.0), (to.x, to.y - 4.0));
    let low = (a.1 + b.1) / 2.0;
    let points = [a, (a.0 + 20.0, low + 40.0), (b.0 - 10.0, low + 50.0), b];
    let on = |t: f32| {
        let part = |p: [f32; 4]| {
            let u = 1.0 - t;
            p[0] * u * u * u + 3.0 * p[1] * u * u * t + 3.0 * p[2] * u * t * t + p[3] * t * t * t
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

fn tree(which: i32, x: f32, y: f32, row: i32) -> Tree {
    let large = [0.7, 0.9, 1.0, 1.15][row.clamp(0, 3) as usize];
    Tree {
        kind: which % TREES,
        x,
        y,
        size: large * (0.85 + hash(which, 8) * 0.35),
        row,
    }
}

/// How the houses of a new street are built: each one another way.
pub fn next_style(used: impl Iterator<Item = u8> + Clone) -> u8 {
    let times = |style: &u8| used.clone().filter(|one| one % 5 == *style).count();
    (0..5).min_by_key(times).unwrap_or_default()
}

/// Without streets there is one house of every kind.
pub fn style_alone(seed: u32) -> u8 {
    (seed / 7 % 5) as u8
}

/// How high a house has grown after so many uses, from 1 to 10.
pub fn grown(times: u32) -> u8 {
    (1.0 + 2.0 * f64::from(times.saturating_add(1)).log2()).min(10.0) as u8
}
