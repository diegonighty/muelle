//! Commands the interface can call.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands every argument over by value"
)]

pub mod agent;
pub mod app;
pub mod drag;
pub mod editing;
pub mod files;
pub mod profiles;
pub mod sessions;
pub mod transfers;
