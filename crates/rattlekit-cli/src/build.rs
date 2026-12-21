//! Production build command.

use std::path::Path;
use std::process::Command;

use crate::dev::{ensure_backend, exit_like, Error};
use crate::info::{load_config, require_frontend, require_tool, run_hook};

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

    // A release build embeds `frontendDist`: without it the app serves 404s.
    require_frontend(&config_path, &config)?;
    // Only `dev` reads `devUrl`: say so instead of silently ignoring it.
    if config
        .build
        .dev_url
        .as_deref()
        .is_some_and(|url| !url.is_empty())
    {
        eprintln!(
            "rattlekit: warning: `build.devUrl` is ignored by `rattlekit build`: it is only used by `rattlekit dev` (the release app embeds `build.frontendDist`)"
        );
    }

    run_hook(&config.build.before_build_command, "beforeBuildCommand")?;

    let status = Command::new("cargo")
        .args(["build", "--release"])
        .current_dir(&host)
        .env("RATTLEKIT_CONFIG", &config_path)
        .status()
        .map_err(|e| format!("failed to run `cargo build` in `{}`: {e}", host.display()))?;
    exit_like(status, "cargo build --release")?;

    println!(
        "built {}",
        host.join("target")
            .join("release")
            .join(format!(
                "{}-host{}",
                config.product_name,
                std::env::consts::EXE_SUFFIX
            ))
            .display()
    );
    Ok(())
}
