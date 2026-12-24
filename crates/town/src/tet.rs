//! What is only there at Tết, all of it in lacquer: gold leaf, cinnabar and
//! crushed eggshell.

use std::f32::consts::{PI, TAU};

use crate::{
    house::{flat, glow},
    material::{hash, rgb, Kind, Picture, Rgb, CINNABAR, EGG, LEAF, MARGIN},
    noel::{along, round, Work},
    pen::Pen,
};

const RED: Rgb = rgb(CINNABAR);
const GOLD: Rgb = rgb(LEAF);
const SHELL: Rgb = rgb(EGG);
const BARK: Rgb = rgb(0x4a2110);
const LEAVES: Rgb = rgb(0x4f6a1e);
const DARK_LEAVES: Rgb = rgb(0x35480f);
const PINK: Rgb = rgb(0xe8697a);
const PALE_PINK: Rgb = rgb(0xf7b3b4);
const YELLOW: Rgb = rgb(0xf6c12f);
const BLACK: Rgb = rgb(0x1a0d09);

/// A lantern of red silk that hangs from `y`. It shines in the dark.
pub(crate) fn lantern(out: &mut Picture, dark: bool, scale: f32, (x, y): (f32, f32), r: f32) {
    let middle = y + r * 1.25;
    let body = |pen: &mut Pen| round(pen, x, middle, r * 1.08, r * 0.88);
    if dark {
        glow(out, scale, rgb(0xff6a30), 0.85, r * 2.6, &body);
    }
    flat(
        out,
        scale,
        rgb(if dark { 0xe8432a } else { 0xc22a18 }),
        1.0,
        &body,
    );
    // The light inside, and the ribs over it.
    let light = |pen: &mut Pen| round(pen, x, middle + r * 0.1, r * 0.5, r * 0.62);
    let (warm, part) = if dark {
        (0xffc25a, 0.75)
    } else {
        (0xf0643a, 0.7)
    };
    flat(out, scale, rgb(warm), part, &light);
    let gold = |pen: &mut Pen| {
        pen.line = (r * 0.14).max(0.5);
        for wide in [0.0, 0.62] {
            pen.arc(x, middle, r * wide, r * 0.86, 0.0, TAU);
            pen.stroke();
        }
        pen.fill_box(x - r * 0.42, middle - r * 1.02, r * 0.84, r * 0.26);
        pen.fill_box(x - r * 0.42, middle + r * 0.76, r * 0.84, r * 0.26);
        along(pen, r * 0.16, &[(x, y), (x, middle - r)]);
        for aside in [-0.24, 0.0, 0.24] {
            let x = x + r * aside;
            along(pen, r * 0.14, &[(x, middle + r), (x, middle + r * 1.75)]);
        }
    };
    flat(out, scale, rgb(0xe9b04c), 1.0, &gold);
}

/// The two lines of a wish on red paper, left and right of a door.
pub(crate) fn couplets(
    out: &mut Picture,
    dark: bool,
    scale: f32,
    (middle, h): (f32, f32),
    size: f32,
) {
    let sheets = |pen: &mut Pen| {
        for x in [middle - 12.6 * size, middle + 8.8 * size] {
            pen.fill_box(x, h - 18.0 * size, 3.8 * size, 15.5 * size);
        }
    };
    flat(
        out,
        scale,
        rgb(if dark { 0xd93a22 } else { 0xbb2414 }),
        1.0,
        &sheets,
    );
    let words = |pen: &mut Pen| {
        for x in [middle - 10.7 * size, middle + 10.7 * size] {
            // Lines close to each other, as signs from afar.
            for at in 0..7 {
                let y = h - (16.6 - at as f32 * 2.1) * size;
                let wide = [1.0, 0.6, 1.0, 0.8][at % 4] * size;
                along(pen, 0.8 * size, &[(x - wide, y), (x + wide, y)]);
            }
        }
    };
    flat(out, scale, rgb(0xffd98a), 1.0, &words);
}

/// Red paper on its corner, with a blossom of gold.
pub(crate) fn wish(out: &mut Picture, dark: bool, scale: f32, (x, y): (f32, f32), r: f32) {
    let sheet = |r: f32| {
        move |pen: &mut Pen| {
            pen.to(x, y - r);
            pen.line(x + r, y);
            pen.line(x, y + r);
            pen.line(x - r, y);
            pen.close();
        }
    };
    let red = rgb(if dark { 0xd23a22 } else { 0xc62a17 });
    flat(out, scale, red, 1.0, &|pen| {
        sheet(r)(pen);
        pen.fill();
    });
    flat(out, scale, rgb(0xf0bf5a), 1.0, &|pen| {
        pen.line = r * 0.07;
        sheet(r * 0.84)(pen);
        pen.stroke();
        blossom(pen, x, y, r * 0.42, 0.0);
    });
    flat(out, scale, red, 1.0, &|pen| {
        round(pen, x, y, r * 0.1, r * 0.1)
    });
}

/// Five round petals.
fn blossom(pen: &mut Pen, x: f32, y: f32, r: f32, turn: f32) {
    for at in 0..5 {
        let angle = turn + at as f32 * TAU / 5.0 - PI / 2.0;
        let (px, py) = (x + angle.cos() * r * 0.56, y + angle.sin() * r * 0.56);
        round(pen, px, py, r * 0.46, r * 0.46);
    }
}

/// Blossoms in their places, with a heart each. `r` is for the largest.
fn blossoms(work: &mut Work, colours: [Rgb; 2], heart: Rgb, r: f32, places: &[(f32, f32)]) {
    let large = |at: usize| r * (0.68 + 0.32 * hash(at as i32, 41));
    for (pale, colour) in colours.into_iter().enumerate() {
        work.draw(colour, &|pen| {
            for (at, (x, y)) in places.iter().enumerate() {
                if usize::from(at % 3 == 1) == pale {
                    blossom(pen, *x, *y, large(at), hash(at as i32, 42) * TAU);
                }
            }
        });
    }
    work.draw(heart, &|pen| {
        for (at, (x, y)) in places.iter().enumerate() {
            round(pen, *x, *y, large(at) * 0.16, large(at) * 0.16);
        }
    });
}

/// A branch and all that grows from it: every part of it, how wide it is, and
/// where flowers can be.
fn grow(
    branches: &mut Vec<([(f32, f32); 3], f32)>,
    flowers: &mut Vec<(f32, f32)>,
    (x, y): (f32, f32),
    (angle, long, wide): (f32, f32, f32),
    (left, seed): (i32, i32),
) {
    let any = |what: i32| hash(seed * 31 + left, what * 17 + 5) - 0.5;
    // It bends once on its way.
    let half = angle + any(1) * 0.9;
    let knee = (x + half.cos() * long * 0.5, y + half.sin() * long * 0.5);
    let end = (
        knee.0 + angle.cos() * long * 0.55,
        knee.1 + angle.sin() * long * 0.55,
    );
    branches.push(([(x, y), knee, end], wide));
    if left <= 2 {
        flowers.push(knee);
        flowers.push(end);
        let aside = (
            end.0 - knee.1.sin() * 3.0,
            (knee.1 + end.1) / 2.0 + any(2) * 6.0,
        );
        flowers.push(aside);
    }
    if left == 0 {
        return;
    }
    let turns: &[f32] = if left % 2 == 0 {
        &[-0.62, 0.55]
    } else {
        &[-0.5, 0.1, 0.66]
    };
    for (at, turn) in turns.iter().enumerate() {
        let at = at as i32;
        let angle = angle + turn + any(at + 3) * 0.4;
        // Branches do not grow into the ground.
        let angle = angle.clamp(-PI - 0.12, 0.12);
        let long = long * (0.72 + any(at + 7) * 0.16);
        grow(
            branches,
            flowers,
            end,
            (angle, long, wide * 0.62),
            (left - 1, seed * 3 + at + 1),
        );
    }
}

fn wood(work: &mut Work, branches: &[([(f32, f32); 3], f32)]) {
    let bark = |pen: &mut Pen| {
        for ([a, b, c], wide) in branches {
            // It gets thinner on its way.
            const STEPS: usize = 6;
            let at = |step: usize| {
                let t = step as f32 / STEPS as f32;
                let on = |a: f32, b: f32, c: f32| {
                    let rest = 1.0 - t;
                    a * rest * rest + 2.0 * b * rest * t + c * t * t
                };
                (on(a.0, b.0, c.0), on(a.1, b.1, c.1))
            };
            for step in 0..STEPS {
                let part = step as f32 / (STEPS - 1) as f32;
                along(pen, wide * (1.0 - 0.36 * part), &[at(step), at(step + 1)]);
            }
        }
    };
    let colour = if work.dark { rgb(0x7f4a25) } else { BARK };
    work.draw(colour, &bark);
}

/// A small tree beside the houses: peach, a kumquat in its pot, or apricot.
pub(crate) fn tree(dark: bool, which: i32, scale: f32) -> Picture {
    let size = (44.0, 60.0);
    let pixels = |length: f32| ((length + 2.0 * MARGIN) * scale).ceil() as u32;
    let mut work = Work {
        kind: Kind::Lacquer,
        out: Picture::new(pixels(size.0), pixels(size.1)),
        size,
        dark,
        scale,
    };
    if which % 3 == 1 {
        kumquat(&mut work);
        return work.out;
    }
    let (mut branches, mut flowers) = (Vec::new(), Vec::new());
    let peach = which % 3 == 0;
    let start = (-PI / 2.0 + if peach { 0.12 } else { -0.16 }, 17.0, 4.2);
    let seed = if peach { 5 } else { 9 };
    grow(&mut branches, &mut flowers, (22.0, 60.0), start, (3, seed));
    wood(&mut work, &branches);
    let (colours, heart) = match peach {
        true => ([PINK, PALE_PINK], rgb(0xffe08a)),
        false => ([YELLOW, rgb(0xffdc6b)], rgb(0xc2431a)),
    };
    let open: Vec<_> = flowers.iter().step_by(2).copied().collect();
    blossoms(&mut work, colours, heart, 4.2, &open);
    work.out
}

fn kumquat(work: &mut Work) {
    let crown = |pen: &mut Pen| {
        for (x, y, r) in [
            (22.0, 11.0, 8.0),
            (15.0, 21.0, 9.0),
            (29.0, 21.0, 9.0),
            (12.0, 33.0, 9.0),
            (32.0, 33.0, 9.0),
            (22.0, 29.0, 11.0),
        ] {
            round(pen, x, y, r, r);
        }
    };
    work.draw(BARK, &|pen| pen.fill_box(20.5, 38.0, 3.0, 9.0));
    work.make(DARK_LEAVES, 4.0, &crown);
    let leaves = |pen: &mut Pen| {
        for at in 0..34 {
            let (x, y) = (5.0 + hash(at, 1) * 34.0, 6.0 + hash(at, 2) * 32.0);
            if ((x - 22.0) / 17.0).hypot((y - 23.0) / 18.0) < 0.95 {
                let turn = hash(at, 3) * 2.0 - 1.0;
                along(pen, 1.8, &[(x, y), (x + 3.2, y + 3.0 * turn)]);
            }
        }
    };
    work.draw(rgb(0x7d942c), &leaves);
    let fruit = [
        (21.0, 8.0),
        (28.0, 14.0),
        (14.0, 17.0),
        (22.0, 20.0),
        (33.0, 22.0),
        (9.0, 27.0),
        (16.0, 29.0),
        (27.0, 29.0),
        (35.0, 33.0),
        (11.0, 37.0),
        (21.0, 36.0),
        (29.0, 38.0),
    ];
    work.draw(rgb(0xe9871c), &|pen| {
        fruit.iter().for_each(|(x, y)| round(pen, *x, *y, 2.5, 2.7));
    });
    work.draw(rgb(0xffd98a), &|pen| {
        fruit
            .iter()
            .for_each(|(x, y)| round(pen, x - 0.8, y - 0.9, 0.7, 0.7));
    });
    let pot = |pen: &mut Pen| {
        pen.fill_box(11.0, 45.0, 22.0, 4.0);
        pen.to(12.5, 49.0);
        pen.line(31.5, 49.0);
        pen.quad(31.0, 58.0, 27.0, 60.0);
        pen.line(17.0, 60.0);
        pen.quad(13.0, 58.0, 12.5, 49.0);
        pen.close();
        pen.fill();
    };
    work.make(RED, 3.0, &pot);
    work.draw(GOLD, &|pen| blossom(pen, 22.0, 54.0, 3.4, 0.0));
}

pub(crate) fn peach(work: &mut Work) {
    let (mut branches, mut flowers) = (Vec::new(), Vec::new());
    // The old trunk turns to one side first.
    branches.push(([(60.0, 190.0), (52.0, 160.0), (64.0, 140.0)], 13.0));
    let up = -PI / 2.0;
    for (from, way, seed) in [
        ((64.0, 142.0), (up - 0.1, 36.0, 9.0), 2),
        ((62.0, 146.0), (up - 0.85, 32.0, 6.0), 4),
        ((64.0, 144.0), (up + 0.8, 34.0, 6.0), 7),
    ] {
        grow(&mut branches, &mut flowers, from, way, (4, seed));
    }
    let inside = |(x, y): &(f32, f32)| (4.0..126.0).contains(x) && (2.0..160.0).contains(y);
    flowers.retain(inside);
    branches.retain(|(points, _)| points.iter().all(|one| inside(one) || one.1 > 150.0));
    wood(work, &branches);
    let buds: Vec<_> = flowers.iter().skip(2).step_by(4).copied().collect();
    work.draw(LEAVES, &|pen| {
        for (x, y) in &buds {
            along(pen, 1.8, &[(*x, *y), (x + 4.0, y - 6.0)]);
        }
    });
    let part = |first: usize| flowers.iter().skip(first).step_by(5).copied();
    let open: Vec<_> = part(0).chain(part(2)).collect();
    blossoms(work, [PINK, PALE_PINK], rgb(0xffe08a), 6.4, &open);
    // Others are still closed.
    work.draw(PINK, &|pen| {
        part(3).for_each(|(x, y)| round(pen, x, y, 1.9, 2.3));
    });
    // Wishes and small lanterns hang in it.
    for (at, (x, y)) in [(30.0, 92.0), (98.0, 84.0), (66.0, 62.0)]
        .into_iter()
        .enumerate()
    {
        if at == 2 {
            envelope(work, (x, y), 1.0);
        } else {
            lantern(&mut work.out, work.dark, work.scale, (x, y), 8.0);
        }
    }
    envelope(work, (112.0, 112.0), 0.9);
    envelope(work, (14.0, 116.0), 0.9);
}

/// Lucky money in red paper, on a thread.
fn envelope(work: &mut Work, (x, y): (f32, f32), size: f32) {
    let (w, h) = (10.0 * size, 15.0 * size);
    work.draw(GOLD, &|pen| along(pen, 0.9, &[(x, y - 8.0 * size), (x, y)]));
    work.make(rgb(0xc62a17), 2.5, &|pen| {
        pen.round_box(x - w / 2.0, y, w, h, 1.0);
        pen.fill();
    });
    work.draw(rgb(0xf0bf5a), &|pen| {
        pen.line = 0.9;
        pen.to(x - w / 2.0 + 0.6, y + 0.8);
        pen.line(x, y + h * 0.32);
        pen.line(x + w / 2.0 - 0.6, y + 0.8);
        pen.stroke();
        blossom(pen, x, y + h * 0.64, 2.9 * size, 0.0);
    });
}

pub(crate) fn pot(work: &mut Work) {
    // Steam, a little to one side.
    let steam = rgb(if work.dark { 0xf0d6a6 } else { 0xb08a5a });
    work.draw(steam, &|pen| {
        pen.strength = 0.5;
        pen.line = 1.6;
        for (x, y) in [(15.0, 17.0), (23.0, 14.0), (30.0, 18.0)] {
            pen.to(x, y);
            pen.curve((x + 5.0, y - 5.0), (x - 4.0, y - 9.0), (x + 2.0, y - 15.0));
            pen.stroke();
        }
    });
    work.draw(BARK, &|pen| {
        along(pen, 3.0, &[(4.0, 58.5), (20.0, 55.5)]);
        along(pen, 3.0, &[(24.0, 55.5), (40.0, 58.5)]);
    });
    let flames = |size: f32| {
        move |pen: &mut Pen| {
            for (x, h) in [(12.0, 11.0), (18.5, 15.0), (25.5, 14.0), (32.0, 11.0)] {
                let (w, h) = (4.0 * size, h * size);
                pen.to(x - w, 57.0);
                pen.quad(x - w, 57.0 - h * 0.5, x + 0.6, 57.0 - h);
                pen.quad(x + w, 57.0 - h * 0.5, x + w, 57.0);
                pen.close();
                pen.fill();
            }
        }
    };
    if work.dark {
        glow(
            &mut work.out,
            work.scale,
            rgb(0xff7a28),
            0.9,
            12.0,
            &flames(1.0),
        );
    }
    work.draw(rgb(0xd6441a), &flames(1.0));
    work.draw(rgb(0xffc84a), &flames(0.6));
    work.draw(rgb(0x8c3518), &|pen| {
        pen.fill_box(5.0, 46.0, 5.0, 13.0);
        pen.fill_box(34.0, 46.0, 5.0, 13.0);
    });
    let body = |pen: &mut Pen| {
        pen.to(4.0, 23.0);
        pen.line(40.0, 23.0);
        pen.line(38.5, 43.0);
        pen.quad(38.0, 48.0, 32.0, 48.0);
        pen.line(12.0, 48.0);
        pen.quad(6.0, 48.0, 5.5, 43.0);
        pen.close();
        pen.fill();
    };
    work.make(rgb(if work.dark { 0x3a1c11 } else { 0x2a140d }), 5.0, &body);
    work.draw(GOLD, &|pen| {
        round(pen, 22.0, 22.6, 20.0, 3.6);
        along(pen, 1.8, &[(3.5, 29.0), (0.8, 31.0), (1.4, 36.0)]);
        along(pen, 1.8, &[(40.5, 29.0), (43.2, 31.0), (42.6, 36.0)]);
    });
    work.draw(rgb(0x5a2a14), &|pen| round(pen, 22.0, 22.0, 18.2, 2.6));
    work.draw(GOLD, &|pen| round(pen, 22.0, 19.6, 3.0, 1.9));
}

pub(crate) fn cakes(work: &mut Work) {
    for (x, y) in [(1.0, 20.0), (22.0, 21.0), (11.0, 2.0)] {
        // Wrapped in green leaves, tied with strips of bamboo.
        work.make(LEAVES, 2.5, &|pen| pen.fill_box(x, y, 20.0, 18.0));
        work.draw(rgb(0x7d942c), &|pen| {
            pen.strength = 0.5;
            along(pen, 1.2, &[(x + 2.0, y + 15.0), (x + 17.0, y + 3.0)]);
        });
        work.draw(SHELL, &|pen| {
            for at in [6.6, 13.4] {
                pen.fill_box(x + at - 0.7, y, 1.4, 18.0);
                pen.fill_box(x, y + at - 1.7, 20.0, 1.4);
            }
        });
    }
    envelope(work, (48.0, 23.0), 1.1);
}

pub(crate) fn sky(work: &mut Work) {
    match work.dark {
        true => fireworks(work),
        false => swallows(work),
    }
}

fn fireworks(work: &mut Work) {
    for (at, (x, y, r, colour, tip)) in [
        (98.0, 62.0, 56.0, GOLD, rgb(0xfff0c0)),
        (226.0, 44.0, 40.0, rgb(0xe2502c), rgb(0xffc06a)),
        (342.0, 66.0, 60.0, rgb(0xf2ddb0), rgb(0xffffff)),
    ]
    .into_iter()
    .enumerate()
    {
        let rays = 22 + at as i32 * 4;
        let ray = |one: i32, part: f32| {
            let angle = one as f32 * TAU / rays as f32;
            let long = r * part * (0.8 + 0.2 * hash(one, at as i32 + 51));
            // The sparks begin to fall.
            let fall = part * part * r * 0.14;
            (x + angle.cos() * long, y + angle.sin() * long + fall)
        };
        let draw = |pen: &mut Pen| {
            for one in 0..rays {
                for (step, strength) in [(0.24, 0.3), (0.45, 0.6), (0.66, 0.9)] {
                    let (a, b) = (ray(one, step), ray(one, step + 0.17));
                    pen.strength = strength;
                    along(pen, 1.0 + step, &[a, b]);
                }
            }
        };
        glow(&mut work.out, work.scale, colour, 0.5, 9.0, &draw);
        work.draw(colour, &draw);
        work.draw(tip, &|pen| {
            for one in 0..rays {
                let (x, y) = ray(one, 0.97);
                round(pen, x, y, 1.7, 1.7);
                if one % 2 == 0 {
                    let (x, y) = ray(one, 0.56);
                    round(pen, x, y, 1.0, 1.0);
                }
            }
        });
    }
}

fn swallows(work: &mut Work) {
    // Where each flies, how large it is, and how it leans.
    for (x, y, size, turn) in [
        (352.0f32, 40.0f32, 1.25f32, -0.24f32),
        (246.0, 66.0, 0.95, -0.12),
        (286.0, 22.0, 0.72, -0.34),
        (152.0, 48.0, 0.78, -0.2),
        (178.0, 96.0, 0.62, -0.05),
        (74.0, 78.0, 0.55, -0.26),
    ] {
        let at = |u: f32, v: f32| {
            let (sin, cos) = turn.sin_cos();
            (
                x + (u * cos - v * sin) * size,
                y + (u * sin + v * cos) * size,
            )
        };
        let leaf = |pen: &mut Pen, points: [(f32, f32); 4]| {
            let [a, b, c, d] = points.map(|(u, v)| at(u, v));
            pen.to(a.0, a.1);
            pen.quad(b.0, b.1, c.0, c.1);
            pen.quad(d.0, d.1, a.0, a.1);
            pen.close();
            pen.fill();
        };
        let bird = |pen: &mut Pen| {
            leaf(pen, [(30.0, 0.0), (8.0, -10.0), (-20.0, 2.0), (8.0, 9.0)]);
            // Long wings, and a tail like a fork.
            leaf(
                pen,
                [(16.0, -2.0), (4.0, -26.0), (-26.0, -34.0), (-6.0, -14.0)],
            );
            leaf(pen, [(14.0, 2.0), (8.0, 20.0), (-16.0, 32.0), (-2.0, 14.0)]);
            leaf(
                pen,
                [(-14.0, 0.0), (-30.0, -6.0), (-46.0, -8.0), (-30.0, 0.0)],
            );
            leaf(
                pen,
                [(-14.0, 2.0), (-28.0, 4.0), (-44.0, 9.0), (-26.0, 9.0)],
            );
        };
        work.make(BLACK, 3.0, &bird);
        work.draw(SHELL, &|pen| {
            leaf(pen, [(20.0, 3.0), (8.0, 8.0), (-10.0, 3.5), (8.0, 4.0)]);
        });
        work.draw(RED, &|pen| {
            let (x, y) = at(23.0, 1.6);
            round(pen, x, y, 3.2 * size, 2.4 * size);
        });
    }
}

/// Petals in the air, and gold dust in the dark, `size` large. It can be
/// repeated from side to side.
pub fn petals(dark: bool, size: (f32, f32), scale: f32) -> Picture {
    let mut out = Picture::new((size.0 * scale) as u32, (size.1 * scale) as u32);
    let place = |at: i32, what: i32| hash(at * 11 + 5, what * 7 + 2);
    let spot = |at: i32| {
        (
            12.0 + place(at, 0) * (size.0 - 24.0) - MARGIN,
            12.0 + place(at, 1) * (size.1 - 24.0) - MARGIN,
        )
    };
    for (first, colour) in [PINK, PALE_PINK, YELLOW].into_iter().enumerate() {
        let draw = |pen: &mut Pen| {
            for at in (first as i32..30).step_by(3) {
                let (x, y) = spot(at);
                let (r, turn) = (3.2 + place(at, 2) * 2.4, place(at, 3) * TAU);
                let (dx, dy) = (turn.cos() * r, turn.sin() * r);
                // Pointed where it was held, with a notch at the other end.
                pen.strength = 0.55 + place(at, 4) * 0.45;
                pen.to(x - dx, y - dy);
                pen.quad(
                    x - dy * 1.1,
                    y + dx * 1.1,
                    x + dx - dy * 0.3,
                    y + dy + dx * 0.3,
                );
                pen.line(x + dx * 0.7, y + dy * 0.7);
                pen.line(x + dx + dy * 0.3, y + dy - dx * 0.3);
                pen.quad(x + dy * 1.1, y - dx * 1.1, x - dx, y - dy);
                pen.close();
                pen.fill();
            }
        };
        flat(
            &mut out,
            scale,
            colour,
            if dark { 0.75 } else { 0.95 },
            &draw,
        );
    }
    let dust = |pen: &mut Pen| {
        for at in 100..170 {
            let (x, y) = spot(at);
            let r = 0.5 + place(at, 2) * 0.7;
            pen.strength = 0.3 + place(at, 3) * 0.6;
            round(pen, x, y, r, r);
        }
    };
    if dark {
        flat(&mut out, scale, rgb(0xe6ad4f), 0.8, &dust);
    }
    out
}
