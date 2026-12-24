use std::f32::consts::{PI, TAU};

use crate::{
    house::fill,
    material::{rgb, Kind, Picture, Piece, MARGIN},
    pen::Pen,
};

/// The house with the keyhole, made the way each material is made. `size` is
/// that of the tile. A small one has no tile, only the house.
pub fn logo(kind: Kind, dark: bool, size: f32, scale: f32, tile: bool) -> Picture {
    // Drawn on a field of 100 by 100.
    let big = scale * size / 100.0;
    let mut out = match tile {
        true => ground(kind, dark, big),
        false => Picture::new(
            ((100.0 + 2.0 * MARGIN) * big).ceil() as u32,
            ((100.0 + 2.0 * MARGIN) * big).ceil() as u32,
        ),
    };
    // Without a tile the house has all the room.
    let grow = if tile { 1.0 } else { 1.42 };
    let at = move |x: f32| 50.0 + (x - 50.0) * grow;
    let hole = move |pen: &mut Pen| keyhole_shape(pen, grow);
    let cut = move |pen: &mut Pen| {
        // Both parts at once would leave their edge between them.
        let (w, y) = (4.6 * grow, at(56.5));
        pen.arc(50.0, y, 7.6 * grow, 7.6 * grow, 0.0, TAU);
        pen.close();
        pen.cut_out();
        pen.to(50.0 - w * 0.62, y + 3.0 * grow);
        pen.line(50.0 + w * 0.62, y + 3.0 * grow);
        pen.line(50.0 + w * 1.25, y + 17.0 * grow);
        pen.line(50.0 - w * 1.25, y + 17.0 * grow);
        pen.close();
        pen.cut_out();
    };
    let mut lay = |piece: Piece| out.lay(&piece.paint(), 0, 0);
    let made = (kind, dark, big, grow);
    match kind {
        // One body of cobalt glaze, thick and round. The keyhole shows the
        // white under it.
        Kind::Porcelain => {
            let shape = |pen: &mut Pen| {
                soft_house(pen, &at, 9.0 * grow);
            };
            lay(Piece {
                round: 9.0 * grow,
                carve: Some(&hole),
                ..part(made, &shape)
            });
        }
        // Two panes: the roof lies over the walls, and where they cross their
        // colours add up.
        Kind::Glass => {
            let walls = |pen: &mut Pen| {
                pen.round_box(at(27.0), at(44.0), 46.0 * grow, 36.0 * grow, 4.0 * grow);
                pen.fill();
                cut(pen);
            };
            let roof = |pen: &mut Pen| {
                pen.to(at(50.0), at(18.0));
                pen.line(at(82.0), at(45.0));
                pen.line(at(76.0), at(53.0));
                pen.line(at(24.0), at(53.0));
                pen.line(at(18.0), at(45.0));
                pen.close();
                pen.fill();
                cut(pen);
            };
            lay(part(made, &walls));
            lay(Piece {
                // A small pane needs more colour to be seen.
                on: !tile,
                tone: (!tile).then(|| rgb(if dark { 0x9fd2ff } else { 0x5b95f2 })),
                shadow: false,
                tint: Some(rgb(if dark { 0xbfe0ff } else { 0x2f74ea })),
                ..part(made, &roof)
            });
        }
        // Folded out of one sheet: the walls, and the roof turned down over
        // them.
        Kind::Paper => {
            let middle = 50.0;
            let walls = |pen: &mut Pen| {
                pen.fill_box(at(27.0), at(40.0), 46.0 * grow, 40.0 * grow);
                cut(pen);
            };
            let roof = |pen: &mut Pen| {
                pen.to(at(50.0), at(17.0));
                pen.line(at(84.0), at(47.0));
                pen.line(at(73.0), at(47.0));
                pen.line(at(50.0), at(41.0));
                pen.line(at(27.0), at(47.0));
                pen.line(at(16.0), at(47.0));
                pen.close();
                pen.fill();
            };
            let fold = move |u: f32| if u < middle { 0.12 } else { -0.95 };
            let bright = move |u: f32| if u < middle { 0.3 } else { -0.5 };
            lay(Piece {
                fold: Some(&fold),
                ..part(made, &walls)
            });
            lay(Piece {
                fold: Some(&bright),
                ..part(made, &roof)
            });
        }
        // Two strokes of the brush: one goes over the roof, one round the
        // walls. The keyhole is a dot with its tail.
        Kind::Ink => {
            let roof = |pen: &mut Pen| {
                stroke(
                    pen,
                    &[
                        (17.0, 49.0),
                        (34.0, 33.0),
                        (50.0, 19.0),
                        (67.0, 33.0),
                        (85.0, 51.0),
                    ]
                    .map(|(x, y)| (at(x), at(y))),
                    &[2.2, 8.2, 9.6, 8.0, 1.6].map(|w| w * grow),
                );
            };
            let walls = |pen: &mut Pen| {
                stroke(
                    pen,
                    &[
                        (29.0, 48.0),
                        (28.5, 66.0),
                        (31.5, 78.0),
                        (50.0, 80.0),
                        (69.0, 78.0),
                        (71.5, 65.0),
                        (71.0, 50.0),
                    ]
                    .map(|(x, y)| (at(x), at(y))),
                    &[6.4, 6.0, 6.4, 5.2, 6.4, 5.6, 2.0].map(|w| w * grow),
                );
            };
            lay(part(made, &walls));
            lay(Piece {
                across: true,
                ..part(made, &roof)
            });
            let red = rgb(if dark { 0xe2553f } else { 0xb5301f });
            lay(Piece {
                tone: Some(red),
                shadow: false,
                ..part(made, &hole)
            });
        }
        // One slip of lacquer, polished until the coats show at its edge. The
        // keyhole goes down to the gold, or in gold leaf to the cinnabar.
        Kind::Lacquer => {
            let shape = |pen: &mut Pen| {
                soft_house(pen, &at, 4.5 * grow);
            };
            lay(Piece {
                round: 7.0 * grow,
                mark: Some(rgb(if dark { 0x8f1a0e } else { 0xf0bf5a })),
                carve: Some(&hole),
                ..part(made, &shape)
            });
        }
        // Knitted, with snow on the roof.
        Kind::Wool => {
            let shape = |pen: &mut Pen| {
                soft_house(pen, &at, 8.0 * grow);
            };
            lay(Piece {
                round: 8.0 * grow,
                mark: Some(rgb(0xf7f4ea)),
                carve: Some(&hole),
                ..part(made, &shape)
            });
            let snow = |pen: &mut Pen| {
                pen.to(at(15.0), at(47.0));
                pen.quad(at(17.0), at(39.0), at(27.0), at(32.0));
                pen.line(at(43.0), at(18.0));
                pen.quad(at(50.0), at(12.5), at(57.0), at(18.0));
                pen.line(at(73.0), at(32.0));
                pen.quad(at(83.0), at(39.0), at(85.0), at(47.0));
                // The rim hangs down in bows.
                for (x, y, cx, cy) in [
                    (71.0, 41.0, 79.0, 53.5),
                    (57.5, 31.0, 63.0, 44.0),
                    (42.5, 31.0, 50.0, 38.5),
                    (29.0, 41.0, 37.0, 44.0),
                    (15.0, 47.0, 21.0, 53.5),
                ] {
                    pen.quad(at(cx), at(cy), at(x), at(y));
                }
                pen.close();
                pen.fill();
            };
            lay(Piece {
                on: false,
                tint: Some(rgb(0xf7f4ea)),
                round: 5.0 * grow,
                ..part(made, &snow)
            });
        }
    }
    out
}

/// What fills the keyhole of a logo without a tile: the light inside the house.
/// It is as large as that logo, so it goes on top of it.
pub fn keyhole(kind: Kind, dark: bool, size: f32, scale: f32) -> Picture {
    let grow = 1.42;
    let shape = |pen: &mut Pen| keyhole_shape(pen, grow);
    let tone = match kind {
        Kind::Porcelain | Kind::Glass => 0xf6f9ff,
        Kind::Paper => 0xffd27a,
        Kind::Ink if dark => 0xe2553f,
        Kind::Ink => 0xb5301f,
        Kind::Wool => 0xf2c14b,
        Kind::Lacquer if dark => 0xc8301c,
        Kind::Lacquer => 0xffcf6a,
    };
    Piece {
        tone: Some(rgb(tone)),
        round: 3.0,
        shadow: false,
        ..part((kind, dark, scale * size / 100.0, grow), &shape)
    }
    .paint()
}

fn keyhole_shape(pen: &mut Pen, grow: f32) {
    let (w, y) = (4.6 * grow, 50.0 + 6.5 * grow);
    pen.arc(50.0, y, 7.6 * grow, 7.6 * grow, 0.0, TAU);
    pen.close();
    pen.fill();
    pen.to(50.0 - w * 0.62, y + 3.0 * grow);
    pen.line(50.0 + w * 0.62, y + 3.0 * grow);
    pen.line(50.0 + w * 1.25, y + 17.0 * grow);
    pen.line(50.0 - w * 1.25, y + 17.0 * grow);
    pen.close();
    pen.fill();
}

/// A part of the house, in the colour of the material.
fn part(
    (kind, dark, scale, grow): (Kind, bool, f32, f32),
    shape: &(dyn Fn(&mut Pen) + Sync),
) -> Piece<'_> {
    Piece {
        round: 6.0 * grow,
        seed: 3.0,
        on: true,
        fray: 0.4,
        ..Piece::new(kind, dark, scale, (100.0, 100.0), shape)
    }
}

/// What the house stands on.
fn ground(kind: Kind, dark: bool, scale: f32) -> Picture {
    let corner = kind.of([26.0, 24.0, 5.0, 6.0, 22.0, 14.0]);
    let shape = |pen: &mut Pen| {
        pen.round_box(2.0, 2.0, 96.0, 96.0, corner);
        pen.fill();
    };
    // Ink needs a sheet to be on.
    let made = if kind == Kind::Ink { Kind::Paper } else { kind };
    let tint = match (kind, dark) {
        (Kind::Ink, false) => Some(rgb(0xfafaf7)),
        (Kind::Ink, true) => Some(rgb(0x191a1e)),
        (Kind::Wool, false) => Some(rgb(0x2f6a55)),
        (Kind::Lacquer, true) => Some(rgb(0x1c0e0a)),
        _ => None,
    };
    let ring = move |pen: &mut Pen| {
        pen.line = 1.6;
        pen.strength = 0.75;
        pen.round_box(8.0, 8.0, 84.0, 84.0, corner - 6.0);
        pen.stroke();
    };
    let mut piece = Piece {
        round: kind.of([14.0, 12.0, 4.0, 4.0, 12.0, 7.0]),
        tint,
        seed: 8.0,
        // As a line of cobalt runs round the foot of a bowl.
        carve: (kind == Kind::Porcelain).then_some(&ring),
        mark: Some(fill(kind, dark)),
        ..Piece::new(
            made,
            dark && kind != Kind::Ink,
            scale,
            (100.0, 100.0),
            &shape,
        )
    };
    if kind == Kind::Porcelain && dark {
        piece.mark = Some(rgb(0x6f93e6));
    }
    piece.paint()
}

/// The outline of the logo, with corners that are `r` round.
fn soft_house(pen: &mut Pen, at: &dyn Fn(f32) -> f32, r: f32) {
    // A thick line round a smaller house has round corners outside.
    pen.line = 2.0 * r;
    let (left, right, low) = (at(18.5) + r, at(81.5) - r, at(81.0) - r);
    let (top, eaves) = (at(16.5) + r, at(45.0));
    let path = |pen: &mut Pen| {
        pen.to(at(50.0), top);
        pen.line(right, eaves);
        pen.line(right, low);
        pen.line(left, low);
        pen.line(left, eaves);
        pen.close();
    };
    path(pen);
    pen.stroke();
    path(pen);
    pen.fill();
}

/// A brush that goes through the points and is pressed as hard as `wide` says.
fn stroke(pen: &mut Pen, points: &[(f32, f32)], wide: &[f32]) {
    const STEPS: usize = 14;
    let point = |at: isize| points[at.clamp(0, points.len() as isize - 1) as usize];
    for part in 0..points.len() - 1 {
        let around = [-1, 0, 1, 2].map(|by| point(part as isize + by));
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            let along = |pick: fn((f32, f32)) -> f32| {
                let [a, b, c, d] = around.map(pick);
                b + 0.5
                    * t
                    * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
            };
            let ease = (1.0 - (t * PI).cos()) / 2.0;
            let r = wide[part] + (wide[part + 1] - wide[part]) * ease;
            pen.arc(along(|p| p.0), along(|p| p.1), r, r, 0.0, TAU);
            pen.close();
            pen.fill();
        }
    }
}
