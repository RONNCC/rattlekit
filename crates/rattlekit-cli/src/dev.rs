//! Development server command.

use std::path::Path;
use std::process::Command;

use crate::info::{frontend_dir, load_config, require_tool, run_hook};

const RUST_INSTALL: &str = "https://rustup.rs";
const RATTLE_INSTALL: &str =
    "https://github.com/anthropics/rattle/blob/main/rattle/README.md#building-from-source";

/// What `rattlekit dev` must do about the Rattle backend before `cargo run`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    /// No `backend/src/main.rt`: nothing to build.
    None,
    /// A backend exists, but this platform cannot link it: skip it.
    Unsupported,
    /// A backend exists on a platform that links it: build it.
    Build,
}

/// Decide from whether the backend source exists and the target OS.
fn backend_plan(has_backend: bool, os: &str) -> Backend {
    match (has_backend, os) {
        (false, _) => Backend::None,
        (true, "linux") => Backend::Build,
        (true, _) => Backend::Unsupported,
    }
}

/// Build the app backend when one exists and this platform can link it.
pub fn ensure_backend(project: &Path) -> Result<(), String> {
    let backend = project.join("backend");
    match backend_plan(backend.join("src/main.rt").is_file(), std::env::consts::OS) {
        Backend::None => Ok(()),
        Backend::Unsupported => {
            eprintln!(
                "rattlekit: backend/src/main.rt found but the Rattle backend links on Linux only; skipping the rattle toolchain check"
            );
            Ok(())
        }
        Backend::Build => {
            require_tool(
                "Rattle toolchain",
                "rattle",
                "to build the app backend (backend/src/main.rt)",
                RATTLE_INSTALL,
            )?;
            // The host build script does not invoke rattle, so rebuild here to
            // avoid running a stale backend.
            let status = Command::new("rattle")
                .arg("build")
                .current_dir(&backend)
                .status()
                .map_err(|e| {
                    format!(
                        "failed to run `rattle build` in `{}`: {e}",
                        backend.display()
                    )
                })?;
            exit_like(status, "rattle build")
        }
    }
}

/// Build and run the app in debug mode.
pub fn run(dev_url: Option<String>) -> Result<(), String> {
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

    run_hook(&config.build.before_dev_command, "beforeDevCommand")?;

    // An empty dev url is unset: the runtime falls back to the embedded
    // assets, so the frontend check below still applies.
    let url = dev_url
        .filter(|url| !url.is_empty())
        .or_else(|| config.build.dev_url.clone().filter(|url| !url.is_empty()));
    if url.is_none() {
        let frontend = frontend_dir(&config_path, &config).ok_or_else(|| {
            "`build.frontendDist` is not set in rattlekit.json\n  set it to your frontend directory, or pass --dev-url".to_string()
        })?;
        if !frontend.is_dir() {
            return Err(format!(
                "frontend assets not found at `{}`\n  set `build.frontendDist` in rattlekit.json, or build your frontend first",
                frontend.display()
            ));
        }
    }

    let mut cmd = Command::new("cargo");
    cmd.arg("run")
        .current_dir(&host)
        .env("RATTLEKIT_CONFIG", &config_path);
    if let Some(url) = &url {
        cmd.env("RATTLEKIT_DEV_URL", url);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_plan_depends_on_backend_and_platform() {
        assert_eq!(backend_plan(false, "linux"), Backend::None);
        assert_eq!(backend_plan(false, "macos"), Backend::None);
        assert_eq!(backend_plan(true, "linux"), Backend::Build);
        assert_eq!(backend_plan(true, "macos"), Backend::Unsupported);
    }
}
