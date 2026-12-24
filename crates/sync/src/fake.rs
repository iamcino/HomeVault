//! Answers like Google and Microsoft. For the tests here and those of the app.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpStream,
    sync::{Arc, Mutex},
};

use axum::{
    body::Bytes,
    extract::{Request, State as Shared},
    http::{Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json, Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::{form_urlencoded, Url};

use super::{Provider, Service};

/// What the fake service holds: files by id, with their names.
type Held = Arc<Mutex<BTreeMap<String, (String, Vec<u8>)>>>;

/// Answers like Google and Microsoft, as far as we use them.
async fn service(Shared(held): Shared<Held>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body: Bytes = axum::body::to_bytes(body, 1 << 24).await.unwrap();
    let path = parts.uri.path().to_owned();
    let query = parts.uri.query().unwrap_or_default().to_owned();
    if path == "/token" {
        let form: BTreeMap<_, _> = form_urlencoded::parse(&body).into_owned().collect();
        assert_eq!(form["client_id"], "me");
        return match form["grant_type"].as_str() {
            "authorization_code" => {
                let challenge = Sha256::digest(form["code_verifier"].as_bytes());
                assert_eq!(form["code"], data_encoding::HEXLOWER.encode(&challenge));
                let scope = "https://www.googleapis.com/auth/drive.appdata";
                Json(json!({ "access_token": "first", "expires_in": 3600, "scope": scope, "refresh_token": "lasting" })).into_response()
            }
            _ if form["refresh_token"] == "lasting" => {
                Json(json!({ "access_token": "good", "expires_in": 3600 })).into_response()
            }
            _ => (StatusCode::BAD_REQUEST, r#"{"error":"invalid_grant"}"#).into_response(),
        };
    }
    let token = parts.headers.get("authorization");
    if path == "/elsewhere" {
        assert!(token.is_none(), "the token went elsewhere");
        return held.lock().unwrap()[&query].1.clone().into_response();
    }
    if token.is_none_or(|token| token != "Bearer good") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut held = held.lock().unwrap();
    let tag = |bytes: &[u8]| data_encoding::HEXLOWER.encode(&Sha256::digest(bytes));
    let last = path.rsplit('/').next().unwrap_or_default().to_owned();
    if let Some(rest) = path.strip_prefix("/one/special/approot:/") {
        assert_eq!(parts.method, Method::PUT);
        let name = rest.strip_suffix(":/content").unwrap().to_owned();
        held.insert(format!("id-{name}"), (name, body.into()));
        return StatusCode::CREATED.into_response();
    }
    if path == "/one/special/approot/children" {
        // One on each page.
        let skip: usize = query
            .rsplit_once("skip=")
            .map_or(0, |(_, n)| n.parse().unwrap());
        let host = parts.headers["host"].to_str().unwrap();
        let files = held.iter().skip(skip).take(1);
        let files: Vec<_> = files
            .map(|(id, (name, bytes))| json!({ "id": id, "name": name, "cTag": tag(bytes) }))
            .collect();
        let mut page = json!({ "value": files });
        if skip + 1 < held.len() {
            let next = format!("http://{host}{path}?skip={}", skip + 1);
            page["@odata.nextLink"] = json!(next);
        }
        return Json(page).into_response();
    }
    if let Some(id) = path.strip_prefix("/one/items/") {
        let id = id.strip_suffix("/content").unwrap();
        return Redirect::temporary(&format!("/elsewhere?{id}")).into_response();
    }
    if path == "/drive/files" && parts.method == Method::POST {
        let about: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(about["parents"], json!(["appDataFolder"]));
        let id = format!("g{}", held.len());
        let name = about["name"].as_str().unwrap().to_owned();
        held.insert(id.clone(), (name, Vec::new()));
        return Json(json!({ "id": id })).into_response();
    }
    if path == "/drive/files" {
        assert!(query.contains("spaces=appDataFolder"));
        let files = held.iter();
        let files: Vec<_> = files
            .map(|(id, (name, bytes))| json!({ "id": id, "name": name, "md5Checksum": tag(bytes) }))
            .collect();
        return Json(json!({ "files": files })).into_response();
    }
    if path.starts_with("/upload/files/") {
        assert_eq!(
            (parts.method, query.as_str()),
            (Method::PATCH, "uploadType=media")
        );
        held.get_mut(&last).unwrap().1 = body.into();
        return Json(json!({ "id": last })).into_response();
    }
    if path.starts_with("/drive/files/") {
        assert_eq!(query, "alt=media");
        return held[&last].1.clone().into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

pub fn start(provider: Provider) -> (Service, tokio::runtime::Runtime) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(service).with_state(Held::default());
    runtime.spawn(async move { axum::serve(listener, app).await });
    let files = match provider {
        Provider::Google => "drive",
        Provider::OneDrive => "one",
    };
    let service = Service {
        provider,
        client: "me".into(),
        secret: None,
        sign_in: format!("{at}/sign-in"),
        token: format!("{at}/token"),
        files: format!("{at}/{files}"),
        upload: format!("{at}/upload"),
    };
    (service, runtime)
}

pub fn visit(address: &str, path: &str) -> String {
    let mut stream = TcpStream::connect(address.strip_prefix("http://").unwrap()).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\nhost: x\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// What the browser does once the person agreed on the page.
pub fn agree(page: &str) -> String {
    let page = Url::parse(page).unwrap();
    let asked: BTreeMap<_, _> = page.query_pairs().into_owned().collect();
    // The fake service takes the challenge itself as the code.
    let challenge = data_encoding::BASE64URL_NOPAD.decode(asked["code_challenge"].as_bytes());
    let code = data_encoding::HEXLOWER.encode(&challenge.unwrap());
    let path = format!("/?state={}&code={code}", asked["state"]);
    visit(asked["redirect_uri"].trim_end_matches('/'), &path)
}
