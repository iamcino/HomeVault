//! The same store for people without a server: it runs inside the program that
//! needs it, and listens nowhere. Several programs can have one file open.

use std::{
    collections::HashMap,
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use axum::{
    body::{to_bytes, Body},
    extract::ConnectInfo,
    http::Request,
    Router,
};
use tokio::runtime::Runtime;
use tower::ServiceExt;

use crate::{
    http::{router, App},
    mail::Outbox,
    store::Store,
    Error, Result,
};

pub struct Local {
    file: PathBuf,
    app: Arc<App>,
    router: Router,
}

impl Local {
    /// Makes the file when there is none. Kept open for the whole process.
    pub fn at(file: &Path) -> Result<Arc<Self>> {
        static OPEN: Mutex<Option<HashMap<PathBuf, Arc<Local>>>> = Mutex::new(None);
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        let open = open.get_or_insert_default();
        if let Some(local) = open.get(file) {
            return Ok(local.clone());
        }
        let app = Arc::new(App {
            store: Store::open(file)?,
            limit: Default::default(),
            mail: Outbox::off(),
            behind_proxy: false,
            web: &[],
        });
        let local = Arc::new(Self {
            file: file.into(),
            router: router(app.clone()),
            app,
        });
        open.insert(file.into(), local.clone());
        Ok(local)
    }

    pub fn store(&self) -> &Store {
        &self.app.store
    }

    /// Answers like the server would. May be called from any thread.
    pub fn answer(&self, request: Request<Vec<u8>>) -> Result<(u16, Vec<u8>)> {
        let mut request = request.map(Body::from);
        let here = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        request.extensions_mut().insert(ConnectInfo(here));
        let router = self.router.clone();
        let (sender, answer) = std::sync::mpsc::channel();
        runtime()?.spawn(async move {
            let Ok(response) = router.oneshot(request).await;
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), usize::MAX).await;
            let _ = sender.send(body.map(|body| (status, body.to_vec())));
        });
        match answer.recv() {
            Ok(Ok(answer)) => Ok(answer),
            _ => Err(Error::Internal("the vault gave no answer".into())),
        }
    }

    /// Puts what a backup holds in the place of everything here. What was here
    /// stays in a file next to it, whose path comes back.
    pub fn restore(&self, backup: &Path, now: i64) -> Result<Option<PathBuf>> {
        let copy = self.file.with_extension("restoring");
        let done = self.restore_with(backup, &copy, now);
        for ending in ["restoring", "restoring-wal", "restoring-shm"] {
            let _ = fs::remove_file(self.file.with_extension(ending));
        }
        done
    }

    fn restore_with(&self, backup: &Path, copy: &Path, now: i64) -> Result<Option<PathBuf>> {
        const UNREADABLE: Error =
            Error::Invalid("this is not a Home Vault backup, or it is damaged");
        // A copy, because opening it can bring it up to date.
        // Not `fs::copy`, which would keep it read-only when the backup is.
        fs::read(backup)
            .and_then(|bytes| fs::write(copy, bytes))
            .map_err(|_| Error::Invalid("the backup file cannot be read"))?;
        Store::check_backup(copy).map_err(|_| UNREADABLE)?;
        let new = match Store::open(copy) {
            Err(Error::Invalid(why)) => return Err(Error::Invalid(why)),
            other => other.map_err(|_| UNREADABLE)?,
        };
        if new.people()?.is_empty() {
            return Err(UNREADABLE);
        }
        let mut kept = None;
        if self.store().has_accounts()? {
            let old = self.file.with_extension(format!("before-{now}.homevault"));
            self.store().backup(&old)?;
            kept = Some(old);
        }
        self.store().replace_with(&new)?;
        Ok(kept)
    }
}

fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let new = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .map_err(|error| Error::Internal(error.to_string()))?;
    // Another thread may have been faster, and then its runtime is used.
    Ok(RUNTIME.get_or_init(|| new))
}
