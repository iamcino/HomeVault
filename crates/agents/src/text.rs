//! What people type and read.

pub use vault_client::{asks::duration, plain};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_text_cannot_fake_the_screen() {
        assert_eq!(plain("a\x1b[2J\r\nb\u{202e}c"), "a [2J  b c");
        assert_eq!(plain(&"x".repeat(500)).len(), 200);
        assert_eq!(plain("đăng bản mới"), "đăng bản mới");
    }
}
