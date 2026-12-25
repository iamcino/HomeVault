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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub length: usize,
    pub lower: bool,
    pub upper: bool,
    pub digits: bool,
    pub symbols: bool,
    pub avoid_ambiguous: bool,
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
        }
    }
}

const MAX_LENGTH: usize = 256;

/// Every chosen kind of character appears at least once.
pub fn password(options: &Options) -> Result<Zeroizing<String>> {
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
