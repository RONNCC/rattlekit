//! Instrument demo host: real commands over the RattleKit IPC bridge.

use std::{
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};

use rattlekit::ipc::{Invoke, InvokeError, InvokeResponse};
use serde_json::json;

static START: OnceLock<Instant> = OnceLock::new();

#[rattlekit::command(raw)]
fn greet(invoke: Invoke) -> InvokeResponse {
    let name = invoke
        .payload()
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("world");
    Ok(json!({ "message": format!("Hello, {name}!") }))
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

#[rattlekit::command(raw)]
fn system_info(_invoke: Invoke) -> InvokeResponse {
    Ok(json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "family": std::env::consts::FAMILY,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "host": hostname(),
    }))
}

#[rattlekit::command(raw)]
fn uptime(_invoke: Invoke) -> InvokeResponse {
    let seconds = START.get_or_init(Instant::now).elapsed().as_secs();
    Ok(json!({ "seconds": seconds }))
}

/// Lists a directory, but only inside the process working directory.
#[rattlekit::command(raw)]
fn read_dir(invoke: Invoke) -> InvokeResponse {
    let requested = invoke
        .payload()
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or(".");
    let root = std::env::current_dir().map_err(|e| InvokeError::InvalidPayload(e.to_string()))?;
    // Canonicalize before the prefix check so `..` and symlinks cannot escape.
    let dir = PathBuf::from(requested)
        .canonicalize()
        .map_err(|e| InvokeError::InvalidPayload(e.to_string()))?;
    if !dir.starts_with(&root) {
        return Err(InvokeError::InvalidPayload(format!(
            "{} is outside {}",
            dir.display(),
            root.display()
        )));
    }
    let mut entries: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| InvokeError::InvalidPayload(e.to_string()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    Ok(json!({ "path": dir.display().to_string(), "entries": entries }))
}

fn main() -> rattlekit::Result<()> {
    START.get_or_init(Instant::now);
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
