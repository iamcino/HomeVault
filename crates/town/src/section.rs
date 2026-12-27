use crate::{
    house::{roof, roof_tint, seed, wall_tint, ROOM},
    material::{Kind, Picture, Piece},
    noel,
    pen::Pen,
    tet,
};

/// The width and height of a house that is cut open, with [`ROOM`] at its
/// sides, and where its walls begin.
pub const SECTION: (f32, f32) = (WALLS + 2.0 * ROOM, SECTION_ROOF + BELOW);
pub const SECTION_ROOF: f32 = 150.0;
pub const DOOR: (f32, f32) = (80.0, 134.0);

const WALLS: f32 = 440.0;
const BELOW: f32 = 372.0;

/// The rooms, from the upper left corner of the walls: the first floor, the
/// safe, the door and the cellar.
const ROOMS: [(f32, f32, f32, f32); 4] = [
    (34.0, 14.0, 372.0, 92.0),
    (34.0, 122.0, 262.0, 128.0),
    (312.0, 122.0, 94.0, 148.0),
    (34.0, 284.0, 372.0, 74.0),
];

/// A house that is cut open. Where the rooms are, one looks through it.
pub fn section(kind: Kind, dark: bool, style: u8, any: u32, scale: f32) -> Picture {
    let middle = ROOM + WALLS / 2.0;
    let shape = |pen: &mut Pen| {
        pen.frame(ROOM, SECTION_ROOF - 8.0, WALLS, BELOW - 1.0);
        for (x, y, w, h) in ROOMS {
            pen.frame(ROOM + x, SECTION_ROOF + y, w, h);
        }
        pen.fill_with_holes();
    };
    let fold = move |u: f32| if u < middle { 0.25 } else { -0.3 };
    let mut out = Piece {
        round: 9.0,
        seed: seed(any) + 3.0,
        tint: wall_tint(kind, dark),
        across: true,
        dry: 0.12,
        fold: Some(&fold),
        ..Piece::new(kind, dark, scale, SECTION, &shape)
    }
    .paint();
    let corner = if kind == Kind::Paper { 3.0 } else { 14.0 };
    let attic = |pen: &mut Pen| {
        pen.round_box(middle - 84.0, SECTION_ROOF - 78.0, 168.0, 60.0, corner);
        pen.cut_out();
    };
    // The attic does not fit under two roofs, a low one or an awning.
    let style = match style % 5 {
        0..=2 => 3,
        style => usize::from(style),
    };
    let size = (style, WALLS, SECTION_ROOF);
    let roof = roof(kind, dark, scale, size, seed(any) + 5.0, Some(&attic));
    out.lay(&roof, 0, 0);
    if kind == Kind::Wool {
        let bulbs: Vec<_> = (0..=16)
            .map(|at| {
                let sag = [0.0, 3.0, 4.0, 3.0][at % 4];
                (ROOM + 12.0 + at as f32 * 26.0, SECTION_ROOF + 2.0 + sag)
            })
            .collect();
        noel::lights(&mut out, dark, scale, 3.8, &bulbs);
    }
    if kind == Kind::Lacquer {
        for x in [ROOM + 17.0, ROOM + WALLS - 17.0] {
            tet::lantern(&mut out, dark, scale, (x, SECTION_ROOF + 6.0), 9.0);
        }
    }
    out
}

/// The leaf of its door, with the handle.
pub fn door(kind: Kind, dark: bool, scale: f32) -> Picture {
    let corner = match kind {
        Kind::Paper | Kind::Glass => 2.0,
        _ => 10.0,
    };
    let shape = |pen: &mut Pen| {
        pen.round_box(0.0, 0.0, DOOR.0, DOOR.1, corner);
        pen.fill();
    };
    let handle = |pen: &mut Pen| {
        pen.arc(68.0, 84.0, 4.5, 4.5, 0.0, std::f32::consts::TAU);
        pen.close();
        pen.fill();
    };
    let fold = |u: f32| if u < 40.0 { 0.3 } else { -0.3 };
    let mut out = Piece {
        tint: Some(roof_tint(kind, dark)),
        seed: 4.0,
        fold: Some(&fold),
        carve: Some(&handle),
        dry: 0.3,
        ..Piece::new(kind, dark, scale, DOOR, &shape)
    }
    .paint();
    if kind == Kind::Wool {
        noel::wreath(&mut out, dark, scale, (34.0, 74.0), 14.0);
    }
    if kind == Kind::Lacquer {
        tet::wish(&mut out, dark, scale, (40.0, 70.0), 18.0);
    }
    out
}

/// The box in which the vault lies, without its margin.
pub const STRONGBOX: (f32, f32) = (76.0, 56.0);

pub fn strongbox(kind: Kind, dark: bool, scale: f32) -> Picture {
    let (w, h) = STRONGBOX;
    let corner = if kind == Kind::Paper { 3.0 } else { 9.0 };
    let shape = |pen: &mut Pen| {
        pen.round_box(0.0, 0.0, w, h, corner);
        pen.fill();
    };
    let marks = |pen: &mut Pen| {
        // Under the lid, and the keyhole of the logo.
        pen.fill_box(0.0, 17.0, w, 1.8);
        pen.arc(w / 2.0, 31.0, 5.0, 5.0, 0.0, std::f32::consts::TAU);
        pen.close();
        pen.fill();
        pen.to(w / 2.0 - 2.4, 33.0);
        pen.line(w / 2.0 + 2.4, 33.0);
        pen.line(w / 2.0 + 4.0, 44.0);
        pen.line(w / 2.0 - 4.0, 44.0);
        pen.close();
        pen.fill();
    };
    Piece {
        on: true,
        round: 10.0,
        seed: 6.0,
        carve: Some(&marks),
        ..Piece::new(kind, dark, scale, STRONGBOX, &shape)
    }
    .paint()
}
