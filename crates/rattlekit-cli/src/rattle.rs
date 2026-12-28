//! Building a Rattle app: `rattle` compiles `src/`, rustc links the RattleKit
//! library into an image, and `rattle link` joins the two. Upstream Rattle has
//! its own rules for Bazel; this is the same steps without it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::SystemTime;

use rattlekit_config::Config;

use crate::dev::{exit_like, Error};
use crate::info::{require_tool, spawn_group, stop_group};

/// The libraries an app links, in dependency order.
const LIBRARIES: [&str; 7] = ["core", "os", "access", "heap", "global", "alloc", "std"];
/// The crate name the template's `image/main.rs` expects.
const CRATE: &str = "app";

const HOW_TO_GET: &str = "run `rattlekit setup` to install it";

/// Whether `project` is a Rattle app rather than a Rust host app.
pub fn is_project(project: &Path) -> bool {
    project.join("src/main.rt").is_file() && project.join("image/Cargo.toml").is_file()
}

/// Whether `dir` holds a compiler and its libraries.
pub fn is_stage(dir: &Path) -> bool {
    dir.join("rattle").is_file() && dir.join("std.interface").is_file()
}

/// Where `rattlekit setup` puts the compiler.
pub fn installed_stage() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let data = absolute("XDG_DATA_HOME").or_else(|| Some(absolute("HOME")?.join(".local/share")));
    Some(data?.join("rattlekit/compiler"))
}

/// The folder holding the `rattle` executable and the compiled libraries:
/// `RATTLE_STAGE`, else beside `rattle` on PATH, else what `setup` installed.
pub fn find_stage(
    explicit: Option<PathBuf>,
    on_path: Option<PathBuf>,
    installed: Option<PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(dir) = explicit {
        return if is_stage(&dir) {
            Ok(dir)
        } else {
            Err(format!(
                "RATTLE_STAGE={} has no `rattle` and `std.interface`\n  {HOW_TO_GET}",
                dir.display()
            ))
        };
    }
    // `bootstrap.sh` installs build/rattle beside the stage folders.
    let beside = on_path.and_then(|exe| {
        let dir = exe.canonicalize().ok()?.parent()?.to_path_buf();
        [dir.clone(), dir.join("stage5"), dir.join("stage2")]
            .into_iter()
            .find(|dir| is_stage(dir))
    });
    beside
        .or_else(|| installed.filter(|dir| is_stage(dir)))
        .ok_or_else(|| format!("no Rattle compiler found\n  {HOW_TO_GET}"))
}

pub fn stage_from_env() -> Result<PathBuf, String> {
    find_stage(
        std::env::var_os("RATTLE_STAGE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        which::which("rattle").ok(),
        installed_stage(),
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
    // Linked beside it and renamed into place, which works while it runs.
    let linked = out.join("app.linked");
    let mut command = compiler(&stage, "link", &linked);
    command
        .arg("--unproved")
        .arg("--image")
        .arg(target.join("release/image"));
    step("linking", command.arg(&object).args(&libraries))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&linked, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("could not make `{}` executable: {e}", linked.display()))?;
    }
    std::fs::rename(&linked, &binary)
        .map_err(|e| format!("could not write `{}`: {e}", binary.display()))?;
    Ok(binary)
}

/// The files under `src/` and when each last changed.
fn sources(project: &Path) -> Vec<(PathBuf, SystemTime)> {
    fn visit(dir: &Path, found: &mut Vec<(PathBuf, SystemTime)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // Hidden files are editors' swap and lock files.
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            match entry.metadata() {
                Ok(data) if data.is_dir() => visit(&path, found),
                Ok(data) => {
                    found.extend(data.modified().ok().map(|time| (path, time)));
                }
                Err(_) => {}
            }
        }
    }
    let mut found = Vec::new();
    visit(&project.join("src"), &mut found);
    found.sort();
    found
}

/// Builds the app and runs it from the project folder, again after each change
/// to `src/`, until its window is closed.
pub fn dev(project: &Path, config: &Config) -> Result<(), Error> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    let mut seen = sources(project);
    let mut binary = Some(build(project, config));
    let interrupted = Arc::new(AtomicBool::new(false));
    let flag = interrupted.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|e| format!("could not install the signal handler: {e}"))?;
    let mut app: Option<Child> = None;
    while !interrupted.load(Ordering::SeqCst) {
        // A build that fails leaves the last good one running.
        match binary.take() {
            Some(Ok(path)) => {
                if let Some(old) = app.take() {
                    stop_group(old);
                }
                let child = spawn_group(Command::new(&path).current_dir(project))
                    .map_err(|e| format!("failed to run `{}`: {e}", path.display()))?;
                app = Some(child);
                println!("rattlekit: running; save a file in src/ to rebuild");
            }
            Some(Err(error)) => {
                eprintln!("error: {}", error.message);
                eprintln!(
                    "rattlekit: {}; waiting for a change in src/",
                    if app.is_some() {
                        "the last good build is still running"
                    } else {
                        "nothing to run yet"
                    }
                );
            }
            None => {}
        }
        if let Some(child) = app.as_mut() {
            if let Some(status) = child
                .try_wait()
                .map_err(|e| format!("could not watch the app: {e}"))?
            {
                return exit_like(status, "the app");
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        let now = sources(project);
        if now != seen {
            // Let an editor finish writing.
            std::thread::sleep(Duration::from_millis(100));
            seen = sources(project);
            println!("rattlekit: src/ changed, rebuilding");
            binary = Some(build(project, config));
        }
    }
    if let Some(child) = app {
        stop_group(child);
    }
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
        assert!(find_stage(Some(stage.clone()), None, None)
            .unwrap_err()
            .contains("std.interface"));
        for file in ["rattle", "std.interface"] {
            std::fs::write(stage.join(file), "").unwrap();
        }
        assert_eq!(find_stage(Some(stage.clone()), None, None).unwrap(), stage);
        assert_eq!(find_stage(None, None, Some(stage.clone())).unwrap(), stage);
        // `rattle` on PATH as build/rattle, with the stage beside it.
        std::fs::write(root.join("rattle"), "").unwrap();
        let found = find_stage(None, Some(root.join("rattle")), None).unwrap();
        assert_eq!(found, stage.canonicalize().unwrap());
        assert!(find_stage(None, None, Some(root.join("nowhere"))).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_binary_stays_in_the_target_folder() {
        assert_eq!(binary_name("My App"), "My App");
        assert_eq!(binary_name("../x"), "app");
        assert_eq!(binary_name(""), "app");
    }
}
