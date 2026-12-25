//! Where the houses of a town stand, the same in the app and in the browser.

use std::fmt::Write;

use crate::{hash, House, ROOM, TREES};

/// How wide a window is, measured by its height, for which the houses are made
/// as large as they can be.
const SHAPE: f32 = 1.42;
/// How much larger the houses are than their pictures.
const LARGE: f32 = 1.3;
/// From one row to the next, and from the last row to the ground's end.
const STEP: f32 = 148.0;
const FOOT: f32 = 90.0;
/// The sign of a street stands under its houses, and takes this much.
const SIGN: f32 = 42.0;
const ABOVE: f32 = 156.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub width: f32,
    pub height: f32,
    /// Where the houses of each row stand.
    pub rows: Vec<f32>,
    /// Where the large tree of a season is seen between the houses.
    pub square: f32,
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
    /// Its first and its last row.
    pub rows: (usize, usize),
    pub columns: usize,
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
    /// How much room it has from side to side, for its name.
    pub room: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// 0 is the far hill, 1 the first row of houses.
    pub row: i32,
    /// There is room beside it for what a season brings.
    pub roomy: bool,
}

/// What to look at: its middle, its width and height.
pub type View = [f32; 4];

impl Place {
    /// How much larger it is than its picture.
    pub fn large(&self) -> f32 {
        LARGE
    }
}

impl Plan {
    /// `streets` has the houses of each. Of all the ways to build them, on one
    /// slope or on two, it takes the one that has the largest houses.
    pub fn new(streets: &[Vec<House>]) -> Self {
        let mut best = Self::default();
        let mut largest = 0.0;
        for (slopes, rows) in [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2)] {
            if slopes > streets.len().max(1) {
                continue;
            }
            let plan = Self::outline(streets, slopes, rows);
            let large = (SHAPE * 700.0 / plan.width).min(700.0 / plan.height);
            if large > largest * 1.02 {
                (best, largest) = (plan, large);
            }
        }
        for (at, list) in streets.iter().enumerate() {
            best.build(at, list);
        }
        // A few on the far hill.
        for (at, part) in [0.5, 0.7, 0.3].into_iter().enumerate() {
            let y = best.rows[0] - 24.0 + [2.0, 0.0, 6.0][at];
            best.trees.push(tree(at as i32, best.width * part, y, 0));
        }
        best.make_room();
        best
    }

    fn make_room(&mut self) {
        let half = |one: &Place| (one.looks.size().width / 2.0 + ROOM) * LARGE;
        let edges = |row: usize| {
            let here = self.places.iter().filter(move |one| one.row == row);
            here.map(|one| (one.x - half(one), one.x + half(one)))
        };
        // The widest gap of the first row, and rather one that is not far from
        // the middle.
        let mut row: Vec<_> = edges(0).collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ends = [(0.0, 0.0), (self.width, self.width)];
        let row: Vec<_> = ends[..1].iter().chain(&row).chain(&ends[1..]).collect();
        let middle = self.width * 0.45;
        let gaps = row.windows(2).map(|two| {
            let (left, right) = (two[0].1, two[1].0);
            let at = match right - left >= 130.0 {
                true => middle.clamp(left + 65.0, right - 65.0),
                false => (left + right) / 2.0,
            };
            (at, (right - left).min(130.0) - (at - middle).abs() * 0.15)
        });
        let best = gaps.max_by(|a, b| a.1.total_cmp(&b.1));
        self.square = best.map_or(middle, |(at, _)| at);
        let last = self.rows.len();
        let near: Vec<_> = edges(last - 1).collect();
        for tree in self.trees.iter_mut().filter(|one| one.row == last as i32) {
            let (left, right) = (tree.x + 22.0, tree.x + 76.0);
            tree.roomy = right < self.width && near.iter().all(|one| one.1 < left || one.0 > right);
        }
    }

    fn outline(streets: &[Vec<House>], slopes: usize, rows: usize) -> Self {
        let mut plan = Self::default();
        let columns: Vec<_> = streets
            .iter()
            .map(|list| list.len().div_ceil(rows).max(1))
            .collect();
        let wide = |columns: &usize| (*columns as f32 * 128.0 + 28.0).max(170.0);
        let wide: Vec<_> = columns.iter().map(wide).collect();
        // The streets stay in their order. Those before `split` are behind.
        let sum = |some: &[f32]| some.iter().sum::<f32>();
        let split = match slopes {
            1 => streets.len(),
            _ => (1..streets.len())
                .min_by(|a, b| {
                    let width = |at: &usize| sum(&wide[..*at]).max(sum(&wide[*at..]));
                    width(a).total_cmp(&width(b))
                })
                .unwrap_or(streets.len()),
        };
        let mut y = ABOVE;
        for row in 0..slopes * rows {
            plan.rows.push(y);
            y += STEP + if (row + 1) % rows == 0 { SIGN } else { 0.0 };
        }
        plan.height = y - STEP - SIGN + FOOT;
        // Not so low that the ground ends in the air.
        let lower = (420.0 - plan.height).max(0.0);
        plan.height += lower;
        plan.rows.iter_mut().for_each(|y| *y += lower);
        plan.width = sum(&wide[..split]).max(sum(&wide[split..]));
        plan.width = plan.width.max(plan.height * SHAPE);
        for (slope, here) in [0..split, split..streets.len()].into_iter().enumerate() {
            let room = (plan.width - sum(&wide[here.clone()])) / here.len().max(1) as f32;
            let mut left = 0.0;
            for at in here {
                let width = wide[at] + room;
                plan.streets.push(Part {
                    x: left + width / 2.0,
                    width,
                    rows: (slope * rows, slope * rows + rows - 1),
                    columns: columns[at],
                });
                left += width;
            }
        }
        plan
    }

    fn build(&mut self, at: usize, houses: &[House]) {
        let part = self.streets[at];
        let columns = part.columns;
        let mut list: Vec<_> = houses.iter().copied().enumerate().collect();
        // The high ones stand behind.
        list.sort_by(|a, b| b.1.size().height().total_cmp(&a.1.size().height()));
        let step = ((part.width - 24.0) / (columns as f32 + 0.1)).min(190.0);
        let nudge = [-6.0, 5.0, -3.0, 6.0, -5.0][at % 5];
        let turn = if at % 2 == 1 { 1.0 } else { -1.0 };
        // Few houses stand in front, by the sign.
        let rows = part.rows.1 + 1 - part.rows.0;
        let free = rows - list.len().div_ceil(columns).clamp(1, rows);
        for (n, row) in (part.rows.0..=part.rows.1).enumerate() {
            let here = n.checked_sub(free).map(|n| n * columns);
            let here = here.and_then(|first| list.get(first..)).unwrap_or(&[]);
            let here = &here[..here.len().min(columns)];
            let base = self.rows[row] + nudge;
            // Fewer houses than places stand between those of the other row.
            let shift = match list.len() > columns {
                true if n % 2 == 0 => 0.17 * turn * step,
                true => -0.17 * turn * step,
                false => 0.0,
            };
            for (n, (house, looks)) in here.iter().enumerate() {
                self.places.push(Place {
                    street: at,
                    house: *house,
                    looks: *looks,
                    x: part.x + shift + (n as f32 - (here.len() as f32 - 1.0) / 2.0) * step,
                    y: base + if n % 2 == 1 { 5.0 } else { -5.0 },
                    row,
                    room: step,
                });
            }
            let mut grow = |x, y| {
                let which = self.trees.len() as i32;
                self.trees.push(tree(which, x, y, row as i32 + 1));
            };
            // Something grows where nobody lives.
            let side = (here.len() as f32 / 2.0 + 0.1) * step;
            if part.width / 2.0 - side > 40.0 {
                let aside = (side + part.width / 2.0) / 2.0;
                grow(part.x + aside, base + 8.0);
                if part.width / 2.0 - side > 70.0 {
                    grow(part.x - aside, base - 4.0);
                }
            }
            grow(part.x - part.width / 2.0 + 4.0, base + 14.0);
        }
    }

    /// Where the sign of a street stands.
    pub fn sign(&self, at: usize) -> f32 {
        self.rows[self.streets[at].rows.1] + 60.0
    }

    /// The whole of one street.
    pub fn street(&self, at: usize) -> Option<View> {
        let part = self.streets.get(at)?;
        let (top, low) = (self.rows[part.rows.0] - 130.0, self.sign(at) + 24.0);
        Some([part.x, (top + low) / 2.0, part.width.min(1000.0), low - top])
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
    let large = if row == 0 { 0.7 } else { 1.05 };
    Tree {
        kind: which % TREES,
        x,
        y,
        size: large * (0.85 + hash(which, 8) * 0.35),
        row,
        roomy: false,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn streets(counts: &[usize]) -> Vec<Vec<House>> {
        let house = |at: usize| House {
            style: (at % 5) as u8,
            seed: at as u32 * 7919,
            grown: (at % 11) as u8,
            ..House::default()
        };
        let list = |(at, count): (usize, &usize)| (0..*count).map(|n| house(at * 40 + n)).collect();
        counts.iter().enumerate().map(list).collect()
    }

    #[test]
    fn every_house_has_a_place_of_its_own() {
        let towns: [&[usize]; 9] = [
            &[],
            &[0],
            &[1],
            &[7],
            &[80],
            &[0, 3],
            &[6, 4, 5, 4, 4],
            &[1; 14],
            &[30, 1, 0, 12],
        ];
        for counts in towns {
            let plan = Plan::new(&streets(counts));
            assert_eq!(
                plan.places.len(),
                counts.iter().sum::<usize>(),
                "{counts:?}"
            );
            assert!((0.0..=plan.width).contains(&plan.square), "{counts:?}");
            for (at, one) in plan.places.iter().enumerate() {
                let half = one.looks.size().width / 2.0 * one.large();
                assert!(
                    one.x > half - 4.0 && one.x + half < plan.width + 4.0,
                    "{counts:?}"
                );
                assert!(one.y < plan.height - 40.0);
                for other in plan.places[at + 1..]
                    .iter()
                    .filter(|two| two.row == one.row)
                {
                    let both = half + other.looks.size().width / 2.0 * other.large();
                    assert!(
                        (one.x - other.x).abs() > both,
                        "{counts:?} {one:?} {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn many_streets_stand_on_two_slopes() {
        let few = Plan::new(&streets(&[2]));
        assert_eq!(few.rows.len(), 1);
        let many = Plan::new(&streets(&[6, 4, 5, 4, 4]));
        assert_eq!(many.rows.len(), 4);
        assert!(many.sign(0) < many.sign(4));
    }
}
