//! Environment information command.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use rattlekit_config::Config;

/// Config file name, looked up by walking up from the working directory.
pub const CONFIG_FILE: &str = "rattlekit.json";

/// Walk up from `start` to the filesystem root looking for `rattlekit.json`.
pub fn find_config(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(CONFIG_FILE))
        .find(|candidate| candidate.is_file())
}

/// Load the config, or fail with the standard "no config" message.
pub fn load_config() -> Result<(PathBuf, Config), String> {
    let cwd = std::env::current_dir()
        .map_err(|e| format!("could not read the current directory: {e}"))?;
    let path = find_config(&cwd).ok_or_else(|| {
        format!(
            "no `{CONFIG_FILE}` found in {} or any parent directory\n  run `rattlekit init` to create a project",
            cwd.display()
        )
    })?;
    let config = Config::from_path(&path).map_err(|e| e.to_string())?;
    Ok((path, config))
}

/// `<tool> --version` output, or `None` when the tool is not on PATH.
pub fn tool_version(tool: &str, flag: &str) -> Option<String> {
    let output = Command::new(tool).arg(flag).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let text = text.trim();
    Some(if text.is_empty() {
        "installed".to_string()
    } else {
        text.lines().next().unwrap_or(text).to_string()
    })
}

/// Require `exe` on PATH or fail with the CLI's standard toolchain error.
pub fn require_tool(what: &str, exe: &str, needed: &str, install: &str) -> Result<(), String> {
    if which::which(exe).is_ok() {
        return Ok(());
    }
    Err(format!(
        "{what} not found: `{exe}` is not on PATH\n  needed {needed}\n  install: {install}\n  run `rattlekit doctor` to check every tool"
    ))
}

/// A `Command` that runs `script` through the platform shell.
fn shell(script: &str) -> Command {
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C");
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.arg("-c");
        cmd
    };
    cmd.arg(script);
    cmd
}

/// Run a configured hook command through the shell, if non-empty.
pub fn run_hook(command: &str, label: &str) -> Result<(), String> {
    if command.trim().is_empty() {
        return Ok(());
    }
    let status = shell(command)
        .status()
        .map_err(|e| format!("{label} failed to start `{command}`: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} failed: `{command}` exited with {}",
            status.code().map_or("a signal".into(), |c| c.to_string())
        ))
    }
}

/// Start a configured hook command in the background, if non-empty.
/// The caller owns the child and must stop it with [`stop_hook`].
///
/// On unix the hook leads its own process group, so stopping it also stops
/// the server it started (`sh -c "vite"` would otherwise orphan vite).
pub fn spawn_hook(command: &str, label: &str) -> Result<Option<Child>, String> {
    if command.trim().is_empty() {
        return Ok(None);
    }
    let mut cmd = shell(command);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn()
        .map(Some)
        .map_err(|e| format!("{label} failed to start `{command}`: {e}"))
}

/// Stop a hook started by [`spawn_hook`] and reap it.
///
/// Unix: signal the whole process group, not just the shell, so the dev
/// server goes too. Windows has no process groups here: stop the shell only.
pub fn stop_hook(mut hook: Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", hook.id());
        let signal = |sig: &str| {
            // The group may already be gone: its stderr is noise.
            let _ = Command::new("kill")
                .args([sig, "--", &group])
                .stderr(std::process::Stdio::null())
                .status();
        };
        signal("-TERM");
        // A dev server may ignore TERM: wait a moment, then force the group.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline && matches!(hook.try_wait(), Ok(None)) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        signal("-KILL");
    }
    #[cfg(not(unix))]
    let _ = hook.kill();
    let _ = hook.wait();
}

/// One-line verdict for `rattlekit doctor`.
fn summary(problems: usize, optional_missing: usize) -> String {
    if problems > 0 {
        return format!("{problems} problem(s) found");
    }
    match optional_missing {
        0 => "your system is ready for RattleKit development".to_string(),
        1 => "your system is ready, with 1 optional tool missing".to_string(),
        n => format!("your system is ready, with {n} optional tools missing"),
    }
}

/// Directory `frontendDist` points at, resolved from the config directory
/// like `generate_context!` and `rattlekit_build`, so `"ui"` means
/// `<project>/ui`. `None` when `frontendDist` is unset: joining an empty
/// path would yield the project dir, which always exists, and the app
/// would serve 404s for every page.
pub fn frontend_dir(config_path: &Path, config: &Config) -> Option<PathBuf> {
    if config.build.frontend_dist.is_empty() {
        return None;
    }
    let base = config_path.parent().unwrap_or(Path::new("."));
    Some(base.join(&config.build.frontend_dist))
}

/// Resolve `frontendDist` to an existing directory, or say what to fix.
pub fn require_frontend(config_path: &Path, config: &Config) -> Result<PathBuf, String> {
    let frontend = frontend_dir(config_path, config).ok_or_else(|| {
        "`build.frontendDist` is not set in rattlekit.json\n  set it to your frontend directory"
            .to_string()
    })?;
    if frontend.is_dir() {
        Ok(frontend)
    } else {
        Err(format!(
            "frontend assets not found at `{}`\n  set `build.frontendDist` in rattlekit.json, or build your frontend first",
            frontend.display()
        ))
    }
}

/// What `doctor` found for `rattlekit.json`: an absent config is only a
/// note (doctor checks the machine), but one that exists and does not load
/// is a problem.
enum ConfigState {
    Absent,
    Loaded(PathBuf, Box<Config>),
    Invalid(String),
}

fn config_state(start: &Path) -> ConfigState {
    match find_config(start) {
        None => ConfigState::Absent,
        Some(path) => match Config::from_path(&path) {
            Ok(config) => ConfigState::Loaded(path, Box::new(config)),
            Err(error) => ConfigState::Invalid(error.to_string()),
        },
    }
}

/// Print the environment report.
pub fn run() -> Result<(), String> {
    println!("OS:    {}", std::env::consts::OS);
    println!("Arch:  {}", std::env::consts::ARCH);

    let tools = [
        ("rustc", "--version"),
        ("cargo", "--version"),
        ("rattle", "--version"),
        ("bazel", "--version"),
    ];
    let mut problems = 0;
    let mut optional_missing = 0;
    for (tool, flag) in tools {
        match tool_version(tool, flag) {
            Some(version) => println!("✔ {tool} {version}"),
            None => {
                // `rattle` and `bazel` are optional; the Rust tools are not.
                if tool == "cargo" || tool == "rustc" {
                    println!("✘ {tool} MISSING");
                    problems += 1;
                } else {
                    println!("✘ {tool} MISSING (optional, x86-64 Linux Rattle backend)");
                    optional_missing += 1;
                }
            }
        }
    }

    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    match config_state(&cwd) {
        ConfigState::Absent => println!("note: config: none (run `rattlekit init`)"),
        ConfigState::Invalid(error) => {
            println!("✘ config: {error}");
            problems += 1;
        }
        ConfigState::Loaded(path, config) => {
            println!("config: {}", path.display());
            match require_frontend(&path, &config) {
                Ok(frontend) => println!("✔ frontendDist: {}", frontend.display()),
                Err(error) => {
                    println!("✘ {error}");
                    problems += 1;
                }
            }
        }
    }

    if problems == 0 {
        println!("{}", summary(problems, optional_missing));
        Ok(())
    } else {
        Err(summary(problems, optional_missing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_config_walking_up() {
        let root = std::env::temp_dir().join(format!("rattlekit-find-{}", std::process::id()));
        let nested = root.join("a/b/c");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&nested).unwrap();

        assert_eq!(find_config(&nested), None);

        let config = root.join(CONFIG_FILE);
        std::fs::write(&config, "{}").unwrap();
        assert_eq!(find_config(&nested), Some(config.clone()));
        assert_eq!(find_config(&root), Some(config.clone()));
        assert_eq!(find_config(&root.join("a")), Some(config));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn config_problem_only_when_it_exists_and_fails() {
        let root = std::env::temp_dir().join(format!("rattlekit-doctor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        // No config: a note, not a problem.
        assert!(matches!(config_state(&root), ConfigState::Absent));

        // Config that exists but cannot be parsed: a problem.
        std::fs::write(root.join(CONFIG_FILE), "{not json").unwrap();
        assert!(matches!(config_state(&root), ConfigState::Invalid(_)));

        // Config that parses and validates: fine.
        std::fs::write(
            root.join(CONFIG_FILE),
            r#"{"identifier": "com.example.app"}"#,
        )
        .unwrap();
        assert!(matches!(config_state(&root), ConfigState::Loaded(..)));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn summary_names_missing_optional_tools() {
        assert_eq!(
            summary(0, 0),
            "your system is ready for RattleKit development"
        );
        assert_eq!(
            summary(0, 1),
            "your system is ready, with 1 optional tool missing"
        );
        assert_eq!(
            summary(0, 2),
            "your system is ready, with 2 optional tools missing"
        );
        // Real problems win over optional gaps.
        assert_eq!(summary(3, 2), "3 problem(s) found");
    }
}
