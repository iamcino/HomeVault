//! Puts the web pages into the program, when there are any. They come from
//! `extension/pack.py`, and HOME_VAULT_WEB_FILES says in which folder they are.

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

const FOLDER: &str = "HOME_VAULT_WEB_FILES";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={FOLDER}");
    let mut files = Vec::new();
    if let Some(folder) = env::var_os(FOLDER).filter(|folder| !folder.is_empty()) {
        // Seen from the folder of the repository.
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(folder);
        println!("cargo::rerun-if-changed={}", folder.display());
        gather(&folder, &mut files);
        assert!(!files.is_empty(), "{} has no web pages", folder.display());
        files = files
            .iter()
            .map(|file| entry(&folder, Path::new(file)))
            .collect();
        files.sort();
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("web.rs");
    fs::write(out, format!("&[{}]", files.concat())).unwrap();
}

fn gather(folder: &Path, into: &mut Vec<String>) {
    let all = fs::read_dir(folder).unwrap_or_else(|why| panic!("{}: {why}", folder.display()));
    for path in all.map(|one| one.unwrap().path()) {
        match path.is_dir() {
            true => gather(&path, into),
            false => into.push(path.to_str().unwrap().to_owned()),
        }
    }
}

fn entry(folder: &Path, file: &Path) -> String {
    let name = file.strip_prefix(folder).unwrap().to_str().unwrap();
    let name = name.replace('\\', "/");
    let mut print = DefaultHasher::new();
    fs::read(file).unwrap().hash(&mut print);
    let (name, zipped) = match name.strip_suffix(".gz") {
        Some(name) => (name, true),
        None => (&*name, false),
    };
    format!(
        "File {{ name: {name:?}, zipped: {zipped}, print: \"\\\"{:016x}\\\"\", body: include_bytes!({:?}) }},\n",
        print.finish(),
        file.canonicalize().unwrap()
    )
}
