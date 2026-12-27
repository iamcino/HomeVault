//! The desktop app of Home Vault.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod desk;
mod host;
mod paint;
mod show;
#[cfg(test)]
mod tests;
mod tray;
#[cfg(windows)]
mod windows;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant, SystemTime},
};

use slint::ComponentHandle;
use vault_agents::{broker, gateway, home::Home, Result};

use desk::{Cmd, Computer, Desk, Files};
use show::*;

/// How long the app waits for a question after Windows started it. The question
/// comes a moment after the start, and often another one after that.
const LINGER: Duration = Duration::from_secs(30);

fn main() -> Result<()> {
    let home = Home::open()?;
    // The app starts its own program again to hold the agents' keys.
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "broker") {
        return broker::run(home, true);
    }
    // An AI that is connected starts it to reach its vault.
    if args.first().is_some_and(|arg| arg == "mcp") {
        return gateway::serve_here(home);
    }
    if host::is_wanted(&args) {
        return host::run(&home);
    }
    let (sender, commands) = mpsc::channel();
    let asked = sender.clone();
    let ask = move |question| drop(asked.send(Cmd::Browser(question)));
    let hidden = args.iter().any(|arg| arg == tray::HIDDEN);
    if browser::serve(&home, ask)?.is_none() {
        if hidden {
            return Ok(());
        }
        return browser::show_running(&home);
    }
    #[cfg(windows)]
    {
        windows::serve(sender.clone());
        BACKGROUND.store(windows::is_wanted(&args), Ordering::Relaxed);
    }
    BACKGROUND.fetch_or(hidden, Ordering::Relaxed);
    #[cfg(windows)]
    windows::choose_renderer(BACKGROUND.load(Ordering::Relaxed));
    let ui = AppWindow::new()?;
    let _kit = cino_ui::bootstrap!(ui, path: Some(home.path("appearance.json")));
    let season = show::season(SystemTime::now());
    show::choose_material(&ui, home.path("material"), season);
    // The drop of the glass material. Without a graphics card the keys stay as
    // they are.
    let _drops = cino_ui::bind_drops!(ui, Drops);

    let ticking = Arc::new(AtomicBool::new(false));
    let window = ui.as_weak();
    let ticked = ticking.clone();
    std::thread::spawn(move || {
        let mut desk = Desk::new(home, Box::new(System(None)));
        let mut last = Instant::now();
        for cmd in commands {
            match cmd {
                Cmd::Tick => ticked.store(false, Ordering::Relaxed),
                _ => last = Instant::now(),
            }
            let updates = desk.handle(cmd);
            #[cfg(windows)]
            windows::set_open(desk.is_open());
            let idle = !desk.is_open() && !desk.is_asked() && last.elapsed() > LINGER;
            // Nothing to do when the window is gone: the app is closing.
            let _ = window.upgrade_in_event_loop(move |ui| {
                show::update(&ui, updates);
                tray::follow(&ui);
                #[cfg(windows)]
                windows::hide_from_pictures(ui.window(), ui.global::<State>().get_hides());
                // Nobody sees the app, and the next question starts it again.
                let stays = tray::STAYS.load(Ordering::Relaxed);
                let unseen = BACKGROUND.load(Ordering::Relaxed) && !ui.window().is_visible();
                if idle && unseen && !stays {
                    let _ = slint::quit_event_loop();
                }
            });
        }
    });

    let send = move |cmd| drop(sender.send(cmd));
    let refuse = send.clone();
    ui.window().on_close_requested(move || {
        refuse(Cmd::RefusePasskey(None));
        if tray::STAYS.load(Ordering::Relaxed) {
            // The next question finds nobody looking at the window.
            BACKGROUND.store(true, Ordering::Relaxed);
        }
        if !BACKGROUND.load(Ordering::Relaxed) {
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::HideWindow
    });
    show::connect(&ui, send.clone());
    tray::make(&ui, send.clone())?;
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
    if !BACKGROUND.load(Ordering::Relaxed) {
        appear(&ui)?;
    }
    let end = slint::run_event_loop_until_quit();
    #[cfg(windows)]
    if end.is_err() {
        windows::draw_without_card();
    }
    Ok(end?)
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

fn chooser(files: Files) -> rfd::FileDialog {
    let window = rfd::FileDialog::new();
    match files {
        Files::Backup => window.add_filter("Home Vault", &["homevault"]),
        Files::Passwords => window,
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

    fn open_page(&mut self, url: &str) -> Result<()> {
        Ok(webbrowser::open(url)?)
    }

    #[cfg(windows)]
    fn updates(&self) -> Option<PathBuf> {
        let here = std::env::current_exe().ok()?;
        // Only the installer leaves this beside the app.
        let installed = here.with_file_name("uninstall-home-vault.exe").is_file();
        let local = dirs::data_local_dir()?;
        installed.then(|| local.join("Home Vault Update"))
    }

    #[cfg(windows)]
    fn update(&mut self, setup: &std::path::Path) -> Result<()> {
        std::process::Command::new(setup).arg("--update").spawn()?;
        Ok(())
    }

    fn file_to_save(&mut self, files: Files, name: &str) -> Option<PathBuf> {
        let mut window = chooser(files).set_file_name(name);
        if files == Files::Passwords {
            // The one that is chosen says how to write it.
            window = window.add_filter("JSON", &["json"]);
            window = window.add_filter("CSV", &["csv"]);
        }
        window.save_file()
    }

    fn file_to_open(&mut self, files: Files) -> Option<PathBuf> {
        let mut window = chooser(files);
        if files == Files::Passwords {
            window = window.add_filter("CSV, JSON", &["csv", "json", "txt"]);
        }
        window.pick_file()
    }

    fn folder_to_share(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new().pick_folder()
    }

    fn tell_browsers(&self, home: &Home) -> Result<()> {
        host::register(home)
    }

    #[cfg(windows)]
    fn can_hello(&self) -> bool {
        windows::can_sign()
    }

    #[cfg(windows)]
    fn needs_pin(&self) -> bool {
        !windows::can_sign()
    }

    #[cfg(windows)]
    fn pin_settings(&self) -> Result<()> {
        windows::pin_settings()
    }

    #[cfg(windows)]
    fn hello_sign(&mut self, new: bool, what: &[u8]) -> Result<Vec<u8>> {
        windows::sign(new, what)
    }

    #[cfg(windows)]
    fn starts(&self) -> Option<bool> {
        Some(windows::starts())
    }

    #[cfg(windows)]
    fn set_start(&self, on: bool) -> Result<()> {
        windows::set_start(on)
    }

    #[cfg(windows)]
    fn can_keep(&self) -> bool {
        true
    }

    #[cfg(windows)]
    fn keep(&self, what: &[u8]) -> Result<Vec<u8>> {
        windows::keep(what)
    }

    #[cfg(windows)]
    fn kept(&self, closed: &[u8]) -> Result<Vec<u8>> {
        windows::kept(closed)
    }

    #[cfg(windows)]
    fn is_locked(&self) -> Option<bool> {
        windows::is_locked()
    }

    #[cfg(windows)]
    fn offered(&self) -> desk::Offered {
        windows::offered()
    }

    #[cfg(windows)]
    fn offer_passkeys(&mut self, on: bool) -> Result<()> {
        windows::offer(on)
    }

    #[cfg(windows)]
    fn passkey_settings(&self) -> Result<()> {
        windows::settings()
    }

    #[cfg(windows)]
    fn list_passkeys(&mut self, all: &[desk::Listed]) -> Result<()> {
        windows::list(all)
    }

    #[cfg(windows)]
    fn verify(&mut self, place: &desk::Place, user: &str, hint: &str) -> desk::Verified {
        windows::verify(place, user, hint)
    }
}
