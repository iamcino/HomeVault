//! The icon beside the clock. While it is there, closing the window does not
//! end the app, so browsers go on filling in passwords.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};

use slint::ComponentHandle;

use crate::{
    desk::Cmd,
    show::{self, AppWindow, Lang, Stage, State, Town, Tray},
};

/// What starts the app without its window, at login.
pub const HIDDEN: &str = "--hidden";

/// Whether the app stays when its window is closed.
pub static STAYS: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

pub fn make(
    ui: &AppWindow,
    send: impl Fn(Cmd) + Clone + 'static,
) -> Result<(), slint::PlatformError> {
    let tray = Tray::new()?;
    let window = ui.as_weak();
    tray.on_open(move || {
        if let Some(ui) = window.upgrade() {
            show::BACKGROUND.store(false, Ordering::Relaxed);
            show::front(&ui);
        }
    });
    let renew = send.clone();
    tray.on_renew(move || renew(Cmd::OpenNewer));
    tray.on_lock(move || send(Cmd::Lock));
    tray.on_quit(|| drop(slint::quit_event_loop()));
    TRAY.set(Some(tray));
    Ok(())
}

/// Shows on it what the window knows.
pub fn follow(ui: &AppWindow) {
    let state = ui.global::<State>();
    let on = state.get_tray();
    STAYS.store(on, Ordering::Relaxed);
    TRAY.with_borrow(|tray| {
        let Some(tray) = tray else { return };
        if !on {
            let _ = tray.hide();
            return;
        }
        // There is no icon at all before it has a picture.
        tray.set_picture(ui.global::<Town>().get_icon());
        tray.set_english(ui.global::<Lang>().get_english());
        let newer = state.get_newer();
        // While it is coming there is nothing more to press.
        tray.set_newer(if newer.going {
            "".into()
        } else {
            newer.version
        });
        tray.set_unlocked(state.get_stage() == Stage::Open);
        let _ = tray.show();
    });
}
