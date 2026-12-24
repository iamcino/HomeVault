//! The part of `webauthn.dll` for apps that keep passkeys. Older versions of
//! Windows do not have it, so it is looked for while the app runs.
//!
//! See <https://github.com/microsoft/webauthn>, `webauthnplugin.h`.

use std::{ffi::c_void, ptr::null_mut};

use data_encoding::{BASE64, BASE64URL_NOPAD};
use vault_agents::Result;
use vault_core::ctap;
use windows::{
    core::{s, w, GUID, HRESULT, HSTRING, PCSTR, PCWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND, NTE_USER_CANCELLED},
        System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{GetForegroundWindow, SW_SHOWNORMAL},
        },
    },
};

use super::{is_packaged, plugin::CLASS};
use crate::desk::{Listed, Offered, Place, Verified};

const NAME: PCWSTR = w!("Home Vault");
/// Only for passkeys that the app would use for itself. It has none.
const SITE: PCWSTR = w!("cino.pw");
const LOGO: &str = include_str!("../../ui/logo.svg");

type GetState = unsafe extern "system" fn(*const GUID, *mut i32) -> HRESULT;
type Add = unsafe extern "system" fn(*const AddOptions, *mut *mut c_void) -> HRESULT;
type FreeAdded = unsafe extern "system" fn(*mut c_void);
type ForClass = unsafe extern "system" fn(*const GUID) -> HRESULT;
type AddCredentials = unsafe extern "system" fn(*const GUID, u32, *const Credential) -> HRESULT;
type Verify = unsafe extern "system" fn(*const Verification, *mut u32, *mut *mut u8) -> HRESULT;
type GetKey = unsafe extern "system" fn(*const GUID, *mut u32, *mut *mut u8) -> HRESULT;
type Free = unsafe extern "system" fn(*mut u8);

#[repr(C)]
struct AddOptions {
    name: PCWSTR,
    class: *const GUID,
    site: PCWSTR,
    light_logo: PCWSTR,
    dark_logo: PCWSTR,
    info_length: u32,
    info: *const u8,
    /// All sites when there are none.
    sites_length: u32,
    sites: *const PCWSTR,
}

#[repr(C)]
struct Credential {
    id_length: u32,
    id: *const u8,
    rp_id: PCWSTR,
    rp_name: PCWSTR,
    user_id_length: u32,
    user_id: *const u8,
    user_name: PCWSTR,
    display_name: PCWSTR,
}

#[repr(C)]
struct Verification {
    window: HWND,
    transaction: *const GUID,
    user_name: PCWSTR,
    hint: PCWSTR,
}

/// # Safety
/// `T` has to be the type of the function with this name.
pub(super) unsafe fn function<T: Copy>(name: PCSTR) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    // SAFETY: only the folder of Windows is searched, and the library stays
    // loaded for as long as the app runs.
    unsafe {
        let library =
            LoadLibraryExW(w!("webauthn.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(library, name)?;
        Some(std::mem::transmute_copy(&found))
    }
}

/// # Safety
/// As for [`function`].
unsafe fn needed<T: Copy>(name: PCSTR) -> Result<T> {
    // SAFETY: the caller promises it.
    let found = unsafe { function(name) };
    found.ok_or_else(|| "this Windows cannot use passkeys from other apps".into())
}

pub fn offered() -> Offered {
    if !is_packaged() {
        return Offered::Cannot;
    }
    // SAFETY: the types are those of the header, and the pointers live longer
    // than the call.
    unsafe {
        let Some(get) = function::<GetState>(s!("WebAuthNPluginGetAuthenticatorState")) else {
            return Offered::Cannot;
        };
        let mut state = 0;
        match get(&CLASS, &mut state) {
            done if done.is_err() => Offered::No,
            _ if state == 1 => Offered::Yes,
            _ => Offered::Waiting,
        }
    }
}

pub fn offer(on: bool) -> Result<()> {
    // SAFETY: as above.
    unsafe {
        if !on {
            let remove: ForClass = needed(s!("WebAuthNPluginRemoveAuthenticator"))?;
            return Ok(remove(&CLASS).ok()?);
        }
        let add: Add = needed(s!("WebAuthNPluginAddAuthenticator"))?;
        let free: FreeAdded = needed(s!("WebAuthNPluginFreeAddAuthenticatorResponse"))?;
        let logo = HSTRING::from(BASE64.encode(LOGO.as_bytes()));
        let info = ctap::info();
        let options = AddOptions {
            name: NAME,
            class: &CLASS,
            site: SITE,
            light_logo: PCWSTR(logo.as_ptr()),
            dark_logo: PCWSTR(logo.as_ptr()),
            info_length: info.len() as u32,
            info: info.as_ptr(),
            sites_length: 0,
            sites: std::ptr::null(),
        };
        let mut added = null_mut();
        add(&options, &mut added).ok()?;
        // It has the key that Windows signs with, which can be asked for later.
        free(added);
        Ok(())
    }
}

/// Where people allow the app to keep passkeys.
pub fn settings() -> Result<()> {
    open_settings(w!("ms-settings:passkeys-advancedoptions"))
}

pub fn pin_settings() -> Result<()> {
    open_settings(w!("ms-settings:signinoptions"))
}

fn open_settings(page: PCWSTR) -> Result<()> {
    // SAFETY: the callers pass constants.
    let opened = unsafe { ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL) };
    match opened.0 as usize > 32 {
        true => Ok(()),
        false => Err("the settings of Windows did not open".into()),
    }
}

/// Replaces the list that Windows shows while people type a user name.
pub fn list(all: &[Listed]) -> Result<()> {
    struct Texts([HSTRING; 3], [Vec<u8>; 2]);
    let texts = all.iter().map(|one| {
        let bytes = |text: &str| BASE64URL_NOPAD.decode(text.as_bytes());
        Ok(Texts(
            [&one.rp_id, &one.name, &one.user_name].map(HSTRING::from),
            [bytes(&one.id)?, bytes(&one.user_id)?],
        ))
    });
    let texts = texts.collect::<Result<Vec<_>>>()?;
    let credentials: Vec<_> = texts
        .iter()
        .map(|Texts([rp_id, name, user], [id, user_id])| Credential {
            id_length: id.len() as u32,
            id: id.as_ptr(),
            rp_id: PCWSTR(rp_id.as_ptr()),
            rp_name: PCWSTR(name.as_ptr()),
            user_id_length: user_id.len() as u32,
            user_id: user_id.as_ptr(),
            user_name: PCWSTR(user.as_ptr()),
            display_name: PCWSTR(user.as_ptr()),
        })
        .collect();
    // SAFETY: `texts` holds everything that the list points to.
    unsafe {
        let clear: ForClass = needed(s!("WebAuthNPluginAuthenticatorRemoveAllCredentials"))?;
        let add: AddCredentials = needed(s!("WebAuthNPluginAuthenticatorAddCredentials"))?;
        // There may be nothing to remove.
        let _ = clear(&CLASS);
        if !credentials.is_empty() {
            add(&CLASS, credentials.len() as u32, credentials.as_ptr()).ok()?;
        }
    }
    Ok(())
}

/// Asks for a finger, a face or the PIN.
pub fn verify(place: &Place, user: &str, hint: &str) -> Verified {
    let (user, hint) = (HSTRING::from(user), HSTRING::from(hint));
    let transaction = GUID::from_u128(place.transaction);
    // SAFETY: the types are those of the header, and the pointers live longer
    // than the call.
    unsafe {
        let ask = function::<Verify>(s!("WebAuthNPluginPerformUserVerification"));
        let free = function::<Free>(s!("WebAuthNPluginFreeUserVerificationResponse"));
        let (Some(ask), Some(free)) = (ask, free) else {
            return Verified::Cannot;
        };
        let request = Verification {
            window: match place.window {
                // People pressed a button in the app just now.
                0 => GetForegroundWindow(),
                window => HWND(window as *mut c_void),
            },
            transaction: &transaction,
            user_name: PCWSTR(user.as_ptr()),
            hint: PCWSTR(hint.as_ptr()),
        };
        let (mut length, mut signature) = (0, null_mut());
        let done = ask(&request, &mut length, &mut signature);
        free(signature);
        match done {
            done if done.is_ok() => Verified::Yes,
            NTE_USER_CANCELLED => Verified::No,
            done if done == ERROR_CANCELLED.to_hresult() => Verified::No,
            _ => Verified::Cannot,
        }
    }
}

/// The key that Windows signs its questions with.
pub(super) fn question_key() -> Result<Vec<u8>> {
    // SAFETY: as above. Windows gives as many bytes as it says.
    unsafe {
        let get: GetKey = needed(s!("WebAuthNPluginGetOperationSigningPublicKey"))?;
        let free: Free = needed(s!("WebAuthNPluginFreePublicKeyResponse"))?;
        let (mut length, mut key) = (0, null_mut());
        get(&CLASS, &mut length, &mut key).ok()?;
        if key.is_null() {
            return Err("Windows gave no key".into());
        }
        let copy = std::slice::from_raw_parts(key, length as usize).to_vec();
        free(key);
        Ok(copy)
    }
}
