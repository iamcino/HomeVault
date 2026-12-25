//! Pictures of everything it paints: `cargo run -p vault-town --example sheet
//! -- folder`.

use std::path::Path;

use tiny_skia::{IntSize, Pixmap};
use vault_town::*;

fn main() {
    let folder = std::env::args().nth(1).expect("a folder for the pictures");
    let folder = Path::new(&folder);
    let save = |name: String, picture: Picture| {
        let size = IntSize::from_wh(picture.width, picture.height).expect("a size");
        let map = Pixmap::from_vec(picture.pixels.concat(), size).expect("a picture");
        map.save_png(folder.join(name + ".png")).expect("a file");
    };
    for dark in [false, true] {
        let shade = if dark { "dark" } else { "light" };
        for one in Decor::ALL {
            save(format!("{one:?}-{shade}"), one.paint(dark, 2.0));
        }
        save(format!("Snow-{shade}"), snow(dark, (640.0, 420.0), 1.0));
        save(format!("Petals-{shade}"), petals(dark, (640.0, 420.0), 1.0));
    }
    for kind in Kind::ALL {
        for dark in [false, true] {
            let name =
                |what: &str| format!("{kind:?}-{}-{what}", if dark { "dark" } else { "light" });
            let started = std::time::Instant::now();
            let houses = [0, 1, 2, 3, 4].map(|style| {
                let house = House {
                    style,
                    seed: u32::from(style) + 1,
                    grown: 2 * style + 1,
                    lit: style % 2 == 0,
                    ajar: style == 2,
                };
                house.paint(kind, dark, 2.0)
            });
            let took = started.elapsed();
            for (style, house) in houses.into_iter().enumerate() {
                save(name(&format!("house{style}")), house);
            }
            save(name("section"), section(kind, dark, 3, 5, 2.0));
            save(name("door"), door(kind, dark, 2.0));
            for which in 0..TREES {
                save(name(&format!("tree{which}")), tree(kind, dark, which, 2.0));
            }
            save(name("disc"), disc(kind, dark, 2.0));
            let started = std::time::Instant::now();
            for at in 0..HILLS.len() {
                save(
                    name(&format!("hill{at}")),
                    hill(kind, dark, at, 1400.0, 1.0),
                );
            }
            println!("{}: {took:?}, hills {:?}", name(""), started.elapsed());
            for size in [256.0, 64.0, 32.0, 16.0] {
                save(
                    name(&format!("logo{size}")),
                    logo(kind, dark, size, 1.0, size > 32.0),
                );
            }
        }
    }
}
