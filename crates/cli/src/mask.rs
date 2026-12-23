//! Hides secrets in what a command prints, so that they do not end up in an
//! agent's context by accident. It is no defence against a command that wants
//! to leak them: one that prints a secret backwards gets it through.

use std::io::{self, Read, Write};

use zeroize::Zeroizing;

const HIDDEN: &[u8] = b"[hidden by hv]";

/// Shorter values would hide half of any normal output.
const SHORTEST: usize = 4;

#[derive(Clone, Default)]
pub struct Mask {
    /// Longest first, so a secret that contains another is hidden whole.
    secrets: Vec<Zeroizing<Vec<u8>>>,
}

impl Mask {
    pub fn add(&mut self, value: &str) {
        for line in value.lines().map(str::trim) {
            if line.len() >= SHORTEST {
                self.secrets.push(Zeroizing::new(line.into()));
            }
        }
        self.secrets.sort_by_key(|secret| usize::MAX - secret.len());
        self.secrets.dedup();
    }

    /// Cleans text that is held whole. When it was `cut` off, a piece of a
    /// secret at the end is left out too.
    pub fn text(&self, input: &[u8], cut: bool) -> String {
        String::from_utf8_lossy(&self.clean(input, !cut).0).into_owned()
    }

    /// Copies everything, holding back only what may be the start of a secret.
    pub fn copy(&self, mut from: impl Read, mut to: impl Write) -> io::Result<()> {
        let mut chunk = Zeroizing::new(vec![0; 64 * 1024]);
        let mut held = Zeroizing::new(Vec::new());
        loop {
            let read = match from.read(&mut chunk) {
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            held.extend_from_slice(&chunk[..read]);
            let (out, used) = self.clean(&held, read == 0);
            to.write_all(&out)?;
            to.flush()?;
            if read == 0 {
                return Ok(());
            }
            held.drain(..used);
        }
    }

    /// The cleaned text, and how much of the input it stands for.
    fn clean(&self, input: &[u8], end: bool) -> (Vec<u8>, usize) {
        let mut out = Vec::with_capacity(input.len());
        let mut at = 0;
        while at < input.len() {
            let rest = &input[at..];
            let may_grow =
                |secret: &Zeroizing<Vec<u8>>| secret.len() > rest.len() && secret.starts_with(rest);
            if !end && self.secrets.iter().any(may_grow) {
                break;
            }
            match self.secrets.iter().find(|s| rest.starts_with(s)) {
                Some(secret) => {
                    out.extend_from_slice(HIDDEN);
                    at += secret.len();
                }
                None => {
                    out.push(rest[0]);
                    at += 1;
                }
            }
        }
        (out, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hands out a few bytes at a time, like a slow command.
    struct Slowly<'a>(&'a [u8], usize);

    impl Read for Slowly<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let size = self.1.min(self.0.len());
            buffer[..size].copy_from_slice(&self.0[..size]);
            self.0 = &self.0[size..];
            Ok(size)
        }
    }

    fn masked(secrets: &[&str], text: &str, step: usize) -> String {
        let mut mask = Mask::default();
        secrets.iter().for_each(|secret| mask.add(secret));
        let mut out = Vec::new();
        mask.copy(Slowly(text.as_bytes(), step), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn hides_secrets_wherever_the_output_is_cut() {
        let secrets = ["hunter22", "hunter22-long", "tài khoản"];
        let text = "a hunter22 b hunter22-long c hunter2 tài khoản hunt";
        let want = "a [hidden by hv] b [hidden by hv] c hunter2 [hidden by hv] hunt";
        for step in 1..=text.len() {
            assert_eq!(masked(&secrets, text, step), want, "step {step}");
        }
    }

    #[test]
    fn hides_what_is_left_of_a_secret_that_was_cut_off() {
        let mut mask = Mask::default();
        mask.add("hunter22");
        assert_eq!(mask.text(b"x hunter22 hunt", true), "x [hidden by hv] ");
        assert_eq!(
            mask.text(b"x hunter22 hunt", false),
            "x [hidden by hv] hunt"
        );
    }

    #[test]
    fn hides_each_line_of_a_key_and_leaves_short_values() {
        assert_eq!(
            masked(&["-BEGIN-\nabcdef\n"], "x abcdef y", 3),
            "x [hidden by hv] y"
        );
        assert_eq!(masked(&["ab", ""], "ab cab", 2), "ab cab");
    }
}
