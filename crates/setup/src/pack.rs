//! `pack-setup SETUP OUT FILE...` puts programs into the installer.

use std::{error::Error, fs, path::Path};
use vault_setup::package::{pack, File};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [stub, out, files @ ..] = &arguments[..] else {
        return Err("pack-setup SETUP OUT FILE...".into());
    };
    let files = files
        .iter()
        .map(|path| {
            let name = Path::new(path).file_name().and_then(|name| name.to_str());
            Ok(File {
                name: name.ok_or("a file without a name")?.into(),
                bytes: fs::read(path)?,
            })
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    let packed = pack(&fs::read(stub)?, &files)?;
    fs::write(out, &packed)?;
    println!("{}: {} KB", Path::new(out).display(), packed.len() / 1024);
    Ok(())
}
