//! How well a password stands up to guessing. A rough guess that errs on the
//! strict side: it only knows what a password looks like, not where else it is
//! used.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Weak,
    Fair,
    Strong,
}

/// What people begin with, before they add a year and a sign.
const USUAL: [&str; 20] = [
    "password", "matkhau", "mk", "admin", "qwerty", "qazwsx", "iloveyou", "anhyeuem", "letmein",
    "welcome", "abc", "dragon", "monkey", "vietnam", "saigon", "hanoi", "pass", "login", "root",
    "user",
];

impl Strength {
    pub fn of(password: &str) -> Self {
        match bits(password) {
            ..45.0 => Self::Weak,
            ..70.0 => Self::Fair,
            _ => Self::Strong,
        }
    }
}

/// About how many times the number of guesses doubles.
fn bits(password: &str) -> f64 {
    let lower = password.to_lowercase();
    let known = USUAL.iter().filter(|word| lower.starts_with(**word));
    let usual = known.map(|word| word.len()).max().unwrap_or(0);
    let rest: Vec<char> = password.chars().skip(usual).collect();

    let has = |is: fn(&char) -> bool| rest.iter().any(is);
    let signs = [
        (has(char::is_ascii_lowercase), 26.0),
        (has(char::is_ascii_uppercase), 26.0),
        (has(char::is_ascii_digit), 10.0),
        (
            has(|one| one.is_ascii() && !one.is_ascii_alphanumeric()),
            30.0,
        ),
        (has(|one| !one.is_ascii()), 60.0),
    ];
    let signs: f64 = signs
        .iter()
        .filter(|(has, _)| *has)
        .map(|(_, many)| many)
        .sum();
    // What repeats, or goes on as counting does, adds next to nothing.
    let next = |pair: &[char]| (pair[1] as i64 - pair[0] as i64).abs() <= 1;
    let easy = rest.windows(2).filter(|pair| next(pair)).count();
    let known = (rest.len() - easy) as f64 + easy as f64 * 0.2;
    let different = rest.iter().collect::<BTreeSet<_>>().len() as f64;
    // Six different letters in a word of twenty are no word of twenty.
    let long = known.min(different * 2.5);
    let words = if usual > 0 { 6.0 } else { 0.0 };
    long * signs.max(1.0).log2() + words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_weak_from_strong() {
        for weak in [
            "",
            "123456",
            "password",
            "Password123!",
            "matkhau2024",
            "aaaaaaaaaaaaaaaaaaaaaaaa",
            "abcdefghijklmnop",
            "cino1990",
            "0900000000",
        ] {
            assert_eq!(Strength::of(weak), Strength::Weak, "{weak}");
        }
        for fair in ["k7Tq-9xLm", "mua-he-2019"] {
            assert_eq!(Strength::of(fair), Strength::Fair, "{fair}");
        }
        for strong in ["correct horse battery staple", "vG7#kQ2!pZx9Lm4t"] {
            assert_eq!(Strength::of(strong), Strength::Strong, "{strong}");
        }
        for _ in 0..200 {
            let made = crate::generator::password(&Default::default()).unwrap();
            assert_eq!(Strength::of(&made), Strength::Strong, "{}", *made);
        }
    }
}
