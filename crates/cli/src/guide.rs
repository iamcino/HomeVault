//! Teaches agents to use `hv`. The text ships inside the program, so it always
//! fits the version that is installed.

use std::{fs, path::PathBuf};

use vault_agents::Result;

const TEXT: &str = include_str!("../../../skills/home-vault/SKILL.md");
const GATEWAY: &str = include_str!("../../../skills/home-vault-gateway/SKILL.md");

/// Claude Code reads the first, Codex the second, and OpenCode both.
const PLACES: [&str; 2] = [".claude/skills/home-vault", ".agents/skills/home-vault"];

pub fn run(install: bool, gateway: bool) -> Result<()> {
    // Git on Windows may have changed the line ends of the source.
    let text = if gateway { GATEWAY } else { TEXT };
    let text = text.replace("\r\n", "\n");
    if !install {
        print!("{text}");
        return Ok(());
    }
    let home = match std::env::var_os("HOME_VAULT_SKILLS") {
        Some(folder) => PathBuf::from(folder),
        None => dirs::home_dir().ok_or("no home folder found")?,
    };
    for place in PLACES {
        let folder = home.join(place);
        fs::create_dir_all(&folder)?;
        let file = folder.join("SKILL.md");
        fs::write(&file, &text)?;
        println!("Saved {}", file.display());
    }
    println!("Agents that are running need a new session to see it.");
    Ok(())
}
