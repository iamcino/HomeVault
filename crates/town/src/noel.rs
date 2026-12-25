//! What is only there at Christmas, all of it knitted.

use std::f32::consts::{PI, TAU};

use crate::{
    house::{flat, glow},
    material::{rgb, Kind, Picture, Piece, Rgb, MARGIN},
    pen::Pen,
    tet,
};

pub(crate) const SNOW: Rgb = rgb(0xf7f4ea);
const RED: Rgb = rgb(0xc4302a);
const GOLD: Rgb = rgb(0xf0b53c);
const GREEN: Rgb = rgb(0x2f8a5f);
const BROWN: Rgb = rgb(0x9a6743);
const DARK_BROWN: Rgb = rgb(0x6b4329);
const SKIN: Rgb = rgb(0xf0bd98);
const COAL: Rgb = rgb(0x22302c);

/// Things to put into the town: four at Christmas, and four at Tết in the same
/// places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decor {
    /// Santa Claus, on his way.
    Sleigh,
    /// The large tree of the town.
    Tree,
    Snowman,
    Presents,
    /// Swallows by day, fireworks by night.
    Sky,
    /// A peach tree in bloom.
    Peach,
    /// The pot in which the cakes of the new year boil through the night.
    Pot,
    /// Those cakes, and a red envelope.
    Cakes,
}

impl Decor {
    pub const ALL: [Decor; 8] = [
        Decor::Sleigh,
        Decor::Tree,
        Decor::Snowman,
        Decor::Presents,
        Decor::Sky,
        Decor::Peach,
        Decor::Pot,
        Decor::Cakes,
    ];

    /// The one that has this place in the town: what is in the sky, the large
    /// tree, and two for the front row.
    pub fn of(kind: Kind, place: usize) -> Self {
        let first = if kind == Kind::Lacquer { 4 } else { 0 };
        Self::ALL[first + place.min(3)]
    }

    pub fn size(self) -> (f32, f32) {
        match self {
            Decor::Sleigh | Decor::Sky => (430.0, 128.0),
            Decor::Tree | Decor::Peach => (130.0, 190.0),
            Decor::Snowman | Decor::Pot => (44.0, 60.0),
            Decor::Presents | Decor::Cakes => (54.0, 40.0),
        }
    }

    pub fn kind(self) -> Kind {
        match self {
            Decor::Sleigh | Decor::Tree | Decor::Snowman | Decor::Presents => Kind::Wool,
            _ => Kind::Lacquer,
        }
    }

    pub fn paint(self, dark: bool, scale: f32) -> Picture {
        let (w, h) = self.size();
        let pixels = |length: f32| ((length + 2.0 * MARGIN) * scale).ceil() as u32;
        let mut work = Work {
            kind: self.kind(),
            out: Picture::new(pixels(w), pixels(h)),
            size: (w, h),
            dark,
            scale,
        };
        match self {
            Decor::Sleigh => sleigh(&mut work),
            Decor::Tree => town_tree(&mut work),
            Decor::Snowman => snowman(&mut work),
            Decor::Presents => presents(&mut work),
            Decor::Sky => tet::sky(&mut work),
            Decor::Peach => tet::peach(&mut work),
            Decor::Pot => tet::pot(&mut work),
            Decor::Cakes => tet::cakes(&mut work),
        }
        work.out
    }
}

/// A picture that is put together from pieces of one colour each.
pub(crate) struct Work {
    pub kind: Kind,
    pub out: Picture,
    pub size: (f32, f32),
    pub dark: bool,
    pub scale: f32,
}

impl Work {
    pub fn make(&mut self, colour: Rgb, round: f32, draw: &(dyn Fn(&mut Pen) + Sync)) {
        let piece = Piece {
            round,
            tone: Some(colour),
            on: true,
            ..Piece::new(self.kind, self.dark, self.scale, self.size, draw)
        };
        self.out.lay(&piece.paint(), 0, 0);
    }

    /// A thread, or something too small to show its material.
    pub fn draw(&mut self, colour: Rgb, draw: &dyn Fn(&mut Pen)) {
        flat(&mut self.out, self.scale, colour, 1.0, draw);
    }
}

pub(crate) fn round(pen: &mut Pen, x: f32, y: f32, rx: f32, ry: f32) {
    pen.arc(x, y, rx, ry, 0.0, TAU);
    pen.close();
    pen.fill();
}

pub(crate) fn along(pen: &mut Pen, wide: f32, points: &[(f32, f32)]) {
    pen.line = wide;
    for (at, (x, y)) in points.iter().enumerate() {
        match at {
            0 => pen.to(*x, *y),
            _ => pen.line(*x, *y),
        }
    }
    pen.stroke();
}

pub(crate) fn star(pen: &mut Pen, x: f32, y: f32, r: f32) {
    for at in 0..10 {
        let far = if at % 2 == 0 { r } else { r * 0.46 };
        let angle = at as f32 * PI / 5.0 - PI / 2.0;
        let (x, y) = (x + far * angle.cos(), y + far * angle.sin());
        match at {
            0 => pen.to(x, y),
            _ => pen.line(x, y),
        }
    }
    pen.close();
    pen.fill();
}

/// Small lights, one colour after the other. They shine in the dark.
pub(crate) fn lights(out: &mut Picture, dark: bool, scale: f32, r: f32, places: &[(f32, f32)]) {
    let colours = match dark {
        true => [rgb(0xff6a58), rgb(0xffd166), rgb(0x6fe0a4)],
        false => [rgb(0xd1332a), rgb(0xeaa21f), rgb(0x23875a)],
    };
    for (first, colour) in colours.into_iter().enumerate() {
        let draw = |pen: &mut Pen| {
            for (x, y) in places.iter().skip(first).step_by(3) {
                round(pen, *x, *y, r, r * 1.15);
            }
        };
        if dark {
            glow(out, scale, colour, 0.8, r * 2.6, &draw);
        }
        flat(out, scale, colour, 1.0, &draw);
    }
    let shine = |pen: &mut Pen| {
        for (x, y) in places {
            round(pen, x - r * 0.3, y - r * 0.4, r * 0.3, r * 0.3);
        }
    };
    flat(out, scale, rgb(0xffffff), 0.7, &shine);
}

/// A ring of fir with berries and a bow.
pub(crate) fn wreath(out: &mut Picture, dark: bool, scale: f32, (x, y): (f32, f32), r: f32) {
    let ring = |pen: &mut Pen| {
        pen.line = r * 0.62;
        pen.arc(x, y, r, r, 0.0, TAU);
        pen.stroke();
    };
    flat(
        out,
        scale,
        rgb(if dark { 0x3fa878 } else { 0x1f6a4a }),
        1.0,
        &ring,
    );
    let berries = |pen: &mut Pen| {
        for at in 0..6 {
            let angle = at as f32 * TAU / 6.0 - 0.5;
            let (x, y) = (x + r * angle.cos(), y + r * angle.sin());
            round(pen, x, y, r * 0.16, r * 0.16);
        }
    };
    flat(out, scale, GOLD, 1.0, &berries);
    let bow = |pen: &mut Pen| {
        let y = y + r;
        for side in [-1.0, 1.0] {
            pen.to(x, y);
            pen.line(x + side * r * 0.62, y - r * 0.34);
            pen.line(x + side * r * 0.62, y + r * 0.34);
            pen.close();
            pen.fill();
        }
    };
    flat(
        out,
        scale,
        rgb(if dark { 0xff7a69 } else { 0xe04a3e }),
        1.0,
        &bow,
    );
}

/// One jump of a reindeer that looks to the right.
fn reindeer(work: &mut Work, x: f32, y: f32, first: bool) {
    let far = |pen: &mut Pen| {
        along(
            pen,
            4.0,
            &[
                (x + 13.0, y + 34.0),
                (x + 4.0, y + 45.0),
                (x - 6.0, y + 47.0),
            ],
        );
        along(
            pen,
            4.0,
            &[
                (x + 40.0, y + 34.0),
                (x + 53.0, y + 38.0),
                (x + 56.0, y + 47.0),
            ],
        );
    };
    work.make(DARK_BROWN, 2.0, &far);
    let horns = |pen: &mut Pen| {
        along(
            pen,
            2.6,
            &[
                (x + 52.0, y + 9.0),
                (x + 47.0, y - 1.0),
                (x + 49.0, y - 11.0),
            ],
        );
        along(pen, 2.2, &[(x + 47.0, y - 1.0), (x + 40.0, y - 6.0)]);
        along(
            pen,
            2.6,
            &[
                (x + 55.0, y + 9.0),
                (x + 57.0, y - 1.0),
                (x + 63.0, y - 9.0),
            ],
        );
        along(pen, 2.2, &[(x + 57.0, y - 1.0), (x + 55.0, y - 8.0)]);
    };
    work.draw(rgb(if work.dark { 0xd9b48c } else { 0x7a4d2e }), &horns);
    let body = |pen: &mut Pen| {
        round(pen, x + 26.0, y + 28.0, 19.0, 10.5);
        pen.to(x + 34.0, y + 24.0);
        pen.line(x + 46.0, y + 8.0);
        pen.line(x + 56.0, y + 13.0);
        pen.line(x + 44.0, y + 34.0);
        pen.close();
        pen.fill();
        round(pen, x + 56.0, y + 13.0, 9.5, 6.4);
        along(pen, 4.6, &[(x + 47.0, y + 9.0), (x + 41.0, y + 6.0)]);
        along(
            pen,
            4.6,
            &[
                (x + 17.0, y + 34.0),
                (x + 9.0, y + 42.0),
                (x + 1.0, y + 41.0),
            ],
        );
        along(
            pen,
            4.6,
            &[
                (x + 37.0, y + 35.0),
                (x + 48.0, y + 42.0),
                (x + 49.0, y + 51.0),
            ],
        );
    };
    work.make(BROWN, 5.0, &body);
    work.draw(SNOW, &|pen| round(pen, x + 7.0, y + 22.0, 4.0, 3.2));
    // The collar with its bell.
    work.draw(RED, &|pen| {
        along(pen, 4.4, &[(x + 39.0, y + 17.0), (x + 50.0, y + 24.0)])
    });
    work.draw(GOLD, &|pen| round(pen, x + 50.0, y + 27.0, 2.8, 2.8));
    work.draw(COAL, &|pen| round(pen, x + 56.0, y + 11.0, 1.5, 1.7));
    let nose = |pen: &mut Pen| round(pen, x + 66.0, y + 13.5, 3.2, 3.2);
    if first && work.dark {
        glow(&mut work.out, work.scale, rgb(0xff5040), 0.9, 9.0, &nose);
    }
    let colour = if first { rgb(0xf04a3a) } else { COAL };
    work.draw(colour, &nose);
}

fn santas_face(pen: &mut Pen) {
    pen.to(150.0, 29.5);
    pen.line(169.0, 28.5);
    pen.quad(170.5, 31.0, 169.5, 34.0);
    pen.quad(159.0, 41.0, 150.0, 35.0);
    pen.close();
    pen.fill();
}

fn sleigh(work: &mut Work) {
    // The way he came: a running stitch.
    let thread = rgb(if work.dark { 0xb7ccc3 } else { 0x6f9685 });
    let way = |pen: &mut Pen| {
        pen.line = 2.0;
        for at in 0..7 {
            let point = |x: f32| (x, 118.0 - 22.0 * (x / 92.0 * PI / 2.0).sin());
            let from = at as f32 * 13.0;
            let (a, b) = (point(from), point(from + 7.0));
            pen.strength = 0.25 + at as f32 * 0.1;
            pen.to(a.0, a.1);
            pen.line(b.0, b.1);
            pen.stroke();
        }
    };
    work.draw(thread, &way);
    // The reins go behind everyone.
    let reins = |pen: &mut Pen| {
        pen.line = 1.8;
        pen.to(166.0, 66.0);
        pen.quad(240.0, 88.0, 296.0, 52.0);
        pen.stroke();
        pen.to(166.0, 66.0);
        pen.quad(300.0, 84.0, 392.0, 38.0);
        pen.stroke();
    };
    work.draw(GOLD, &reins);
    // The sack, full of presents.
    let boxes = |pen: &mut Pen| {
        pen.fill_box(108.0, 22.0, 17.0, 20.0);
    };
    work.make(GOLD, 3.0, &boxes);
    work.draw(RED, &|pen| pen.fill_box(114.5, 22.0, 4.0, 20.0));
    work.make(RED, 3.0, &|pen| pen.fill_box(124.0, 28.0, 14.0, 16.0));
    work.draw(SNOW, &|pen| pen.fill_box(129.5, 28.0, 3.2, 16.0));
    let sack = |pen: &mut Pen| {
        pen.to(103.0, 78.0);
        pen.quad(96.0, 48.0, 108.0, 38.0);
        pen.line(136.0, 38.0);
        pen.quad(148.0, 52.0, 140.0, 78.0);
        pen.close();
        pen.fill();
    };
    work.make(GREEN, 9.0, &sack);
    // Santa Claus.
    let coat = |pen: &mut Pen| {
        pen.to(142.0, 82.0);
        pen.quad(140.0, 48.0, 156.0, 44.0);
        pen.quad(174.0, 48.0, 174.0, 82.0);
        pen.close();
        pen.fill();
    };
    work.make(RED, 8.0, &coat);
    work.make(RED, 3.5, &|pen| {
        along(pen, 9.0, &[(158.0, 56.0), (172.0, 62.0)])
    });
    work.make(SNOW, 3.0, &|pen| round(pen, 175.0, 63.0, 5.0, 5.0));
    work.draw(SKIN, &|pen| round(pen, 159.0, 33.0, 10.0, 10.0));
    let beard = |pen: &mut Pen| {
        pen.to(149.0, 34.0);
        pen.quad(159.0, 41.0, 170.0, 33.0);
        pen.quad(173.0, 50.0, 162.0, 55.0);
        pen.quad(148.0, 52.0, 149.0, 34.0);
        pen.close();
        pen.fill();
    };
    work.make(SNOW, 5.0, &beard);
    let hat = |pen: &mut Pen| {
        pen.to(148.0, 27.0);
        pen.quad(148.0, 9.0, 160.0, 8.0);
        pen.quad(148.0, 6.0, 138.0, 16.0);
        pen.quad(146.0, 4.0, 160.0, 5.0);
        pen.quad(171.0, 10.0, 171.0, 26.0);
        pen.close();
        pen.fill();
    };
    work.make(RED, 5.0, &hat);
    work.make(SNOW, 3.0, &|pen| round(pen, 138.0, 17.0, 5.0, 5.0));
    work.make(SNOW, 3.0, &|pen| {
        along(pen, 7.0, &[(149.0, 26.0), (170.0, 25.0)])
    });
    // Out of the shadow of the hat.
    work.draw(SKIN, &santas_face);
    let face = |pen: &mut Pen| {
        round(pen, 160.0, 32.5, 1.4, 1.6);
        round(pen, 166.0, 32.0, 1.4, 1.6);
    };
    work.draw(COAL, &face);
    work.draw(rgb(0xe08468), &|pen| round(pen, 164.5, 36.0, 2.5, 2.1));
    // The sleigh itself, on gold runners.
    let runners = |pen: &mut Pen| {
        pen.line = 4.0;
        pen.to(98.0, 113.0);
        pen.line(186.0, 113.0);
        pen.quad(208.0, 112.0, 205.0, 94.0);
        pen.stroke();
        along(pen, 3.4, &[(118.0, 98.0), (114.0, 113.0)]);
        along(pen, 3.4, &[(168.0, 98.0), (172.0, 113.0)]);
    };
    work.make(GOLD, 2.0, &runners);
    let hull = |pen: &mut Pen| {
        pen.to(94.0, 58.0);
        pen.quad(104.0, 60.0, 106.0, 72.0);
        pen.quad(140.0, 80.0, 172.0, 74.0);
        pen.quad(188.0, 72.0, 190.0, 58.0);
        pen.quad(202.0, 54.0, 203.0, 66.0);
        pen.quad(200.0, 102.0, 172.0, 103.0);
        pen.line(122.0, 103.0);
        pen.quad(96.0, 102.0, 94.0, 58.0);
        pen.close();
        pen.fill();
    };
    work.make(RED, 8.0, &hull);
    let rim = |pen: &mut Pen| {
        pen.line = 5.0;
        pen.to(106.0, 73.0);
        pen.quad(140.0, 81.0, 172.0, 75.0);
        pen.quad(188.0, 73.0, 191.0, 59.0);
        pen.stroke();
    };
    work.make(SNOW, 2.5, &rim);
    work.draw(GOLD, &|pen| star(pen, 146.0, 91.0, 7.0));
    reindeer(work, 246.0, 34.0, false);
    reindeer(work, 344.0, 20.0, true);
}

fn town_tree(work: &mut Work) {
    const TIERS: [(f32, f32, f32); 4] = [
        (16.0, 58.0, 26.0),
        (40.0, 94.0, 38.0),
        (72.0, 132.0, 50.0),
        (106.0, 170.0, 62.0),
    ];
    let middle = 65.0;
    work.make(DARK_BROWN, 4.0, &|pen| {
        pen.fill_box(middle - 7.0, 160.0, 14.0, 28.0);
    });
    for (top, foot, half) in TIERS.into_iter().rev() {
        let tier = |pen: &mut Pen| {
            pen.to(middle, top);
            pen.quad(middle + half * 0.4, foot - 14.0, middle + half, foot);
            // The rim hangs down in bows.
            for at in (0..5).rev() {
                let x = middle - half + at as f32 * half * 0.4;
                pen.quad(x + half * 0.2, foot + 9.0, x, foot);
            }
            pen.quad(middle - half * 0.4, foot - 14.0, middle, top);
            pen.close();
            pen.fill();
        };
        let snow = |pen: &mut Pen| {
            tier(pen);
            pen.erase = true;
            pen.shift(0.0, 9.0);
            tier(pen);
        };
        work.make(rgb(0x2f7a5b), 9.0, &tier);
        work.make(SNOW, 4.0, &snow);
        let count = (half / 8.0) as i32;
        let bulbs: Vec<_> = (0..=count)
            .map(|at| {
                let part = at as f32 / count as f32 * 2.0 - 1.0;
                let sag = (1.0 - part * part) * 9.0;
                (middle + part * half * 0.72, foot - 14.0 + sag)
            })
            .collect();
        let wire = |pen: &mut Pen| along(pen, 1.1, &bulbs);
        work.draw(rgb(0x1a4636), &wire);
        lights(&mut work.out, work.dark, work.scale, 3.2, &bulbs);
    }
    let tip = |pen: &mut Pen| star(pen, middle, 12.0, 14.0);
    if work.dark {
        glow(&mut work.out, work.scale, rgb(0xffd166), 0.8, 14.0, &tip);
    }
    work.make(GOLD, 5.0, &tip);
}

fn snowman(work: &mut Work) {
    let arms = |pen: &mut Pen| {
        along(pen, 2.0, &[(11.0, 33.0), (2.0, 24.0)]);
        along(pen, 2.0, &[(33.0, 33.0), (42.0, 25.0)]);
    };
    work.draw(DARK_BROWN, &arms);
    work.make(SNOW, 9.0, &|pen| round(pen, 22.0, 46.0, 15.0, 13.5));
    work.make(SNOW, 7.0, &|pen| round(pen, 22.0, 29.0, 11.0, 10.0));
    work.make(SNOW, 6.0, &|pen| round(pen, 22.0, 14.0, 8.6, 8.4));
    work.make(RED, 2.0, &|pen| {
        along(pen, 4.4, &[(14.0, 21.5), (22.0, 23.0), (30.0, 21.5)])
    });
    work.make(RED, 2.0, &|pen| {
        along(pen, 4.0, &[(27.0, 23.0), (29.0, 33.0)])
    });
    let hat = |pen: &mut Pen| {
        pen.fill_box(16.0, -5.0, 12.0, 11.0);
        pen.fill_box(12.0, 5.0, 20.0, 2.8);
    };
    work.make(COAL, 2.0, &hat);
    work.draw(RED, &|pen| pen.fill_box(16.0, 2.0, 12.0, 2.6));
    let coal = |pen: &mut Pen| {
        round(pen, 19.0, 12.5, 1.2, 1.2);
        round(pen, 25.5, 12.5, 1.2, 1.2);
        round(pen, 22.0, 30.0, 1.2, 1.2);
        round(pen, 22.0, 35.0, 1.2, 1.2);
    };
    work.draw(COAL, &coal);
    let nose = |pen: &mut Pen| {
        pen.to(22.0, 14.0);
        pen.line(31.0, 16.6);
        pen.line(22.0, 17.4);
        pen.close();
        pen.fill();
    };
    work.draw(rgb(0xe9802e), &nose);
}

fn presents(work: &mut Work) {
    for (x, y, w, h, colour, ribbon) in [
        (2.0, 14.0, 24.0, 26.0, RED, SNOW),
        (30.0, 8.0, 18.0, 32.0, GREEN, GOLD),
        (18.0, 24.0, 22.0, 16.0, GOLD, RED),
    ] {
        work.make(colour, 4.0, &|pen| {
            pen.round_box(x, y, w, h, 2.0);
            pen.fill();
        });
        let bow = |pen: &mut Pen| {
            let middle = x + w / 2.0;
            pen.fill_box(middle - 1.6, y, 3.2, h);
            for side in [-1.0, 1.0] {
                pen.line = 1.9;
                pen.to(middle, y);
                pen.quad(middle + side * 9.0, y - 8.0, middle + side * 6.0, y);
                pen.line(middle, y);
                pen.stroke();
            }
        };
        work.draw(ribbon, &bow);
    }
}

/// Snow in the air, `size` large: single stitches, and a few knitted
/// flakes. It can be repeated from side to side.
pub fn snow(dark: bool, size: (f32, f32), scale: f32) -> Picture {
    let mut out = Picture::new((size.0 * scale) as u32, (size.1 * scale) as u32);
    let place = |at: i32, what: i32| crate::material::hash(at * 7 + 3, what * 13 + 1);
    // Without the margin that the pen adds.
    let draw = |pen: &mut Pen| {
        for at in 0..46 {
            let x = 12.0 + place(at, 0) * (size.0 - 24.0) - MARGIN;
            let y = 12.0 + place(at, 1) * (size.1 - 24.0) - MARGIN;
            pen.strength = 0.35 + place(at, 2) * 0.5;
            if at % 6 == 0 {
                let r = 6.0 + place(at, 3) * 4.0;
                pen.line = 1.6;
                for turn in 0..3 {
                    let angle = turn as f32 * PI / 3.0 + PI / 2.0;
                    let (dx, dy) = (angle.cos() * r, angle.sin() * r);
                    pen.to(x - dx, y - dy);
                    pen.line(x + dx, y + dy);
                    pen.stroke();
                    for side in [-1.0, 1.0] {
                        let (bx, by) = (x + side * dx * 0.55, y + side * dy * 0.55);
                        for bend in [-0.8, 0.8] {
                            let angle = angle + bend;
                            pen.to(bx, by);
                            pen.line(
                                bx + side * angle.cos() * r * 0.38,
                                by + side * angle.sin() * r * 0.38,
                            );
                            pen.stroke();
                        }
                    }
                }
            } else {
                let r = 1.2 + place(at, 3) * 1.6;
                round(pen, x, y, r, r);
            }
        }
    };
    if !dark {
        glow(&mut out, scale, rgb(0x5f8a7a), 0.5, 2.4, &draw);
    }
    flat(
        &mut out,
        scale,
        rgb(0xffffff),
        if dark { 0.7 } else { 1.0 },
        &draw,
    );
    out
}
