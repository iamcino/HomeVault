//! Asks Have I Been Pwned about passwords. Only the first five signs of a
//! print go there, without anything about the person, and the answer is always
//! about as long, whatever is in it.

use http::Request;
use vault_core::leaks::Print;

use crate::{transport, Error, Result};

pub const SERVICE: &str = "https://api.pwnedpasswords.com";

/// How often each of them was seen. They must all begin the same.
pub fn times(service: &str, prints: &[Print]) -> Result<Vec<u64>> {
    let Some(first) = prints.first() else {
        return Ok(Vec::new());
    };
    let request = Request::get(format!("{service}/range/{}", first.shared()))
        .header("add-padding", "true")
        .header("user-agent", "HomeVault")
        .body(Vec::new())
        .map_err(|error| Error::Invalid(error.to_string()))?;
    let (status, answer) = transport::run(request)?;
    let answer = String::from_utf8(answer).map_err(|_| Error::Answer)?;
    if status != 200 {
        return Err(Error::Answer);
    }
    let times = prints.iter().map(|print| print.times_in(&answer));
    times.collect::<Option<_>>().ok_or(Error::Answer)
}
