//! Tauri-like desktop app framework for Rattle.

pub mod abi;
pub mod acl;
pub mod app;
pub mod assets;
pub mod builder;
pub mod error;
pub mod event;
pub mod ipc;
pub mod manager;

#[cfg(feature = "wry")]
pub use app::AppHandle;
pub use app::{manager, App, Context};
pub use builder::Builder;
pub use error::Error;
pub use ipc::{Invoke, InvokeError, InvokeResponse};
pub use manager::Manager;
pub use rattlekit_macros::{command, generate_context, generate_handler};
/// The serde and serde_json the macros expand to, so a command crate needs
/// no direct dependency on them (`::rattlekit::serde_json::json!` works).
pub use serde;
pub use serde_json;

/// Result alias for fallible RattleKit operations.
pub type Result<T, E = Error> = std::result::Result<T, E>;
