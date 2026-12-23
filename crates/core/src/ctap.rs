//! How Windows talks to a program that keeps passkeys: in the words that
//! browsers use with security keys.
//!
//! See <https://fidoalliance.org/specs/fido-v2.1-ps-20210615/fido-client-to-authenticator-protocol-v2.1-ps-errata-20220621.html>.

use data_encoding::BASE64URL_NOPAD;
use sha2::{Digest, Sha256};

use crate::{
    passkey::{Registration, Signed},
    Error, Result,
};

/// ES256, the only kind of key that Home Vault makes. Every site takes it.
const ES256: i64 = -7;
/// Nothing in a request is nested deeper than this.
const DEEPEST: u8 = 8;

/// Binary values are in Base64url, as everywhere else in the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    pub client_data_hash: [u8; 32],
    pub rp_id: String,
    pub rp_name: String,
    pub user_id: String,
    pub user_name: String,
    /// The account has these already.
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Get {
    pub client_data_hash: [u8; 32],
    pub rp_id: String,
    /// Any passkey of the site when empty.
    pub allow: Vec<String>,
}

impl New {
    pub fn parse(request: &[u8]) -> Result<Self> {
        let request = parse(request)?;
        let site = request.at(2)?;
        let user = request.at(3)?;
        let rp_id = site.named("id")?.text()?;
        let user_name = user.named("name").or_else(|_| user.named("displayName"));
        let kinds = request.at(4)?.list()?;
        let known = |kind: &Value| kind.named("alg").is_ok_and(|alg| *alg == Value::Int(ES256));
        if !kinds.iter().any(known) {
            return Err(Error::Format);
        }
        Ok(Self {
            client_data_hash: hash(request.at(1)?)?,
            rp_name: match site.named("name") {
                Ok(name) => name.text()?.into(),
                Err(_) => rp_id.into(),
            },
            rp_id: rp_id.into(),
            user_id: BASE64URL_NOPAD.encode(user.named("id")?.bytes()?),
            user_name: user_name.and_then(Value::text).unwrap_or_default().into(),
            exclude: ids(request.at(5))?,
        })
    }
}

impl Get {
    pub fn parse(request: &[u8]) -> Result<Self> {
        let request = parse(request)?;
        Ok(Self {
            rp_id: request.at(1)?.text()?.into(),
            client_data_hash: hash(request.at(2)?)?,
            allow: ids(request.at(3))?,
        })
    }
}

/// The answer to a request for a new passkey.
pub fn registered(made: &Registration) -> Result<Vec<u8>> {
    let mut out = vec![0xa3, 0x01];
    text(&mut out, "none");
    out.push(0x02);
    bytes(&mut out, &decode(&made.authenticator_data)?);
    out.extend([0x03, 0xa0]);
    Ok(out)
}

/// The answer to a request to log in.
pub fn signed(signed: &Signed) -> Result<Vec<u8>> {
    let mut out = vec![0xa4, 0x01, 0xa2];
    text(&mut out, "id");
    bytes(&mut out, &decode(&signed.id)?);
    text(&mut out, "type");
    text(&mut out, "public-key");
    out.push(0x02);
    bytes(&mut out, &decode(&signed.authenticator_data)?);
    out.push(0x03);
    bytes(&mut out, &decode(&signed.signature)?);
    out.extend([0x04, 0xa1]);
    text(&mut out, "id");
    bytes(&mut out, &decode(&signed.user_id)?);
    Ok(out)
}

/// What Home Vault can do.
pub fn info() -> Vec<u8> {
    let mut out = vec![0xa5, 0x01, 0x82];
    text(&mut out, "FIDO_2_0");
    text(&mut out, "FIDO_2_1");
    out.push(0x03);
    // The same as in every new passkey: no model number.
    bytes(&mut out, &[0; 16]);
    out.extend([0x04, 0xa3]);
    for option in ["rk", "up", "uv"] {
        text(&mut out, option);
        out.push(0xf5);
    }
    out.extend([0x09, 0x81]);
    text(&mut out, "internal");
    out.extend([0x0a, 0x81, 0xa2]);
    text(&mut out, "alg");
    out.push(0x26);
    text(&mut out, "type");
    text(&mut out, "public-key");
    out
}

/// What Windows signs of a request.
pub fn digest(request: &[u8]) -> [u8; 32] {
    Sha256::digest(request).into()
}

fn head(out: &mut Vec<u8>, kind: u8, length: usize) {
    match length {
        0..24 => out.push(kind | length as u8),
        24..256 => out.extend([kind | 24, length as u8]),
        // Nothing here comes near the most this can hold.
        _ => {
            out.push(kind | 25);
            out.extend((length as u16).to_be_bytes());
        }
    }
}

fn text(out: &mut Vec<u8>, text: &str) {
    head(out, 0x60, text.len());
    out.extend(text.as_bytes());
}

fn bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    head(out, 0x40, bytes.len());
    out.extend(bytes);
}

fn decode(text: &str) -> Result<Vec<u8>> {
    BASE64URL_NOPAD
        .decode(text.as_bytes())
        .map_err(|_| Error::Format)
}

fn hash(value: &Value) -> Result<[u8; 32]> {
    value.bytes()?.try_into().map_err(|_| Error::Format)
}

/// The passkeys in a list that may be missing.
fn ids(list: Result<&Value>) -> Result<Vec<String>> {
    let Ok(list) = list else {
        return Ok(Vec::new());
    };
    let ids = list.list()?.iter().map(|one| {
        let id = one.named("id")?.bytes()?;
        Ok(BASE64URL_NOPAD.encode(id))
    });
    ids.collect()
}

#[derive(Debug, PartialEq)]
enum Value<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    Text(&'a str),
    List(Vec<Value<'a>>),
    Map(Vec<(Value<'a>, Value<'a>)>),
    /// True, false and the like, which decide nothing here.
    Other,
}

impl<'a> Value<'a> {
    fn get(&self, key: &Value) -> Result<&Value<'a>> {
        let Value::Map(pairs) = self else {
            return Err(Error::Format);
        };
        let found = pairs.iter().find(|(name, _)| name == key);
        found.map(|(_, value)| value).ok_or(Error::Format)
    }

    fn at(&self, key: i64) -> Result<&Value<'a>> {
        self.get(&Value::Int(key))
    }

    fn named(&self, key: &str) -> Result<&Value<'a>> {
        self.get(&Value::Text(key))
    }

    fn text(&self) -> Result<&'a str> {
        match self {
            Value::Text(text) => Ok(text),
            _ => Err(Error::Format),
        }
    }

    fn bytes(&self) -> Result<&'a [u8]> {
        match self {
            Value::Bytes(bytes) => Ok(bytes),
            _ => Err(Error::Format),
        }
    }

    fn list(&self) -> Result<&[Value<'a>]> {
        match self {
            Value::List(list) => Ok(list),
            _ => Err(Error::Format),
        }
    }
}

fn parse(mut from: &[u8]) -> Result<Value<'_>> {
    let value = read(&mut from, 0)?;
    match from.is_empty() {
        true => Ok(value),
        false => Err(Error::Format),
    }
}

fn read<'a>(from: &mut &'a [u8], depth: u8) -> Result<Value<'a>> {
    if depth > DEEPEST {
        return Err(Error::Format);
    }
    let first = take(from, 1)?[0];
    let small = first & 0x1f;
    let number = match small {
        0..24 => u64::from(small),
        24..28 => {
            let bytes = take(from, 1 << (small - 24))?;
            let add = |sum, byte: &u8| sum << 8 | u64::from(*byte);
            bytes.iter().fold(0, add)
        }
        // Without a length up front, which this protocol does not allow.
        _ => return Err(Error::Format),
    };
    let length = || usize::try_from(number).map_err(|_| Error::Format);
    let int = || i64::try_from(number).map_err(|_| Error::Format);
    Ok(match first >> 5 {
        0 => Value::Int(int()?),
        1 => Value::Int(-1 - int()?),
        2 => Value::Bytes(take(from, length()?)?),
        3 => {
            let text = take(from, length()?)?;
            Value::Text(std::str::from_utf8(text).map_err(|_| Error::Format)?)
        }
        // These stop at the end of the request, however long they claim to be.
        4 => {
            let items = (0..number).map(|_| read(from, depth + 1));
            Value::List(items.collect::<Result<_>>()?)
        }
        5 => {
            let pairs = (0..number).map(|_| Ok((read(from, depth + 1)?, read(from, depth + 1)?)));
            Value::Map(pairs.collect::<Result<_>>()?)
        }
        7 => Value::Other,
        _ => return Err(Error::Format),
    })
}

fn take<'a>(from: &mut &'a [u8], length: usize) -> Result<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(length).ok_or(Error::Format)?;
    *from = rest;
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passkey::Passkey;

    fn new_request(alg: u8) -> Vec<u8> {
        let mut out = vec![0xa6, 0x01];
        bytes(&mut out, &[7; 32]);
        out.extend([0x02, 0xa2]);
        for part in ["id", "example.com", "name", "Example"] {
            text(&mut out, part);
        }
        out.extend([0x03, 0xa3]);
        text(&mut out, "id");
        bytes(&mut out, b"user");
        for part in ["name", "ann", "displayName", "Ann"] {
            text(&mut out, part);
        }
        out.extend([0x04, 0x82]);
        // -257 is RSA.
        for kind in [&[0x39, 0x01, 0x00][..], &[alg]] {
            out.push(0xa2);
            text(&mut out, "alg");
            out.extend(kind);
            text(&mut out, "type");
            text(&mut out, "public-key");
        }
        out.extend([0x05, 0x81, 0xa2]);
        text(&mut out, "id");
        bytes(&mut out, b"old");
        text(&mut out, "type");
        text(&mut out, "public-key");
        out.extend([0x07, 0xa1]);
        text(&mut out, "rk");
        out.push(0xf5);
        out
    }

    #[test]
    fn reads_a_request_for_a_new_passkey() {
        let new = New {
            client_data_hash: [7; 32],
            rp_id: "example.com".into(),
            rp_name: "Example".into(),
            user_id: BASE64URL_NOPAD.encode(b"user"),
            user_name: "ann".into(),
            exclude: vec![BASE64URL_NOPAD.encode(b"old")],
        };
        assert_eq!(New::parse(&new_request(0x26)).unwrap(), new);
        // Without ES256 there is no key that the site would take.
        assert!(New::parse(&new_request(0x27)).is_err());
    }

    #[test]
    fn reads_a_request_to_log_in() {
        let mut request = vec![0xa2, 0x01];
        text(&mut request, "example.com");
        request.push(0x02);
        bytes(&mut request, &[7; 32]);
        let get = Get::parse(&request).unwrap();
        assert_eq!((&*get.rp_id, get.allow.len()), ("example.com", 0));
    }

    #[test]
    fn broken_requests_are_refused() {
        let good = new_request(0x26);
        for end in 0..good.len() {
            assert!(New::parse(&good[..end]).is_err());
        }
        assert!(New::parse(&[&good[..], &[0]].concat()).is_err());
        assert!(parse(&[0x81; 100]).is_err());
        // A list and a text that claim to be endless.
        assert!(parse(&[0x9b, 255, 255, 255, 255, 255, 255, 255, 255]).is_err());
        assert!(parse(&[0x7b, 255, 255, 255, 255, 255, 255, 255, 255]).is_err());
    }

    #[test]
    fn answers_can_be_read_back() {
        let passkey = Passkey::generate("example.com", "dXNlcg", "ann").unwrap();
        let made = passkey.register().unwrap();
        let answer = registered(&made).unwrap();
        let answer = parse(&answer).unwrap();
        assert_eq!(answer.at(1).unwrap().text().unwrap(), "none");
        let data = decode(&made.authenticator_data).unwrap();
        assert_eq!(answer.at(2).unwrap().bytes().unwrap(), data);

        let proof = passkey.sign_hash(&[7; 32]).unwrap();
        let answer = signed(&proof).unwrap();
        let answer = parse(&answer).unwrap();
        let id = answer.at(1).unwrap().named("id").unwrap().bytes().unwrap();
        assert_eq!(BASE64URL_NOPAD.encode(id), passkey.id);
        let user = answer.at(4).unwrap().named("id").unwrap();
        assert_eq!(user.bytes().unwrap(), b"user");

        let info = info();
        let kinds = parse(&info).unwrap();
        let kinds = kinds.at(10).unwrap().list().unwrap();
        assert_eq!(*kinds[0].named("alg").unwrap(), Value::Int(ES256));
    }
}
