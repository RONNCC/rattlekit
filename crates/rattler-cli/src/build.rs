//! Production build command.

use std::path::Path;
use std::process::Command;

use crate::dev::exit_like;
use crate::info::{load_config, require_tool, run_hook};

const RUST_INSTALL: &str = "https://rustup.rs";
const RATTLE_INSTALL: &str =
    "https://github.com/anthropics/rattle/blob/main/rattle/README.md#building-from-source";

/// Build the app for release.
pub fn run() -> Result<(), String> {
    let (config_path, config) = load_config()?;
    let host = config_path.parent().unwrap_or(Path::new(".")).join("host");

    require_tool(
        "Rust toolchain",
        "cargo",
        "to build the host runtime and the app",
        RUST_INSTALL,
    )?;
    require_tool(
        "Rattle toolchain",
        "rattle",
        "to build the app backend (backend/src/main.rt)",
        RATTLE_INSTALL,
    )?;

    run_hook(&config.build.before_build_command, "beforeBuildCommand")?;

    let status = Command::new("cargo")
        .args(["build", "--release", "--features", "custom-protocol"])
        .current_dir(&host)
        .env("RATTLER_CONFIG", &config_path)
        .status()
        .map_err(|e| format!("failed to run `cargo build` in `{}`: {e}", host.display()))?;
    exit_like(status, "cargo build --release")
}
