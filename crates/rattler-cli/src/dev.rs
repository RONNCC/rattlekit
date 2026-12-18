//! Development server command.

use std::path::Path;
use std::process::Command;

use crate::info::{frontend_dir, load_config, require_tool, run_hook};

const RUST_INSTALL: &str = "https://rustup.rs";
const RATTLE_INSTALL: &str =
    "https://github.com/anthropics/rattle/blob/main/rattle/README.md#building-from-source";

/// Build and run the app in debug mode.
pub fn run(dev_url: Option<String>) -> Result<(), String> {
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

    run_hook(&config.build.before_dev_command, "beforeDevCommand")?;

    let url = dev_url.or_else(|| config.build.dev_url.clone());
    if url.is_none() {
        let frontend = frontend_dir(&config_path, &config);
        if !frontend.is_dir() {
            return Err(format!(
                "frontend assets not found at `{}`\n  set `build.frontendDist` in rattler.json, or build your frontend first",
                frontend.display()
            ));
        }
    }

    let mut cmd = Command::new("cargo");
    cmd.arg("run")
        .current_dir(&host)
        .env("RATTLER_CONFIG", &config_path);
    if let Some(url) = &url {
        cmd.env("RATTLER_DEV_URL", url);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run `cargo run` in `{}`: {e}", host.display()))?;
    exit_like(status, "cargo run")
}

/// Propagate a child's exit code, or 1 when it died from a signal.
pub fn exit_like(status: std::process::ExitStatus, what: &str) -> Result<(), String> {
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{what} exited with {}",
            status.code().map_or("a signal".into(), |c| c.to_string())
        ))
    }
}
