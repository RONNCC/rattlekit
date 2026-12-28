//! `rattlekit setup`: installs the Rattle compiler, which Rattle itself does
//! not publish. RattleKit's CI builds it, without proof checking, and keeps it
//! as a workflow artifact; GitHub only hands those to a signed-in user, so this
//! goes through the `gh` CLI.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::dev::{exit_like, Error};
use crate::info::require_tool;
use crate::rattle::{installed_stage, is_stage};

const REPOSITORY: &str = "RONNCC/rattlekit";
const ARTIFACT: &str = "rattle-compiler";
const ARCHIVE: &str = "rattle-compiler.tar.gz";
const BY_HAND: &str = "or download `rattle-compiler` from the latest run at\n  https://github.com/RONNCC/rattlekit/actions/workflows/rattle.yml?query=branch%3Amaster\n  and run `rattlekit setup --from <that file>`";

/// Installs the compiler from CI, or from the archive `from`.
pub fn run(from: Option<PathBuf>, force: bool) -> Result<(), Error> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(Error::from(
            "Rattle only runs on x86-64 Linux (with AVX2). On this machine, `rattlekit init --rust` writes a Rust app instead".to_string(),
        ));
    }
    let stage = installed_stage().ok_or_else(|| {
        Error::from("neither HOME nor XDG_DATA_HOME is set to an absolute path".to_string())
    })?;
    if is_stage(&stage) && from.is_none() && !force {
        println!(
            "the Rattle compiler is already in {} (`--force` fetches it again)",
            stage.display()
        );
        return Ok(());
    }
    let parent = stage.parent().unwrap_or(Path::new("."));
    let work = parent.join(format!("setup-{}", std::process::id()));
    let result = install(&work, &stage, from);
    let _ = std::fs::remove_dir_all(&work);
    result?;
    println!("installed the Rattle compiler in {}", stage.display());
    println!("next: rattlekit init hello && cd hello && rattlekit dev");
    Ok(())
}

fn failed(what: &str, path: &Path, error: std::io::Error) -> Error {
    Error::from(format!("could not {what} `{}`: {error}", path.display()))
}

/// Unpacks into `work`, checks the compiler runs, then moves it to `stage`, so
/// a failure leaves what was installed before.
fn install(work: &Path, stage: &Path, from: Option<PathBuf>) -> Result<(), Error> {
    let unpacked = work.join("stage");
    std::fs::create_dir_all(&unpacked).map_err(|e| failed("create", &unpacked, e))?;
    let archive = match from {
        Some(file) if file.extension().is_some_and(|e| e == "zip") => {
            unzip(&file, work)?;
            work.join(ARCHIVE)
        }
        Some(file) => file,
        None => download(work)?,
    };
    step(
        "unpacking",
        Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&unpacked),
    )?;
    if !is_stage(&unpacked) {
        return Err(Error::from(format!(
            "`{}` is not a Rattle compiler: it has no `rattle` and `std.interface`",
            archive.display()
        )));
    }
    let compiler = unpacked.join("rattle");
    let runs = Command::new(&compiler)
        .arg("--help")
        .output()
        .map_err(|e| failed("run", &compiler, e))?;
    if !runs.status.success() {
        return Err(Error::from(format!(
            "the compiler does not run on this machine:\n{}\nIt is built on Ubuntu 24.04; on an older system build it with scripts/rattle-toolchain.sh",
            String::from_utf8_lossy(&runs.stderr).trim()
        )));
    }
    if stage.exists() {
        std::fs::remove_dir_all(stage).map_err(|e| failed("remove", stage, e))?;
    }
    std::fs::rename(&unpacked, stage).map_err(|e| failed("install into", stage, e))
}

fn step(what: &str, command: &mut Command) -> Result<(), Error> {
    let status = command
        .status()
        .map_err(|e| format!("{what}: failed to start: {e}"))?;
    exit_like(status, what)
}

fn unzip(file: &Path, into: &Path) -> Result<(), Error> {
    require_tool(
        "unzip",
        "unzip",
        "to open the download",
        "apt install unzip",
    )?;
    step(
        "unzipping",
        Command::new("unzip")
            .arg("-q")
            .arg(file)
            .arg("-d")
            .arg(into),
    )
}

fn gh(arguments: &[&str]) -> Result<Vec<u8>, Error> {
    let output = Command::new("gh")
        .args(arguments)
        .output()
        .map_err(|e| format!("could not run gh: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(Error::from(format!(
            "gh failed: {}\n  sign in with `gh auth login`, {BY_HAND}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Fetches the newest compiler the main branch built.
fn download(work: &Path) -> Result<PathBuf, Error> {
    require_tool(
        "GitHub CLI",
        "gh",
        &format!("to download the compiler\n  {BY_HAND}"),
        "apt install gh, then gh auth login",
    )?;
    let listing = gh(&[
        "api",
        &format!("repos/{REPOSITORY}/actions/artifacts?name={ARTIFACT}&per_page=100"),
    ])?;
    let listing: Value = serde_json::from_slice(&listing)
        .map_err(|e| format!("could not read GitHub's answer: {e}"))?;
    let run = newest_run(&listing).ok_or_else(|| {
        Error::from(format!(
            "GitHub has no compiler download at the moment (they expire after 90 days): run the Rattle workflow of {REPOSITORY} again, or build it with scripts/rattle-toolchain.sh"
        ))
    })?;
    println!("rattlekit: downloading the Rattle compiler (about 100 MB)");
    let into = work.join("download");
    gh(&[
        "run",
        "download",
        &run.to_string(),
        "--repo",
        REPOSITORY,
        "--name",
        ARTIFACT,
        "--dir",
        &into.to_string_lossy(),
    ])?;
    Ok(into.join(ARCHIVE))
}

/// The run behind the newest usable artifact. Only the repository's own main
/// branch counts: anyone's pull request can upload an artifact of this name,
/// and this one gets executed.
fn newest_run(listing: &Value) -> Option<u64> {
    listing["artifacts"]
        .as_array()?
        .iter()
        .filter(|artifact| {
            let run = &artifact["workflow_run"];
            artifact["expired"] == false
                && run["head_branch"] == "master"
                && run["repository_id"].is_u64()
                && run["head_repository_id"] == run["repository_id"]
        })
        .max_by_key(|artifact| artifact["created_at"].as_str())
        .and_then(|artifact| artifact["workflow_run"]["id"].as_u64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_main_branch_of_the_repository_is_trusted() {
        let artifact = |run: u64, branch: &str, head: u64, expired: bool, day: u32| {
            json!({
                "expired": expired,
                "created_at": format!("2026-12-{day:02}T00:00:00Z"),
                "workflow_run": {
                    "id": run, "head_branch": branch,
                    "repository_id": 1, "head_repository_id": head,
                },
            })
        };
        let listing = json!({ "artifacts": [
            artifact(10, "master", 1, false, 1),
            artifact(11, "master", 1, false, 2),
            artifact(12, "master", 2, false, 9), // a fork's `master`
            artifact(13, "feature", 1, false, 9),
            artifact(14, "master", 1, true, 9),
        ]});
        assert_eq!(newest_run(&listing), Some(11));
        assert_eq!(newest_run(&json!({ "artifacts": [] })), None);
        assert_eq!(newest_run(&json!({ "message": "Not Found" })), None);
    }
}
