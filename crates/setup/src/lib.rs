//! The installer of Home Vault: its window, and the programs inside it.

pub mod package;
#[cfg(windows)]
pub mod win;

slint::include_modules!();

use cino_ui::scene::{
    mark::{Bar, Mark, MarkPart},
    stage::Stage,
    Canvas, Look,
};
use slint::ComponentHandle;
use std::sync::Arc;
use vault_town::{keyhole, logo, Kind, Picture, MARGIN};

/// Sets the font, the materials and the scene. The scene lives as long as what
/// this returns.
#[must_use]
pub fn dress(ui: &SetupWindow) -> Stage {
    cino_ui::bind_materials!(ui.global::<Material>());
    ui.global::<Theme>().set_font("Be Vietnam Pro".into());
    cino_ui::bind_setup!(ui, SetupStage, mark())
}

/// The house of the logo. While the files are copied it takes its colour from
/// the ground up, and at the end the light falls into the keyhole.
fn mark() -> Mark {
    let bar = |from, to, radius, light, dark| Bar {
        from,
        to,
        radius,
        above: -999.0,
        below: 999.0,
        tint: [light, dark],
    };
    let (deep, blue, light) = (
        ([0.02, 0.22, 0.80], [0.10, 0.34, 0.98]),
        ([0.05, 0.42, 0.98], [0.24, 0.62, 1.0]),
        ([0.04, 0.70, 0.90], [0.50, 0.90, 1.0]),
    );
    // The glass one is made of bars, the others of our own pictures. The snow
    // of the Christmas scene also lies on the bars.
    let mut bars = vec![
        bar([70.0, 130.0], [70.0, 200.0], 17.0, deep.0, deep.1),
        bar([70.0, 200.0], [186.0, 200.0], 17.0, deep.0, deep.1),
        bar([186.0, 200.0], [186.0, 130.0], 17.0, deep.0, deep.1),
        bar([52.0, 126.0], [128.0, 58.0], 19.0, blue.0, blue.1),
        bar([204.0, 126.0], [128.0, 58.0], 19.0, blue.0, blue.1),
    ];
    bars.push(bar([128.0, 136.0], [128.0, 160.0], 15.0, light.0, light.1));
    Mark {
        bars,
        flow: vec![[128.0, 236.0], [128.0, 20.0]],
        paint: Some(Arc::new(part)),
        hat: Some([0.0, 0.0, 1.0]),
        snow: None,
    }
}

/// How much of the square the field of the logo takes.
const FIELD: f32 = 0.78;

fn part(look: Look, dark: bool, part: MarkPart, side: usize) -> Canvas {
    let kind = match look {
        Look::Porcelain => Kind::Porcelain,
        Look::Glass => Kind::Glass,
        Look::Paper => Kind::Paper,
        Look::Ink => Kind::Ink,
        Look::Christmas => Kind::Wool,
        Look::Tet => Kind::Lacquer,
    };
    let field = side as f32 * FIELD;
    let mut picture = match part {
        MarkPart::Tip => keyhole(kind, dark, field, 1.0),
        MarkPart::Body | MarkPart::Mold => logo(kind, dark, field, 1.0, false),
    };
    if part == MarkPart::Mold {
        unpainted(&mut picture, look, dark);
    }
    let mut out = Picture::new(side as u32, side as u32);
    let corner = (side as f32 * (1.0 - FIELD) / 2.0 - MARGIN * field / 100.0).round() as i32;
    out.lay(&picture, corner, corner);
    Canvas {
        width: side,
        height: side,
        scale: side as f32 / 256.0,
        pixels: out.pixels,
    }
}

/// Before it has any colour: the bare stuff that it is made of.
fn unpainted(picture: &mut Picture, look: Look, dark: bool) {
    let bare: [f32; 3] = match (look, dark) {
        (Look::Porcelain, false) => [0.86, 0.90, 0.96],
        (Look::Porcelain, true) => [0.30, 0.36, 0.50],
        (Look::Glass, _) => [0.70, 0.78, 0.90],
        (Look::Paper, false) => [0.97, 0.91, 0.82],
        (Look::Tet, false) => [0.93, 0.87, 0.76],
        (Look::Paper, true) => [0.47, 0.34, 0.25],
        (Look::Tet, true) => [0.36, 0.20, 0.13],
        (Look::Ink, false) => [0.62, 0.62, 0.64],
        (Look::Ink, true) => [0.42, 0.42, 0.45],
        (Look::Christmas, false) => [0.90, 0.85, 0.76],
        (Look::Christmas, true) => [0.60, 0.58, 0.58],
    };
    for pixel in &mut picture.pixels {
        let [r, g, b, a] = pixel.map(f32::from);
        if a == 0.0 {
            continue;
        }
        // The light and the shadows stay, so that it still has a form.
        let light = 0.80 + 0.28 * (0.3 * r + 0.59 * g + 0.11 * b) / a;
        let part = |one: f32| (one * light).min(1.0) * a;
        *pixel = [part(bare[0]), part(bare[1]), part(bare[2]), a].map(|one| one as u8);
    }
}
