//! Connects the AIs on this computer: each gets an agent account of its own,
//! and its settings start this program as its MCP server with that agent's
//! ticket. So an AI never has to know or choose who it is.
//!
//! The settings belong to the person and to that AI. Only our own entry is
//! changed, comments and order stay, and a file that cannot be read is left
//! alone.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use clap::ValueEnum;
use jsonc_parser::{
    cst::{CstInputValue, CstObject, CstRootNode},
    ParseOptions,
};
use toml_edit::{Array, DocumentMut, Item, Table};
use uuid::Uuid;
use vault_client::Vault;
use vault_core::code::Code;

use crate::{
    approve,
    home::{write_private, Home},
    wire::{self, Ask},
    Result, TICKET,
};

/// What our entry is called in their settings.
const ENTRY: &str = "home-vault";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum App {
    ClaudeCode,
    ClaudeDesktop,
    /// Google Antigravity, both its command line and its editor
    Agy,
    Codex,
    #[value(name = "opencode")]
    OpenCode,
}

impl App {
    pub const ALL: [App; 5] = [
        App::ClaudeCode,
        App::ClaudeDesktop,
        App::Agy,
        App::Codex,
        App::OpenCode,
    ];

    /// Also what its agent account is called.
    pub fn id(self) -> &'static str {
        match self {
            App::ClaudeCode => "claude-code",
            App::ClaudeDesktop => "claude-desktop",
            App::Agy => "agy",
            App::Codex => "codex",
            App::OpenCode => "opencode",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            App::ClaudeCode => "Claude Code",
            App::ClaudeDesktop => "Claude Desktop",
            App::Agy => "Google Antigravity (agy)",
            App::Codex => "Codex",
            App::OpenCode => "OpenCode",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|app| app.id() == id)
    }
}

/// What others have to start to reach this program, also after an update.
pub fn program() -> Result<PathBuf> {
    let program = std::env::current_exe()?;
    let lasting = dirs::data_local_dir().and_then(|local| lasting(&program, &local));
    Ok(match lasting {
        // To Windows it is a link that only starting it can follow.
        Some(name) if fs::symlink_metadata(&name).is_ok() => name,
        _ => program,
    })
}

/// The folder of a Windows package changes with each version. The package has
/// a name for its programs that stays, see `packaging/windows`.
fn lasting(program: &Path, local: &Path) -> Option<PathBuf> {
    let packaged = program
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"));
    let name = program.file_name().filter(|_| packaged)?;
    Some(local.join("Microsoft/WindowsApps").join(name))
}

/// Where the AIs keep their settings.
#[derive(Clone, Debug)]
pub struct Folders {
    home: PathBuf,
    /// `%APPDATA%`, `~/.config` or `~/Library/Application Support`.
    config: PathBuf,
    /// `%LOCALAPPDATA%`, where Windows keeps the files of packaged apps.
    local: PathBuf,
}

impl Folders {
    pub fn here() -> Result<Self> {
        if let Some(folder) = std::env::var_os("HOME_VAULT_APPS") {
            return Ok(Self::at(Path::new(&folder)));
        }
        Ok(Self {
            home: dirs::home_dir().ok_or("no home folder found")?,
            config: dirs::config_dir().ok_or("no settings folder found")?,
            local: dirs::data_local_dir().ok_or("no data folder found")?,
        })
    }

    pub fn at(folder: &Path) -> Self {
        Self {
            home: folder.into(),
            config: folder.join("config"),
            local: folder.join("local"),
        }
    }

    /// The settings files of an AI, or none when it is not on this computer.
    fn files(&self, app: App) -> Vec<PathBuf> {
        let only = |there: bool, file: PathBuf| there.then_some(file).into_iter().collect();
        match app {
            App::ClaudeCode => {
                let file = self.home.join(".claude.json");
                only(file.exists() || self.home.join(".claude").is_dir(), file)
            }
            App::ClaudeDesktop => {
                // From the Microsoft kind of package, it sees another folder,
                // and which of the two counts depends on how it was set up.
                let packages = fs::read_dir(self.local.join("Packages"));
                let packaged = packages
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|one| one.file_name().to_string_lossy().starts_with("Claude_"))
                    .map(|one| one.path().join("LocalCache/Roaming/Claude"));
                [self.config.join("Claude")]
                    .into_iter()
                    .chain(packaged)
                    .filter(|folder| folder.is_dir())
                    .map(|folder| folder.join("claude_desktop_config.json"))
                    .collect()
            }
            App::Agy => {
                let folder = self.home.join(".gemini");
                let there = ["config", "antigravity", "antigravity-cli"]
                    .iter()
                    .any(|name| folder.join(name).is_dir());
                only(there, folder.join("config/mcp_config.json"))
            }
            App::Codex => {
                let folder = self.home.join(".codex");
                only(folder.is_dir(), folder.join("config.toml"))
            }
            App::OpenCode => {
                let folder = self.home.join(".config/opencode");
                let commented = folder.join("opencode.jsonc");
                let file = match commented.exists() {
                    true => commented,
                    false => folder.join("opencode.json"),
                };
                only(folder.is_dir(), file)
            }
        }
    }

    pub fn has(&self, app: App) -> bool {
        !self.files(app).is_empty()
    }

    /// Which agent an AI is, if it is connected and set up on this machine.
    pub fn agent(&self, home: &Home, app: App) -> Option<Uuid> {
        Some(home.agent(&self.ticket(app)?).ok()?.account)
    }

    fn ticket(&self, app: App) -> Option<Code> {
        let files = self.files(app);
        let entry = files.iter().find_map(|file| entry(app, file).ok()?)?;
        Code::parse(&entry.ticket).ok()
    }

    fn write(&self, app: App, entry: Option<&Entry>) -> Result<()> {
        // All are read before any is changed.
        let mut changed = Vec::new();
        for file in self.files(app) {
            let old = read(&file)?;
            let new = change(app, &old, entry)
                .map_err(|error| format!("cannot change {}: {error}", file.display()))?;
            if new != old {
                changed.push((file, new));
            }
        }
        for (file, text) in changed {
            // A link stays a link: people keep such files elsewhere.
            let file = fs::canonicalize(&file).unwrap_or(file);
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            write_private(&file, text.as_bytes())?;
        }
        Ok(())
    }

    /// Updates can move this program. Entries whose program is gone get the
    /// one that runs now.
    pub fn repair(&self, program: &Path) {
        for app in App::ALL {
            for file in self.files(app) {
                let Ok(Some(mut entry)) = entry(app, &file) else {
                    continue;
                };
                if fs::symlink_metadata(&entry.program).is_err() {
                    entry.program = program.to_string_lossy().into();
                    // The next start tries again.
                    let _ = self.write(app, Some(&entry));
                }
            }
        }
    }
}

/// Makes an account for an AI and tells the AI about it. Gives its name.
pub fn connect(
    home: &Home,
    folders: &Folders,
    server: &str,
    owner: &str,
    vault: &Vault,
    app: App,
) -> Result<String> {
    let title = app.title();
    if !folders.has(app) {
        return Err(format!("{title} was not found on this computer").into());
    }
    let known = vault.agents()?;
    if let Some(account) = folders.agent(home, app) {
        if known.iter().any(|agent| agent.account == account) {
            return Err(format!("{title} is already connected").into());
        }
    }
    let mut entry = Entry {
        program: program()?.to_string_lossy().into(),
        ticket: String::new(),
        home: std::env::var(HOME).ok(),
    };
    // Finds out what cannot be changed before there is an account.
    for file in folders.files(app) {
        change(app, &read(&file)?, Some(&entry))
            .map_err(|error| format!("cannot change {}: {error}", file.display()))?;
    }
    let code = add_agent(vault, owner, app)?;
    let (name, ticket) = approve::set_up_agent(home, server, &code)?;
    entry.ticket = ticket.to_string();
    if let Err(error) = folders.write(app, Some(&entry)) {
        let ticket = Code::parse(&ticket)?;
        vault.remove_agent(home.agent(&ticket)?.account)?;
        home.forget_agent(&ticket)?;
        return Err(error);
    }
    Ok(name)
}

/// Names are unique on a server, and an AI can be on several computers.
fn add_agent(vault: &Vault, owner: &str, app: App) -> Result<Code> {
    let id = app.id();
    let names = [id.to_owned(), format!("{owner}-{id}")]
        .into_iter()
        .chain((2..100).map(|number| format!("{owner}-{id}-{number}")));
    for name in names {
        match vault.add_agent(&name) {
            Err(vault_client::Error::Refused { status: 409, .. }) => {}
            done => return Ok(done?),
        }
    }
    Err("there are too many agents with this name".into())
}

/// Deletes the account of an AI, and our entry in its settings.
pub fn disconnect(home: &Home, folders: &Folders, vault: &Vault, app: App) -> Result<()> {
    if let Some(account) = folders.agent(home, app) {
        if vault.agents()?.iter().any(|one| one.account == account) {
            vault.remove_agent(account)?;
        }
    }
    if let Some(ticket) = folders.ticket(app) {
        home.forget_agent(&ticket)?;
        let ticket = ticket.to_text().to_string();
        wire::ask_running(home, Ask::Forget { ticket })?;
    }
    folders.write(app, None)
}

/// Says where our own files are, when they are not at the usual place.
const HOME: &str = "HOME_VAULT_HOME";

/// Our entry in the settings of an AI.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    program: String,
    ticket: String,
    home: Option<String>,
}

impl Entry {
    fn env(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let home = self.home.as_deref().map(|home| (HOME, home));
        [(TICKET, self.ticket.as_str())].into_iter().chain(home)
    }
}

fn read(file: &Path) -> Result<String> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot read {}: {error}", file.display()).into()),
        Ok(text) => Ok(text),
    }
}

/// Where the servers are in the JSON files, and the ticket in our entry.
fn keys(app: App) -> (&'static str, &'static str) {
    match app {
        App::OpenCode => ("mcp", "environment"),
        _ => ("mcpServers", "env"),
    }
}

fn entry(app: App, file: &Path) -> Result<Option<Entry>> {
    let text = read(file)?;
    if app == App::Codex {
        let settings: DocumentMut = text.parse()?;
        let entry = settings
            .get("mcp_servers")
            .and_then(|servers| servers.get(ENTRY));
        let program = entry.and_then(|entry| entry.get("command")?.as_str());
        let env = |name| entry.and_then(|entry| entry.get("env")?.get(name)?.as_str());
        return Ok(program.zip(env(TICKET)).map(|(program, ticket)| Entry {
            program: program.into(),
            ticket: ticket.into(),
            home: env(HOME).map(Into::into),
        }));
    }
    let (servers, env) = keys(app);
    let read = || {
        let entry = json(&text).ok()?.object_value()?;
        let entry = entry.object_value(servers)?.object_value(ENTRY)?;
        let word = |object: &CstObject, name: &str| {
            let value = object.get(name)?.value()?;
            value.as_string_lit()?.decoded_value().ok()
        };
        let program = match entry.array_value("command") {
            Some(words) => {
                let first = words.elements().into_iter().next()?;
                first.as_string_lit()?.decoded_value().ok()?
            }
            None => word(&entry, "command")?,
        };
        let env = entry.object_value(env)?;
        Some(Entry {
            program,
            ticket: word(&env, TICKET)?,
            home: word(&env, HOME),
        })
    };
    Ok(read())
}

/// These files are JSON, some with comments. Anything stranger is not ours to
/// guess about.
fn json(text: &str) -> Result<CstRootNode> {
    let options = ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    };
    // Windows programs like to begin a file with this mark.
    let text = text.trim_start_matches('\u{feff}');
    Ok(CstRootNode::parse(text, &options)?)
}

/// The settings with our entry as given, or without it.
fn change(app: App, text: &str, entry: Option<&Entry>) -> Result<String> {
    match app {
        App::Codex => change_toml(text, entry),
        _ => change_json(app, text, entry),
    }
}

fn change_json(app: App, text: &str, entry: Option<&Entry>) -> Result<String> {
    const STRANGE: &str = "its content is not what was expected";
    let root = json(text)?;
    let (servers, env) = keys(app);
    let Some(entry) = entry else {
        let servers = root
            .object_value()
            .and_then(|all| all.object_value(servers));
        return Ok(match servers.and_then(|servers| servers.get(ENTRY)) {
            Some(old) => {
                old.remove();
                root.to_string()
            }
            None => text.into(),
        });
    };
    let servers = root
        .object_value_or_create()
        .and_then(|all| all.object_value_or_create(servers))
        .ok_or(STRANGE)?;
    let word = |text: &str| CstInputValue::String(text.into());
    let object = |pairs: Vec<(&str, CstInputValue)>| {
        let pairs = pairs.into_iter().map(|(name, value)| (name.into(), value));
        CstInputValue::Object(pairs.collect())
    };
    let values = object(
        entry
            .env()
            .map(|(name, value)| (name, word(value)))
            .collect(),
    );
    let program = word(&entry.program);
    let new = match app {
        App::OpenCode => object(vec![
            ("type", word("local")),
            ("command", CstInputValue::Array(vec![program, word("mcp")])),
            ("enabled", CstInputValue::Bool(true)),
            (env, values),
        ]),
        _ => {
            let kind = (app == App::ClaudeCode).then(|| ("type", word("stdio")));
            let rest = [
                ("command", program),
                ("args", CstInputValue::Array(vec![word("mcp")])),
                (env, values),
            ];
            object(kind.into_iter().chain(rest).collect())
        }
    };
    match servers.get(ENTRY) {
        Some(old) => old.set_value(new),
        None => drop(servers.append(ENTRY, new)),
    }
    Ok(root.to_string())
}

fn change_toml(text: &str, entry: Option<&Entry>) -> Result<String> {
    let mut settings: DocumentMut = text.parse()?;
    let Some(entry) = entry else {
        let servers = settings.get_mut("mcp_servers");
        if let Some(servers) = servers.and_then(Item::as_table_like_mut) {
            servers.remove(ENTRY);
        }
        return Ok(settings.to_string());
    };
    let servers = settings.entry("mcp_servers").or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    let servers = servers
        .as_table_like_mut()
        .ok_or("its content is not what was expected")?;
    let mut env = Table::new();
    for (name, value) in entry.env() {
        env.insert(name, value.into());
    }
    let mut new = Table::new();
    new.insert("command", entry.program.as_str().into());
    new.insert("args", Array::from_iter(["mcp"]).into());
    new.insert("env", Item::Table(env));
    servers.insert(ENTRY, Item::Table(new));
    Ok(settings.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_of(program: &str) -> Entry {
        Entry {
            program: program.into(),
            ticket: "abc".into(),
            home: Some("D:\\vault".into()),
        }
    }

    /// Connected, connected again elsewhere, and gone without a trace.
    fn there_and_back(app: App, before: &str) -> String {
        let first = change(app, before, Some(&entry_of(r"C:\old\hv.exe"))).unwrap();
        let new = entry_of(r"C:\Home Vault\home-vault.exe");
        let there = change(app, &first, Some(&new)).unwrap();
        let folder = std::env::temp_dir().join(format!("hv-{}", Uuid::new_v4()));
        fs::write(&folder, &there).unwrap();
        assert_eq!(entry(app, &folder).unwrap(), Some(new));
        fs::remove_file(folder).unwrap();
        assert_eq!(change(app, &there, None).unwrap(), before, "{app:?}");
        there
    }

    #[test]
    fn a_packaged_program_goes_by_the_name_that_stays() {
        let local = Path::new("/local");
        let packaged = Path::new("/Program Files/WindowsApps/Cino.HomeVault_0.1.0.0_x64/hv.exe");
        let name = Some(local.join("Microsoft/WindowsApps/hv.exe"));
        assert_eq!(lasting(packaged, local), name);
        assert_eq!(lasting(Path::new("/tools/hv.exe"), local), None);
    }

    #[test]
    fn only_our_entry_changes() {
        let before = r#"{
  "numStartups": 12, "cost": 0.30000000000000004,
  "mcpServers": {
    "other": { "command": "npx" }
  },
  "projects": {}
}
"#;
        for app in [App::ClaudeCode, App::ClaudeDesktop, App::Agy] {
            let there = there_and_back(app, before);
            let value: serde_json::Value = serde_json::from_str(&there).unwrap();
            assert_eq!(value["mcpServers"]["other"]["command"], "npx");
            let ours = &value["mcpServers"]["home-vault"];
            assert_eq!(ours["args"][0], "mcp");
            assert_eq!(ours["env"]["HV_AGENT"], "abc");
        }
        let before =
            "{\n  // my models\n  \"model\": \"x\",\n  \"mcp\": {\n    \"a\": {},\n  },\n}\n";
        let there = there_and_back(App::OpenCode, before);
        assert!(there.contains("// my models") && there.contains(r#""type": "local""#));
        let before =
            "# mine\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = \"npx\"\n\n[tui]\na = 1\n";
        let there = there_and_back(App::Codex, before);
        assert!(there.contains("[mcp_servers.home-vault]"), "{there}");
        assert!(there.contains("[mcp_servers.home-vault.env]"), "{there}");
    }

    #[test]
    fn a_new_file_is_made_and_a_broken_one_is_left_alone() {
        for app in App::ALL {
            let new = change(app, "", Some(&entry_of("hv"))).unwrap();
            assert!(new.contains("home-vault"), "{new}");
            for broken in ["{ \"mcpServers\": ", "[mcp_servers", "[]"] {
                assert!(change(app, broken, Some(&entry_of("hv"))).is_err());
            }
        }
        let strange = r#"{ "mcpServers": [] }"#;
        assert!(change(App::ClaudeCode, strange, Some(&entry_of("hv"))).is_err());
    }
}
