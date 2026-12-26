//! ```text
//! HomeVault-Setup.exe [--silent | --update] [--no-hv]
//! uninstall-home-vault.exe [--silent]
//! ```
//!
//! `--update` comes from the app: the work starts at once, and at the end the
//! app opens again. Both are this program: without files inside, it removes Home Vault. It ends
//! with 0 when that worked, 1223 when the person closed it, 2 when it was
//! started in a wrong way, or a [`Failure`](vault_setup::win::Failure).

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("the installer runs on Windows only");
}

#[cfg(windows)]
fn main() {
    std::process::exit(app::run());
}

#[cfg(windows)]
mod app {
    use slint::{CloseRequestResponse, ComponentHandle, PlatformError};
    use std::{rc::Rc, thread};
    use vault_setup::{
        package::find,
        win::{self, Choices, Failure},
        Lang, Material, SetupStage, SetupState, SetupWindow, Theme, WindowFrame,
    };
    use windows::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    const WRONG_USE: i32 = 2;
    const CANCELLED: i32 = 1223;

    pub fn run() -> i32 {
        // Before anything else loads: this may run from the Downloads folder.
        // SAFETY: a plain call with a constant.
        let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
        let (mut silent, mut updates, mut with_hv) = (false, false, true);
        for argument in std::env::args_os().skip(1) {
            match argument.to_str() {
                Some("--silent") => silent = true,
                Some("--update") => updates = true,
                Some("--no-hv") => with_hv = false,
                _ => return WRONG_USE,
            }
        }
        let here = std::env::current_exe().and_then(std::fs::read);
        let removes = here.is_ok_and(|program| find(&program).is_none());
        if !silent {
            if let Ok(code) = show(removes, updates && !removes, with_hv) {
                return code;
            }
            // Without a window there is still the work that the person wants,
            // but removing is not for anyone who only wanted to look.
            if removes {
                return Failure::Files as i32;
            }
        }
        let result = if removes {
            win::remove()
        } else {
            let choices = Choices {
                material: None,
                with_hv: win::installed().is_none().then_some(with_hv),
            };
            win::install(choices, |_| {})
        };
        code(result)
    }

    fn code(result: Result<(), Failure>) -> i32 {
        result.map_or_else(|failure| failure as i32, |()| 0)
    }

    fn explain(failure: Failure, removes: bool, english: bool) -> &'static str {
        let (vi, en) = match failure {
            Failure::Damaged => (
                "Tệp cài bị hỏng. Hãy tải lại.",
                "This file is damaged. Download it again.",
            ),
            Failure::Older => (
                "Máy đang có bản mới hơn, nên không thay đổi gì.",
                "A newer version is here already. Nothing was changed.",
            ),
            Failure::Entry => (
                "Windows chưa ghi nhận Home Vault. Hãy thử lại.",
                "Windows did not register Home Vault. Try again.",
            ),
            Failure::Files if removes => (
                "Chưa xóa được tệp. Hãy đóng Home Vault và các AI đang dùng nó, rồi thử lại.",
                "Files could not be deleted. Close Home Vault and the AIs that use it, and try again.",
            ),
            Failure::Files => (
                "Chưa ghi được tệp. Hãy xem ổ đĩa còn chỗ không và phần mềm diệt virus có chặn không.",
                "Files could not be written. Check the free disk space and your antivirus software.",
            ),
        };
        if english {
            en
        } else {
            vi
        }
    }

    fn show(removes: bool, updates: bool, with_hv: bool) -> Result<i32, PlatformError> {
        cino_ui::windows::select_backend();
        let ui = SetupWindow::new()?;
        ui.global::<Lang>()
            .set_english(!cino_ui::windows::windows_is_vietnamese());
        let theme = ui.global::<Theme>();
        theme.set_dark(cino_ui::windows::windows_prefers_dark());
        theme.set_text_scale(cino_ui::windows::text_scale_factor());
        let upgrade = !removes && win::installed().is_some();
        let season = win::season();
        let (material, before) = win::material(season);
        ui.set_season(season > 0 && !removes);
        ui.set_material(material);
        let theme = ui.global::<Material>();
        theme.set_kind(material);
        if season > 0 {
            theme.set_season(season);
        }
        ui.set_version(env!("CARGO_PKG_VERSION").into());
        ui.set_with_hv(with_hv);
        ui.set_state(if removes {
            SetupState::Remove
        } else if upgrade {
            SetupState::Upgrade
        } else {
            SetupState::Start
        });
        let _stage = vault_setup::dress(&ui);
        let _frame = bind_frame(&ui);

        // To close it without doing anything is to cancel.
        ui.set_result(CANCELLED);
        let start = Rc::new({
            let ui = ui.as_weak();
            move || {
                let Some(window) = ui.upgrade() else { return };
                let chosen = window.get_material();
                let choices = Choices {
                    // Someone who goes from a season to a material keeps that.
                    material: (!upgrade || chosen != material).then_some((chosen, before)),
                    with_hv: (!upgrade).then(|| window.get_with_hv()),
                };
                window.set_progress(if removes { -1.0 } else { 0.0 });
                window.set_state(if removes {
                    SetupState::Removing
                } else {
                    SetupState::Working
                });
                let ui = ui.clone();
                thread::spawn(move || {
                    let outcome = if removes {
                        win::remove()
                    } else {
                        win::install(choices, |done| {
                            let _ = ui.upgrade_in_event_loop(move |ui| ui.set_progress(done));
                        })
                    };
                    let _ = ui.upgrade_in_event_loop(move |ui| finish(&ui, outcome, removes));
                });
            }
        });
        ui.on_install({
            let start = start.clone();
            move || start()
        });

        ui.on_remove({
            let start = start.clone();
            move || start()
        });
        ui.on_open_app({
            let ui = ui.as_weak();
            move || match (win::start(), ui.upgrade()) {
                (false, Some(ui)) => blocked(&ui),
                _ => {
                    let _ = slint::quit_event_loop();
                }
            }
        });
        ui.on_drag_window({
            let ui = ui.as_weak();
            move || {
                if let Some(ui) = ui.upgrade() {
                    cino_ui::window::drag(ui.window());
                }
            }
        });
        ui.on_close_window(|| {
            let _ = slint::quit_event_loop();
        });
        // Alt+F4 and the taskbar.
        ui.window().on_close_requested({
            let ui = ui.as_weak();
            move || match ui.upgrade().map(|ui| ui.get_state()) {
                Some(SetupState::Working | SetupState::Removing) => {
                    CloseRequestResponse::KeepWindowShown
                }
                _ => {
                    let _ = slint::quit_event_loop();
                    CloseRequestResponse::HideWindow
                }
            }
        });
        ui.show()?;
        let _pace = updates.then(|| pace(&ui, start));
        slint::run_event_loop()?;
        Ok(ui.get_result())
    }

    /// For the app, which asked the person already: starts by itself once the
    /// window is there, and opens the app when the house is done.
    fn pace(ui: &SetupWindow, start: Rc<impl Fn() + 'static>) -> slint::Timer {
        let (timer, ui) = (slint::Timer::default(), ui.as_weak());
        let mut waited = 0;
        let every = std::time::Duration::from_millis(100);
        timer.start(slint::TimerMode::Repeated, every, move || {
            let Some(ui) = ui.upgrade() else { return };
            let state = ui.get_state();
            let done = SetupState::Done;
            let ready = match state {
                SetupState::Start | SetupState::Upgrade => true,
                _ => state == done && ui.global::<SetupStage>().get_shown() == done as i32,
            };
            waited = if ready { waited + 1 } else { 0 };
            if waited == 9 && state != done {
                start();
            }
            if waited == 16 && state == done {
                match win::start() {
                    true => {
                        let _ = slint::quit_event_loop();
                    }
                    false => blocked(&ui),
                }
            }
        });
        timer
    }

    /// The files are in place, but nobody would know why no app comes.
    fn blocked(ui: &SetupWindow) {
        let (vi, en) = (
            "Đã cài xong nhưng Windows không mở được Home Vault. Hãy xem phần mềm diệt virus có chặn không.",
            "Installed, but Windows does not open Home Vault. Check whether your antivirus software blocks it.",
        );
        let english = ui.global::<Lang>().get_english();
        ui.set_failure(if english { en } else { vi }.into());
        ui.set_state(SetupState::Failed);
    }

    fn finish(ui: &SetupWindow, outcome: Result<(), Failure>, removes: bool) {
        ui.set_result(code(outcome));
        match outcome {
            Ok(()) if removes => ui.set_state(SetupState::Removed),
            Ok(()) => ui.set_state(SetupState::Done),
            Err(failure) => {
                let english = ui.global::<Lang>().get_english();
                ui.set_failure(explain(failure, removes, english).into());
                ui.set_state(SetupState::Failed);
            }
        }
    }

    fn bind_frame(ui: &SetupWindow) -> slint::Timer {
        let config = cino_ui::windows::FrameConfig {
            radius: ui.global::<Theme>().get_r_window() as i32,
            corners: cino_ui::windows::CornerMode::Auto,
            // The window has its own buttons and says itself where to drag.
            caption_height: 0,
            minimize: false,
            maximize: false,
            resizable: false,
            ..Default::default()
        };
        cino_ui::windows::bind_frame(ui, config, |ui, config, state| {
            ui.set_frame(WindowFrame {
                native: state.native,
                active: state.active,
                maximized: state.maximized,
                resizable: config.resizable,
                minimize: config.minimize,
                maximize: config.maximize,
                radius: config.radius as f32,
                caption_height: config.caption_height as f32,
                button_width: config.button_width as f32,
                button_height: config.button_height as f32,
                hover_hit: state.hover_hit,
                pressed_hit: state.pressed_hit,
                smooth: state.smooth,
            });
        })
    }
}
