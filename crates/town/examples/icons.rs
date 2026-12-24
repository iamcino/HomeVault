//! Writes the icons that cannot follow the chosen material: those of the
//! program, the extension and the repository. They are of porcelain.
//! `cargo run -p vault-town --example icons`.

use std::{error::Error, fs, path::Path};

use tiny_skia::{IntRect, IntSize, Pixmap};
use vault_town::{logo, House, Kind};

/// A small one has no tile, only the house.
fn icon(size: u32, dark: bool) -> Result<Vec<u8>, Box<dyn Error>> {
    let tile = size > 32;
    // The shadow stays inside.
    let inner = size as f32 * if tile { 0.86 } else { 0.98 };
    let picture = logo(Kind::Porcelain, dark, inner, 1.0, tile);
    let around = picture.width.saturating_sub(size) / 2;
    let whole = IntSize::from_wh(picture.width, picture.height).ok_or("no size")?;
    let map = Pixmap::from_vec(picture.pixels.concat(), whole).ok_or("no picture")?;
    let part = IntRect::from_xywh(around as i32, around as i32, size, size).ok_or("no part")?;
    Ok(map.clone_rect(part).ok_or("too small")?.encode_png()?)
}

/// Windows takes pictures as they are inside of an ICO file.
fn ico(sizes: &[u32]) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut head = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut body = Vec::new();
    let start = 6 + 16 * sizes.len();
    for size in sizes {
        let picture = icon(*size, false)?;
        // 256 is written as 0.
        head.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        head.extend((picture.len() as u32).to_le_bytes());
        head.extend(((start + body.len()) as u32).to_le_bytes());
        body.extend(picture);
    }
    head.extend(body);
    Ok(head)
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::write(
        root.join("crates/app/icon.ico"),
        ico(&[256, 128, 64, 48, 32, 24, 20, 16])?,
    )?;
    for size in [128, 48, 32, 16] {
        let name = format!("extension/src/icons/{size}.png");
        fs::write(root.join(name), icon(size, false)?)?;
    }
    for (name, size) in [("small", 176), ("store", 100), ("large", 300)] {
        let name = format!("packaging/windows/images/{name}.png");
        fs::write(root.join(name), icon(size, false)?)?;
    }
    for (name, dark) in [("light", false), ("dark", true)] {
        let name = format!("assets/logo/home-vault-{name}.png");
        fs::write(root.join(name), icon(512, dark)?)?;
    }
    // The page for phones: a house that waits, and one where someone knocks.
    let phone = root.join("crates/server/src/phone");
    fs::write(phone.join("icon.png"), icon(512, false)?)?;
    for (shade, dark) in [("light", false), ("dark", true)] {
        for (name, lit) in [("quiet", false), ("asked", true)] {
            let house = House {
                style: 3,
                seed: 7,
                grown: 1,
                lit,
                ajar: false,
            };
            let picture = house.paint(Kind::Porcelain, dark, 3.0);
            let size = IntSize::from_wh(picture.width, picture.height).ok_or("no size")?;
            let map = Pixmap::from_vec(picture.pixels.concat(), size).ok_or("no picture")?;
            fs::write(phone.join(format!("{name}-{shade}.png")), map.encode_png()?)?;
        }
    }
    Ok(())
}
