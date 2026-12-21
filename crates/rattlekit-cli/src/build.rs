//! Production build command.

use std::path::Path;
use std::process::Command;

use crate::dev::{ensure_backend, exit_like, Error};
use crate::info::{load_config, require_tool, run_hook};

const RUST_INSTALL: &str = "https://rustup.rs";

/// Build the app for release.
pub fn run() -> Result<(), Error> {
    let (config_path, config) = load_config()?;
    let project = config_path.parent().unwrap_or(Path::new("."));
    let host = project.join("host");

    require_tool(
        "Rust toolchain",
        "cargo",
        "to build the host runtime and the app",
        RUST_INSTALL,
    )?;
    ensure_backend(project)?;

    run_hook(&config.build.before_build_command, "beforeBuildCommand")?;

    let status = Command::new("cargo")
        .args(["build", "--release"])
        .current_dir(&host)
        .env("RATTLEKIT_CONFIG", &config_path)
        .status()
        .map_err(|e| format!("failed to run `cargo build` in `{}`: {e}", host.display()))?;
    exit_like(status, "cargo build --release")
}
