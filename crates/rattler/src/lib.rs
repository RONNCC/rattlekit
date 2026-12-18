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

pub use app::{App, Context};
pub use builder::Builder;
pub use error::Error;
pub use manager::Manager;
