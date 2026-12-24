//! A key that Windows keeps and that signs only after Windows Hello.

use vault_agents::Result;
use windows::{
    core::{Array, HSTRING},
    Security::{
        Credentials::{
            KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
        },
        Cryptography::CryptographicBuffer,
    },
};

const NAME: &str = "Home Vault";

pub fn can_sign() -> bool {
    KeyCredentialManager::IsSupportedAsync()
        .and_then(|asked| asked.join())
        .unwrap_or_default()
}

/// The same signature each time for the same text. `new` replaces the key.
pub fn sign(new: bool, what: &[u8]) -> Result<Vec<u8>> {
    let name = HSTRING::from(NAME);
    let found = match new {
        true => {
            let replace = KeyCredentialCreationOption::ReplaceExisting;
            KeyCredentialManager::RequestCreateAsync(&name, replace)?.join()?
        }
        false => KeyCredentialManager::OpenAsync(&name)?.join()?,
    };
    check(found.Status()?)?;
    let key: KeyCredential = found.Credential()?;
    let signed = key
        .RequestSignAsync(&CryptographicBuffer::CreateFromByteArray(what)?)?
        .join()?;
    check(signed.Status()?)?;
    let mut signature = Array::new();
    CryptographicBuffer::CopyToByteArray(&signed.Result()?, &mut signature)?;
    Ok(signature.to_vec())
}

fn check(status: KeyCredentialStatus) -> Result<()> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err("Windows Hello was cancelled".into())
        }
        KeyCredentialStatus::NotFound => {
            Err("Windows Hello has changed. Use the master password".into())
        }
        _ => Err("Windows Hello does not work now".into()),
    }
}
