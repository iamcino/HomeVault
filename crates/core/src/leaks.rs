//! Whether a password is in the lists that were stolen from other places. The
//! list is with Have I Been Pwned. It is asked for everything that begins with
//! the same five signs, so it never learns which password was meant.

use std::fmt::Write;

use sha1::{Digest, Sha1};

/// The SHA-1 of a password, as that list has it. It must not leave the device.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Print(String);

const SHARED: usize = 5;

impl Print {
    pub fn of(password: &str) -> Self {
        let mut text = String::with_capacity(40);
        for byte in Sha1::digest(password.as_bytes()) {
            let _ = write!(text, "{byte:02X}");
        }
        Self(text)
    }

    /// The part that others may see. About one in a million passwords has the
    /// same.
    pub fn shared(&self) -> &str {
        &self.0[..SHARED]
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// How often the password was seen, by the answer for [`Print::shared`].
    /// None when that is no such answer, but the page of a hotel, say.
    pub fn times_in(&self, answer: &str) -> Option<u64> {
        let mut times = 0;
        let mut lines = 0;
        for line in answer.lines().filter(|line| !line.is_empty()) {
            let (rest, count) = line.split_once(':')?;
            if rest.len() != 40 - SHARED || !rest.bytes().all(|one| one.is_ascii_hexdigit()) {
                return None;
            }
            let count: u64 = count.trim().parse().ok()?;
            if rest.eq_ignore_ascii_case(&self.0[SHARED..]) {
                times = count;
            }
            lines += 1;
        }
        (lines > 0).then_some(times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_password_by_the_rest_of_its_print() {
        let print = Print::of("password");
        assert_eq!(print.as_str(), "5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8");
        assert_eq!(print.shared(), "5BAA6");
        let other = "0018A45C4D1DEF81644B54AB7F969B88D65:3\r\n";
        let own = "1E4C9B93F3F0682250B6CF8331B7EE68FD8:52256179\r\n";
        // What only makes the answer longer is counted as 0.
        let padding = "0123456789ABCDEF0123456789ABCDEF012:0";
        let answer = format!("{other}{own}{padding}");
        assert_eq!(print.times_in(&answer), Some(52_256_179));
        assert_eq!(print.times_in(other), Some(0));
    }

    #[test]
    fn takes_no_other_page_for_an_answer() {
        let print = Print::of("password");
        for page in ["", "<!doctype html>", "a: 1", "Welcome: 5\n"] {
            assert_eq!(print.times_in(page), None, "{page}");
        }
    }
}
