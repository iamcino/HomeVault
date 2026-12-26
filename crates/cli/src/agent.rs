//! What agents use. Secrets go to the command that needs them, not to the
//! agent's own output.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, ExitStatus, Stdio},
};

use clap::Args;

use vault_core::code::Code;

use vault_agents::{
    home::Home,
    mask::Mask,
    reference::{names, Field, Reference, SCHEME},
    wire::{self, Answer, Ask, Filled, What},
    Result, TICKET,
};

#[derive(Args)]
pub struct Find {
    /// Words that must be in the name, user name or address
    query: Vec<String>,
    #[arg(long, default_value_t = 20)]
    limit: usize,
    #[arg(long, default_value_t = 0)]
    skip: usize,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Asking {
    /// Tell the owner why, in a few words
    #[arg(long, default_value = "")]
    purpose: String,
    /// How many seconds to wait when the owner has to approve
    #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(0..=3600))]
    wait: u64,
}

/// Every environment variable that is exactly `hv://ITEM/FIELD` gets the real
/// value. `totp` gives a one-time code. Secrets in the output are hidden.
#[derive(Args)]
pub struct Run {
    /// Set a variable for the command
    #[arg(long, short, value_name = "NAME=VALUE", value_parser = variable)]
    env: Vec<(String, String)>,
    /// Read variables from a file with NAME=VALUE lines
    #[arg(long, value_name = "FILE")]
    env_file: Option<PathBuf>,
    #[command(flatten)]
    asking: Asking,
    #[arg(last = true, required = true)]
    command: Vec<OsString>,
}

#[derive(Args)]
pub struct Totp {
    /// Name or id
    item: String,
    #[command(flatten)]
    asking: Asking,
}

pub fn find(home: &Home, args: Find) -> Result<ExitCode> {
    let ask = Ask::Find {
        ticket: ticket()?,
        query: args.query.join(" "),
        skip: args.skip,
        limit: args.limit,
    };
    let Answer::Found(found) = wire::ask(home, ask, || {})? else {
        return Err("unexpected answer from the broker".into());
    };
    if args.json {
        println!("{}", serde_json::to_string(&found)?);
        return Ok(ExitCode::SUCCESS);
    }
    for item in &found.items {
        let mut line = vec![item.reference.clone()];
        if !item.reference.ends_with(&item.name) {
            line.push(item.name.clone());
        }
        line.extend((!item.username.is_empty()).then(|| item.username.clone()));
        line.extend(item.urls.first().cloned());
        line.push(format!("[{}]", names(&item.fields)));
        line.extend(item.asks.then(|| "owner approves".into()));
        println!("{}", line.join("  "));
    }
    let shown = args.skip + found.items.len();
    if found.total == 0 {
        eprintln!("hv: nothing found");
    } else if shown < found.total {
        eprintln!(
            "hv: {} more. Narrow it down or add --skip {shown}",
            found.total - shown
        );
    }
    if found.damaged > 0 {
        eprintln!(
            "hv: {} items could not be opened. Tell the owner",
            found.damaged
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub fn receive(home: &Home, file: &Path) -> Result<ExitCode> {
    let login =
        home.agent(&Code::parse(&ticket()?).map_err(|_| "HV_AGENT is not a valid ticket")?)?;
    if !login.has_parcel() {
        return Err("this agent has a server and needs no files".into());
    }
    let text = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let count = login.check_parcel(&text)?;
    home.save_parcel(login.account, &text)?;
    eprintln!("hv: {count} items. See them with: hv find");
    Ok(ExitCode::SUCCESS)
}

pub fn totp(home: &Home, args: Totp) -> Result<ExitCode> {
    let reference = Reference {
        item: args.item,
        field: Field::Totp,
    };
    let filled = fill(home, vec![reference], args.asking, "hv totp".into())?;
    let code = filled.first().ok_or("no code came back")?;
    println!("{}", code.value);
    if let Some(seconds) = code.seconds {
        eprintln!("hv: works for {seconds} more seconds");
    }
    Ok(ExitCode::SUCCESS)
}

pub fn run(home: &Home, args: Run) -> Result<ExitCode> {
    let mut variables = BTreeMap::new();
    for (name, value) in std::env::vars_os() {
        if let (Ok(name), Ok(value)) = (name.into_string(), value.into_string()) {
            if value.starts_with(SCHEME) {
                variables.insert(name, value);
            }
        }
    }
    if let Some(path) = &args.env_file {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        variables.extend(env_file(&text)?);
    }
    variables.extend(args.env);

    let wanted: Vec<_> = variables
        .iter()
        .filter(|(_, value)| value.starts_with(SCHEME))
        .map(|(name, value)| Ok((name.clone(), value.parse::<Reference>()?)))
        .collect::<Result<_>>()?;
    let mut mask = Mask::default();
    if !wanted.is_empty() {
        let shown: Vec<_> = args.command.iter().map(|a| a.to_string_lossy()).collect();
        let references = wanted.iter().map(|(_, r)| r.clone()).collect();
        let filled = fill(home, references, args.asking, shown.join(" "))?;
        for ((name, reference), filled) in wanted.into_iter().zip(filled) {
            if reference.field.is_secret() {
                mask.add(&filled.value);
            }
            variables.insert(name, filled.value);
        }
    }

    let (program, arguments) = args.command.split_first().ok_or("no command given")?;
    let mut child = Command::new(find_program(program))
        .args(arguments)
        .envs(&variables)
        // The command gets what was asked for, not the right to ask for more.
        .env_remove(TICKET)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run {}: {error}", program.to_string_lossy()))?;
    drop(variables);
    let (out, err) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        // A reader that went away must not stop the command.
        scope.spawn(|| out.map(|out| mask.copy(out, io::stdout())));
        scope.spawn(|| err.map(|err| mask.copy(err, io::stderr())));
    });
    Ok(exit_code(child.wait()?))
}

fn fill(
    home: &Home,
    references: Vec<Reference>,
    asking: Asking,
    command: String,
) -> Result<Vec<Filled>> {
    let count = references.len();
    let ask = Ask::Fill {
        ticket: ticket()?,
        references,
        purpose: asking.purpose,
        command,
        wait: asking.wait,
        what: What::Use,
    };
    let wait = asking.wait;
    let on_asking = || {
        eprintln!("hv: waiting up to {wait} seconds for the owner, who runs: hv approve");
    };
    match wire::ask(home, ask, on_asking)? {
        Answer::Filled(filled) if filled.len() == count => Ok(filled),
        _ => Err("unexpected answer from the broker".into()),
    }
}

fn ticket() -> Result<String> {
    std::env::var(TICKET).map_err(|_| {
        format!("{TICKET} is not set. The owner gets it from: hv agent add NAME").into()
    })
}

fn variable(text: &str) -> std::result::Result<(String, String), String> {
    match text.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => Ok((name.trim().into(), value.into())),
        _ => Err("must be like NAME=VALUE".into()),
    }
}

fn env_file(text: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (name, value) =
            variable(line).map_err(|why| format!("line {} of the file {why}", number + 1))?;
        let value = value.trim();
        let quoted = |mark: char| {
            value
                .strip_prefix(mark)
                .and_then(|rest| rest.strip_suffix(mark))
        };
        let value = quoted('"').or_else(|| quoted('\'')).unwrap_or(value);
        out.push((name, value.into()));
    }
    Ok(out)
}

fn exit_code(status: ExitStatus) -> ExitCode {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return ExitCode::from(128u8.wrapping_add(signal as u8));
    }
    match status.code() {
        Some(code) => match u8::try_from(code) {
            Ok(code) => ExitCode::from(code),
            // Windows codes can be larger. What matters is that it failed.
            Err(_) => ExitCode::FAILURE,
        },
        None => ExitCode::FAILURE,
    }
}

#[cfg(not(windows))]
fn find_program(program: &OsString) -> PathBuf {
    program.into()
}

/// Rust only finds `.exe` files by a bare name, but on Windows tools such as
/// `npm` are `.cmd` files.
#[cfg(windows)]
fn find_program(program: &OsString) -> PathBuf {
    let bare = PathBuf::from(program);
    if bare.extension().is_some() || bare.components().count() > 1 {
        return bare;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .flat_map(|folder| ["exe", "cmd", "bat"].map(|end| folder.join(&bare).with_extension(end)))
        .find(|file| file.is_file())
        .unwrap_or(bare)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_env_files() {
        let text = "# comment\n\nA=1\nexport B = \"hv://My shop/password\"\r\nC='x=y'\nD=\n";
        let want = [
            ("A", "1"),
            ("B", "hv://My shop/password"),
            ("C", "x=y"),
            ("D", ""),
        ];
        let want = want.map(|(name, value)| (name.to_string(), value.to_string()));
        assert_eq!(env_file(text).unwrap(), want);
        let error = env_file("A=1\noops").unwrap_err().to_string();
        assert!(error.contains("line 2") && !error.contains("oops"));
    }
}
