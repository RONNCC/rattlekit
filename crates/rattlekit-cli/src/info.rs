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
/// The caller owns the child and must stop it.
pub fn spawn_hook(command: &str, label: &str) -> Result<Option<Child>, String> {
    if command.trim().is_empty() {
        return Ok(None);
    }
    shell(command)
        .spawn()
        .map(Some)
        .map_err(|e| format!("{label} failed to start `{command}`: {e}"))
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
                println!("✘ {tool} MISSING");
                // `rattle` and `bazel` are optional; the Rust tools are not.
                if tool == "cargo" || tool == "rustc" {
                    problems += 1;
                } else {
                    optional_missing += 1;
                }
            }
        }
    }

    match find_config(&std::env::current_dir().map_err(|e| e.to_string())?) {
        Some(path) => {
            println!("config: {}", path.display());
            match Config::from_path(&path) {
                Ok(config) => match frontend_dir(&path, &config) {
                    Some(frontend) if frontend.is_dir() => {
                        println!("✔ frontendDist: {}", frontend.display());
                    }
                    Some(frontend) => {
                        println!("✘ frontendDist: {} not found", frontend.display());
                        problems += 1;
                    }
                    None => {
                        println!("✘ frontendDist: not set in rattlekit.json");
                        problems += 1;
                    }
                },
                Err(error) => {
                    println!("✘ config: {error}");
                    problems += 1;
                }
            }
        }
        None => {
            println!("✘ config: none (run `rattlekit init`)");
            problems += 1;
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
