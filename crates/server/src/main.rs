use std::{env, net::SocketAddr, path::PathBuf, process::ExitCode, sync::Arc};

use vault_server::{
    http::{self, App},
    mail::{self, Outbox},
    store::Store,
    web::File,
};

/// The pages for browsers. Only releases have them, see `build.rs`.
static WEB: &[File] = include!(concat!(env!("OUT_DIR"), "/web.rs"));

const HELP: &str = "\
Home Vault server

  vault-server            run the server
  vault-server invite     print a code for one new account
  vault-server reset NAME print a code for resetting that person's password.
                          They also need their recovery code.
  vault-server no-second-step NAME
                          turn off two-step login for a person who lost the
                          phone and the backup codes
  vault-server backup F   write a copy of the database to the new file F

Settings, as environment variables:
  HOME_VAULT_DATA          folder for the database (default: ./data)
  HOME_VAULT_ADDR          address to listen on (default: 127.0.0.1:8770)
  HOME_VAULT_BEHIND_PROXY  set to 1 when a reverse proxy handles HTTPS. It must
                           set X-Forwarded-Proto and X-Forwarded-For, and be the
                           only thing that can reach this server.
  HOME_VAULT_WEB           set to 0 to turn the vault in the browser off. The
                           extension and the apps work without it.
  HOME_VAULT_SMTP          mail server, off if not set. For example
                           smtps://user:password@mail.example.com:465 or
                           smtp://user:password@mail.example.com:587?tls=required
                           Write special characters as %40 and so on.
  HOME_VAULT_MAIL_FROM     sender, such as Home Vault <vault@example.com>
  HOME_VAULT_MAIL_LANG     vi (default) or en
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let data = PathBuf::from(env::var_os("HOME_VAULT_DATA").unwrap_or_else(|| "data".into()));
    let open = || -> Result<Store, Box<dyn std::error::Error>> {
        create_private_dir(&data)?;
        if let Some(why) = not_ours(&data) {
            return Err(why.into());
        }
        Ok(Store::open(&data.join("vault.db"))?)
    };
    match args[..] {
        [] => serve(open()?),
        ["invite"] => {
            println!("{}", open()?.invite(None, http::now())?.code);
            Ok(())
        }
        ["reset", name] => {
            println!("{}", open()?.reset_code(name, http::now())?);
            Ok(())
        }
        ["no-second-step", name] => Ok(open()?.remove_second(name, http::now())?),
        ["backup", to] => Ok(open()?.backup(to.as_ref())?),
        ["help" | "--help" | "-h"] => {
            print!("{HELP}");
            Ok(())
        }
        _ => Err(format!("unknown command\n\n{HELP}").into()),
    }
}

#[tokio::main]
async fn serve(store: Store) -> Result<(), Box<dyn std::error::Error>> {
    let address: SocketAddr = env::var("HOME_VAULT_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8770".into())
        .parse()
        .map_err(|_| "HOME_VAULT_ADDR must look like 127.0.0.1:8770")?;
    let behind_proxy = env::var("HOME_VAULT_BEHIND_PROXY").is_ok_and(|value| value == "1");
    if !store.has_accounts()? {
        // Only whoever can read the server's output can make the first account.
        println!(
            "No accounts yet. Invite code: {}",
            store.invite(None, http::now())?.code
        );
    }
    let mail = match env::var("HOME_VAULT_SMTP") {
        Ok(url) => {
            let from = env::var("HOME_VAULT_MAIL_FROM")
                .map_err(|_| "HOME_VAULT_MAIL_FROM must be set along with HOME_VAULT_SMTP")?;
            let lang = env::var("HOME_VAULT_MAIL_LANG").unwrap_or_else(|_| "vi".into());
            mail::start_smtp(&url, &from, &lang)?
        }
        Err(_) => Outbox::off(),
    };
    let app = Arc::new(App {
        store,
        limit: Default::default(),
        mail,
        behind_proxy,
        web: match env::var("HOME_VAULT_WEB").as_deref() {
            Ok("0") => &[],
            _ => WEB,
        },
    });
    let listener = tokio::net::TcpListener::bind(address).await?;
    println!("Listening on http://{}", listener.local_addr()?);
    axum::serve(
        listener,
        http::router(app).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stop_signal())
    .await?;
    Ok(())
}

async fn stop_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
            return;
        }
    }
    let _ = ctrl_c.await;
}

fn create_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(path)
}

/// What to do when the folder belongs to someone else, as one of the host does
/// that is mounted into a container.
#[cfg(unix)]
fn not_ours(data: &std::path::Path) -> Option<String> {
    use std::{fs, io::ErrorKind, os::unix::fs::MetadataExt};

    let denied = |tried: std::io::Result<()>| {
        tried.is_err_and(|error| error.kind() == ErrorKind::PermissionDenied)
    };
    let probe = data.join(format!(".probe-{}", std::process::id()));
    let folder = denied(fs::File::create_new(&probe).map(drop));
    let _ = fs::remove_file(&probe);
    let file = |path: &std::path::PathBuf| {
        denied(fs::OpenOptions::new().append(true).open(path).map(drop))
    };
    let mut files = ["vault.db", "vault.db-wal", "vault.db-shm"]
        .map(|name| data.join(name))
        .into_iter();
    let which = if folder {
        data.to_owned()
    } else {
        files.find(file)?
    };
    let owner = fs::metadata(&which).ok()?;
    // The kernel shows a process as a folder of its user.
    let me = fs::metadata("/proc/self").ok()?;
    let (me, owner) = (
        format!("{}:{}", me.uid(), me.gid()),
        format!("{}:{}", owner.uid(), owner.gid()),
    );
    let (which, here) = (which.display(), data.display());
    Some(format!(
        "user {me} may not write to {which}, which belongs to {owner}.\n\
         On the computer that has the folder, run: chown -R {me} FOLDER\n\
         With Docker, FOLDER is what is mounted at {here}."
    ))
}

#[cfg(not(unix))]
fn not_ours(_: &std::path::Path) -> Option<String> {
    None
}
