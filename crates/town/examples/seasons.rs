//! The things of the seasons for `tools/surfaces.py`, which puts them into the
//! extension: `cargo run -p vault-town --example seasons -- folder`.

use std::{error::Error, path::Path};

use tiny_skia::{IntSize, Pixmap};
use vault_town::{hill, Decor, Kind, Picture};

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args().nth(1).ok_or("a folder for the pictures")?;
    let save = |name: String, picture: Picture| -> Result<(), Box<dyn Error>> {
        let size = IntSize::from_wh(picture.width, picture.height).ok_or("no size")?;
        let map = Pixmap::from_vec(picture.pixels.concat(), size).ok_or("no picture")?;
        Ok(map.save_png(Path::new(&folder).join(name + ".png"))?)
    };
    for (shade, dark) in [("light", false), ("dark", true)] {
        for one in Decor::ALL {
            save(
                format!("{one:?}-{shade}").to_lowercase(),
                one.paint(dark, 2.4),
            )?;
        }
        for (name, kind) in [("snow", Kind::Wool), ("ground", Kind::Lacquer)] {
            save(format!("{name}-{shade}"), hill(kind, dark, 2, 400.0, 2.0))?;
        }
    }
    Ok(())
}
