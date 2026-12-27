//! The part of Home Vault that every client shares: turning a master password
//! into keys, encrypting and sharing items, generating passwords and one-time codes.
//!
//! Nothing here does I/O. The server never needs the keys this crate produces,
//! apart from [`keys::LoginKey`], which proves the password without revealing it.

pub mod code;
pub mod ctap;
pub mod error;
pub mod generator;
pub mod item;
pub mod keys;
pub mod leaks;
pub mod link;
mod merge;
pub mod own;
pub mod passkey;
pub mod phone;
pub mod recovery;
pub mod seal;
pub mod share;
pub mod strength;
pub mod totp;

pub use error::{Error, Result};
