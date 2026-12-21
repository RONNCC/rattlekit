//! Development server command.

use std::path::Path;
use std::process::Command;

use rattlekit_config::Config;

use crate::info::{frontend_dir, load_config, require_tool, spawn_hook};

const RUST_INSTALL: &str = "https://rustup.rs";
const RATTLE_INSTALL: &str =
    "https://github.com/anthropics/rattle/blob/main/rattle/README.md#building-from-source";

/// A CLI failure: the message to print and the code to exit with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Process exit code to propagate.
    pub code: i32,
    /// Message printed after `error:`.
    pub message: String,
}

impl Error {
    /// Plain failure: exit 1 with `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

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
pub fn ensure_backend(project: &Path) -> Result<(), Error> {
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
            // The backend is not linked into the host in 0.0.1, so a missing
            // Rattle toolchain is a warning: a Rust-only app still runs.
            if which::which("rattle").is_err() {
                eprintln!(
                    "rattlekit: warning: backend/src/main.rt found but `rattle` is not on PATH; skipping the backend build (install: {RATTLE_INSTALL})"
                );
                return Ok(());
            }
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
            exit_like(status, "rattle build")?;
            // The backend is built, not linked: say so instead of letting a
            // successful build look like a running backend.
            eprintln!(
                "rattlekit: warning: the Rattle backend was built, but it is NOT linked into the host: the C ABI is experimental and not wired in RattleKit 0.0.1, so backend commands do not run"
            );
            Ok(())
        }
    }
}

/// Build and run the app in debug mode.
pub fn run(dev_url: Option<String>) -> Result<(), Error> {
    let (config_path, config) = load_config()?;
    let project = config_path.parent().unwrap_or(Path::new(".")).to_path_buf();

    require_tool(
        "Rust toolchain",
        "cargo",
        "to build the host runtime and the app",
        RUST_INSTALL,
    )?;
    ensure_backend(&project)?;

    // A dev server hook (e.g. `vite`) never returns on its own: spawn it and
    // stop it once the app exits, on error paths too.
    let hook = spawn_hook(&config.build.before_dev_command, "beforeDevCommand")?;
    let result = run_app(&config_path, &config, dev_url);
    if let Some(mut hook) = hook {
        let _ = hook.kill();
        let _ = hook.wait();
    }
    result
}

/// Run the host app; the caller owns the dev hook's lifetime.
fn run_app(config_path: &Path, config: &Config, dev_url: Option<String>) -> Result<(), Error> {
    let host = config_path.parent().unwrap_or(Path::new(".")).join("host");

    // An empty dev url is unset: the runtime falls back to the embedded
    // assets, so the frontend check below still applies.
    let url = dev_url
        .filter(|url| !url.is_empty())
        .or_else(|| config.build.dev_url.clone().filter(|url| !url.is_empty()));
    if url.is_none() {
        let frontend = frontend_dir(config_path, config).ok_or_else(|| {
            "`build.frontendDist` is not set in rattlekit.json\n  set it to your frontend directory, or pass --dev-url".to_string()
        })?;
        if !frontend.is_dir() {
            return Err(format!(
                "frontend assets not found at `{}`\n  set `build.frontendDist` in rattlekit.json, or build your frontend first",
                frontend.display()
            )
            .into());
        }
    }

    let mut cmd = Command::new("cargo");
    cmd.arg("run")
        .current_dir(&host)
        .env("RATTLEKIT_CONFIG", config_path);
    if let Some(url) = &url {
        cmd.env("RATTLEKIT_DEV_URL", url);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run `cargo run` in `{}`: {e}", host.display()))?;
    exit_like(status, "cargo run")
}

/// Propagate a child's exit code; a signal death maps to 128+signal on unix.
pub fn exit_like(status: std::process::ExitStatus, what: &str) -> Result<(), Error> {
    if status.success() {
        return Ok(());
    }
    let (code, how) = match status.code() {
        Some(code) => (code, code.to_string()),
        None => (signal_code(status), "a signal".to_string()),
    };
    Err(Error {
        code,
        message: format!("{what} exited with {how}"),
    })
}

/// Shell convention for a child killed by a signal: 128 + signal number.
fn signal_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        128 + status.signal().unwrap_or(1)
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        1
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

    #[cfg(unix)]
    #[test]
    fn exit_like_carries_the_child_code() {
        use std::os::unix::process::ExitStatusExt;

        assert!(exit_like(std::process::ExitStatus::from_raw(0), "cmd").is_ok());

        let error = exit_like(std::process::ExitStatus::from_raw(3 << 8), "cmd").unwrap_err();
        assert_eq!(error.code, 3);
        assert_eq!(error.message, "cmd exited with 3");

        // 15 = SIGTERM: a shell reports the death as 128 + 15.
        let error = exit_like(std::process::ExitStatus::from_raw(15), "cmd").unwrap_err();
        assert_eq!(error.code, 128 + 15);
        assert_eq!(error.message, "cmd exited with a signal");
    }
}
