//! Instrument demo host: real commands over the RattleKit IPC bridge.

use std::{
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};

use rattlekit::serde_json::json;

static START: OnceLock<Instant> = OnceLock::new();

/// Process-wide start time, read by `uptime`. A `OnceLock` because no app
/// state exists yet when the tick thread starts, and every command reads the
/// same value.
fn start() -> Instant {
    *START.get_or_init(Instant::now)
}

/// `HOSTNAME` is only a shell variable on macOS, so fall back to `uname -n`.
fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .or_else(|| {
            let out = std::process::Command::new("uname").arg("-n").output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into())
}

// `name` is optional: the form may send nothing, and a primitive would reject
// the UI's `{ name }` object, so the payload is an object with a defaulted field.
#[rattlekit::command(payload = "object")]
fn greet(name: Option<String>) -> Result<rattlekit::serde_json::Value, String> {
    let name = name.as_deref().unwrap_or("world");
    Ok(json!({ "message": format!("Hello, {name}!") }))
}

#[rattlekit::command]
fn system_info() -> Result<rattlekit::serde_json::Value, String> {
    Ok(json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "family": std::env::consts::FAMILY,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "host": hostname(),
    }))
}

#[rattlekit::command]
fn uptime() -> Result<rattlekit::serde_json::Value, String> {
    Ok(json!({ "seconds": start().elapsed().as_secs() }))
}

/// Lists a directory, but only inside the process working directory.
#[rattlekit::command]
fn read_dir(path: Option<String>) -> Result<rattlekit::serde_json::Value, String> {
    let requested = path.as_deref().unwrap_or(".");
    let root = std::env::current_dir().map_err(|e| e.to_string())?;
    // Canonicalize before the prefix check so `..` and symlinks cannot escape.
    let dir = PathBuf::from(requested)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !dir.starts_with(&root) {
        return Err(format!("{} is outside {}", dir.display(), root.display()));
    }
    let mut entries: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    Ok(json!({ "path": dir.display().to_string(), "entries": entries }))
}

fn main() -> rattlekit::Result<()> {
    start();
    // Pushes a tick event to the frontend every second from a plain thread.
    std::thread::spawn(|| {
        let mut n = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            n += 1;
            let _ = rattlekit::event::emit_to_frontend("tick", json!({ "n": n }));
        }
    });
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![
            greet,
            system_info,
            uptime,
            read_dir
        ])
        .run(rattlekit::generate_context!())
}
