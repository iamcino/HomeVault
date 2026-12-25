//! The programs inside the installer. They lie behind its own code:
//!
//! ```text
//! the installer | xz of the files | length of that, 8 bytes | MARK
//! ```
//!
//! The installer without them is the program that removes Home Vault again.

use lzma_rust2::{XzOptions, XzReader, XzWriter};
use std::{
    fmt,
    io::{self, Read, Write},
};

const MARK: &[u8; 8] = b"HVSETUP1";
/// More than this is not ours.
const MOST: u64 = 512 << 20;

pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Puts the files behind the installer.
pub fn pack(stub: &[u8], files: &[File]) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    for file in files {
        all.extend((file.name.len() as u32).to_le_bytes());
        all.extend(file.name.as_bytes());
        all.extend((file.bytes.len() as u64).to_le_bytes());
        all.extend(&file.bytes);
    }
    let mut options = XzOptions::with_preset(6);
    // Large enough to find what the programs have in common.
    options.lzma_options.dict_size = 64 << 20;
    let mut xz = XzWriter::new(Vec::new(), options)?;
    xz.write_all(&all)?;
    let packed = xz.finish()?;

    let mut out = stub.to_vec();
    out.extend(&packed);
    out.extend((packed.len() as u64).to_le_bytes());
    out.extend(MARK);
    Ok(out)
}

/// What an installer carries, and where its own code ends.
pub struct Found<'a> {
    pub packed: &'a [u8],
    pub start: usize,
}

pub fn find(program: &[u8]) -> Option<Found<'_>> {
    // A signature comes last, after up to 7 bytes to fill the line.
    let end = signature(program).map_or(program.len(), |at| at.start);
    let mark = (0..8).find_map(|fill| {
        let at = end.checked_sub(fill + MARK.len())?;
        (program.get(at..at + MARK.len())? == MARK).then_some(at)
    })?;
    let length = program.get(mark.checked_sub(8)?..mark)?;
    let length = usize::try_from(u64::from_le_bytes(length.try_into().ok()?)).ok()?;
    let start = (mark - 8).checked_sub(length)?;
    Some(Found {
        packed: &program[start..mark - 8],
        start,
    })
}

#[derive(Debug)]
pub struct Broken;

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the installer is damaged")
    }
}

impl std::error::Error for Broken {}

/// Says how much is done, from 0 to 1.
pub fn unpack(packed: &[u8], mut done: impl FnMut(f32)) -> Result<Vec<File>, Broken> {
    let mut all = Vec::new();
    // Only what we packed ourselves, so there is one stream.
    let mut xz = XzReader::new(
        Counted {
            left: packed,
            all: packed.len(),
            done: &mut done,
        },
        false,
    )
    .take(MOST);
    xz.read_to_end(&mut all).map_err(|_| Broken)?;
    let mut rest = &all[..];
    let mut take = |length: usize| {
        let (one, after) = rest.split_at_checked(length)?;
        rest = after;
        Some(one)
    };
    let mut files = Vec::new();
    while let Some(length) = take(4) {
        let mut one = || {
            let length = u32::from_le_bytes(length.try_into().ok()?);
            let name = String::from_utf8(take(length as usize)?.to_vec()).ok()?;
            let length = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let bytes = take(usize::try_from(length).ok()?)?.to_vec();
            // A name only, never a way to another folder.
            let plain = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "..";
            plain.then_some(File { name, bytes })
        };
        files.push(one().ok_or(Broken)?);
    }
    Ok(files)
}

struct Counted<'a, F> {
    left: &'a [u8],
    all: usize,
    done: F,
}

impl<F: FnMut(f32)> Read for Counted<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let before = self.left.len() >> 16;
        let read = self.left.read(buffer)?;
        if self.left.len() >> 16 != before {
            (self.done)(1.0 - self.left.len() as f32 / self.all.max(1) as f32);
        }
        Ok(read)
    }
}

/// The installer without the files, and without the signature that covered
/// them too.
pub fn bare(program: &[u8]) -> Vec<u8> {
    let mut out = match find(program) {
        Some(found) => program[..found.start].to_vec(),
        None => return program.to_vec(),
    };
    if let Some(entry) = security_entry(&out) {
        out[entry..entry + 8].fill(0);
    }
    out
}

struct Signature {
    start: usize,
}

fn signature(program: &[u8]) -> Option<Signature> {
    let start = number(program, security_entry(program)?)? as usize;
    (start > 0 && start < program.len()).then_some(Signature { start })
}

fn number(program: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        program.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Where the header of a Windows program says where its signature is.
fn security_entry(program: &[u8]) -> Option<usize> {
    if program.get(..2)? != b"MZ" {
        return None;
    }
    let header = number(program, 0x3c)? as usize;
    if program.get(header..header.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let optional = header + 24;
    let tables = match program.get(optional..optional + 2)? {
        [0x0b, 0x01] => 96,
        [0x0b, 0x02] => 112,
        _ => return None,
    };
    let entry = optional + tables + 4 * 8;
    program.get(entry..entry + 8)?;
    Some(entry)
}

/// Is version `a` older than `b`? A version that is not three numbers is older
/// than any other.
pub fn is_older(a: &str, b: &str) -> bool {
    let parts = |version: &str| {
        let plain = version.split(['-', '+']).next().unwrap_or_default();
        let mut parts = plain.split('.').map(|part| part.parse::<u32>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    parts(a) < parts(b)
}

/// The list of folders in which Windows looks for commands, with ours or
/// without it. Everything else stays as it was.
pub fn with_folder(list: &str, folder: &str, wanted: bool) -> Option<String> {
    let same = |one: &str| {
        one.trim_matches('"')
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(folder)
    };
    if wanted == list.split(';').any(same) {
        return None;
    }
    if wanted {
        let list = list.trim_end_matches(';');
        let between = if list.is_empty() { "" } else { ";" };
        return Some(format!("{list}{between}{folder}"));
    }
    let others: Vec<_> = list.split(';').filter(|one| !same(one)).collect();
    Some(others.join(";"))
}

/// What the app reads at its start: a season also names what comes after it.
pub fn material_file(chosen: i32, before: i32) -> String {
    let before = before.clamp(0, SEASONS - 1);
    match chosen {
        SEASONS.. => format!("{chosen} {before}"),
        _ => chosen.max(0).to_string(),
    }
}

/// The themes from this number on belong to a season.
const SEASONS: i32 = 4;

/// The material in use, and the one from before the season. `season` is the
/// number of the theme that is offered now, or 0.
pub fn read_material(text: &str, season: i32) -> (i32, i32) {
    let mut numbers = text.split_whitespace().map_while(|one| one.parse().ok());
    let chosen = numbers.next().unwrap_or(0);
    let before = match chosen {
        SEASONS.. => numbers.next().unwrap_or(0),
        _ => chosen,
    };
    let before = before.clamp(0, SEASONS - 1);
    match chosen {
        SEASONS.. if chosen == season => (chosen, before),
        _ => (before, before),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<File> {
        let long = (0..300_000u32).flat_map(|n| (n / 7).to_le_bytes());
        vec![
            File {
                name: "home-vault.exe".into(),
                bytes: long.collect(),
            },
            File {
                name: "hv.exe".into(),
                bytes: b"small".to_vec(),
            },
        ]
    }

    /// The least that counts as a Windows program.
    fn program() -> Vec<u8> {
        let mut out = vec![0; 512];
        out[..2].copy_from_slice(b"MZ");
        out[0x3c] = 0x80;
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x98..0x9a].copy_from_slice(&[0x0b, 0x02]);
        out
    }

    #[test]
    fn files_come_back_as_they_were() {
        let packed = pack(&program(), &files()).unwrap();
        assert!(packed.len() < 600_000);
        let found = find(&packed).unwrap();
        assert_eq!(found.start, 512);
        let mut last = 0.0;
        let back = unpack(found.packed, |done| {
            assert!((last..=1.0).contains(&done));
            last = done;
        })
        .unwrap();
        for (a, b) in files().iter().zip(&back) {
            assert_eq!(a.name, b.name);
            assert!(a.bytes == b.bytes);
        }
        assert_eq!(back.len(), 2);
        assert_eq!(bare(&packed), program());
        assert!(find(&program()).is_none());
    }

    #[test]
    fn a_signed_installer_still_has_its_files() {
        let mut signed = pack(&program(), &files()).unwrap();
        signed.resize(signed.len().next_multiple_of(8), 0);
        let start = signed.len() as u32;
        signed.extend([7; 1000]);
        let entry = 0x98 + 112 + 32;
        signed[entry..entry + 4].copy_from_slice(&start.to_le_bytes());
        signed[entry + 4..entry + 8].copy_from_slice(&1000u32.to_le_bytes());
        assert_eq!(
            unpack(find(&signed).unwrap().packed, |_| {}).unwrap().len(),
            2
        );
        assert_eq!(bare(&signed), program());
    }

    #[test]
    fn a_damaged_one_is_refused() {
        let mut packed = pack(&program(), &files()).unwrap();
        let middle = 512 + (packed.len() - 512) / 2;
        packed[middle] ^= 1;
        assert!(unpack(find(&packed).unwrap().packed, |_| {}).is_err());
        let away = [File {
            name: r"..\other.exe".into(),
            bytes: vec![1],
        }];
        let packed = pack(&program(), &away).unwrap();
        assert!(unpack(find(&packed).unwrap().packed, |_| {}).is_err());
    }

    #[test]
    fn versions_are_numbers() {
        assert!(is_older("0.9.0", "0.10.0"));
        assert!(!is_older("0.1.0", "0.1.0"));
        assert!(!is_older("1.0.0", "0.9.9"));
        assert!(is_older("", "0.1.0"));
    }

    #[test]
    fn the_list_of_folders_keeps_what_others_put_there() {
        let ours = r"C:\Users\A\Home Vault";
        let list = r"%USERPROFILE%\bin;C:\x;";
        let with = with_folder(list, ours, true).unwrap();
        assert_eq!(with, format!(r"%USERPROFILE%\bin;C:\x;{ours}"));
        assert_eq!(with_folder(&with, &ours.to_lowercase(), true), None);
        assert_eq!(
            with_folder(&with, ours, false).unwrap(),
            r"%USERPROFILE%\bin;C:\x"
        );
        assert_eq!(with_folder(list, ours, false), None);
        assert_eq!(with_folder("", ours, true).unwrap(), ours);
    }

    #[test]
    fn a_season_remembers_the_material_before() {
        assert_eq!(material_file(4, 2), "4 2");
        assert_eq!(material_file(3, 2), "3");
        assert_eq!(material_file(5, 1), "5 1");
        assert_eq!(read_material("4 2", 4), (4, 2));
        assert_eq!(read_material("4 2", 0), (2, 2));
        assert_eq!(read_material("4 2", 5), (2, 2));
        assert_eq!(read_material("5 1", 5), (5, 1));
        assert_eq!(read_material("", 4), (0, 0));
    }
}
