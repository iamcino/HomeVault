use std::{io::Write, time::Duration};

use zeroize::Zeroizing;

use crate::Result;

/// Asks the person. Secrets are never taken from arguments, because other
/// programs can read those.
pub struct Prompt {
    stdin: bool,
}

impl Prompt {
    pub fn new(stdin: bool) -> Self {
        Self { stdin }
    }

    pub fn secret(&self, label: &str) -> Result<Zeroizing<String>> {
        if self.stdin {
            return read_line().map(Zeroizing::new);
        }
        Ok(Zeroizing::new(rpassword::prompt_password(format!(
            "{label}: "
        ))?))
    }

    pub fn new_password(&self) -> Result<Zeroizing<String>> {
        let password = self.secret("New master password")?;
        if password.chars().count() < 12 {
            return Err("use at least 12 characters. A few random words work well".into());
        }
        if !self.stdin && *self.secret("Once more")? != *password {
            return Err("the two passwords are different".into());
        }
        Ok(password)
    }

    pub fn line(&self, label: &str) -> Result<String> {
        eprint!("{label}: ");
        std::io::stderr().flush()?;
        read_line()
    }
}

fn read_line() -> Result<String> {
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line)? == 0 {
        return Err("no answer".into());
    }
    Ok(line.trim_end_matches(['\r', '\n']).into())
}

/// `30s`, `15m`, `8h` or `7d`.
pub fn duration(text: &str) -> std::result::Result<Duration, String> {
    let bad = || format!("\"{text}\" is not a time. Use for example 15m, 8h or 7d");
    let unit = text.chars().last().ok_or_else(bad)?;
    let seconds = match unit {
        's' => 1,
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        _ => return Err(bad()),
    };
    let count: u32 = text[..text.len() - 1].parse().map_err(|_| bad())?;
    if count == 0 {
        return Err(bad());
    }
    Ok(Duration::from_secs(u64::from(count) * seconds))
}

/// Makes text from elsewhere safe to show: it stays on one line and cannot
/// move the cursor, hide something or change the reading direction.
pub fn plain(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    text.chars()
        .map(|c| if hidden(c) { ' ' } else { c })
        .take(200)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(duration("15m"), Ok(Duration::from_secs(900)));
        assert_eq!(duration("7d"), Ok(Duration::from_secs(604_800)));
        for bad in ["", "m", "0m", "5", "-1h", "1w", "5é"] {
            assert!(duration(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn foreign_text_cannot_fake_the_screen() {
        assert_eq!(plain("a\x1b[2J\r\nb\u{202e}c"), "a [2J  b c");
        assert_eq!(plain(&"x".repeat(500)).len(), 200);
        assert_eq!(plain("đăng bản mới"), "đăng bản mới");
    }
}
