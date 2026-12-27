use std::f32::consts::PI;

use crate::{
    material::{hash, rgb, Kind, Picture, Piece, Rgb, MARGIN},
    noel,
    pen::Pen,
    tet,
};

/// Room for the eaves on both sides of a house.
pub const ROOM: f32 = 9.0;

/// What is seen of a login from the street.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct House {
    /// How the street builds: offices, banks, shops, homes or domes.
    pub style: u8,
    /// Any random number that stays the same.
    pub seed: u32,
    /// From 0 to 10: a login that is used more is a higher house.
    pub grown: u8,
    /// Someone was there lately.
    pub lit: bool,
    /// The password is weak or was stolen, so the door does not close.
    pub ajar: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub wall: f32,
    pub roof: f32,
}

impl Size {
    pub fn height(&self) -> f32 {
        self.wall + self.roof
    }
}

impl House {
    fn style(&self) -> usize {
        usize::from(self.style) % 5
    }

    pub fn size(&self) -> Size {
        let style = self.style();
        let grown = f32::from(self.grown.min(10));
        let wider = (hash(self.seed as i32, 5) * 8.0).round();
        Size {
            width: [46.0, 74.0, 64.0, 60.0, 66.0][style] + wider,
            wall: [40.0, 34.0, 28.0, 26.0, 30.0][style] + grown * [5.4, 2.6, 2.8, 2.6, 3.0][style],
            roof: [46.0, 34.0, 40.0, 34.0, 34.0][style],
        }
    }

    /// The left upper corners of the windows.
    fn windows(&self) -> Vec<(f32, f32)> {
        let (size, style) = (self.size(), self.style());
        let (columns, first, gap) = match style {
            0 => (2, 0.0, size.width / 2.0),
            // Between the columns.
            1 => (4, 7.5, (size.width - 15.0) / 4.0),
            _ => (3, 0.0, size.width / 3.0),
        };
        let (middle, h) = (ROOM + size.width / 2.0, size.height());
        let mut y = size.roof + if style == 2 { 13.0 } else { 8.0 };
        let mut all = Vec::new();
        loop {
            let row = (0..columns).map(|at| (ROOM + first + gap * (at as f32 + 0.5) - 4.5, y));
            // The door needs its place.
            all.extend(row.filter(|(x, y)| (x + 4.5 - middle).abs() > 11.0 || *y < h - 30.0));
            y += 17.0;
            if y > h - 27.0 {
                break;
            }
        }
        all
    }

    /// With [`MARGIN`] on every side.
    pub fn paint(&self, kind: Kind, dark: bool, scale: f32) -> Picture {
        let mut out = self.walls(kind, dark, scale);
        self.cover(&mut out, kind, dark, scale);
        self.shine(&mut out, kind, dark, scale);
        out
    }

    /// Its walls, and its roof, in two pictures that lie on each other: for a
    /// house that is being built.
    pub fn apart(&self, kind: Kind, dark: bool, scale: f32) -> [Picture; 2] {
        let mut walls = self.walls(kind, dark, scale);
        let mut roof = Picture::new(walls.width, walls.height);
        self.cover(&mut roof, kind, dark, scale);
        self.shine(&mut walls, kind, dark, scale);
        [walls, roof]
    }

    fn walls(&self, kind: Kind, dark: bool, scale: f32) -> Picture {
        let (size, style) = (self.size(), self.style());
        let (w, r, h) = (size.width, size.roof, size.height());
        let (full, middle) = (w + 2.0 * ROOM, ROOM + w / 2.0);
        let windows = self.windows();
        let walls = |pen: &mut Pen| pen.fill_box(ROOM, r - 6.0, w, size.wall + 6.0);
        let openings = |pen: &mut Pen| {
            if style == 1 {
                // The door has the middle.
                for at in [0, 1, 3, 4] {
                    let x = ROOM + 6.0 + at as f32 * (w - 15.0) / 4.0;
                    pen.fill_box(x, r + 2.0, 3.0, size.wall - 2.0);
                }
            }
            if !self.lit {
                for (x, y) in &windows {
                    pen.fill_box(*x, *y, 9.0, 9.0);
                }
            }
            if !self.ajar {
                pen.to(middle - 7.0, h);
                pen.line(middle - 7.0, h - 12.0);
                pen.arc(middle, h - 12.0, 7.0, 7.0, PI, 2.0 * PI);
                pen.line(middle + 7.0, h);
                pen.fill();
            }
        };
        let fold = move |u: f32| if u < middle { 0.25 } else { -0.55 };
        let mut out = Piece {
            round: 5.0,
            seed: seed(self.seed) + 1.0,
            tint: wall_tint(kind, dark),
            fold: Some(&fold),
            carve: Some(&openings),
            ..Piece::new(kind, dark, scale, (full, h), &walls)
        }
        .paint();
        if kind == Kind::Wool && !self.ajar {
            noel::wreath(&mut out, dark, scale, (middle, h - 11.5), 3.4);
        }
        if kind == Kind::Lacquer {
            tet::couplets(&mut out, dark, scale, (middle, h), 1.0);
        }
        out
    }

    fn cover(&self, out: &mut Picture, kind: Kind, dark: bool, scale: f32) {
        let (size, style) = (self.size(), self.style());
        let (w, r) = (size.width, size.roof);
        let seed = seed(self.seed);
        let roof = roof(kind, dark, scale, (style, w, r), seed + 9.0, None);
        out.lay(&roof, 0, 0);
        if kind == Kind::Wool {
            // Along the eaves, or over the awning.
            let y = if style == 2 { r * 0.68 } else { r + 2.5 };
            let count = (w / 8.0) as usize;
            let step = (w - 2.0) / count as f32;
            let bulbs: Vec<_> = (0..=count)
                .map(|at| (ROOM + 1.0 + at as f32 * step, y))
                .collect();
            noel::lights(out, dark, scale, 1.5, &bulbs);
        }
        if kind == Kind::Lacquer {
            // Under both ends of the eaves.
            for x in [ROOM - 3.0, ROOM + w + 3.0] {
                tet::lantern(out, dark, scale, (x, r + 1.0), 3.6);
            }
        }
    }

    /// The light in the windows, and what falls through an open door.
    fn shine(&self, out: &mut Picture, kind: Kind, dark: bool, scale: f32) {
        let (size, windows) = (self.size(), self.windows());
        let (middle, h) = (ROOM + size.width / 2.0, size.height());
        let lamp = lamp(kind, dark);
        let place = |x: f32, y: f32| (x + MARGIN, y + MARGIN);
        if self.lit {
            let draw = |pen: &mut Pen| {
                for (x, y) in &windows {
                    pen.round_box(*x, *y, 9.0, 9.0, 2.0);
                }
                pen.fill();
            };
            if dark {
                glow(out, scale, lamp, 0.55, 5.0, &draw);
            }
            flat(out, scale, lamp, 1.0, &draw);
            if kind == Kind::Ink && !dark {
                let edges = |pen: &mut Pen| {
                    for (x, y) in &windows {
                        pen.round_box(*x + 0.5, *y + 0.5, 8.0, 8.0, 1.5);
                    }
                    pen.stroke();
                };
                flat(out, scale, rgb(0), 0.3, &edges);
            }
        }
        if self.ajar {
            // The light falls out on the road.
            let (left, top) = place(middle - 14.0, h - 1.0);
            fade(out, scale, lamp, (left, top, 28.0, 12.0));
            let door = |pen: &mut Pen| {
                let (x, y) = (middle - 8.0, h - 21.0);
                pen.to(x, y + 21.0);
                pen.line(x, y + 7.0);
                pen.quad(x, y, x + 7.0, y);
                pen.line(x + 9.0, y);
                pen.quad(x + 16.0, y, x + 16.0, y + 7.0);
                pen.line(x + 16.0, y + 21.0);
                pen.close();
                pen.fill();
            };
            flat(out, scale, lamp, 1.0, &door);
            let leaf = |pen: &mut Pen| {
                let (x, y) = (middle - 8.0, h - 21.0);
                pen.to(x, y + 21.0);
                pen.line(x, y + 7.0);
                pen.quad(x, y + 1.0, x + 5.0, y + 0.3);
                pen.line(x + 6.0, y + 4.0);
                pen.line(x + 6.0, y + 21.0);
                pen.close();
                pen.fill();
            };
            flat(out, scale, fill(kind, dark), 1.0, &leaf);
        }
    }
}

/// Small enough for the sums of the paint, and never a round number of its waves.
pub(crate) fn seed(any: u32) -> f32 {
    (any % 997) as f32
}

/// The colour of what is pressed or chosen, as in the kit.
pub(crate) fn fill(kind: Kind, dark: bool) -> Rgb {
    let pair = kind.of([
        [0x1650b8, 0x2f62c4],
        [0x0a58d8, 0x55adff],
        [0xb23a22, 0xf09a55],
        [0x15161a, 0xeeeff2],
        [0xb3221a, 0xb8281f],
        [0xa3200f, 0xd9a23c],
    ]);
    rgb(pair[usize::from(dark)])
}

fn lamp(kind: Kind, dark: bool) -> Rgb {
    rgb(match (kind, dark) {
        (Kind::Ink, _) => 0xffffff,
        (_, true) => 0xffcf70,
        _ => 0xffb93d,
    })
}

pub(crate) fn wall_tint(kind: Kind, dark: bool) -> Option<Rgb> {
    let ink = if dark { 0x77787f } else { 0xa9aab0 };
    (kind == Kind::Ink).then(|| rgb(ink))
}

pub(crate) fn roof_tint(kind: Kind, dark: bool) -> Rgb {
    let pair = kind.of([
        [0xdbe6fa, 0x33477c],
        [0xa9c6ff, 0x6f9df0],
        [0xd9825c, 0xa8562c],
        [0x1d1e22, 0xececf0],
        [0xc9473c, 0xeef3f0],
        [0xa62a16, 0x8a2412],
    ]);
    rgb(pair[usize::from(dark)])
}

/// A roof `r` high over walls `w` wide. `cut` takes something out of it.
pub(crate) fn roof(
    kind: Kind,
    dark: bool,
    scale: f32,
    (style, w, r): (usize, f32, f32),
    seed: f32,
    cut: Option<&(dyn Fn(&mut Pen) + Sync)>,
) -> Picture {
    let middle = ROOM + w / 2.0;
    let big = cut.is_some();
    let shape = |pen: &mut Pen| {
        outline(pen, kind, style, (w, r), big);
        if let Some(cut) = cut {
            cut(pen);
        }
    };
    let tiles = |pen: &mut Pen| tiles(pen, kind, style, w, r);
    let mark = kind.of([
        [0x1c53bd, 0xa9c2f5],
        [0xffffff, 0xd6e8ff],
        [0xfbf3e2, 0xf0b07a],
        [0xa9aab0, 0x77787f],
        [0xf7f4ea, 0xc23027],
        [0xe6ad4f, 0xe0853f],
    ]);
    let fold = move |u: f32| match u < middle {
        true => 0.35,
        false => -0.8,
    };
    let below = if big { 40.0 } else { 16.0 };
    let size = (w + 2.0 * ROOM, r + below);
    let mut out = Piece {
        round: if big { 14.0 } else { 6.0 },
        dry: if big { 0.3 } else { 1.0 },
        seed,
        tint: Some(roof_tint(kind, dark)),
        across: true,
        mark: Some(rgb(mark[usize::from(dark)])),
        fold: Some(&fold),
        carve: Some(&tiles),
        ..Piece::new(kind, dark, scale, size, &shape)
    }
    .paint();
    // In the dark all of the roof is white already.
    if kind == Kind::Wool && !dark {
        let snow = |pen: &mut Pen| {
            shape(pen);
            pen.erase = true;
            pen.shift(0.0, if big { 26.0 } else { 7.0 });
            outline(pen, kind, style, (w, r), big);
        };
        let snow = Piece {
            round: if big { 9.0 } else { 3.5 },
            seed,
            tint: Some(noel::SNOW),
            ..Piece::new(kind, dark, scale, size, &snow)
        };
        out.lay(&snow.paint(), 0, 0);
    }
    out
}

fn tiles(pen: &mut Pen, kind: Kind, style: usize, w: f32, r: f32) {
    pen.line = 1.1;
    pen.strength = 0.75;
    if kind == Kind::Porcelain {
        let middle = ROOM + w / 2.0;
        let mut x = ROOM + 5.0;
        while x < ROOM + w {
            pen.to(middle + (x - middle) * 0.35, 4.0);
            pen.line(x, r);
            pen.stroke();
            x += 7.0;
        }
    }
    if kind == Kind::Lacquer {
        // Scales, as the tiles of a village hall.
        pen.line = 0.9;
        pen.strength = 0.7;
        let (step, mut y, mut odd) = (6.0, r * 0.12, false);
        while y < r {
            let mut x = ROOM - 8.0 + if odd { step / 2.0 } else { 0.0 };
            while x < ROOM + w + 8.0 {
                pen.to(x, y);
                pen.quad(x + step / 2.0, y + 5.0, x + step, y);
                x += step;
            }
            pen.stroke();
            y += 4.6;
            odd = !odd;
        }
    }
    if style == 2 {
        pen.strength = 0.9;
        let stripe = (w + 10.0) / 5.0;
        for at in [0.0, 2.0, 4.0] {
            pen.fill_box(ROOM - 5.0 + at * stripe, r * 0.72, stripe, r * 0.5);
        }
    }
}

fn gable(pen: &mut Pen, kind: Kind, left: f32, right: f32, top: f32, y: f32) {
    let middle = (left + right) / 2.0;
    let (h, half) = (y - top, (right - left) / 2.0);
    match kind {
        Kind::Porcelain | Kind::Ink | Kind::Lacquer => {
            pen.to(left - 8.0, y - 7.0);
            pen.quad(left + half * 0.55, y - h * 0.18, middle - 5.0, top);
            pen.line(middle + 5.0, top);
            pen.quad(right - half * 0.55, y - h * 0.18, right + 8.0, y - 7.0);
            pen.line(right + 3.0, y);
            pen.line(left - 3.0, y);
        }
        Kind::Glass => {
            pen.to(left - 2.0, y);
            pen.line(left + half * 0.5, top + h * 0.2);
            pen.line(middle + half * 0.15, top);
            pen.line(right + 2.0, y);
        }
        Kind::Wool => {
            pen.to(left - 6.0, y - 3.0);
            pen.quad(left + half * 0.4, top + h * 0.3, middle, top);
            pen.quad(right - half * 0.4, top + h * 0.3, right + 6.0, y - 3.0);
            pen.quad(right + 5.0, y + 4.0, right - 2.0, y + 2.0);
            pen.line(left + 2.0, y + 2.0);
            pen.quad(left - 5.0, y + 4.0, left - 6.0, y - 3.0);
        }
        Kind::Paper => {
            pen.to(left - 6.0, y);
            pen.line(middle, top);
            pen.line(right + 6.0, y);
        }
    }
    pen.close();
    pen.fill();
}

fn outline(pen: &mut Pen, kind: Kind, style: usize, (w, r): (f32, f32), big: bool) {
    let (left, right, middle) = (ROOM, ROOM + w, ROOM + w / 2.0);
    match style {
        // Offices: one roof above the other.
        0 => {
            let (part, from, top) = match r > 60.0 {
                true => (0.3, 0.42, 0.46),
                false => (0.27, 0.34, 0.42),
            };
            pen.fill_box(middle - w * part, r * from, w * part * 2.0, r * 0.4);
            let wide = w * (part + 0.02);
            gable(pen, kind, middle - wide, middle + wide, 0.0, r * top);
            gable(pen, kind, left, right, r * 0.56, r);
        }
        // Banks: low, on columns.
        1 => gable(pen, kind, left, right, r * 0.3, r),
        // Shops: an awning.
        2 => {
            let aside = w * 0.08;
            gable(pen, kind, left + aside, right - aside, r * 0.12, r * 0.74);
            pen.to(left, r * 0.7);
            pen.line(right, r * 0.7);
            pen.line(right + 5.0, r);
            let stripe = (w + 10.0) / 5.0;
            for at in (1..=5).rev() {
                let x = left - 5.0 + at as f32 * stripe;
                pen.quad(x - stripe / 2.0, r + stripe * 0.42, x - stripe, r);
            }
            pen.close();
            pen.fill();
        }
        // Homes: a chimney.
        3 if big && matches!(kind, Kind::Porcelain | Kind::Ink | Kind::Lacquer) => {
            // Steeper, so that the attic fits under it.
            let (h, half) = (r, w / 2.0);
            pen.to(left - 8.0, r - 9.0);
            pen.quad(left + half * 0.5, r - h * 0.41, middle - 22.0, 0.0);
            pen.line(middle + 22.0, 0.0);
            pen.quad(right - half * 0.5, r - h * 0.41, right + 8.0, r - 9.0);
            pen.line(right + 3.0, r);
            pen.line(left - 3.0, r);
            pen.close();
            pen.fill();
        }
        3 => {
            pen.fill_box(right - w * 0.3, r * 0.08, w * 0.13, r * 0.7);
            gable(pen, kind, left, right, 0.0, r);
        }
        // For fun: a dome.
        _ => {
            if matches!(kind, Kind::Paper | Kind::Glass) {
                pen.to(left - 2.0, r);
                pen.line(left + w * 0.1, r * 0.42);
                pen.line(middle, r * 0.06);
                pen.line(right - w * 0.1, r * 0.42);
                pen.line(right + 2.0, r);
            } else {
                pen.to(left - 3.0, r);
                pen.curve((left, r * 0.05), (right, r * 0.05), (right + 3.0, r));
            }
            pen.close();
            pen.fill();
            pen.fill_box(middle - 1.6, 0.0, 3.2, r * 0.3);
        }
    }
}

/// Lays one colour on a picture.
pub(crate) fn flat(out: &mut Picture, scale: f32, colour: Rgb, part: f32, draw: &dyn Fn(&mut Pen)) {
    if let Some(mut pen) = Pen::new(out.width, out.height, scale, MARGIN) {
        draw(&mut pen);
        lay(out, colour, part / 255.0, |at| f32::from(pen.cover_at(at)));
    }
}

pub(crate) fn glow(
    out: &mut Picture,
    scale: f32,
    colour: Rgb,
    part: f32,
    blur: f32,
    draw: &dyn Fn(&mut Pen),
) {
    if let Some(mut pen) = Pen::new(out.width, out.height, scale, MARGIN) {
        draw(&mut pen);
        let (w, h) = (out.width as usize, out.height as usize);
        let soft = crate::material::blurred(&pen.cover(), w, h, blur * scale / 2.0);
        lay(out, colour, part / 255.0, |at| soft[at]);
    }
}

/// Light on the ground that gets weaker away from the door.
fn fade(out: &mut Picture, scale: f32, colour: Rgb, (x, y, w, h): (f32, f32, f32, f32)) {
    let width = out.width as usize;
    lay(out, colour, 0.75, |at| {
        let u = ((at % width) as f32 / scale - x) / w;
        let v = ((at / width) as f32 / scale - y) / h;
        let narrow = 0.22 * (1.0 - v);
        let inside = (0.0..1.0).contains(&v) && u > narrow && u < 1.0 - narrow;
        if inside {
            1.0 - v
        } else {
            0.0
        }
    });
}

fn lay(out: &mut Picture, colour: Rgb, part: f32, cover: impl Fn(usize) -> f32) {
    for (at, pixel) in out.pixels.iter_mut().enumerate() {
        let alpha = cover(at) * part;
        if alpha > 0.0 {
            *pixel = crate::material::over(crate::material::premultiplied(colour, alpha), *pixel);
        }
    }
}
