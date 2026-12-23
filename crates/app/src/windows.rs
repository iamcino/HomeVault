//! What only Windows has: Windows Hello, and its list of places for passkeys.

mod hello;
mod plugin;
mod webauthn;

pub use hello::{can_sign, sign};
pub use plugin::{is_wanted, serve, set_open};
pub use webauthn::{list, offer, offered, pin_settings, settings, verify};

use windows::Win32::{Foundation::APPMODEL_ERROR_NO_PACKAGE, Storage::Packaging::Appx};

/// Windows takes passkeys only from apps that were installed as a package.
fn is_packaged() -> bool {
    let mut length = 0;
    // SAFETY: without room for the name, only its length is written.
    let known = unsafe { Appx::GetCurrentPackageFullName(&mut length, None) };
    known != APPMODEL_ERROR_NO_PACKAGE
}
