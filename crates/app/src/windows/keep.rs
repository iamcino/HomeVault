//! What Windows closes so that only this person's account on this computer can
//! open it.

use vault_agents::Result;
use windows::{
    core::w,
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    },
};
use zeroize::Zeroize;

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        // Windows only reads what it is given here.
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Takes what Windows has made, and wipes the place where it was.
fn take(made: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: Windows gave this many bytes, and nobody else has them.
    let bytes = unsafe { std::slice::from_raw_parts_mut(made.pbData, made.cbData as usize) };
    let taken = bytes.to_vec();
    bytes.zeroize();
    // SAFETY: this is how Windows wants it back, and it is not used after.
    unsafe { LocalFree(Some(HLOCAL(made.pbData.cast()))) };
    taken
}

pub fn keep(what: &[u8]) -> Result<Vec<u8>> {
    let (what, mut made) = (blob(what)?, CRYPT_INTEGER_BLOB::default());
    let quiet = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: both live until it returns.
    unsafe { CryptProtectData(&what, w!("Home Vault"), None, None, None, quiet, &mut made)? };
    Ok(take(made))
}

pub fn kept(closed: &[u8]) -> Result<Vec<u8>> {
    let (closed, mut made) = (blob(closed)?, CRYPT_INTEGER_BLOB::default());
    let quiet = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: both live until it returns.
    unsafe { CryptUnprotectData(&closed, None, None, None, None, quiet, &mut made)? };
    Ok(take(made))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_gives_back_what_it_kept() {
        let closed = keep(b"a key").unwrap();
        assert!(!closed.windows(5).any(|some| some == b"a key"));
        assert_eq!(kept(&closed).unwrap(), b"a key");
        assert!(kept(&closed[1..]).is_err());
    }
}
