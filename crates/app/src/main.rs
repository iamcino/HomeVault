//! The desktop app of Home Vault.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod desk;
mod host;
mod show;
#[cfg(test)]
mod tests;

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use slint::ComponentHandle;
use vault_cli::{broker, home::Home, Result};

use desk::{Cmd, Computer, Desk};
use show::*;

fn main() -> Result<()> {
    let home = Home::open()?;
    // The app starts its own program again to hold the agents' keys.
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "broker") {
        return broker::run(home, true);
    }
    if host::is_wanted(&args) {
        return host::run(&home);
    }
    let (sender, commands) = mpsc::channel();
    let asked = sender.clone();
    let ask = move |question| drop(asked.send(Cmd::Browser(question)));
    if browser::serve(&home, ask)?.is_none() {
        return browser::show_running(&home);
    }
    let ui = AppWindow::new()?;
    let _kit = cino_ui::bootstrap!(ui, path: Some(home.path("appearance.json")));

    let ticking = Arc::new(AtomicBool::new(false));
    let window = ui.as_weak();
    let ticked = ticking.clone();
    std::thread::spawn(move || {
        let mut desk = Desk::new(home, Box::new(System(None)));
        for cmd in commands {
            if matches!(cmd, Cmd::Tick) {
                ticked.store(false, Ordering::Relaxed);
            }
            let updates = desk.handle(cmd);
            // Nothing to do when the window is gone: the app is closing.
            let _ = window.upgrade_in_event_loop(move |ui| show::update(&ui, updates));
        }
    });

    let send = move |cmd| drop(sender.send(cmd));
    show::connect(&ui, send.clone());
    send(Cmd::Start);
    let clock = slint::Timer::default();
    clock.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(1),
        move || {
            // A slow server must not leave a queue of these.
            if !ticking.swap(true, Ordering::Relaxed) {
                send(Cmd::Tick);
            }
        },
    );
    Ok(ui.run()?)
}

/// Kept open, because on Linux what was copied goes with its owner.
struct System(Option<arboard::Clipboard>);

impl System {
    fn get(&mut self) -> Result<&mut arboard::Clipboard> {
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new()?);
        }
        self.0
            .as_mut()
            .ok_or_else(|| "there is no clipboard".into())
    }
}

impl Computer for System {
    fn set(&mut self, text: &str) -> Result<()> {
        let set = self.get()?.set();
        #[cfg(windows)]
        let set = {
            use arboard::SetExtWindows;
            set.exclude_from_history()
                .exclude_from_cloud()
                .exclude_from_monitoring()
        };
        Ok(set.text(text)?)
    }

    fn clear(&mut self, text: &str) {
        let Ok(clipboard) = self.get() else { return };
        if clipboard.get_text().is_ok_and(|now| now == text) {
            let _ = clipboard.clear();
        }
    }

    fn tell_browsers(&self, home: &Home) -> Result<()> {
        host::register(home)
    }
}
