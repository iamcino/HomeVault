//! Fills any shape with one of the materials. The distance to the edge
//! gives the height, and the height gives the light: one light for everything,
//! from the upper left.

use crate::pen::Pen;

/// Room for the shadow on every side of a picture.
pub const MARGIN: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Porcelain,
    Glass,
    Paper,
    Ink,
    /// Christmas.
    Wool,
    /// Tết.
    Lacquer,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Porcelain,
        Kind::Glass,
        Kind::Paper,
        Kind::Ink,
        Kind::Wool,
        Kind::Lacquer,
    ];

    /// As Cino UI counts them.
    pub fn from_number(number: i32) -> Self {
        let at = usize::try_from(number).unwrap_or_default();
        Self::ALL.get(at).copied().unwrap_or(Kind::Porcelain)
    }

    /// One of them, in the order of [`Kind::ALL`].
    pub(crate) fn of<T: Copy>(self, all: [T; 6]) -> T {
        all[self as usize]
    }
}

pub type Rgb = [f32; 3];

pub const fn rgb(hex: u32) -> Rgb {
    [
        (hex >> 16 & 255) as f32,
        (hex >> 8 & 255) as f32,
        (hex & 255) as f32,
    ]
}

const WHITE: Rgb = rgb(0xffffff);
const BLACK: Rgb = rgb(0);

/// Lacquer that is one of these is leaf of gold, crushed eggshell or cinnabar.
pub(crate) const LEAF: u32 = 0xdda63c;
pub(crate) const EGG: u32 = 0xf3e8d2;
pub(crate) const CINNABAR: u32 = 0xb0251a;

/// A picture whose colours are multiplied by how much they cover.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

impl Picture {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0; 4]; width as usize * height as usize],
        }
    }

    /// Puts another one on top, `x` and `y` pixels from the corner.
    pub fn lay(&mut self, other: &Picture, x: i32, y: i32) {
        for row in 0..other.height as i32 {
            for column in 0..other.width as i32 {
                let (to_x, to_y) = (x + column, y + row);
                if to_x < 0 || to_y < 0 || to_x >= self.width as i32 || to_y >= self.height as i32 {
                    continue;
                }
                let top = other.pixels[row as usize * other.width as usize + column as usize];
                let at = to_y as usize * self.width as usize + to_x as usize;
                self.pixels[at] = over(top, self.pixels[at]);
            }
        }
    }
}

pub fn over(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let rest = 255 - u32::from(top[3]);
    let mix = |at: usize| top[at].saturating_add(((u32::from(under[at]) * rest + 127) / 255) as u8);
    [mix(0), mix(1), mix(2), mix(3)]
}

pub(crate) fn premultiplied(colour: Rgb, alpha: f32) -> [u8; 4] {
    let alpha = alpha.clamp(0.0, 1.0);
    let part = |one: f32| (one.clamp(0.0, 255.0) * alpha + 0.5) as u8;
    [
        part(colour[0]),
        part(colour[1]),
        part(colour[2]),
        (alpha * 255.0 + 0.5) as u8,
    ]
}

type Draw<'a> = &'a (dyn Fn(&mut Pen) + Sync);

pub struct Piece<'a> {
    pub kind: Kind,
    pub dark: bool,
    /// Pixels for each unit of length.
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    /// What is solid, and what is painted on it.
    pub shape: Draw<'a>,
    pub carve: Option<Draw<'a>>,
    /// How far the edge is round.
    pub round: f32,
    /// In the colour of the material.
    pub on: bool,
    /// How a side of folded paper meets the light, from -1 to 1.
    pub fold: Option<&'a (dyn Fn(f32) -> f32 + Sync)>,
    /// The brush went from side to side.
    pub across: bool,
    pub seed: f32,
    /// Another colour of the material while it is not `on`, or in any case.
    pub tint: Option<Rgb>,
    pub tone: Option<Rgb>,
    /// The colour of what is painted on it.
    pub mark: Option<Rgb>,
    pub shadow: bool,
    /// How far ink runs along the fibres.
    pub fray: f32,
    /// How dry the brush was. A stroke over a large surface is full in the
    /// middle, or it is only stripes.
    pub dry: f32,
}

impl<'a> Piece<'a> {
    pub fn new(kind: Kind, dark: bool, scale: f32, size: (f32, f32), shape: Draw<'a>) -> Self {
        Self {
            kind,
            dark,
            scale,
            width: size.0,
            height: size.1,
            shape,
            carve: None,
            round: 7.0,
            on: false,
            fold: None,
            across: false,
            seed: 1.0,
            tint: None,
            tone: None,
            mark: None,
            shadow: true,
            fray: 1.0,
            dry: 1.0,
        }
    }

    pub fn paint(&self) -> Picture {
        let pixels = |length: f32| ((length + 2.0 * MARGIN) * self.scale).ceil() as u32;
        let (w, h) = (pixels(self.width), pixels(self.height));
        let mut out = Picture::new(w, h);
        let layer = |draw: Draw| {
            let mut pen = Pen::new(w, h, self.scale, MARGIN)?;
            draw(&mut pen);
            Some(pen.cover())
        };
        let Some(solid) = layer(self.shape) else {
            return out;
        };
        let art = self.carve.and_then(layer);
        let (w, h) = (w as usize, h as usize);
        let cover = match self.kind {
            Kind::Ink => self.fray(&solid, w, h),
            _ => solid,
        };
        self.fill(&mut out, &cover, art.as_deref(), w, h);
        self.cast(&mut out, &cover, w, h);
        out
    }

    /// The edge of ink follows the fibres.
    fn fray(&self, solid: &[u8], w: usize, h: usize) -> Vec<u8> {
        let (s, seed) = (self.scale * 2.2, self.seed);
        let far = 3.4 * self.scale * self.fray;
        let mut cover = vec![0; w * h];
        in_rows(&mut cover, w, |y, row| {
            for (x, cover) in row.iter_mut().enumerate() {
                let (u, v) = (x as f32 / s, y as f32 / s);
                let dx = (noise(u + seed * 7.0, v) - 0.5) * far;
                let dy = (noise(u, v + 40.0 + seed * 3.0) - 0.5) * far;
                let near = |at: usize, by: f32, size: usize| {
                    ((at as f32 + by).round().max(0.0) as usize).min(size - 1)
                };
                *cover = solid[near(y, dy, h) * w + near(x, dx, w)];
            }
        });
        cover
    }

    fn fill(&self, out: &mut Picture, cover: &[u8], art: Option<&[u8]>, w: usize, h: usize) {
        let far = distance(cover, w, h);
        let round = self.round * self.scale;
        let mut height: Vec<f32> = far
            .iter()
            .map(|far| {
                let part = 1.0 - (far / round).min(1.0);
                (1.0 - part * part).max(0.0).sqrt() * round
            })
            .collect();
        // The ridge in the middle is smoothed away. A fold stays sharp.
        if self.kind != Kind::Paper {
            let times = (self.round * self.scale * 0.45).max(2.0).round() as usize;
            smooth(&mut height, w, h, times);
        }
        let look = Look::of(self);
        in_rows(&mut out.pixels, w, |y, row| {
            for (x, out) in row.iter_mut().enumerate() {
                let at = y * w + x;
                if cover[at] == 0 {
                    continue;
                }
                let next = |there: bool, at: usize| if there { height[at] } else { 0.0 };
                let left = next(x > 0, at.wrapping_sub(1));
                let right = next(x + 1 < w, at + 1);
                let above = next(y > 0, at.wrapping_sub(w));
                let below = next(y + 1 < h, at + w);
                let (nx, ny) = ((left - right) / 2.0, (above - below) / 2.0);
                let long = (nx * nx + ny * ny + 1.0).sqrt();
                let spot = Spot {
                    x: x as f32 / self.scale - MARGIN,
                    y: y as f32 / self.scale - MARGIN,
                    pixel: (x as i32, y as i32),
                    far: far[at] / self.scale,
                    normal: [nx / long, ny / long, 1.0 / long],
                    cover: f32::from(cover[at]) / 255.0,
                    painted: art.map_or(0.0, |art| f32::from(art[at]) / 255.0),
                };
                let (colour, alpha) = self.colour(&look, &spot);
                *out = premultiplied(colour, alpha);
            }
        });
    }

    fn colour(&self, look: &Look, spot: &Spot) -> (Rgb, f32) {
        let (dark, on, seed) = (self.dark, self.on, self.seed);
        let (u, v, far) = (spot.x, spot.y, spot.far);
        let [nx, ny, nz] = spot.normal;
        let lit = nx * -0.5 + ny * -0.62 + nz * 0.605;
        let edge = (1.0 - far / self.round).max(0.0);
        let painted = spot.painted;
        let facing = nx + ny < 0.0;
        let pick = |light, dim| rgb(if dark { dim } else { light });
        let (mut c, mut k) = (look.base, spot.cover);
        match self.kind {
            Kind::Porcelain => {
                let shade = if dark { 1.1 } else { 0.95 };
                c = mix(c, pick(0x6f93d6, 0), (0.605 - lit).max(0.0) * shade);
                let shine = if on || dark { 0.55 } else { 0.9 };
                c = mix(c, WHITE, (lit - 0.605).max(0.0) * shine);
                if on {
                    let cloud = noise(u / 9.0 + seed, v / 9.0) * 0.3;
                    c = mix(c, pick(0x0c3a94, 0x1d418f), cloud);
                }
                if painted > 0.0 {
                    let wash = if on {
                        0.95
                    } else {
                        0.82 + 0.18 * noise(u / 2.0, v / 2.0)
                    };
                    c = mix(c, look.mark, painted * wash);
                }
                // The window, small and sharp, in the glaze.
                let window = (nx * -0.36 + ny * -0.45 + nz * 0.817).max(0.0).powi(160);
                c = mix(c, WHITE, (window * edge * 5.0).min(1.0) * 0.95);
                if far < 1.1 {
                    let rim = if on { WHITE } else { pick(0xffffff, 0x7f9be0) };
                    c = mix(c, rim, 0.55);
                }
            }
            Kind::Glass => {
                let rim = edge.powf(2.2);
                let face = if on {
                    0.78
                } else if dark {
                    0.16
                } else {
                    0.34
                };
                let base = if on { 0.0 } else { 0.25 };
                c = mix(c, WHITE, (lit - 0.5).max(0.0) * 1.1 + base);
                let deep = if on { 0.4 } else { 0.75 };
                c = mix(c, pick(0x7ea6ee, 0x1a3a86), (0.5 - lit).max(0.0) * deep);
                k *= (face + rim * if dark { 0.5 } else { 0.42 }).min(1.0);
                // Light that leaves on the far side.
                let glow = (nx * 0.5 + ny * 0.62).max(0.0) * edge;
                c = mix(c, WHITE, glow * 0.55);
                if far < 1.2 {
                    c = mix(c, WHITE, if facing { 0.95 } else { 0.5 });
                    k = k.max(spot.cover * if facing { 0.95 } else { 0.55 });
                }
                if painted > 0.0 {
                    c = mix(c, look.mark, painted);
                    k = k.max(painted * spot.cover);
                }
            }
            Kind::Paper => {
                let side = self.fold.map_or(0.0, |fold| fold(u));
                c = match side > 0.0 {
                    true => mix(c, WHITE, side * if dark { 0.1 } else { 0.5 }),
                    false => mix(c, BLACK, -side * if dark { 0.3 } else { 0.13 }),
                };
                let fibre = noise(u / 1.3 + seed * 9.0, v / 14.0) * noise(u / 17.0, v / 1.6 + seed);
                c = mix(c, if on { BLACK } else { rgb(0x8a5a2a) }, fibre * 0.125);
                if on && noise(u / 1.1, v / 1.1 + seed) > 0.86 {
                    c = mix(c, pick(0xe58a68, 0xfff0cf), 0.3);
                }
                if dark {
                    // The lantern behind it.
                    let (lamp, part) = if on { (0xffd694, 0.5) } else { (0x9a5428, 0.3) };
                    c = mix(c, rgb(lamp), part * (1.0 - edge));
                }
                c = mix(c, look.mark, painted * 0.92);
                if far < 0.9 {
                    c = match facing {
                        true => mix(c, WHITE, 0.6),
                        false => mix(c, rgb(0x6b4420), 0.3),
                    };
                }
            }
            Kind::Ink => {
                let hair = match self.across {
                    true => noise(v / 1.15 + seed * 5.0, u / 60.0 + seed),
                    false => noise(u / 1.15 + seed * 5.0, v / 46.0 + seed),
                };
                let dry = match on {
                    true => (hair - 0.8).max(0.0) * 1.4,
                    false => {
                        let part = if self.across { 1.15 } else { 2.3 };
                        let pool = 0.4 + 0.6 * noise(u / 30.0, v / 30.0 + seed);
                        // It runs dry where the stroke ends.
                        let (at, long) = match self.across {
                            true => (u, self.width),
                            false => (v, self.height),
                        };
                        let end = 1.0 - (at.min(long - at) / 46.0).clamp(0.0, 1.0);
                        let dry = self.dry + (1.0 - self.dry) * end * end;
                        (hair - 0.47).max(0.0) * part * pool * dry
                    }
                };
                let wash = match on {
                    // On a large surface the wash runs with the brush, and the
                    // ink gathers at its edge.
                    _ if self.dry < 1.0 => {
                        let (a, b) = if self.across { (u, v) } else { (v, u) };
                        let slow = noise(a / 150.0 + seed, b / 26.0);
                        let fine = noise(a / 60.0, b / 7.0 + seed);
                        let inside = (far / self.round.max(1.0)).clamp(0.0, 1.0);
                        (slow * 0.7 + fine * 0.3) * 0.3 * (0.35 + 0.65 * inside)
                    }
                    true => noise(u / 14.0, v / 14.0 + seed) * 0.16,
                    false => noise(u / 16.0, v / 16.0 + seed) * 0.34,
                };
                c = mix(c, if dark { BLACK } else { WHITE }, wash);
                k *= 1.0 - dry.min(0.92);
                if far < 1.4 {
                    k *= 0.93;
                }
                match self.mark {
                    Some(mark) => c = mix(c, mark, painted),
                    None => k *= 1.0 - painted,
                }
            }
            Kind::Wool => {
                // One stitch is a V.
                const WIDE: f32 = 4.4;
                const HIGH: f32 = 3.7;
                let cx = u.rem_euclid(WIDE) - WIDE / 2.0;
                let cy = (v + cx.abs() * 0.95).rem_euclid(HIGH) - HIGH / 2.0;
                let up = (cy.abs() / (HIGH / 2.0)).powi(2) * 0.75;
                let aside = ((cx.abs() - WIDE / 4.0).abs() / (WIDE / 4.0)).powi(2) * 0.45;
                let stitch = 1.0 - (up + aside).min(1.0);
                if painted > 0.4 {
                    c = look.mark;
                }
                c = mix(c, BLACK, (1.0 - stitch) * if dark { 0.42 } else { 0.24 });
                let bright = if on {
                    0.16
                } else if dark {
                    0.1
                } else {
                    0.3
                };
                c = mix(c, WHITE, stitch * bright);
                c = mix(c, BLACK, (0.55 - lit).max(0.0) * 0.42);
                c = mix(c, WHITE, (lit - 0.605).max(0.0) * 0.35);
                k *= (far / 1.1 + hash(spot.pixel.0, spot.pixel.1) * 0.7).min(1.0);
            }
            Kind::Lacquer => {
                // A hill is brushed with a wide brush, and evenly.
                c = match self.across && self.round > 9.0 {
                    true => mix(c, coat(c, u / 9.0, v / 9.0, seed), 0.4),
                    false => coat(c, u, v, seed),
                };
                c = mix(c, look.mark, painted * 0.95);
                // Ground flat, so only the edge shows how the coats lie on
                // each other: black, cinnabar, gold.
                let thin = (self.round / 6.0).clamp(0.45, 1.3);
                for (at, ring, part) in [
                    (0.5, pick(0x3d150b, 0x050302), 0.7),
                    (1.4, rgb(0xa8210f), 0.55),
                    (2.3, rgb(0xe6ad4f), 0.75),
                ] {
                    let near = 1.0 - ((far / thin - at).abs() - 0.2).max(0.0) / 0.5;
                    c = mix(c, ring, near.clamp(0.0, 1.0) * part);
                }
                // One sharp line of light in the clear coat on top.
                let near = (1.0 - (far / thin - 3.8).abs()).clamp(0.0, 1.0);
                let towards = (nx * -0.57 + ny * -0.82).max(0.0) * 1.4;
                c = mix(
                    c,
                    WHITE,
                    near * towards.min(1.0) * if dark { 0.35 } else { 0.6 },
                );
            }
        }
        (c, k)
    }

    /// The shadow, under everything.
    fn cast(&self, out: &mut Picture, cover: &[u8], w: usize, h: usize) {
        if !self.shadow || (self.kind == Kind::Ink && !self.on) {
            return;
        }
        let (dark, on) = (self.dark, self.on);
        let mut under = Picture::new(w as u32, h as u32);
        let mut lay = |colour: Rgb, part: f32, blur: f32, dx: f32, dy: f32| {
            let soft = blurred(cover, w, h, blur * self.scale / 2.0);
            let (dx, dy) = ((dx * self.scale) as i32, (dy * self.scale) as i32);
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let (from_x, from_y) = (x - dx, y - dy);
                    if from_x < 0 || from_y < 0 {
                        continue;
                    }
                    let alpha = soft[from_y as usize * w + from_x as usize] / 255.0 * part;
                    let at = y as usize * w + x as usize;
                    under.pixels[at] = over(premultiplied(colour, alpha), under.pixels[at]);
                }
            }
        };
        match self.kind {
            Kind::Porcelain | Kind::Wool | Kind::Glass | Kind::Lacquer => {
                let (colour, part) = match (self.kind, dark, on) {
                    (Kind::Porcelain, true, _) => (BLACK, 0.6),
                    (Kind::Porcelain, false, _) => (rgb(0x1e3e82), 0.34),
                    (Kind::Glass, false, true) => (rgb(0x1e5adc), 0.4),
                    (Kind::Glass, false, false) => (rgb(0x3c5aaa), 0.3),
                    (Kind::Wool, false, _) => (rgb(0x14302a), 0.34),
                    (Kind::Lacquer, false, _) => (rgb(0x3b1a0d), 0.34),
                    _ => (BLACK, 0.5),
                };
                lay(colour, part, 7.0, 2.0, 5.0);
                lay(colour, part, 1.6, 0.6, 1.2);
            }
            Kind::Paper => {
                if dark && on {
                    lay(rgb(0xffa050), 0.6, 13.0, 0.0, 0.0);
                }
                let (colour, part) = if dark {
                    (BLACK, 0.55)
                } else {
                    (rgb(0x603610), 0.4)
                };
                lay(colour, part, 3.0, 2.4, 3.0);
            }
            // It runs a little into the paper.
            Kind::Ink => lay(Look::of(self).base, 0.28, 6.0, 0.0, 0.0),
        }
        // Glass lets the light through: no dark shadow under itself.
        if self.kind == Kind::Glass {
            for (one, cover) in under.pixels.iter_mut().zip(cover) {
                let rest = 1.0 - 0.82 * f32::from(*cover) / 255.0;
                *one = one.map(|part| (f32::from(part) * rest) as u8);
            }
        }
        for (top, under) in out.pixels.iter_mut().zip(&under.pixels) {
            *top = over(*top, *under);
        }
    }
}

struct Spot {
    x: f32,
    y: f32,
    pixel: (i32, i32),
    /// From the edge.
    far: f32,
    normal: Rgb,
    cover: f32,
    painted: f32,
}

struct Look {
    base: Rgb,
    mark: Rgb,
}

impl Look {
    fn of(piece: &Piece) -> Self {
        let at = usize::from(piece.dark);
        let (kind, on) = (piece.kind, piece.on);
        let own = match on {
            true => kind.of([
                [0x1c56c4, 0x3a70d8],
                [0x2a70e8, 0x5fb2ff],
                [0xbb3f26, 0xf0a05c],
                [0x0f1013, 0xf6f6f8],
                [0xb9271e, 0xc23027],
                [CINNABAR, LEAF],
            ]),
            false => kind.of([
                [0xfbfdff, 0x26304f],
                [0xdfe9ff, 0x9fc4ff],
                [0xfbf3e2, 0x4a2614],
                [0x2a2b30, 0xd6d7dc],
                [0xf7f4ea, 0x28493f],
                [EGG, 0x5b2a17],
            ]),
        };
        let tint = piece.tint.filter(|_| !on);
        let on_light = piece.dark && { !matches!(kind, Kind::Porcelain | Kind::Wool) };
        let mark = match on {
            true if on_light => rgb(0x1c1008),
            true => WHITE,
            false => rgb(kind.of([
                [0x1c53bd, 0x9dbdff],
                [0x0b4cb8, 0xd6e8ff],
                [0x8f2f1c, 0xffc48c],
                [0xffffff, 0x000000],
                [0xae241b, 0xffb0a2],
                [0x8f1f12, 0xa9481f],
            ])[at]),
        };
        Self {
            base: piece.tone.or(tint).unwrap_or(rgb(own[at])),
            mark: piece.mark.unwrap_or(mark),
        }
    }
}

/// One coat of lacquer: gold is laid on in square leaves, eggshell is crushed
/// into it, and any other colour is deeper where the coat is thick.
fn coat(c: Rgb, u: f32, v: f32, seed: f32) -> Rgb {
    let (x, y) = (u + seed * 3.1, v + seed * 1.7);
    if c == rgb(LEAF) {
        let (a, b) = (x / 13.0, y / 13.0);
        let tone = 0.95 + 0.1 * hash(a.floor() as i32, b.floor() as i32);
        let seam = 1.0 - ((a - a.floor()).min(b - b.floor()) / 0.07).min(1.0);
        return mix(c.map(|one| one * tone), rgb(0xffe9a8), seam * 0.6);
    }
    if c == rgb(EGG) {
        let (x, y) = (x / 5.0, y / 5.0);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let (mut near, mut next) = (9.0f32, 9.0f32);
        for b in j - 1..=j + 1 {
            for a in i - 1..=i + 1 {
                let dx = a as f32 + 0.1 + 0.8 * hash(a, b * 3 + 1) - x;
                let dy = b as f32 + 0.1 + 0.8 * hash(a * 3 + 2, b) - y;
                let far = dx.hypot(dy);
                match far < near {
                    true => (near, next) = (far, near),
                    false => next = next.min(far),
                }
            }
        }
        let crack = 1.0 - ((next - near) / 0.14).min(1.0);
        return mix(c, rgb(0xa58a66), crack * 0.4);
    }
    let thick = noise(x / 11.0, y / 11.0) * 0.65 + noise(x / 4.0, y / 4.0) * 0.35;
    c.map(|one| one * (0.86 + 0.28 * thick))
}

fn mix(a: Rgb, b: Rgb, part: f32) -> Rgb {
    let part = part.clamp(0.0, 1.0);
    [0, 1, 2].map(|at| a[at] + (b[at] - a[at]) * part)
}

/// Looks random, and is the same every time. From 0 to 1.
pub fn hash(x: i32, y: i32) -> f32 {
    let n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n ^ (n >> 16)) as f32 / 4_294_967_296.0
}

fn noise(x: f32, y: f32) -> f32 {
    // Rounding down is a slow call on older processors.
    let down = |one: f32| one as i32 - i32::from(one < (one as i32) as f32);
    let (a, b) = (down(x), down(y));
    let (u, v) = (x - a as f32, y - b as f32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (s, t) = (ease(u), ease(v));
    let (c, d) = (a.wrapping_add(1), b.wrapping_add(1));
    let upper = hash(a, b) * (1.0 - s) + hash(c, b) * s;
    let lower = hash(a, d) * (1.0 - s) + hash(c, d) * s;
    upper * (1.0 - t) + lower * t
}

/// How far each pixel that is covered is from the edge, exactly.
fn distance(cover: &[u8], w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e9;
    let mut far: Vec<f32> = cover
        .iter()
        .map(|cover| if *cover > 127 { FAR } else { 0.0 })
        .collect();
    let long = w.max(h);
    let mut line = vec![0.0f32; long];
    let mut low = vec![0usize; long];
    let mut from = vec![0.0f32; long + 1];
    let mut pass = |start: usize, step: usize, count: usize| {
        for at in 0..count {
            line[at] = far[start + at * step];
        }
        let mut last = 0;
        low[0] = 0;
        from[0] = -FAR;
        from[1] = FAR;
        let meet = |q: usize, p: usize| {
            let (a, b) = (q as f32, p as f32);
            (line[q] + a * a - line[p] - b * b) / (2.0 * a - 2.0 * b)
        };
        for q in 1..count {
            let mut at = meet(q, low[last]);
            while at <= from[last] && last > 0 {
                last -= 1;
                at = meet(q, low[last]);
            }
            last += 1;
            low[last] = q;
            from[last] = at;
            from[last + 1] = FAR;
        }
        let mut now = 0;
        for q in 0..count {
            while from[now + 1] < q as f32 {
                now += 1;
            }
            let away = q as f32 - low[now] as f32;
            far[start + q * step] = away * away + line[low[now]];
        }
    };
    for x in 0..w {
        pass(x, w, h);
    }
    for y in 0..h {
        pass(y * w, 1, w);
    }
    far.iter_mut().for_each(|far| *far = far.sqrt());
    far
}

/// Works on the rows of a large picture side by side.
fn in_rows<T: Send>(all: &mut [T], width: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    const SMALL: usize = 200_000;
    let rows = all.len() / width.max(1);
    let hands = match all.len() < SMALL {
        true => 1,
        false => std::thread::available_parallelism().map_or(1, |many| many.get().min(8)),
    };
    if hands == 1 {
        let rows = all.chunks_mut(width.max(1)).enumerate();
        return rows.for_each(|(y, row)| work(y, row));
    }
    let part = rows.div_ceil(hands);
    std::thread::scope(|scope| {
        for (at, rows) in all.chunks_mut(part * width).enumerate() {
            let work = &work;
            scope.spawn(move || {
                let rows = rows.chunks_mut(width).enumerate();
                rows.for_each(|(y, row)| work(at * part + y, row));
            });
        }
    });
}

fn smooth(height: &mut Vec<f32>, w: usize, h: usize, times: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let mut next = height.clone();
    for _ in 0..times {
        in_rows(&mut next, w, |y, out| {
            if y == 0 || y + 1 == h {
                return;
            }
            let rows = (&height[(y - 1) * w..y * w], &height[y * w..(y + 1) * w]);
            let below = &height[(y + 1) * w..(y + 2) * w];
            for x in 1..w - 1 {
                let here = rows.1[x] * 2.0 + rows.1[x - 1] + rows.1[x + 1];
                out[x] = (here + rows.0[x] + below[x]) / 6.0;
            }
        });
        std::mem::swap(height, &mut next);
    }
}

/// Three boxes in a row are close to a bell.
pub(crate) fn blurred(cover: &[u8], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let mut soft: Vec<f32> = cover.iter().map(|cover| f32::from(*cover)).collect();
    let reach = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    if reach == 0 {
        return soft;
    }
    let mut line = vec![0.0; w.max(h)];
    let mut pass = |soft: &mut [f32], start: usize, step: usize, count: usize| {
        for (at, one) in line[..count].iter_mut().enumerate() {
            *one = soft[start + at * step];
        }
        let line = &line[..count];
        let mut sum: f32 = line.iter().take(reach).sum();
        for at in 0..count {
            sum += line.get(at + reach).copied().unwrap_or_default();
            soft[start + at * step] = sum / (2 * reach + 1) as f32;
            sum -= at.checked_sub(reach).map_or(0.0, |gone| line[gone]);
        }
    };
    for _ in 0..3 {
        (0..w).for_each(|x| pass(&mut soft, x, w, h));
        (0..h).for_each(|y| pass(&mut soft, y * w, 1, w));
    }
    soft
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_distance_is_exact() {
        // A box of 5 by 5 in a field of 9 by 9.
        let inside = |at: usize| (2..7).contains(&at);
        let cover: Vec<u8> = (0..81)
            .map(|at| {
                if inside(at % 9) && inside(at / 9) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let far = distance(&cover, 9, 9);
        assert_eq!((far[0], far[4 * 9 + 4], far[2 * 9 + 2]), (0.0, 3.0, 1.0));
    }

    #[test]
    fn a_blur_keeps_the_weight() {
        let mut cover = vec![0; 41 * 41];
        cover[20 * 41 + 20] = 200;
        let soft = blurred(&cover, 41, 41, 3.0);
        assert!((soft.iter().sum::<f32>() - 200.0).abs() < 0.5);
        assert!(soft[20 * 41 + 20] < 10.0);
    }
}
