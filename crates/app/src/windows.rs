//! What only Windows has: Windows Hello, and its list of places for passkeys.

mod hello;
mod keep;
mod plugin;
mod webauthn;

pub use hello::{can_sign, sign};
pub use keep::{keep, kept};
pub use plugin::{is_wanted, serve, set_open};
pub use webauthn::{list, offer, offered, pin_settings, settings, verify};

use std::cell::Cell;

use vault_agents::{connect, Result};
use windows::Win32::{
    Foundation::{APPMODEL_ERROR_NO_PACKAGE, HWND},
    Storage::Packaging::Appx,
    System::RemoteDesktop::{
        WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
        WTS_CURRENT_SESSION,
    },
    UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
};
use windows_registry::CURRENT_USER;

use crate::tray::HIDDEN;

/// Slint reads it, and whoever sets it gets what they ask for.
const RENDERER: &str = "SLINT_BACKEND";

/// Before the first window. The graphics card takes about 90 MB, so an app that
/// starts beside the clock waits with it until its window opens.
pub fn choose_renderer(hidden: bool) {
    if hidden && std::env::var_os(RENDERER).is_none() {
        let card = cino_ui::windows::graphics_when_shown();
        let selector = slint::BackendSelector::new().backend_name("winit".into());
        if selector.require_wgpu_30(card).select().is_ok() {
            return;
        }
    }
    cino_ui::windows::select_backend();
}

/// Starts the app again after the card failed as late as that. Comes back only
/// when the processor was drawing already.
pub fn draw_without_card() {
    if std::env::var_os(RENDERER).is_some() {
        return;
    }
    let again = std::env::current_exe().and_then(|program| {
        let mut again = std::process::Command::new(program);
        again.env(RENDERER, "winit-software").spawn()
    });
    if again.is_ok() {
        std::process::exit(0);
    }
}

/// What Windows starts at login. The installer's crate removes it by the same
/// name.
const AT_LOGIN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Home Vault";

pub fn starts() -> bool {
    let key = CURRENT_USER.open(AT_LOGIN);
    key.is_ok_and(|key| key.get_string(NAME).is_ok())
}

pub fn set_start(on: bool) -> Result<()> {
    let key = CURRENT_USER.create(AT_LOGIN)?;
    if !on {
        // Gone already is just as good.
        let _ = key.remove_value(NAME);
        return Ok(());
    }
    let program = connect::program()?;
    let program = program.to_str().ok_or("the folder has a strange name")?;
    let program = program.strip_prefix(r"\\?\").unwrap_or(program);
    Ok(key.set_string(NAME, format!("\"{program}\" {HIDDEN}"))?)
}

/// A new window begins without it, so this is asked for often and does
/// something only when it has to.
pub fn hide_from_pictures(window: &slint::Window, hide: bool) {
    thread_local! {
        static DONE: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    }
    let Some(handle) = cino_ui::window::win32_handle(window) else {
        return;
    };
    if DONE.get() == (handle, hide) {
        return;
    }
    let how = if hide {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: it is the window of this program, on its own thread.
    if unsafe { SetWindowDisplayAffinity(HWND(handle as _), how) }.is_ok() {
        DONE.set((handle, hide));
    }
}

/// Whether the person has locked Windows. None when it does not say.
pub fn is_locked() -> Option<bool> {
    // As Windows 8 and later have them. Windows 7 had them the other way round.
    const LOCKED: i32 = 0;
    const UNLOCKED: i32 = 1;
    let mut answer = windows::core::PWSTR::null();
    let mut length = 0;
    // SAFETY: Windows makes room for the answer and says how long it is. It is
    // read only when it is whole, and given back afterwards.
    let flags = unsafe {
        let class = WTSSessionInfoEx;
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, class, &mut answer, &mut length)
            .ok()?;
        let whole = length as usize >= size_of::<WTSINFOEXW>();
        let info = answer.0.cast::<WTSINFOEXW>();
        let flags =
            (whole && (*info).Level == 1).then(|| (*info).Data.WTSInfoExLevel1.SessionFlags);
        WTSFreeMemory(answer.0.cast());
        flags?
    };
    match flags {
        LOCKED => Some(true),
        UNLOCKED => Some(false),
        _ => None,
    }
}

/// Windows takes passkeys only from apps that were installed as a package.
fn is_packaged() -> bool {
    let mut length = 0;
    // SAFETY: without room for the name, only its length is written.
    let known = unsafe { Appx::GetCurrentPackageFullName(&mut length, None) };
    known != APPMODEL_ERROR_NO_PACKAGE
}
