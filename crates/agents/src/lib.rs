//! What `hv` and the app share: the agents of this computer, what they may use
//! here, and how the owner answers them. Nothing in it reads a command line or
//! draws a window.

pub mod approve;
pub mod broker;
pub mod connect;
pub mod gateway;
pub mod here;
pub mod home;
mod jobs;
pub mod mask;
pub mod parcels;
pub mod reference;
pub mod tailnet;
pub mod text;
pub mod wire;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// The variable that holds an agent's ticket.
pub const TICKET: &str = "HV_AGENT";

pub fn device_name(program: &str) -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .unwrap_or_default();
    match name.trim() {
        "" => program.into(),
        name => format!("{program} on {name}"),
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
