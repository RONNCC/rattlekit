//! Building a Rattle app: `rattle` compiles `src/`, rustc links the RattleKit
//! library into an image, and `rattle link` joins the two. Upstream Rattle has
//! its own rules for Bazel; this is the same steps without it.

use std::path::{Path, PathBuf};
use std::process::Command;

use rattlekit_config::Config;

use crate::dev::{exit_like, Error};
use crate::info::{require_tool, spawn_group, stop_group};

/// The libraries an app links, in dependency order.
const LIBRARIES: [&str; 7] = ["core", "os", "access", "heap", "global", "alloc", "std"];
/// The crate name the template's `image/main.rs` expects.
const CRATE: &str = "app";

const HOW_TO_BUILD: &str = "Rattle has no releases; build it from source with\n  RattleKit's scripts/rattle-toolchain.sh, then set\n  RATTLE_STAGE=<checkout>/rattle/build/stage2";

/// Whether `project` is a Rattle app rather than a Rust host app.
pub fn is_project(project: &Path) -> bool {
    project.join("src/main.rt").is_file() && project.join("image/Cargo.toml").is_file()
}

/// The folder holding the `rattle` executable and the compiled libraries.
pub fn find_stage(explicit: Option<PathBuf>, on_path: Option<PathBuf>) -> Result<PathBuf, String> {
    let complete = |dir: &Path| dir.join("rattle").is_file() && dir.join("std.interface").is_file();
    if let Some(dir) = explicit {
        return if complete(&dir) {
            Ok(dir)
        } else {
            Err(format!(
                "RATTLE_STAGE={} has no `rattle` and `std.interface`\n  {HOW_TO_BUILD}",
                dir.display()
            ))
        };
    }
    // `bootstrap.sh` installs build/rattle beside the stage folders.
    let beside = on_path.and_then(|exe| {
        let dir = exe.canonicalize().ok()?.parent()?.to_path_buf();
        [dir.clone(), dir.join("stage5"), dir.join("stage2")]
            .into_iter()
            .find(|dir| complete(dir))
    });
    beside.ok_or_else(|| format!("no Rattle compiler found\n  {HOW_TO_BUILD}"))
}

pub fn stage_from_env() -> Result<PathBuf, String> {
    find_stage(
        std::env::var_os("RATTLE_STAGE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        which::which("rattle").ok(),
    )
}

/// A file name for the executable: the product name, if it is a plain one.
fn binary_name(product: &str) -> &str {
    let plain =
        !product.is_empty() && !product.starts_with(['.', '-']) && !product.contains(['/', '\\']);
    if plain {
        product
    } else {
        CRATE
    }
}

fn step(what: &str, command: &mut Command) -> Result<(), Error> {
    println!("rattlekit: {what}");
    let status = command
        .status()
        .map_err(|e| format!("{what}: failed to start: {e}"))?;
    exit_like(status, what)
}

/// `rattle <step>` over the app's crate, writing `output`.
fn compiler(stage: &Path, step: &str, output: &Path) -> Command {
    let mut command = Command::new(stage.join("rattle"));
    command
        .arg(step)
        .args(["--library-crates", &LIBRARIES.join(",")])
        .args(["--crate-name", CRATE])
        .arg("--output")
        .arg(output);
    command
}

/// The `--interface` pair of every library.
fn interfaces(command: &mut Command, stage: &Path) {
    for library in LIBRARIES {
        command
            .arg("--interface")
            .arg(stage.join(format!("{library}.interface")))
            .arg("--codegen-interface")
            .arg(stage.join(format!("{library}.codegen-interface")));
    }
}

/// Compiles the app and returns the executable.
pub fn build(project: &Path, config: &Config) -> Result<PathBuf, Error> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(Error::from(
            "Rattle only compiles on x86-64 Linux (with AVX2)".to_string(),
        ));
    }
    require_tool(
        "Rust toolchain",
        "cargo",
        "to link the RattleKit library",
        "https://rustup.rs",
    )?;
    let stage = stage_from_env()?;
    let project = project
        .canonicalize()
        .map_err(|e| format!("could not resolve `{}`: {e}", project.display()))?;
    let out = project.join("target/rattle");
    std::fs::create_dir_all(&out)
        .map_err(|e| format!("could not create `{}`: {e}", out.display()))?;
    let main = project.join("src/main.rt");
    let object = out.join("app.object");
    let shims = out.join("app.shims");
    let imports = out.join("app.imports");

    let mut command = compiler(&stage, "object", &object);
    command.arg("--baseline");
    interfaces(&mut command, &stage);
    step("compiling src/", command.arg(&main))?;

    let mut command = compiler(&stage, "shims", &shims);
    interfaces(&mut command, &stage);
    step("writing the Rust shims", command.arg(&main))?;

    let libraries = LIBRARIES.map(|library| stage.join(format!("{library}.object")));
    let mut command = compiler(&stage, "imports", &imports);
    step("writing the imports", command.arg(&object).args(&libraries))?;

    std::fs::copy(&shims, project.join("image/app.shims"))
        .map_err(|e| format!("could not copy the shims into image/: {e}"))?;
    let target = out.join("cargo");
    let mut native = std::ffi::OsString::from("-Lnative=");
    native.push(&out);
    step(
        "building the RattleKit image",
        Command::new("cargo")
            .args(["rustc", "--release", "--features", "gui", "--bin", "image"])
            .arg("--manifest-path")
            .arg(project.join("image/Cargo.toml"))
            .arg("--target-dir")
            .arg(&target)
            .arg("--")
            .arg(native)
            .arg("-Clink-arg=-Wl,--build-id=sha1"),
    )?;

    let binary = out.join(binary_name(&config.product_name));
    let mut command = compiler(&stage, "link", &binary);
    command
        .arg("--unproved")
        .arg("--image")
        .arg(target.join("release/image"));
    step("linking", command.arg(&object).args(&libraries))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("could not make `{}` executable: {e}", binary.display()))?;
    }
    Ok(binary)
}

/// Builds the app and runs it from the project folder until it exits.
pub fn dev(project: &Path, config: &Config) -> Result<(), Error> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let binary = build(project, config)?;
    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = interrupted.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|e| format!("could not install the signal handler: {e}"))?;
    let failed = |e| format!("failed to run `{}`: {e}", binary.display());
    let mut app = spawn_group(Command::new(&binary).current_dir(project)).map_err(failed)?;
    while !interrupted.load(Ordering::SeqCst) {
        if let Some(status) = app.try_wait().map_err(failed)? {
            return exit_like(status, "the app");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    stop_group(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_stage_folder() {
        let root = std::env::temp_dir().join(format!("rattlekit-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let stage = root.join("stage2");
        std::fs::create_dir_all(&stage).unwrap();
        assert!(find_stage(Some(stage.clone()), None)
            .unwrap_err()
            .contains("std.interface"));
        for file in ["rattle", "std.interface"] {
            std::fs::write(stage.join(file), "").unwrap();
        }
        assert_eq!(find_stage(Some(stage.clone()), None).unwrap(), stage);
        // `rattle` on PATH as build/rattle, with the stage beside it.
        std::fs::write(root.join("rattle"), "").unwrap();
        let found = find_stage(None, Some(root.join("rattle"))).unwrap();
        assert_eq!(found, stage.canonicalize().unwrap());
        assert!(find_stage(None, None).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_binary_stays_in_the_target_folder() {
        assert_eq!(binary_name("My App"), "My App");
        assert_eq!(binary_name("../x"), "app");
        assert_eq!(binary_name(""), "app");
    }
}
