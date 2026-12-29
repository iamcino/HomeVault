//! Random passwords.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{seal::random, Error, Result};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?";
/// Easy to mistake for one another when read from a screen.
const AMBIGUOUS: &str = "Il1O0o";
/// For syllables that sound different, in English and in Vietnamese.
const FIRST: &str = "bcdghklmnprstvxz";
const THEN: &str = "aeiou";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub length: usize,
    pub lower: bool,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
    /// Syllables instead of single characters, for places where people type it
    /// by hand.
    pub easy: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            length: 20,
            lower: true,
            upper: true,
            digits: true,
            symbols: true,
            avoid_ambiguous: false,
            easy: false,
        }
    }
}

const MAX_LENGTH: usize = 256;

/// Every chosen kind of character appears at least once.
pub fn password(options: &Options) -> Result<Zeroizing<String>> {
    if options.easy {
        return easy(options);
    }
    let sets: Vec<Vec<char>> = [
        (options.lower, LOWER),
        (options.upper, UPPER),
        (options.digits, DIGITS),
        (options.symbols, SYMBOLS),
    ]
    .into_iter()
    .filter(|(wanted, _)| *wanted)
    .map(|(_, set)| {
        set.chars()
            .filter(|c| !(options.avoid_ambiguous && AMBIGUOUS.contains(*c)))
            .collect()
    })
    .collect();
    if sets.is_empty() || options.length < sets.len() || options.length > MAX_LENGTH {
        return Err(Error::GeneratorSettings);
    }

    // Draw whole passwords until one has every kind. Forcing one of each into
    // place would make some passwords likelier than others.
    let all: Vec<char> = sets.concat();
    loop {
        let mut candidate = Zeroizing::new(String::with_capacity(options.length));
        for _ in 0..options.length {
            candidate.push(all[below(all.len())?]);
        }
        if sets.iter().all(|set| candidate.contains(set.as_slice())) {
            return Ok(candidate);
        }
    }
}

/// Such as "Kemo-tavi-dulo-7". A syllable is worth about six bits. Capitals,
/// digits and symbols each stand in one place, where they are easy to find:
/// they are for websites that ask for them.
fn easy(options: &Options) -> Result<Zeroizing<String>> {
    let length = options.length;
    if !(6..=MAX_LENGTH).contains(&length) {
        return Err(Error::GeneratorSettings);
    }
    let one = |of: &str| Ok(of.as_bytes()[below(of.len())?] as char);
    let mut made = Zeroizing::new(String::with_capacity(length));
    let group = if options.symbols { 5 } else { 4 };
    while made.len() < length - usize::from(options.digits) {
        let next = match made.len() % group {
            4 => '-',
            0 | 2 => one(FIRST)?,
            _ => one(THEN)?,
        };
        let capital = options.upper && made.is_empty();
        made.push(if capital {
            next.to_ascii_uppercase()
        } else {
            next
        });
    }
    if options.digits {
        made.push(one(DIGITS)?);
    }
    Ok(made)
}

/// A uniform number in `0..limit`, for limits up to 256.
fn below(limit: usize) -> Result<usize> {
    let fair = 256 - 256 % limit;
    loop {
        let [byte] = random::<1>()?;
        if usize::from(byte) < fair {
            return Ok(usize::from(byte) % limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_the_asked_length_and_every_kind() {
        for length in [4, 20, 256] {
            let made = password(&Options {
                length,
                ..Options::default()
            })
            .unwrap();
            assert_eq!(made.chars().count(), length);
            for set in [LOWER, UPPER, DIGITS, SYMBOLS] {
                assert!(made.chars().any(|c| set.contains(c)));
            }
        }
    }

    #[test]
    fn leaves_out_what_was_not_asked_for() {
        let options = Options {
            symbols: false,
            upper: false,
            avoid_ambiguous: true,
            ..Options::default()
        };
        for _ in 0..200 {
            let made = password(&options).unwrap();
            assert!(made
                .chars()
                .all(|c| (LOWER.contains(c) || DIGITS.contains(c)) && !AMBIGUOUS.contains(c)));
        }
    }

    #[test]
    fn an_easy_one_can_be_read_out() {
        let options = |length| Options {
            length,
            easy: true,
            ..Options::default()
        };
        let made = password(&options(20)).unwrap();
        let groups: Vec<_> = made.split('-').collect();
        assert_eq!((made.len(), groups.len()), (20, 4), "{}", *made);
        for (at, letter) in made[..19].chars().enumerate() {
            let set = ["-", FIRST, THEN][[1, 2, 1, 2, 0][at % 5]];
            assert_eq!(letter.is_ascii_uppercase(), at == 0);
            assert!(set.contains(letter.to_ascii_lowercase()), "{}", *made);
        }
        assert!(made.ends_with(|last: char| last.is_ascii_digit()));
        assert_ne!(*made, *password(&options(20)).unwrap());
        let plain = Options {
            upper: false,
            digits: false,
            symbols: false,
            ..options(12)
        };
        let made = password(&plain).unwrap();
        assert!(made.len() == 12 && made.chars().all(|c| c.is_ascii_lowercase()));
        assert_eq!(password(&options(5)), Err(Error::GeneratorSettings));
    }

    #[test]
    fn impossible_settings_are_refused() {
        let none = Options {
            lower: false,
            upper: false,
            digits: false,
            symbols: false,
            ..Options::default()
        };
        for bad in [
            none,
            Options {
                length: 3,
                ..Options::default()
            },
            Options {
                length: 257,
                ..Options::default()
            },
        ] {
            assert_eq!(password(&bad), Err(Error::GeneratorSettings));
        }
    }

    #[test]
    fn numbers_are_spread_evenly() {
        let mut counts = [0u32; 85];
        for _ in 0..85_000 {
            counts[below(85).unwrap()] += 1;
        }
        // Expected 1000 each, with a standard deviation of about 31.
        assert!(counts.iter().all(|n| (750..1250).contains(n)), "{counts:?}");
    }
}
