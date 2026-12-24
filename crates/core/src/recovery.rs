//! Finds the recovery codes in whatever a site gives: numbered lists, two
//! columns, bullets, commas, with or without the words around them.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub code: String,
    /// The text says so, with a tick or in words.
    pub used: bool,
}

/// The codes in a pasted text, each once.
pub fn find(text: &str) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for line in text.lines() {
        let (line, used) = without_marks(line);
        for part in parts(&line) {
            let words: Vec<_> = part.split_whitespace().collect();
            let mut take = |code: String| found.push(Found { code, used });
            // "1234 5678" is one code; so are the groups of longer ones.
            if words.len().is_multiple_of(2) && are_groups(&words) {
                words.chunks(2).for_each(|pair| take(pair.join(" ")));
                continue;
            }
            let codes = words.iter().filter_map(|word| code(word, words.len() == 1));
            codes.for_each(take);
        }
    }
    // Codes of one site look alike; what does not is a date, a name or a word.
    let mut shapes = BTreeMap::<_, usize>::new();
    for one in &found {
        *shapes.entry(shape(&one.code)).or_default() += 1;
    }
    let first = |look: &String| found.iter().position(|one| shape(&one.code) == *look);
    let usual = shapes
        .iter()
        .max_by_key(|(look, count)| (**count, std::cmp::Reverse(first(look))));
    let usual = usual.filter(|(_, count)| **count > 1);
    let usual = usual.map(|(look, _)| look.clone());
    let mut kept: Vec<Found> = Vec::new();
    for one in found {
        let fits = usual.as_ref().is_none_or(|look| shape(&one.code) == *look);
        if fits && kept.iter().all(|other| other.code != one.code) {
            kept.push(one);
        }
    }
    kept
}

const TICKS: [char; 3] = ['✓', '✔', '☑'];
const BULLETS: [char; 4] = ['☐', '•', '·', '*'];
const USED: [&str; 3] = ["(đã dùng)", "(used)", "already used"];

/// The line without its bullets, ticks and numbers, which become wide gaps.
fn without_marks(line: &str) -> (String, bool) {
    let mut line = line.to_owned();
    let start = line.trim_start();
    let mut used = start.starts_with(TICKS) || start.starts_with("[x]") || start.starts_with("[X]");
    for word in USED {
        // Upper case letters may be of another length, so only the usual ones
        // are looked for.
        for word in [word.to_owned(), first_upper(word)] {
            if line.contains(&word) {
                used = true;
                line = line.replace(&word, "  ");
            }
        }
    }
    for mark in ["[x]", "[X]", "[ ]"] {
        line = line.replace(mark, "  ");
    }
    line = line.replace(|c| TICKS.contains(&c) || BULLETS.contains(&c), "  ");
    let start = line.trim_start();
    if let Some(rest) = start.strip_prefix(['-', '–']) {
        if rest.starts_with(char::is_whitespace) {
            line = rest.trim_start().to_owned();
        }
    }
    (without_numbers(&line), used)
}

fn first_upper(word: &str) -> String {
    let mut upper = false;
    let change = |c: char| match !upper && c.is_alphabetic() {
        true => {
            upper = true;
            c.to_uppercase().next().unwrap_or(c)
        }
        false => c,
    };
    word.chars().map(change).collect()
}

/// `1.`, `#2:` and `3)` count the codes and are not part of them.
fn without_numbers(line: &str) -> String {
    let mut out = String::new();
    for piece in line.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let number = word.strip_prefix('#').unwrap_or(word);
        let number = number.strip_suffix(['.', ')', ':']).unwrap_or("");
        let counts = (1..=2).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
            && word.len() < piece.len();
        out.push_str(if counts { "   " } else { piece });
    }
    out
}

/// Columns stand apart by a tab, a sign or more than one space.
fn parts(line: &str) -> Vec<String> {
    let line = line.replace(['\t', ',', ';', '|'], "  ");
    line.split("  ")
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn are_groups(words: &[&str]) -> bool {
    let is_group = |word: &&str| {
        (3..=5).contains(&word.len())
            && word.len() == words[0].len()
            && word.bytes().all(|b| b.is_ascii_digit())
    };
    words.iter().all(is_group)
}

fn code(word: &str, alone: bool) -> Option<String> {
    let word = word.trim_start_matches(['"', '\'', '(']);
    let word = word.trim_end_matches(['"', '\'', ')', '.', ':']);
    let bits: Vec<_> = word.split('-').collect();
    let plain = |bit: &&str| !bit.is_empty() && bit.bytes().all(|b| b.is_ascii_alphanumeric());
    if !(5..=64).contains(&word.len()) || !bits.iter().all(plain) {
        return None;
    }
    let even =
        bits.len() > 1 && bits[0].len() > 2 && bits.iter().all(|bit| bit.len() == bits[0].len());
    let is_code = word.bytes().any(|b| b.is_ascii_digit()) || even || (alone && word.len() > 6);
    is_code.then(|| word.to_owned())
}

fn shape(code: &str) -> String {
    let look = |c: char| if c.is_ascii_alphanumeric() { 'x' } else { c };
    code.chars().map(look).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn is(text: &str, codes: &[&str]) -> Vec<Found> {
        let found = find(text);
        let all: Vec<_> = found.iter().map(|one| one.code.as_str()).collect();
        assert_eq!(all, codes);
        found
    }

    #[test]
    fn reads_the_lists_that_sites_give() {
        is("a1b2c-3d4e5\nf6a7b-8c9d0", &["a1b2c-3d4e5", "f6a7b-8c9d0"]);
        let google = "SAVE YOUR BACKUP CODES\nKeep these backup codes somewhere safe but accessible.\n\n 1. 1234 5678\t 6. 2345 6789\n 2. 3456 7890\t 7. 4567 8901\n\n(someone@example.com)\n* You can only use each backup code once.\n* These codes were generated on: Dec 24, 2026.";
        is(
            google,
            &["1234 5678", "2345 6789", "3456 7890", "4567 8901"],
        );
        is(
            " 1. 1234 5678       6. 2345 6789\r\n10. 3456 7890",
            &["1234 5678", "2345 6789", "3456 7890"],
        );
        is("These are your backup codes for account x. Keep these safe!\n\n* abcd-efgh\n* 1234-ijkl\n* mnop-qrst", &["abcd-efgh", "1234-ijkl", "mnop-qrst"]);
        is("R12345", &["R12345"]);
        is(
            "ABCDE-FGHIJ-KLMNO-PQRST-UVWXY",
            &["ABCDE-FGHIJ-KLMNO-PQRST-UVWXY"],
        );
        is(
            "12345678, 23456789; 34567890",
            &["12345678", "23456789", "34567890"],
        );
        is(
            "abcdefabcd\nfedcbafedc\n0123456789",
            &["abcdefabcd", "fedcbafedc", "0123456789"],
        );
        is("1) 8f3k29d2\n2) 7g4k12k3", &["8f3k29d2", "7g4k12k3"]);
        is(
            "12345678 23456789 34567890",
            &["12345678", "23456789", "34567890"],
        );
    }

    #[test]
    fn leaves_out_what_is_no_code() {
        is(
            "Generated 2026-12-24\n8f3k2-9d2ls\n7g4k1-2k3l4",
            &["8f3k2-9d2ls", "7g4k1-2k3l4"],
        );
        is("Hello there my friend", &[]);
        is(
            "aaaa-1111\naaaa-1111\nbbbb-1111",
            &["aaaa-1111", "bbbb-1111"],
        );
    }

    #[test]
    fn knows_which_are_used() {
        let found = is(
            "[x] aaaa-1111\n[ ] bbbb-2222\ncccc-3333 (đã dùng)\ndddd-4444 (Used)",
            &["aaaa-1111", "bbbb-2222", "cccc-3333", "dddd-4444"],
        );
        let used: Vec<_> = found.iter().map(|one| one.used).collect();
        assert_eq!(used, [true, false, true, true]);
    }
}
