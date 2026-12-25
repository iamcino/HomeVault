//! Wakes a phone through the service of its browser's maker, as RFC 8030 and
//! RFC 8292 say. The message is empty: the phone then asks this server itself,
//! so the service only learns that something happened.

use std::{
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use data_encoding::BASE64URL_NOPAD;
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde_json::json;

use crate::{Error, Result};

/// Else a phone could make this server ask any address in its network.
const HOSTS: [&str; 5] = [
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "push.apple.com",
    "notify.windows.com",
    "jmt17.google.com",
];
/// A question that nobody saw for this long has probably run out.
const KEEP_SECS: u64 = 10 * 60;
const TOKEN_SECS: u64 = 12 * 60 * 60;

pub fn new_key() -> Result<Vec<u8>> {
    EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .map(|key| key.as_ref().to_vec())
        .map_err(|_| Error::Random)
}

fn pair(key: &[u8]) -> Result<EcdsaKeyPair> {
    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key, &SystemRandom::new())
        .map_err(|_| Error::Internal("the push key cannot be read".into()))
}

pub fn public_key(key: &[u8]) -> Result<String> {
    Ok(BASE64URL_NOPAD.encode(pair(key)?.public_key().as_ref()))
}

/// The origin of a push address, which is also who the token is for.
pub fn check(endpoint: &str) -> Result<&str> {
    const WRONG: Error = Error::Invalid("this is not the address of a browser's push service");
    let rest = endpoint.strip_prefix("https://").ok_or(WRONG)?;
    let (host, _) = rest.split_once('/').ok_or(WRONG)?;
    let known = |one: &&str| {
        host.strip_suffix(*one)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    };
    let plain = |c: char| c.is_ascii_graphic();
    if endpoint.len() > 2000 || !endpoint.chars().all(plain) || !HOSTS.iter().any(known) {
        return Err(WRONG);
    }
    Ok(&endpoint[..endpoint.len() - rest.len() + host.len()])
}

fn token(key: &EcdsaKeyPair, origin: &str, now: u64) -> Result<String> {
    let about = json!({
        "aud": origin,
        "exp": now + TOKEN_SECS,
        // The services ask for a way to reach the maker. Not who runs this one.
        "sub": "https://github.com/iamcino/HomeVault",
    });
    let encode = |value: &serde_json::Value| BASE64URL_NOPAD.encode(value.to_string().as_bytes());
    let signed = format!(
        "{}.{}",
        encode(&json!({ "typ": "JWT", "alg": "ES256" })),
        encode(&about)
    );
    let signature = key
        .sign(&SystemRandom::new(), signed.as_bytes())
        .map_err(|_| Error::Random)?;
    Ok(format!(
        "{signed}.{}",
        BASE64URL_NOPAD.encode(signature.as_ref())
    ))
}

/// Waits for the service's answer. `false` when the phone is gone.
pub fn wake(key: &[u8], endpoint: &str) -> Result<bool> {
    let key = pair(key)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let token = token(&key, check(endpoint)?, now)?;
    let public = BASE64URL_NOPAD.encode(key.public_key().as_ref());
    let answer = connections()
        .post(endpoint)
        .header("authorization", format!("vapid t={token}, k={public}"))
        .header("ttl", KEEP_SECS.to_string())
        .header("urgency", "high")
        .send_empty()
        .map_err(|error| Error::Internal(format!("the push service: {error}")))?;
    match answer.status().as_u16() {
        200..=299 => Ok(true),
        404 | 410 => Ok(false),
        status => Err(Error::Internal(format!("the push service said {status}"))),
    }
}

fn connections() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // Fails only when a provider is set already, which is just as good.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .new_agent()
    })
}

#[cfg(test)]
mod tests {
    use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};

    use super::*;

    #[test]
    fn only_the_services_of_browsers_are_asked() {
        let google = "https://fcm.googleapis.com/fcm/send/abc";
        assert_eq!(check(google).unwrap(), "https://fcm.googleapis.com");
        assert!(check("https://web.push.apple.com/x").is_ok());
        assert!(check("https://updates.push.services.mozilla.com/wpush/v2/x").is_ok());
        for wrong in [
            "http://fcm.googleapis.com/x",
            "https://192.168.1.1/x",
            "https://evil-push.apple.com.example/x",
            "https://notpush.apple.com/x",
            "https://fcm.googleapis.com@10.0.0.1/x",
            "https://fcm.googleapis.com:8443/x",
            "https://fcm.googleapis.com",
        ] {
            assert!(check(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_token_is_signed_for_one_service() {
        let key = pair(&new_key().unwrap()).unwrap();
        let token = token(&key, "https://web.push.apple.com", 1000).unwrap();
        let (signed, signature) = token.rsplit_once('.').unwrap();
        let signature = BASE64URL_NOPAD.decode(signature.as_bytes()).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key.public_key().as_ref())
            .verify(signed.as_bytes(), &signature)
            .unwrap();
        let about = signed.split_once('.').unwrap().1;
        let about: serde_json::Value =
            serde_json::from_slice(&BASE64URL_NOPAD.decode(about.as_bytes()).unwrap()).unwrap();
        assert_eq!(about["aud"], "https://web.push.apple.com");
        assert_eq!(about["exp"], 1000 + TOKEN_SECS);
    }
}
