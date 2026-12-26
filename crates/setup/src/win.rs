//! What the installer does to Windows. All of it belongs to the person who
//! runs it, so nobody has to ask an administrator.

use crate::package::{self, File};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Write},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, BOOL, BSTR, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
                COINIT_APARTMENTTHREADED,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            SystemInformation::{GetLocalTime, GetSystemTime},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                PROCESS_TERMINATE,
            },
        },
        UI::{
            Shell::{
                FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KNOWN_FOLDER_FLAG,
            },
            WindowsAndMessaging::{
                EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
                SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_CLOSE, WM_SETTINGCHANGE,
            },
        },
    },
};
use windows_registry::{Type, CURRENT_USER};

const APP: &str = "home-vault.exe";
/// Not just "uninstall": terminals look for commands in this folder.
const REMOVER: &str = "uninstall-home-vault.exe";
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Home Vault";
/// A program that was replaced while it could not be deleted.
const OLD: &str = "old-home-vault";
/// Where the app tells browsers about itself: see `host.rs` there.
const BROWSERS: [&str; 6] = [
    r"Google\Chrome",
    r"Microsoft\Edge",
    "Chromium",
    r"BraveSoftware\Brave-Browser",
    "Vivaldi",
    "Mozilla",
];

/// The number is what the installer ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Damaged = 3,
    /// A newer version is here already.
    Older = 4,
    Files = 5,
    Entry = 6,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        note(&format!("files: {error}"));
        Self::Files
    }
}

impl From<package::Broken> for Failure {
    fn from(_: package::Broken) -> Self {
        Self::Damaged
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Choices {
    /// The material to start with, and the one from before the season.
    pub material: Option<(i32, i32)>,
    /// Commands find `hv`. `None` leaves that as it is.
    pub with_hv: Option<bool>,
}

fn folder() -> io::Result<PathBuf> {
    let local = dirs::data_local_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(local.join("Programs").join("Home Vault"))
}

/// The version that is here now.
pub fn installed() -> Option<String> {
    let version = CURRENT_USER.open(ENTRY).ok()?.get_string("DisplayVersion");
    folder().ok()?.join(APP).is_file().then_some(version.ok()?)
}

/// Where the app keeps its settings.
fn home() -> Option<PathBuf> {
    match std::env::var_os("HOME_VAULT_HOME") {
        Some(home) => Some(home.into()),
        None => Some(dirs::config_dir()?.join("home-vault")),
    }
}

fn material_path() -> Option<PathBuf> {
    Some(home()?.join("material"))
}

/// A line in the log of the app's updates, which stays on this computer. The
/// app keeps it short.
pub fn note(what: &str) {
    // Someone without the app's folder never opened the app.
    let Some(home) = home().filter(|home| home.is_dir()) else {
        return;
    };
    // SAFETY: it only returns numbers.
    let now = unsafe { GetSystemTime() };
    let day = format!("{}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    let time = format!("{:02}:{:02}:{:02}Z", now.wHour, now.wMinute, now.wSecond);
    let line = format!("{day} {time} setup {}: {what}\n", env!("CARGO_PKG_VERSION"));
    let mut log = fs::OpenOptions::new();
    let log = log.create(true).append(true).open(home.join("update.log"));
    let _ = log.and_then(|mut log| log.write_all(line.as_bytes()));
}

pub fn material(season: i32) -> (i32, i32) {
    let text = material_path().and_then(|path| fs::read_to_string(path).ok());
    package::read_material(&text.unwrap_or_default(), season)
}

/// The number of the theme that is only offered now, or 0.
pub fn season() -> i32 {
    // SAFETY: it only returns numbers.
    let now = unsafe { GetLocalTime() };
    let season = cino_ui::season::on(now.wYear.into(), now.wMonth.into(), now.wDay.into());
    season.map_or(0, |kind| kind as i32)
}

pub fn install(choices: Choices, mut progress: impl FnMut(f32)) -> Result<(), Failure> {
    let version = env!("CARGO_PKG_VERSION");
    if installed().is_some_and(|here| package::is_older(version, &here)) {
        return Err(Failure::Older);
    }
    let program = fs::read(std::env::current_exe()?)?;
    let found = package::find(&program).ok_or(Failure::Damaged)?;
    let mut files = package::unpack(found.packed, |done| progress(done * 0.8))?;
    files.push(File {
        name: REMOVER.into(),
        bytes: package::bare(&program),
    });
    let folder = folder()?;
    fs::create_dir_all(&folder)?;
    close_programs(&folder);
    progress(0.85);
    replace(&folder, &files)?;
    progress(0.95);

    // From here Home Vault is installed. Only without its entry nobody could
    // remove it again.
    let size: usize = files.iter().map(|file| file.bytes.len()).sum();
    write_entry(&folder, version, size as u32 / 1024).map_err(|_| Failure::Entry)?;
    if let Some(link) = shortcut() {
        let _ = write_shortcut(&link, &folder.join(APP));
    }
    if let Some(wanted) = choices.with_hv {
        let _ = set_command(&folder, wanted);
    }
    if let (Some((chosen, before)), Some(path)) = (choices.material, material_path()) {
        let _ = path.parent().map(fs::create_dir_all);
        let _ = fs::write(path, package::material_file(chosen, before));
    }
    note("installed");
    progress(1.0);
    Ok(())
}

pub fn remove() -> Result<(), Failure> {
    let folder = folder()?;
    close_programs(&folder);
    // A program that runs can be moved but not deleted.
    let here = std::env::current_exe()?;
    if here.parent().is_some_and(|parent| is_same(parent, &folder)) {
        let name = format!("{OLD}-{}.exe", std::process::id());
        let _ = fs::rename(&here, std::env::temp_dir().join(name));
    }
    if folder.is_dir() {
        for name in [APP, "hv.exe", "LICENSE", REMOVER] {
            match fs::remove_file(folder.join(name)) {
                // This very file, where it could not be moved.
                Err(error) if name != REMOVER && error.kind() != io::ErrorKind::NotFound => {
                    return Err(Failure::Files);
                }
                _ => {}
            }
        }
        sweep(&folder);
        // It stays when the person put something there.
        let _ = fs::remove_dir(&folder);
    }
    if let Some(link) = shortcut() {
        let _ = fs::remove_file(link);
    }
    // Installers that the app fetched.
    if let Some(local) = dirs::data_local_dir() {
        let _ = fs::remove_dir_all(local.join("Home Vault Update"));
    }
    let _ = set_command(&folder, false);
    for browser in BROWSERS {
        let key = format!(r"Software\{browser}\NativeMessagingHosts\pw.cino.home_vault");
        let _ = CURRENT_USER.remove_tree(key);
    }
    // The app adds it when the person wants it to start by itself.
    if let Ok(key) = CURRENT_USER.create(r"Software\Microsoft\Windows\CurrentVersion\Run") {
        let _ = key.remove_value("Home Vault");
    }
    let _ = CURRENT_USER.remove_tree(ENTRY);
    Ok(())
}

/// Opens the app. False when Windows does not start it.
pub fn start() -> bool {
    let started = folder().and_then(|folder| {
        let app = Command::new(folder.join(APP)).current_dir(&folder).spawn();
        app.map(drop)
    });
    if let Err(error) = &started {
        note(&format!("the app does not start: {error}"));
    }
    started.is_ok()
}

fn is_same(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| {
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.into());
        path.to_string_lossy().to_lowercase()
    };
    plain(a) == plain(b)
}

/// Puts all new files in place, or leaves all the old ones.
fn replace(folder: &Path, files: &[File]) -> io::Result<()> {
    sweep(folder);
    let new = |name: &str| folder.join(format!("{name}.{OLD}-new"));
    let old = |name: &str| folder.join(format!("{name}.{OLD}-{}", std::process::id()));
    for file in files {
        if let Err(error) = fs::write(new(&file.name), &file.bytes) {
            sweep(folder);
            return Err(error);
        }
    }
    let mut moved = Vec::new();
    let result = files.iter().try_for_each(|file| {
        let place = folder.join(&file.name);
        if place.exists() {
            patiently(|| fs::rename(&place, old(&file.name)))?;
        }
        moved.push(&file.name);
        patiently(|| fs::rename(new(&file.name), &place))?;
        // Antivirus software may take away what it does not know.
        let here = fs::metadata(&place)?.len() == file.bytes.len() as u64;
        here.then_some(()).ok_or(io::ErrorKind::InvalidData.into())
    });
    if result.is_err() {
        for name in moved {
            let (place, old) = (folder.join(name), old(name));
            if old.exists() {
                let _ = fs::rename(old, place);
            } else {
                let _ = fs::remove_file(place);
            }
        }
    }
    sweep(folder);
    result
}

/// Virus scanners hold a new file for a moment.
fn patiently(mut act: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut result = act();
    for _ in 0..10 {
        if result.is_ok() {
            break;
        }
        sleep(Duration::from_millis(200));
        result = act();
    }
    result
}

/// Deletes what an earlier run had to leave.
fn sweep(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().contains(OLD) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

struct Process(HANDLE);

impl Process {
    fn open(id: u32) -> Option<Self> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: a plain call. The handle is closed once, in `drop`.
        unsafe { OpenProcess(rights, false, id) }.ok().map(Self)
    }

    fn path(&self) -> Option<PathBuf> {
        let mut name = vec![0u16; 32 * 1024];
        let mut length = name.len() as u32;
        // SAFETY: Windows gets the true length of the buffer.
        unsafe {
            let name = PWSTR(name.as_mut_ptr());
            QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, name, &mut length)
        }
        .ok()?;
        Some(OsString::from_wide(&name[..length as usize]).into())
    }

    fn ends_until(&self, end: Instant) -> bool {
        let left = end.saturating_duration_since(Instant::now());
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.0, left.as_millis() as u32) }.0 == 0
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: opened by us, and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn process_ids() -> Vec<u32> {
    let mut ids = Vec::new();
    // SAFETY: the entry says its own size, and the handle is closed at the end.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return ids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list, &mut entry);
        while more.is_ok() {
            ids.push(entry.th32ProcessID);
            more = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    ids
}

/// Ends the programs that run from this folder: first asks, then insists.
fn close_programs(folder: &Path) {
    let own = std::process::id();
    let running: Vec<(u32, Process)> = process_ids()
        .into_iter()
        .filter(|id| *id != own)
        .filter_map(|id| Some((id, Process::open(id)?)))
        .filter(|(_, process)| {
            let path = process.path();
            let parent = path.as_deref().and_then(Path::parent);
            parent.is_some_and(|parent| is_same(parent, folder))
        })
        .collect();
    if running.is_empty() {
        return;
    }
    let mut asked: (Vec<u32>, Vec<u32>) = (running.iter().map(|one| one.0).collect(), vec![]);
    // SAFETY: `ask` gets the address of `asked`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(ask), LPARAM(&raw mut asked as isize)) };
    let end = Instant::now() + Duration::from_secs(4);
    for (id, process) in &running {
        // One without a window has nothing to save and hears nothing.
        if asked.1.contains(id) && process.ends_until(end) {
            continue;
        }
        // SAFETY: the handle is open and may end the process.
        let _ = unsafe { TerminateProcess(process.0, 0) };
        process.ends_until(Instant::now() + Duration::from_secs(3));
    }
}

unsafe extern "system" fn ask(window: HWND, asked: LPARAM) -> BOOL {
    // SAFETY: `close_programs` gives the address of these lists.
    let (wanted, heard) = unsafe { &mut *(asked.0 as *mut (Vec<u32>, Vec<u32>)) };
    let mut id = 0;
    // SAFETY: plain calls on a window that Windows just named.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut id));
        if wanted.contains(&id) && IsWindowVisible(window).as_bool() {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            heard.push(id);
        }
    }
    true.into()
}

fn write_entry(folder: &Path, version: &str, size: u32) -> windows_registry::Result<()> {
    let text = |path: &Path| path.display().to_string();
    let remover = format!("\"{}\"", text(&folder.join(REMOVER)));
    let entry = CURRENT_USER.create(ENTRY)?;
    entry.set_string("DisplayName", "Home Vault")?;
    entry.set_string("DisplayVersion", version)?;
    entry.set_string("Publisher", "Cino")?;
    entry.set_string("DisplayIcon", text(&folder.join(APP)))?;
    entry.set_string("InstallLocation", text(folder))?;
    entry.set_string("UninstallString", &remover)?;
    entry.set_string("QuietUninstallString", format!("{remover} --silent"))?;
    entry.set_string("URLInfoAbout", "https://github.com/iamcino/HomeVault")?;
    entry.set_u32("EstimatedSize", size)?;
    entry.set_u32("NoModify", 1)?;
    entry.set_u32("NoRepair", 1)
}

fn set_command(folder: &Path, wanted: bool) -> windows_registry::Result<()> {
    let key = CURRENT_USER.create("Environment")?;
    let kind = key.get_type("Path").unwrap_or(Type::ExpandString);
    let before = match kind {
        // Something strange is there. It is not ours to repair.
        Type::String | Type::ExpandString => key.get_string("Path").unwrap_or_default(),
        _ => return Ok(()),
    };
    let folder = folder.display().to_string();
    let Some(after) = package::with_folder(&before, &folder, wanted) else {
        return Ok(());
    };
    match kind {
        Type::String => key.set_string("Path", after)?,
        _ => key.set_expand_string("Path", after)?,
    }
    let name = wide("Environment");
    // Terminals that open from now on know it.
    // SAFETY: the text outlives the call, which ends after a second.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(name.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(())
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Our place in the Start menu.
fn shortcut() -> Option<PathBuf> {
    // SAFETY: Windows gives text that ends with a zero, and we free it.
    let programs = unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Programs, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
        path
    };
    Some(programs.join("Home Vault.lnk"))
}

fn write_shortcut(link: &Path, target: &Path) -> windows::core::Result<()> {
    let (target, folder) = (wide(target), wide(target.parent().unwrap_or(target)));
    // SAFETY: COM calls with texts that outlive them.
    unsafe {
        // It may be ready already.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(PCWSTR(target.as_ptr()))?;
        shell.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
        let file: IPersistFile = shell.cast()?;
        file.Save(&BSTR::from(link.to_string_lossy().as_ref()), true)
    }
}
