//! Time-based one-time codes (RFC 6238).

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Totp {
    secret: Secret,
    algorithm: Algorithm,
    digits: u32,
    period: u64,
}

#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
struct Secret(Vec<u8>);

impl Totp {
    /// Reads an `otpauth://totp/` address or a bare Base32 secret.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let is_address = text
            .get(..10)
            .is_some_and(|s| s.eq_ignore_ascii_case("otpauth://"));
        if !is_address {
            return Self::new(text, Algorithm::Sha1, 6, 30);
        }

        let rest = &text[10..];
        if !rest
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("totp/"))
        {
            return Err(Error::Totp);
        }
        let query = rest.split_once('?').ok_or(Error::Totp)?.1;
        let query = query.split('#').next().unwrap_or_default();

        let (mut secret, mut algorithm, mut digits, mut period) = (None, Algorithm::Sha1, 6, 30);
        for (name, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
            match name.to_ascii_lowercase().as_str() {
                "secret" => secret = Some(value),
                "algorithm" => {
                    algorithm = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1,
                        "SHA256" => Algorithm::Sha256,
                        "SHA512" => Algorithm::Sha512,
                        _ => return Err(Error::Totp),
                    }
                }
                "digits" => digits = value.parse().map_err(|_| Error::Totp)?,
                "period" => period = value.parse().map_err(|_| Error::Totp)?,
                _ => {}
            }
        }
        Self::new(secret.ok_or(Error::Totp)?, algorithm, digits, period)
    }

    fn new(secret: &str, algorithm: Algorithm, digits: u32, period: u64) -> Result<Self> {
        // Sites print secrets in lower case, in groups, and with or without
        // padding, which an address may percent-encode.
        let clean = Zeroizing::new(
            secret
                .replace("%3D", "")
                .replace("%3d", "")
                .chars()
                .filter(|c| !matches!(c, ' ' | '-' | '='))
                .map(|c| c.to_ascii_uppercase())
                .collect::<String>(),
        );
        let bytes = data_encoding::BASE32_NOPAD
            .decode(clean.as_bytes())
            .map(Secret)
            .map_err(|_| Error::Totp)?;
        if bytes.0.is_empty() || !(6..=8).contains(&digits) || !(1..=3600).contains(&period) {
            return Err(Error::Totp);
        }
        Ok(Self {
            secret: bytes,
            algorithm,
            digits,
            period,
        })
    }

    /// How long each code is valid, in seconds.
    pub fn period(&self) -> u64 {
        self.period
    }

    /// The code at `unix_seconds`, and how many seconds it stays valid.
    pub fn code(&self, unix_seconds: u64) -> (String, u64) {
        let counter = (unix_seconds / self.period).to_be_bytes();
        let mac = match self.algorithm {
            Algorithm::Sha1 => mac::<Hmac<Sha1>>(&self.secret.0, &counter),
            Algorithm::Sha256 => mac::<Hmac<Sha256>>(&self.secret.0, &counter),
            Algorithm::Sha512 => mac::<Hmac<Sha512>>(&self.secret.0, &counter),
        };
        let start = usize::from(mac[mac.len() - 1] & 0xf);
        let word = u32::from_be_bytes([mac[start], mac[start + 1], mac[start + 2], mac[start + 3]]);
        let code = (word & 0x7fff_ffff) % 10u32.pow(self.digits);
        (
            format!("{code:0width$}", width = self.digits as usize),
            self.period - unix_seconds % self.period,
        )
    }
}

fn mac<M: Mac + KeyInit>(secret: &[u8], counter: &[u8]) -> Vec<u8> {
    let mut mac = <M as KeyInit>::new_from_slice(secret).expect("HMAC takes a key of any length");
    mac.update(counter);
    mac.finalize().into_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B.
    #[test]
    fn matches_the_rfc_vectors() {
        let seed = "1234567890".repeat(7);
        let cases = [
            (
                "SHA1",
                20,
                [
                    "94287082", "07081804", "14050471", "89005924", "69279037", "65353130",
                ],
            ),
            (
                "SHA256",
                32,
                [
                    "46119246", "68084774", "67062674", "91819424", "90698825", "77737706",
                ],
            ),
            (
                "SHA512",
                64,
                [
                    "90693936", "25091201", "99943326", "93441116", "38618901", "47863826",
                ],
            ),
        ];
        let times = [
            59,
            1111111109,
            1111111111,
            1234567890,
            2000000000,
            20000000000,
        ];
        for (algorithm, len, codes) in cases {
            let secret = data_encoding::BASE32_NOPAD.encode(&seed.as_bytes()[..len]);
            let address =
                format!("otpauth://totp/x?secret={secret}&algorithm={algorithm}&digits=8");
            let totp = Totp::parse(&address).unwrap();
            for (time, code) in times.into_iter().zip(codes) {
                assert_eq!(totp.code(time).0, code, "{algorithm} at {time}");
            }
        }
    }

    #[test]
    fn accepts_secrets_the_way_sites_print_them() {
        let plain = Totp::parse("JBSWY3DPEHPK3PXP").unwrap();
        for same in [
            " jbsw y3dp ehpk 3pxp ",
            "JBSW-Y3DP-EHPK-3PXP",
            "otpauth://totp/A:b?secret=JBSWY3DPEHPK3PXP&issuer=A",
            "OTPAUTH://TOTP/A?issuer=A&secret=jbswy3dpehpk3pxp%3D%3D",
        ] {
            assert!(Totp::parse(same).unwrap() == plain, "{same}");
        }
    }

    #[test]
    fn says_how_long_the_code_lasts() {
        let totp = Totp::parse("JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(totp.code(0).1, 30);
        assert_eq!(totp.code(59).1, 1);
        assert_eq!(totp.code(30).0, totp.code(59).0);
    }

    #[test]
    fn bad_input_is_refused() {
        for bad in [
            "",
            "not base32!",
            "otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP",
            "otpauth://totp/x",
            "otpauth://totp/x?issuer=A",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=99",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&period=0",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
            "mật khẩu một",
        ] {
            assert!(Totp::parse(bad).is_err(), "{bad}");
        }
    }
}
