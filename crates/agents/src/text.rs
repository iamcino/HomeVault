//! What people type and read.

use std::time::Duration;

pub use vault_client::plain;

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
