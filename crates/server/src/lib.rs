//! The self-hosted server. It stores what clients encrypted, tells devices what
//! changed, and decides who may fetch what. It never holds a key that opens an
//! item.

mod asks;
pub mod error;
pub mod http;
pub mod limit;
pub mod local;
pub mod mail;
mod push;
mod second;
pub mod store;
pub mod web;

pub use error::{Error, Result};
