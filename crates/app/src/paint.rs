//! The pictures of the town, each painted once.

use std::{cell::RefCell, collections::HashMap, thread};

use slint::{Color, Image, Rgba8Pixel, SharedPixelBuffer};
use vault_town::{self as town, Decor, House, Kind, Picture};

use crate::{
    desk::{library::Sort, read_logo, Png},
    show::Town,
};

/// What a picture depends on. The size is in hundredths.
type Key = (&'static str, i32, bool, [i32; 5], u32);

/// When the pictures take more, all of them go, and those on the screen are
/// painted again.
const ROOM: usize = 160 << 20;
const MANY_LOGOS: usize = 2000;
/// As many more houses are painted at once.
const MOST: usize = 63;

#[derive(Default)]
struct Painted {
    pictures: HashMap<Key, Image>,
    bytes: usize,
}

thread_local! {
    static PAINTED: RefCell<Painted> = RefCell::default();
    static LOGOS: RefCell<HashMap<Png, Image>> = RefCell::default();
    static TINTS: RefCell<HashMap<Png, Option<u32>>> = RefCell::default();
    static HOUSES: RefCell<Vec<(usize, bool, House)>> = RefCell::default();
}

fn known(key: &Key) -> Option<Image> {
    PAINTED.with_borrow(|painted| painted.pictures.get(key).cloned())
}

fn keep(key: Key, picture: Picture) -> Image {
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
}

fn once(key: Key, paint: impl FnOnce(Kind, f32) -> Picture) -> Image {
    known(&key).unwrap_or_else(|| {
        let picture = paint(Kind::from_number(key.1), key.4 as f32 / 100.0);
        keep(key, picture)
    })
}

/// Empty when there is none.
pub fn logo(png: Option<&Png>) -> Image {
    let Some(png) = png else {
        return Image::default();
    };
    LOGOS.with_borrow_mut(|logos| {
        if let Some(image) = logos.get(png) {
            return image.clone();
        }
        if logos.len() > MANY_LOGOS {
            logos.clear();
        }
        let pixels = read_logo(png).and_then(|png| vault_logo::pixels(&png));
        let image = pixels.map_or_else(Image::default, |one| {
            let pixels =
                SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&one.rgba, one.width, one.height);
            Image::from_rgba8(pixels)
        });
        logos.insert(png.clone(), image.clone());
        image
    })
}

/// Deep enough for white on them.
const TONES: [u32; 8] = [
    0x2f6fd6, 0xc43d3d, 0x5a63c8, 0xa04ac0, 0x1c7a4d, 0x9a5a14, 0x1d7480, 0xb83280,
];

/// The colour of an item: of its logo, or of what it is about.
pub fn tone(id: &str, sort: Sort, logo: Option<&Png>) -> Color {
    let of_logo = logo.and_then(|png| {
        TINTS.with_borrow_mut(|tints| {
            if tints.len() > MANY_LOGOS {
                tints.clear();
            }
            *tints.entry(png.clone()).or_insert_with(|| tint(png))
        })
    });
    let colour = of_logo.unwrap_or(match sort {
        // The id is random and says nothing about the item.
        Sort::Letter => {
            let sum = id
                .bytes()
                .fold(7_u32, |sum, one| sum.wrapping_mul(31) + u32::from(one));
            TONES[(sum % 8) as usize]
        }
        Sort::Mail | Sort::Wifi => 0x2f6fd6,
        Sort::Calendar | Sort::Media => 0xc43d3d,
        Sort::Code | Sort::Camera => 0x3b3b46,
        Sort::Server => 0x1d7480,
        Sort::Bank | Sort::Shop => 0x1c7a4d,
        Sort::Wallet => 0xb83280,
        Sort::Card => 0x38496e,
        Sort::Safety => 0x1f6fd0,
        Sort::Note | Sort::Book | Sort::Power => 0x9a5a14,
        Sort::Travel => 0xb34a24,
    });
    Color::from_argb_encoded(0xff00_0000 | colour)
}

/// What a logo looks like from afar. None for a grey one.
fn tint(png: &Png) -> Option<u32> {
    let pixels = read_logo(png).and_then(|png| vault_logo::pixels(&png))?;
    let (mut sum, mut all) = ([0_u64; 3], 0_u64);
    for one in pixels.rgba.chunks_exact(4).filter(|one| one[3] > 127) {
        let vivid = one[..3].iter().max()? - one[..3].iter().min()?;
        if vivid > 40 {
            let weight = u64::from(vivid);
            all += weight;
            for (sum, part) in sum.iter_mut().zip(one) {
                *sum += u64::from(*part) * weight;
            }
        }
    }
    let part = |at: usize| (sum[at] / all.max(1)) as u32;
    (all > 0).then(|| part(0) << 16 | part(1) << 8 | part(2))
}

/// The houses that stand there: in which row, and whether they are only in the
/// background.
pub fn expect(houses: Vec<(usize, bool, House)>) {
    HOUSES.set(houses);
}

fn house_key(house: &House, kind: i32, dark: bool, large: u32) -> Key {
    let looks = [
        house.style.into(),
        house.seed as i32,
        house.grown.into(),
        house.lit.into(),
        house.ajar.into(),
    ];
    ("house", kind, dark, looks, large)
}

/// When one house has to be painted, its neighbours follow at once. All of
/// them are painted together, so that a large town does not take long.
fn house(wanted: House, kind: i32, dark: bool, large: u32) -> Image {
    if let Some(image) = known(&house_key(&wanted, kind, dark, large)) {
        return image;
    }
    let mut all = HOUSES.with_borrow(|houses| {
        let place = houses.iter().find(|one| one.2 == wanted);
        let place = place.map(|(row, away, _)| (*row, *away));
        let near = houses.iter().filter(|one| Some((one.0, one.1)) == place);
        let near = near.map(|one| one.2).filter(|one| *one != wanted);
        let new = |one: &House| known(&house_key(one, kind, dark, large)).is_none();
        near.filter(new).take(MOST).collect::<Vec<_>>()
    });
    all.push(wanted);
    let hands = thread::available_parallelism().map_or(1, usize::from);
    let share = all.len().div_ceil(hands);
    let paint = |house: &House| {
        let picture = house.paint(Kind::from_number(kind), dark, large as f32 / 100.0);
        (house_key(house, kind, dark, large), picture)
    };
    let painted: Vec<_> = thread::scope(|scope| {
        let some = |some| scope.spawn(move || <[House]>::iter(some).map(paint).collect::<Vec<_>>());
        let hands: Vec<_> = all.chunks(share).map(some).collect();
        let done = hands.into_iter().filter_map(|hand| hand.join().ok());
        done.flatten().collect()
    });
    // The one that was asked for comes last.
    let mut last = Image::default();
    for (key, picture) in painted {
        last = keep(key, picture);
    }
    last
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
        let looks = House {
            style: style as u8,
            seed: seed as u32,
            grown: grown as u8,
            lit,
            ajar,
        };
        house(looks, kind, dark, step(large))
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
    ui.on_decor(|kind, dark, which, large| {
        let what = [which, 0, 0, 0, 0];
        once(("decor", kind, dark, what, step(large)), |kind, large| {
            Decor::of(kind, usize::try_from(which).unwrap_or_default()).paint(dark, large)
        })
    });
    ui.on_air(|kind, dark, large| {
        once(("air", kind, dark, [0; 5], step(large)), |kind, large| {
            let paint = match kind {
                Kind::Lacquer => town::petals,
                _ => town::snow,
            };
            paint(dark, (640.0, 420.0), large)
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
