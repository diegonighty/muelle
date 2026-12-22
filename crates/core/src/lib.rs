//! SSH, SFTP and transfer engine behind Muelle.
//!
//! This crate knows nothing about the user interface. It exposes sessions
//! ([`session`]), file systems ([`local`] and [`remote`]) and a resumable
//! transfer queue ([`transfer`]), and leaves presentation to its callers.

pub mod entry;
pub mod error;
pub mod exec;
pub mod export;
pub mod fingerprint;
pub mod hosts;
pub mod local;
pub mod paths;
pub mod profile;
pub mod remote;
pub mod risk;
pub mod secret;
pub mod session;
pub mod settings;
pub mod ssh;
mod storage;
pub mod terminal;
pub mod transfer;

pub use error::{Error, Result};
