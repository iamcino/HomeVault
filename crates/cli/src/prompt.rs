use std::io::Write;

use zeroize::Zeroizing;

use vault_agents::Result;

/// Asks the person. Secrets are never taken from arguments, because other
/// programs can read those.
pub struct Prompt {
    stdin: bool,
}

impl Prompt {
    pub fn new(stdin: bool) -> Self {
        Self { stdin }
    }

    pub fn secret(&self, label: &str) -> Result<Zeroizing<String>> {
        if self.stdin {
            return read_line().map(Zeroizing::new);
        }
        Ok(Zeroizing::new(rpassword::prompt_password(format!(
            "{label}: "
        ))?))
    }

    pub fn new_password(&self) -> Result<Zeroizing<String>> {
        let password = self.secret("New master password")?;
        if password.chars().count() < 12 {
            return Err("use at least 12 characters. A few random words work well".into());
        }
        if !self.stdin && *self.secret("Once more")? != *password {
            return Err("the two passwords are different".into());
        }
        Ok(password)
    }

    pub fn line(&self, label: &str) -> Result<String> {
        eprint!("{label}: ");
        std::io::stderr().flush()?;
        read_line()
    }
}

fn read_line() -> Result<String> {
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line)? == 0 {
        return Err("no answer".into());
    }
    Ok(line.trim_end_matches(['\r', '\n']).into())
}
