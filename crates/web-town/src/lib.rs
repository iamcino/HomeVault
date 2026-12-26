//! The town for the extension's own page, painted by the code of the app. It
//! hears nothing of what is in the vault: only numbers, and no names.

use serde::{Deserialize, Serialize};
use vault_town::{
    plan::{self, Plan},
    Decor, House, Kind, Picture, ROOM,
};
use wasm_bindgen::prelude::*;

/// A house by its street and its place in the list of that street.
type Which = (usize, usize);

#[derive(Deserialize)]
struct Wanted {
    streets: Vec<Vec<Looks>>,
    /// Houses to tie together.
    pairs: Vec<(Which, Which)>,
    /// What to look at: one street, or some houses.
    street: Option<usize>,
    houses: Option<Vec<Which>>,
}

#[derive(Clone, Copy, Deserialize)]
struct Looks {
    /// None builds one house of every kind.
    style: Option<u8>,
    seed: u32,
    times: u32,
    lit: bool,
    ajar: bool,
}

impl From<Looks> for House {
    fn from(looks: Looks) -> Self {
        let Looks {
            style,
            seed,
            times,
            lit,
            ajar,
        } = looks;
        Self {
            style: style.unwrap_or_else(|| plan::style_alone(seed)),
            seed,
            grown: plan::grown(times),
            lit,
            ajar,
        }
    }
}

#[derive(Serialize)]
struct Made {
    width: f32,
    height: f32,
    /// Where the houses of each row stand.
    rows: Vec<f32>,
    /// Where the large tree of a season stands.
    square: f32,
    /// Where the sign of each street stands.
    signs: Vec<(f32, f32)>,
    houses: Vec<Spot>,
    trees: Vec<Tree>,
    threads: String,
    view: Option<plan::View>,
}

#[derive(Serialize)]
struct Spot {
    street: usize,
    house: usize,
    x: f32,
    y: f32,
    row: usize,
    large: f32,
    width: f32,
    height: f32,
    room: f32,
    style: u8,
    grown: u8,
}

#[derive(Serialize)]
struct Tree {
    kind: i32,
    x: f32,
    y: f32,
    size: f32,
    row: i32,
    roomy: bool,
}

/// Where everything stands.
#[wasm_bindgen]
pub fn plan(wanted: &str) -> Result<String, JsError> {
    let wanted: Wanted = serde_json::from_str(wanted)?;
    let streets = wanted.streets.into_iter();
    let streets: Vec<Vec<House>> = streets
        .map(|list| list.into_iter().map(House::from).collect())
        .collect();
    let plan = Plan::new(&streets);
    let at = |(street, house): Which| {
        let mut places = plan.places.iter();
        places.find(|one| (one.street, one.house) == (street, house))
    };
    let mut threads = String::new();
    for (one, other) in wanted.pairs {
        if let (Some(one), Some(other)) = (at(one), at(other)) {
            plan::thread(&mut threads, one, other);
        }
    }
    let view = match (wanted.houses, wanted.street) {
        (Some(houses), _) => plan::around(houses.into_iter().filter_map(at)),
        (None, Some(street)) => plan.street(street),
        (None, None) => None,
    };
    let houses = plan.places.iter().map(|one| {
        let size = one.looks.size();
        Spot {
            street: one.street,
            house: one.house,
            x: one.x,
            y: one.y,
            row: one.row,
            large: one.large(),
            width: size.width + 2.0 * ROOM,
            height: size.height(),
            room: one.room,
            style: one.looks.style,
            grown: one.looks.grown,
        }
    });
    let trees = plan.trees.iter().map(|one| Tree {
        kind: one.kind,
        x: one.x,
        y: one.y,
        size: one.size,
        row: one.row,
        roomy: one.roomy,
    });
    let signs = plan.streets.iter().enumerate();
    let signs = signs.map(|(at, part)| (part.x, plan.sign(at)));
    let made = Made {
        width: plan.width,
        height: plan.height,
        rows: plan.rows.clone(),
        square: plan.square,
        signs: signs.collect(),
        houses: houses.collect(),
        trees: trees.collect(),
        threads,
        view,
    };
    Ok(serde_json::to_string(&made)?)
}

/// How the houses of a new street are built.
#[wasm_bindgen]
pub fn next_style(used: &[u8]) -> u8 {
    plan::next_style(used.iter().copied())
}

#[wasm_bindgen]
pub struct Painted {
    pub width: u32,
    pub height: u32,
    pixels: Vec<u8>,
}

#[wasm_bindgen]
impl Painted {
    /// As a canvas wants them: the colour is not mixed with how clear it is.
    pub fn pixels(self) -> Vec<u8> {
        self.pixels
    }
}

impl From<Picture> for Painted {
    fn from(picture: Picture) -> Self {
        let plain = |[r, g, b, a]: [u8; 4]| {
            let part = |one: u8| match a {
                0 => 0,
                a => (u32::from(one) * 255 / u32::from(a)).min(255) as u8,
            };
            [part(r), part(g), part(b), a]
        };
        Self {
            width: picture.width,
            height: picture.height,
            pixels: picture.pixels.into_iter().flat_map(plain).collect(),
        }
    }
}

#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn house(
    kind: i32,
    dark: bool,
    scale: f32,
    style: u8,
    seed: u32,
    grown: u8,
    lit: bool,
    ajar: bool,
) -> Painted {
    let house = House {
        style,
        seed,
        grown,
        lit,
        ajar,
    };
    house.paint(Kind::from_number(kind), dark, scale).into()
}

#[wasm_bindgen]
pub fn hill(kind: i32, dark: bool, scale: f32, at: usize, width: f32) -> Painted {
    vault_town::hill(Kind::from_number(kind), dark, at, width, scale).into()
}

#[wasm_bindgen]
pub fn tree(kind: i32, dark: bool, scale: f32, which: i32) -> Painted {
    vault_town::tree(Kind::from_number(kind), dark, which, scale).into()
}

#[wasm_bindgen]
pub fn disc(kind: i32, dark: bool, scale: f32) -> Painted {
    vault_town::disc(Kind::from_number(kind), dark, scale).into()
}

/// What a season brings: something in the sky, the large tree, and two things
/// for the front row.
#[wasm_bindgen]
pub fn decor(kind: i32, dark: bool, scale: f32, which: usize) -> Painted {
    Decor::of(Kind::from_number(kind), which)
        .paint(dark, scale)
        .into()
}

/// What falls through the air in a season. It repeats to the side.
#[wasm_bindgen]
pub fn air(kind: i32, dark: bool, scale: f32) -> Painted {
    let paint = match Kind::from_number(kind) {
        Kind::Lacquer => vault_town::petals,
        _ => vault_town::snow,
    };
    paint(dark, (640.0, 420.0), scale).into()
}
