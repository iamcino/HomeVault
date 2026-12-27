use crate::{
    house::{fill, flat, seed},
    material::{rgb, Kind, Picture, Piece},
    noel,
    pen::Pen,
    tet,
};

/// The hills, from the farthest: their height, and where they start in the
/// town.
pub const HILLS: [(f32, f32); 3] = [(630.0, 110.0), (522.0, 218.0), (360.0, 380.0)];
/// How far they reach beyond the town on the left.
pub const HILL_MARGIN: f32 = 58.0;
/// So many trees look different.
pub const TREES: i32 = 3;

/// One line of hills behind a town that is `width` wide.
pub fn hill(kind: Kind, dark: bool, at: usize, width: f32, scale: f32) -> Picture {
    let at = at.min(HILLS.len() - 1);
    let (from, wave, seed) = [(44.0, 26.0, 1.0), (26.0, 14.0, 2.6), (24.0, 10.0, 4.4)][at];
    let h = HILLS[at].0;
    let tones = kind.of([
        [
            [0xd5e1f6, 0x22305a],
            [0xeaf1fd, 0x1c2748],
            [0xc4d5f2, 0x18213f],
        ],
        [
            [0xcfdcff, 0x21346e],
            [0xe3e6ff, 0x1a2a5c],
            [0xc8d8ff, 0x16224c],
        ],
        [
            [0xe7b98c, 0x4b2411],
            [0xeec89c, 0x3f1e0f],
            [0xd99a6c, 0x34180c],
        ],
        [
            [0xbdbec3, 0x4a4b52],
            [0x9b9ca3, 0x55565d],
            [0x6f7077, 0x3a3b41],
        ],
        [
            [0xc9dbd3, 0x234338],
            [0xf1f3ee, 0xc7d8d0],
            [0xffffff, 0xe4ede8],
        ],
        [
            [0xefdfbf, 0x5a180d],
            [0xe8cd9c, 0x421109],
            [0xdcb27a, 0x290c07],
        ],
    ]);
    // How clear it is in the air between.
    let clear = match kind {
        Kind::Ink => [0.3, 0.16, 0.2],
        Kind::Glass => [0.6, 0.8, 0.9],
        _ => [0.6, 1.0, 1.0],
    }[at];
    let folded = matches!(kind, Kind::Paper | Kind::Glass);
    let step = if folded { 140.0 } else { 14.0 };
    let crest = move |x: f32| {
        from + (x / 210.0 + seed).sin() * wave + (x / 90.0 + seed * 2.0).sin() * wave * 0.35
    };
    let (start, end) = (-40.0, width + 130.0);
    let shape = move |pen: &mut Pen| {
        pen.to(start, h + 30.0);
        let mut x = start;
        while x <= end {
            pen.line(x, crest(x));
            x += step;
        }
        pen.line(end, crest(end));
        pen.line(end, h + 30.0);
        pen.close();
        pen.fill();
    };
    // Thrown terraces, as on the jars of Chu Dau.
    let terraces = move |pen: &mut Pen| {
        pen.line = 1.3;
        pen.strength = 0.38;
        for down in 1..5 {
            let mut x = start;
            pen.to(x, crest(x) + down as f32 * 11.0);
            while x < end {
                x += 14.0;
                pen.line(x, crest(x) + down as f32 * 11.0);
            }
            pen.stroke();
        }
    };
    // Every hill is the edge of one coat, with gold along it.
    let coats = move |pen: &mut Pen| {
        for (down, wide, strength) in [(1.2, 2.2, 1.0), (13.0, 1.2, 0.3), (29.0, 1.2, 0.18)] {
            pen.line = wide;
            pen.strength = strength;
            let mut x = start;
            pen.to(x, crest(x) + down);
            while x < end {
                x += 14.0;
                pen.line(x, crest(x) + down + (x * 0.03 + down).sin() * down * 0.12);
            }
            pen.stroke();
        }
    };
    let carve: Option<&(dyn Fn(&mut Pen) + Sync)> = match kind {
        Kind::Porcelain => Some(&terraces),
        Kind::Lacquer => Some(&coats),
        _ => None,
    };
    let fold = |u: f32| match (u / 140.0).floor() as i32 % 2 {
        0 => -0.05,
        _ => 0.05,
    };
    let mut out = Piece {
        round: 10.0,
        seed,
        across: true,
        tint: Some(rgb(tones[at][usize::from(dark)])),
        fold: Some(&fold),
        carve,
        mark: (kind == Kind::Lacquer).then(|| rgb(0xe6ad4f)),
        ..Piece::new(kind, dark, scale, (width + 80.0, h), &shape)
    }
    .paint();
    for pixel in &mut out.pixels {
        *pixel = pixel.map(|part| (f32::from(part) * clear + 0.5) as u8);
    }
    out
}

/// The sun, or the moon in the dark.
pub fn disc(kind: Kind, dark: bool, scale: f32) -> Picture {
    let shape = |pen: &mut Pen| {
        if dark {
            pen.arc(36.0, 36.0, 34.0, 34.0, 0.5, 5.2);
            pen.quad(22.0, 34.0, 65.0, 54.0);
        } else {
            pen.arc(36.0, 36.0, 34.0, 34.0, 0.0, std::f32::consts::TAU);
        }
        pen.close();
        pen.fill();
    };
    let tone = if dark { 0xe9e9ec } else { 0xb5301f };
    let fold = |u: f32| if u < 36.0 { 0.3 } else { -0.4 };
    Piece {
        round: 14.0,
        on: true,
        tone: match kind {
            Kind::Ink => Some(rgb(tone)),
            // The yarn of the moon was not dyed.
            Kind::Wool if dark => Some(rgb(0xe8dcc0)),
            _ => None,
        },
        fold: Some(&fold),
        ..Piece::new(kind, dark, scale, (72.0, 72.0), &shape)
    }
    .paint()
}

pub fn tree(kind: Kind, dark: bool, which: i32, scale: f32) -> Picture {
    if kind == Kind::Lacquer {
        return tet::tree(dark, which, scale);
    }
    let crowns = [
        (22.0, 34.0, 17.0, 9.0),
        (17.0, 23.0, 12.0, 8.0),
        (27.0, 14.0, 10.0, 7.0),
    ];
    let shape = |pen: &mut Pen| {
        pen.fill_box(20.0, 44.0, 4.0, 16.0);
        match kind {
            Kind::Porcelain | Kind::Ink | Kind::Lacquer => {
                for (x, y, rx, ry) in crowns {
                    pen.arc(x, y, rx, ry, 0.0, std::f32::consts::TAU);
                    pen.close();
                    pen.fill();
                }
            }
            Kind::Glass => {
                for (at, (x, y)) in [
                    (22.0, 0.0),
                    (34.0, 26.0),
                    (28.0, 48.0),
                    (14.0, 48.0),
                    (9.0, 28.0),
                ]
                .into_iter()
                .enumerate()
                {
                    match at {
                        0 => pen.to(x, y),
                        _ => pen.line(x, y),
                    }
                }
                pen.close();
                pen.fill();
            }
            Kind::Paper | Kind::Wool => {
                for (y, w) in [(0.0, 11.0), (14.0, 15.0), (28.0, 19.0)] {
                    pen.to(22.0, y);
                    pen.line(22.0 + w, y + 22.0);
                    pen.line(22.0 - w, y + 22.0);
                    pen.close();
                    pen.fill();
                }
            }
        }
    };
    let curls = |pen: &mut Pen| {
        pen.line = 1.2;
        for ((x, y, ..), r) in crowns.into_iter().zip([5.5, 3.9, 3.3]) {
            pen.arc(x, y, r, r, 0.0, 5.0);
            pen.stroke();
        }
    };
    let tint = kind.of([
        [0xcfdcf6, 0x2c3e6e],
        [0xc3d6ff, 0x3c5fb4],
        [0xc7b06a, 0x6d5a24],
        [0x55565c, 0xc4c5ca],
        [0x2f7a5b, 0x2f7a5b],
        [0x3f5a1c, 0x3f5a1c],
    ]);
    let fold = |u: f32| if u < 22.0 { 0.4 } else { -0.8 };
    let mut out = Piece {
        seed: seed(which.unsigned_abs() + 1),
        tint: Some(rgb(tint[usize::from(dark)])),
        fold: Some(&fold),
        carve: (kind == Kind::Porcelain).then_some(&curls),
        mark: (kind == Kind::Porcelain && !dark).then(|| fill(kind, dark)),
        ..Piece::new(kind, dark, scale, (44.0, 60.0), &shape)
    }
    .paint();
    if kind == Kind::Wool {
        let snow = |pen: &mut Pen| {
            shape(pen);
            pen.erase = true;
            pen.shift(0.0, 5.0);
            shape(pen);
        };
        let snow = Piece {
            round: 2.5,
            tint: Some(noel::SNOW),
            ..Piece::new(kind, dark, scale, (44.0, 60.0), &snow)
        };
        out.lay(&snow.paint(), 0, 0);
        // One of three stays as it grew in the wood.
        if which % TREES != 1 {
            let bulbs = [
                (18.0, 18.0),
                (25.0, 20.0),
                (14.0, 32.0),
                (22.0, 34.0),
                (30.0, 31.0),
                (10.0, 46.0),
                (18.5, 47.0),
                (27.0, 47.0),
                (35.0, 45.0),
            ];
            noel::lights(&mut out, dark, scale, 2.0, &bulbs);
            let tip = |pen: &mut Pen| noel::star(pen, 22.0, 0.0, 6.5);
            flat(&mut out, scale, rgb(0xf0b53c), 1.0, &tip);
        }
    }
    out
}
