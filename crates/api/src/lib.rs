//! What clients and the server say to each other, as JSON over HTTPS.
//!
//! Everything named `sealed`, `key`, `content`, `vault_key` or `identity` was
//! encrypted by a client. The server stores it and cannot open it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use vault_core::{keys::KdfSettings, share::PublicKey};

/// Bytes, written as Base64.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Blob(pub Vec<u8>);

impl std::fmt::Debug for Blob {
    /// Only the length: a login key must not end up in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

impl Serialize for Blob {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&data_encoding::BASE64.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(from)?;
        data_encoding::BASE64
            .decode(text.as_bytes())
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Register {
    pub invite: String,
    /// Chosen by the client, because the keys below are bound to it.
    pub account: Uuid,
    pub name: String,
    pub device_name: String,
    pub password: Password,
    pub recovery: Recovery,
    pub public_key: PublicKey,
    pub identity: Blob,
}

/// What proves the master password, and the vault key sealed with it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Password {
    pub kdf: KdfSettings,
    pub login_key: Blob,
    pub vault_key: Blob,
}

/// What proves the recovery code, and the vault key sealed with that code.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    pub proof: Blob,
    pub vault_key: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangeRecovery {
    pub login_key: Blob,
    pub new: Recovery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginStart {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Login {
    pub name: String,
    pub login_key: Blob,
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoggedIn {
    pub account: Uuid,
    pub token: String,
    pub vault_key: Blob,
    pub identity: Blob,
}

/// What a right password gives. With a second step, that comes first.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LoginAnswer {
    Done(LoggedIn),
    More(SecondStep),
}

/// A login that waits for one of these.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SecondStep {
    pub ticket: String,
    /// What a passkey has to sign.
    pub challenge: String,
    pub totp: bool,
    /// Some backup codes are left.
    pub backup: bool,
    /// A hint at the address where a code can go.
    pub mail: Option<String>,
    pub passkeys: Vec<PasskeyId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasskeyId {
    pub id: String,
    /// The domain it was made for.
    pub rp_id: String,
}

/// Asks for a mail with a code for this login.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginMail {
    pub ticket: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinishLogin {
    pub ticket: String,
    pub proof: Proof,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "way", rename_all = "snake_case")]
pub enum Proof {
    Totp { code: String },
    Backup { code: String },
    Mail { code: String },
    Passkey(Assertion),
}

/// What a passkey signed. All of it is Base64url, as in the JSON of WebAuthn.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Assertion {
    pub id: String,
    pub client_data: String,
    pub authenticator_data: String,
    pub signature: String,
}

/// Asks for something that a passkey can sign to log in by itself, without the
/// name and the password.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasskeyStart {
    pub challenge: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasskeyLogin {
    pub challenge: String,
    pub signed: Assertion,
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PasskeyLoggedIn {
    pub name: String,
    pub kdf: KdfSettings,
    /// The vault key, sealed with the secret of this passkey.
    pub vault_key: Blob,
    pub done: LoggedIn,
}

/// What an account asks for besides the password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecondSettings {
    pub totp: bool,
    pub mail: bool,
    pub passkeys: Vec<PasskeyInfo>,
    pub backup_left: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyInfo {
    pub id: String,
    pub name: String,
    pub created: i64,
    /// The vault key, sealed with the secret of this passkey. Without it, the
    /// passkey only comes after the password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_key: Option<Blob>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangeSecond {
    pub login_key: Blob,
    pub change: Change,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Change {
    /// With a code from it, to show that the other app has it too.
    SetTotp {
        secret: String,
        code: String,
    },
    RemoveTotp,
    SetMail {
        on: bool,
    },
    AddPasskey(NewPasskey),
    RemovePasskey {
        id: String,
    },
    /// The old ones stop working.
    NewBackupCodes,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewPasskey {
    pub id: String,
    pub name: String,
    pub rp_id: String,
    /// The public half in SPKI form, as Base64url.
    pub key: String,
    /// See [`PasskeyInfo::vault_key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_key: Option<Blob>,
}

/// Empty when the ones from before still work.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BackupCodes {
    pub codes: Vec<String>,
}

/// Also logs every other device out.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangePassword {
    pub old_login_key: Blob,
    pub new: Password,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Token {
    pub token: String,
}

/// Asks for a mail with a reset code.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResetStart {
    pub name_or_email: String,
}

/// Resetting takes both the code from the mail and the recovery code.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResetOpen {
    pub mail_code: String,
    pub recovery_proof: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResetVault {
    pub account: Uuid,
    pub name: String,
    /// The vault key, sealed with the recovery code.
    pub vault_key: Blob,
}

/// Also logs every device out. The used recovery code is replaced.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResetFinish {
    pub open: ResetOpen,
    pub password: Password,
    pub recovery: Recovery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Email {
    pub email: String,
}

/// The address of the account, and whether the server can send mail at all.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailSettings {
    pub on: bool,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MailCode {
    pub mail_code: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewInvite {
    /// Where to send the code. The new account then has this address.
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Invite {
    pub code: String,
    pub expires: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub created: i64,
    pub last_seen: i64,
    /// The device that asks.
    pub current: bool,
}

/// An agent has no master password and cannot sign up by itself. The owner's
/// client makes its keys, and leaves a sealed copy here so the owner can open
/// the agent's vault and set the agent up again.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewAgent {
    pub account: Uuid,
    pub name: String,
    pub public_key: PublicKey,
    /// The agent's vault key and identity, sealed with the owner's vault key.
    pub owner_copy: Blob,
    pub setup: AgentSetup,
}

/// Lets one machine fetch the agent's keys, once. The owner carries the setup
/// code over; the server only learns the proof of it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentSetup {
    pub proof: Blob,
    /// The agent's vault key and identity, sealed with the setup code.
    pub keys: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentRedeem {
    pub proof: Blob,
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentReady {
    pub account: Uuid,
    pub owner: Uuid,
    pub token: String,
    pub keys: Blob,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub account: Uuid,
    pub name: String,
    pub public_key: PublicKey,
    /// Set for an agent.
    pub owner: Option<Uuid>,
    /// Only shown to the agent's owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_copy: Option<Blob>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredItem {
    pub id: Uuid,
    /// Part of what the content is authenticated with. Goes up by one per edit.
    pub revision: u64,
    pub key: Blob,
    pub content: Blob,
    /// A deleted item stays as an empty marker, so other devices learn of it.
    pub deleted: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Changes {
    pub items: Vec<StoredItem>,
    /// Pass this as `after` next time.
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PutItem {
    /// The revision this edit started from, 0 for a new item. The content must
    /// be sealed for `base + 1`.
    pub base: u64,
    pub key: Blob,
    pub content: Blob,
    /// Give this when the item key is new: the key sealed again for everyone
    /// who keeps access. Members left out lose it in the same step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares: Option<Vec<ShareKey>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShareKey {
    pub to: Uuid,
    pub sealed: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Saved {
    pub revision: u64,
}

/// How an agent may use an item. The agent's machine enforces this, not the
/// server, which cannot see what an item is used for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    Auto,
    /// The owner approves first.
    #[default]
    Ask,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewShare {
    pub item: Uuid,
    pub to: Uuid,
    pub sealed: Blob,
    #[serde(default)]
    pub usage: Use,
    /// The agent's own browser may be given the password, to log in.
    #[serde(default)]
    pub browser: bool,
    /// Unix time in seconds. Without it the share lasts until taken back.
    #[serde(default)]
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedItem {
    pub from: Uuid,
    pub item: Uuid,
    pub revision: u64,
    pub sealed: Blob,
    pub content: Blob,
    pub usage: Use,
    /// The agent's own browser may be given the password, to log in.
    #[serde(default)]
    pub browser: bool,
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SharedItems {
    /// Everything shared with this member now, or nothing at all when it is
    /// the same as at `after`.
    pub items: Option<Vec<SharedItem>>,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GivenShare {
    pub item: Uuid,
    pub to: Uuid,
    pub usage: Use,
    /// The agent's own browser may be given the password, to log in.
    #[serde(default)]
    pub browser: bool,
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub at: i64,
    pub account: Uuid,
    pub action: String,
    pub subject: Option<Uuid>,
}

/// A question of an agent that waits for its owner. It lies here so that the
/// owner can answer from wherever they are, and goes away with the answer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewAsk {
    pub id: Uuid,
    /// How long the agent waits, in seconds.
    pub wait: u64,
    /// Sealed for the owner's own devices.
    pub sealed: Blob,
    /// The same question in few words, sealed for each phone.
    pub phones: Vec<ForPhone>,
}

/// Something for one phone, or the key that an agent shares with that phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForPhone {
    pub phone: Uuid,
    pub sealed: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenAsk {
    pub id: Uuid,
    pub agent: Uuid,
    pub sealed: Blob,
    pub expires: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAnswer {
    /// The phone that sealed it. Without one, the owner did.
    pub phone: Option<Uuid>,
    pub sealed: Blob,
}

/// A phone that may answer agents. It has no part of the vault.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewPhone {
    pub id: Uuid,
    pub proof: Blob,
    /// The phone's code, sealed with the owner's vault key. Agents that come
    /// later get their key from it.
    pub owner_copy: Blob,
    pub agents: Vec<PhoneAgent>,
}

/// What an agent needs to understand a phone, sealed for that agent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhoneAgent {
    pub agent: Uuid,
    pub sealed: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Phone {
    pub id: Uuid,
    /// Empty until the phone was paired.
    pub name: String,
    pub created: i64,
    pub last_seen: Option<i64>,
    pub owner_copy: Blob,
    /// The agents that have a key for it.
    pub agents: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairPhone {
    pub proof: Blob,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneState {
    /// What a browser needs to be woken by this server and by no other.
    pub push_key: String,
    /// The phone is woken when an agent asks.
    pub push: bool,
}

/// Where to wake the phone, or nothing to leave it alone.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Push {
    pub endpoint: Option<String>,
}
