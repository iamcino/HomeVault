//! The pictures of the town, each painted once.

use std::{cell::RefCell, collections::HashMap};

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use vault_town::{self as town, House, Kind, Picture};

use crate::show::Town;

/// What a picture depends on. The size is in hundredths.
type Key = (&'static str, i32, bool, [i32; 5], u32);

/// When the pictures take more, all of them go, and those on the screen are
/// painted again.
const ROOM: usize = 160 << 20;

#[derive(Default)]
struct Painted {
    pictures: HashMap<Key, Image>,
    bytes: usize,
}

thread_local! {
    static PAINTED: RefCell<Painted> = RefCell::default();
}

fn once(key: Key, paint: impl FnOnce(Kind, f32) -> Picture) -> Image {
    let known = PAINTED.with_borrow(|painted| painted.pictures.get(&key).cloned());
    known.unwrap_or_else(|| {
        let picture = paint(Kind::from_number(key.1), key.4 as f32 / 100.0);
        let bytes = picture.pixels.as_flattened();
        let size = (picture.width, picture.height);
        let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(bytes, size.0, size.1);
        let image = Image::from_rgba8_premultiplied(pixels);
        PAINTED.with_borrow_mut(|painted| {
            if painted.bytes + bytes.len() > ROOM {
                *painted = Painted::default();
            }
            painted.bytes += bytes.len();
            painted.pictures.insert(key, image.clone());
        });
        image
    })
}

/// In steps, so that a window that grows does not paint without end.
fn step(large: f32) -> u32 {
    (large.clamp(0.5, 4.0) * 100.0).round() as u32
}

/// What the bar of Windows and the list of windows show.
pub fn icon(kind: i32) -> Image {
    once(("icon", kind, false, [0; 5], 100), |kind, _| {
        // Without the margin around it.
        town::logo(kind, false, 188.0, 1.0, true)
    })
}

pub fn bind(ui: &Town) {
    ui.on_house(|kind, dark, style, seed, grown, lit, ajar, large| {
        let looks = [style, seed, grown, lit.into(), ajar.into()];
        let house = House {
            style: style as u8,
            seed: seed as u32,
            grown: grown as u8,
            lit,
            ajar,
        };
        once(("house", kind, dark, looks, step(large)), |kind, large| {
            house.paint(kind, dark, large)
        })
    });
    ui.on_hill(|kind, dark, at, width| {
        // Hills are soft, so one size does for all of them.
        let width = (width / 50.0).ceil() * 50.0;
        let what = [at, width as i32, 0, 0, 0];
        let large = (2200.0 / width).clamp(0.5, 1.0);
        once(("hill", kind, dark, what, step(large)), |kind, large| {
            town::hill(kind, dark, at.clamp(0, 2) as usize, width, large)
        })
    });
    ui.on_tree(|kind, dark, which, large| {
        let what = [which, 0, 0, 0, 0];
        once(("tree", kind, dark, what, step(large)), |kind, large| {
            town::tree(kind, dark, which, large)
        })
    });
    ui.on_disc(|kind, dark, large| {
        once(("disc", kind, dark, [0; 5], step(large)), |kind, large| {
            town::disc(kind, dark, large)
        })
    });
    ui.on_section(|kind, dark, style, seed, large| {
        let what = [style, seed, 0, 0, 0];
        once(("section", kind, dark, what, step(large)), |kind, large| {
            town::section(kind, dark, style as u8, seed as u32, large)
        })
    });
    ui.on_logo(|kind, dark, size, large| {
        let what = [size as i32, 0, 0, 0, 0];
        once(("logo", kind, dark, what, step(large)), |kind, large| {
            town::logo(kind, dark, size, large, true)
        })
    });
    ui.on_door(|kind, dark, large| {
        once(("door", kind, dark, [0; 5], step(large)), |kind, large| {
            town::door(kind, dark, large)
        })
    });
}
