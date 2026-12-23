//! Google Drive and OneDrive, as a place for a few files. Home Vault only gets
//! into the folder that belongs to it, never to other files of the person.

use std::time::{Duration, Instant};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use ureq::{
    http::{Request, Response},
    Body,
};
use url::Url;

use crate::{oauth, Error, Result};

const MAX_FILE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Google,
    OneDrive,
}

/// Where a service is, and who Home Vault is there. Only tests have others.
#[derive(Clone, Debug)]
pub struct Service {
    pub provider: Provider,
    pub client: String,
    /// Google wants it from desktop apps too, though it is no secret there.
    pub secret: Option<String>,
    pub sign_in: String,
    pub token: String,
    pub files: String,
    pub upload: String,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Google, Provider::OneDrive];

    pub fn title(self) -> &'static str {
        match self {
            Provider::Google => "Google Drive",
            Provider::OneDrive => "OneDrive",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::OneDrive => "onedrive",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.id() == id)
    }

    pub(crate) fn scope(self) -> &'static str {
        match self {
            Provider::Google => "https://www.googleapis.com/auth/drive.appdata",
            Provider::OneDrive => "Files.ReadWrite.AppFolder offline_access",
        }
    }

    /// None when this program was built without an id for it.
    pub fn service(self) -> Option<Service> {
        let given = |value: Option<&str>| value.filter(|one| !one.is_empty()).map(String::from);
        Some(match self {
            Provider::Google => Service {
                provider: self,
                client: given(option_env!("HOME_VAULT_GOOGLE_ID"))?,
                secret: given(option_env!("HOME_VAULT_GOOGLE_SECRET")),
                sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
                token: "https://oauth2.googleapis.com/token".into(),
                files: "https://www.googleapis.com/drive/v3".into(),
                upload: "https://www.googleapis.com/upload/drive/v3".into(),
            },
            Provider::OneDrive => Service {
                provider: self,
                client: given(option_env!("HOME_VAULT_MICROSOFT_ID"))?,
                secret: None,
                sign_in: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
                token: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
                files: "https://graph.microsoft.com/v1.0/me/drive".into(),
                upload: String::new(),
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub name: String,
    /// Changes along with the content.
    pub tag: String,
}

pub trait Cloud {
    fn list(&mut self) -> Result<Vec<Found>>;
    fn get(&mut self, file: &Found) -> Result<Vec<u8>>;
    /// `old` is the file of this name that is there already.
    fn put(&mut self, name: &str, old: Option<&Found>, bytes: &[u8]) -> Result<()>;
}

/// The folder of Home Vault with one of the services.
pub struct Drive {
    service: Service,
    /// Stays the same until the person takes the permission back, but the
    /// service may hand out a new one now and then.
    refresh: String,
    access: Option<(String, Instant)>,
}

impl Drive {
    pub fn new(service: Service, refresh: String) -> Self {
        Self {
            service,
            refresh,
            access: None,
        }
    }

    pub fn refresh(&self) -> &str {
        &self.refresh
    }

    fn access(&mut self) -> Result<String> {
        if let Some((token, until)) = &self.access {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let tokens = oauth::refresh(&self.service, &self.refresh)?;
        if let Some(new) = tokens.refresh_token {
            self.refresh = new;
        }
        // Before it runs out, so that it lasts for the whole request.
        let lasts = Duration::from_secs(tokens.expires_in.saturating_sub(60));
        self.access = Some((tokens.access_token.clone(), Instant::now() + lasts));
        Ok(tokens.access_token)
    }

    fn call(&mut self, method: &str, url: &str, kind: &str, body: &[u8]) -> Result<Response<Body>> {
        let token = self.access()?;
        let request = Request::builder()
            .method(method)
            .uri(url)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", kind)
            .body(body)
            .map_err(|_| Error::Answer)?;
        send(request)
    }

    fn ask<T: DeserializeOwned>(&mut self, method: &str, url: &str, body: &[u8]) -> Result<T> {
        let mut answer = self.call(method, url, "application/json", body)?;
        read_json(&mut answer)
    }

    fn list_google(&mut self) -> Result<Vec<Found>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            #[serde(default)]
            files: Vec<File>,
            next_page_token: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct File {
            id: String,
            name: String,
            #[serde(default)]
            md5_checksum: String,
        }
        let mut found = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut url = parse(&format!("{}/files", self.service.files))?;
            url.query_pairs_mut()
                .append_pair("spaces", "appDataFolder")
                .append_pair("pageSize", "1000")
                .append_pair("fields", "nextPageToken,files(id,name,md5Checksum)");
            if let Some(next) = &next {
                url.query_pairs_mut().append_pair("pageToken", next);
            }
            let page: Page = self.ask("GET", url.as_str(), b"")?;
            found.extend(page.files.into_iter().map(|one| Found {
                id: one.id,
                name: one.name,
                tag: one.md5_checksum,
            }));
            next = page.next_page_token;
            if next.is_none() {
                return Ok(found);
            }
        }
    }

    fn list_onedrive(&mut self) -> Result<Vec<Found>> {
        #[derive(Deserialize)]
        struct Page {
            value: Vec<File>,
            #[serde(rename = "@odata.nextLink")]
            next: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct File {
            id: String,
            name: String,
            // Not the eTag, which also changes with the name and the like.
            #[serde(default)]
            c_tag: String,
        }
        let mut found = Vec::new();
        let first = "special/approot/children?$select=id,name,cTag";
        let mut url = format!("{}/{first}", self.service.files);
        loop {
            // The token must not go to a place that the answer made up.
            if parse(&url)?.origin() != parse(&self.service.files)?.origin() {
                return Err(Error::Answer);
            }
            let page: Page = self.ask("GET", &url, b"")?;
            found.extend(page.value.into_iter().map(|one| Found {
                id: one.id,
                name: one.name,
                tag: one.c_tag,
            }));
            match page.next {
                Some(next) => url = next,
                None => return Ok(found),
            }
        }
    }
}

impl Cloud for Drive {
    fn list(&mut self) -> Result<Vec<Found>> {
        match self.service.provider {
            Provider::Google => self.list_google(),
            Provider::OneDrive => self.list_onedrive(),
        }
    }

    fn get(&mut self, file: &Found) -> Result<Vec<u8>> {
        let files = &self.service.files;
        let url = match self.service.provider {
            Provider::Google => format!("{files}/files/{}?alt=media", file.id),
            Provider::OneDrive => format!("{files}/items/{}/content", file.id),
        };
        let mut answer = self.call("GET", &url, "application/json", b"")?;
        // OneDrive sends people to an address that works without the token,
        // and the token must not go there.
        if answer.status().is_redirection() {
            let to = answer.headers().get("location");
            let to = to.and_then(|to| to.to_str().ok()).ok_or(Error::Answer)?;
            let from = parse(&url)?;
            let to = from.join(to).map_err(|_| Error::Answer)?;
            if to.scheme() != from.scheme() {
                return Err(Error::Answer);
            }
            let request = Request::get(to.as_str()).body(b"".as_slice());
            answer = send(request.map_err(|_| Error::Answer)?)?;
        }
        let body = answer.body_mut().with_config().limit(MAX_FILE);
        body.read_to_vec().map_err(network)
    }

    fn put(&mut self, name: &str, old: Option<&Found>, bytes: &[u8]) -> Result<()> {
        const KIND: &str = "application/octet-stream";
        match self.service.provider {
            Provider::Google => {
                #[derive(Deserialize)]
                struct Made {
                    id: String,
                }
                let id = match old {
                    Some(old) => old.id.clone(),
                    None => {
                        let about = json!({ "name": name, "parents": ["appDataFolder"] });
                        let url = format!("{}/files?fields=id", self.service.files);
                        let made: Made = self.ask("POST", &url, about.to_string().as_bytes())?;
                        made.id
                    }
                };
                let url = format!("{}/files/{id}?uploadType=media", self.service.upload);
                self.call("PATCH", &url, KIND, bytes)?;
            }
            Provider::OneDrive => {
                let files = &self.service.files;
                let url = format!("{files}/special/approot:/{name}:/content");
                self.call("PUT", &url, KIND, bytes)?;
            }
        }
        Ok(())
    }
}

fn parse(url: &str) -> Result<Url> {
    Url::parse(url).map_err(|_| Error::Answer)
}

pub(crate) fn network(error: ureq::Error) -> Error {
    Error::Network(error.to_string())
}

pub(crate) fn send(request: Request<&[u8]>) -> Result<Response<Body>> {
    let mut answer = vault_client::connections().run(request).map_err(network)?;
    let status = answer.status().as_u16();
    match status {
        200..=399 => Ok(answer),
        // The person took the permission back, or it ran out.
        401 => Err(Error::SignedOut),
        507 => Err(Error::Full),
        _ => {
            let body = answer.body_mut().read_to_string().unwrap_or_default();
            if body.contains("invalid_grant") {
                return Err(Error::SignedOut);
            }
            if body.contains("storageQuotaExceeded") {
                return Err(Error::Full);
            }
            Err(Error::Refused(status))
        }
    }
}

pub(crate) fn read_json<T: DeserializeOwned>(answer: &mut Response<Body>) -> Result<T> {
    let body = answer.body_mut().read_to_vec().map_err(network)?;
    serde_json::from_slice(&body).map_err(|_| Error::Answer)
}
