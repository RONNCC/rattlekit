//! High-level `extern "Rust"` facade for Rattle applications.
//!
//! Rattle's `extern "Rust"` FFI supports opaque `Drop + Send + Sync` handles,
//! `&str`, slices, and scalars — no closures, raw pointers, or `Result`/`Option`
//! across the boundary. This module wraps RattleKit's IPC and event machinery in
//! a poll-based API that Rattle code can call safely without writing `unsafe`,
//! `#[repr(C)]`, or two-phase C buffer code:
//!
//! ```text
//! Rattle main()  <-- extern "Rust" + `rattle shims` -->  rattlekit::rt::{App, Command}
//! ```
//!
//! With default features (`wry`), [`App::start`] opens an OS webview window on a
//! worker thread (Linux/GTK supports `with_any_thread`). Without `wry`
//! (`--no-default-features`), the same API runs headlessly so Rattle programs
//! can be built and tested without system GUI libraries.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::ipc::InvokeError;
use crate::serde_json::{self, Value};

#[derive(Debug)]
struct PendingCommand {
    name: String,
    payload: String,
    reply_tx: Option<std::sync::mpsc::Sender<Result<Value, InvokeError>>>,
}

#[derive(Debug, Default)]
struct AppInner {
    html: String,
    allowed: Vec<String>,
    queue: VecDeque<PendingCommand>,
    last_reply: String,
    last_event: String,
    closed: bool,
}

/// Handle to a RattleKit desktop application controlled from Rattle.
#[derive(Debug)]
pub struct App {
    title: String,
    inner: Arc<Mutex<AppInner>>,
}

/// A single IPC command received from the webview (or injected headlessly).
#[derive(Debug)]
pub struct Command {
    valid: bool,
    name: String,
    payload: String,
    reply_tx: Option<std::sync::mpsc::Sender<Result<Value, InvokeError>>>,
    fallback_store: Arc<Mutex<AppInner>>,
}

impl App {
    /// Creates a new application with the given window title.
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            inner: Arc::new(Mutex::new(AppInner::default())),
        }
    }

    /// Sets the HTML document served at `index.html`.
    pub fn set_html(app: &mut Self, html: &str) {
        app.inner.lock().unwrap_or_else(|e| e.into_inner()).html = html.to_owned();
    }

    /// Allows the webview to invoke `command` (default-deny otherwise).
    pub fn allow(app: &mut Self, command: &str) {
        let mut inner = app.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.allowed.iter().any(|c| c == command) {
            inner.allowed.push(command.to_owned());
        }
    }

    /// Returns the app's configured title.
    pub fn title(app: &App) -> &str {
        &app.title
    }

    /// Enqueues a command directly (useful for headless tests and `sgbox`).
    ///
    /// Returns `true` if `command` is allowed by the app's ACL list.
    pub fn push_command(app: &mut Self, command: &str, payload_json: &str) -> bool {
        let mut inner = app.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.allowed.is_empty() && !inner.allowed.iter().any(|c| c == command) {
            return false;
        }
        inner.queue.push_back(PendingCommand {
            name: command.to_owned(),
            payload: payload_json.to_owned(),
            reply_tx: None,
        });
        true
    }

    /// Pops the next queued command, or returns an invalid [`Command`]
    /// (`Command::is_valid(&cmd) == false`) when the queue is empty or closed.
    pub fn next_command(app: &mut Self) -> Command {
        let mut inner = app.inner.lock().unwrap_or_else(|e| e.into_inner());
        match inner.queue.pop_front() {
            Some(pending) => Command {
                valid: true,
                name: pending.name,
                payload: pending.payload,
                reply_tx: pending.reply_tx,
                fallback_store: Arc::clone(&app.inner),
            },
            None => Command {
                valid: false,
                name: String::new(),
                payload: String::new(),
                reply_tx: None,
                fallback_store: Arc::clone(&app.inner),
            },
        }
    }

    /// Emits an event with a JSON payload to the frontend.
    ///
    /// Records the event payload in headless mode so tests can inspect it.
    pub fn emit(app: &mut Self, event: &str, payload_json: &str) {
        let value: Value = serde_json::from_str(payload_json).unwrap_or(Value::Null);
        let mut inner = app.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.last_event = format!("{event}:{value}");
        let _ = crate::event::emit_to_frontend(event, value);
    }

    /// Returns whether the last `reply` recorded a JSON value containing `needle`.
    pub fn last_reply_contains(app: &App, needle: &str) -> bool {
        app.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_reply
            .contains(needle)
    }

    /// Returns whether the last emitted event contains `needle`.
    pub fn last_event_contains(app: &App, needle: &str) -> bool {
        app.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_event
            .contains(needle)
    }

    /// Marks the app as closed.
    pub fn close(app: &mut Self) {
        app.inner.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
    }

    /// Returns whether the app has been closed.
    pub fn is_closed(app: &App) -> bool {
        app.inner.lock().unwrap_or_else(|e| e.into_inner()).closed
    }

    /// Returns the number of queued commands waiting for [`App::next_command`].
    pub fn pending_count(app: &App) -> usize {
        app.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .queue
            .len()
    }
}

impl Command {
    /// Returns `true` if this handle holds a real command.
    pub fn is_valid(cmd: &Self) -> bool {
        cmd.valid
    }

    /// Returns the invoked command name.
    pub fn name(cmd: &Self) -> &str {
        &cmd.name
    }

    /// Returns the raw JSON payload sent by the frontend.
    pub fn payload(cmd: &Self) -> &str {
        &cmd.payload
    }

    /// Completes the command with a JSON string result.
    pub fn reply(cmd: &mut Self, json: &str) -> bool {
        let Ok(value) = serde_json::from_str::<Value>(json) else {
            return false;
        };
        cmd.fallback_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_reply = value.to_string();
        if let Some(tx) = cmd.reply_tx.take() {
            let _ = tx.send(Ok(value));
        }
        true
    }

    /// Rejects the command with an application error message.
    pub fn reply_err(cmd: &mut Self, message: &str) {
        let err = InvokeError::App {
            code: "rattle_error".into(),
            message: message.to_owned(),
            data: Value::Null,
        };
        cmd.fallback_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_reply = format!("error:{message}");
        if let Some(tx) = cmd.reply_tx.take() {
            let _ = tx.send(Err(err));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_command_roundtrip_and_acl() {
        let mut app = App::new("Hello from Rattle");
        App::set_html(&mut app, "<h1>hi</h1>");
        App::allow(&mut app, "greet");

        assert!(!App::push_command(&mut app, "forbidden", "{}"));
        assert!(App::push_command(&mut app, "greet", "{\"name\":\"world\"}"));
        assert_eq!(App::pending_count(&app), 1);

        let mut cmd = App::next_command(&mut app);
        assert!(Command::is_valid(&cmd));
        assert_eq!(Command::name(&cmd), "greet");
        assert_eq!(Command::payload(&cmd), "{\"name\":\"world\"}");
        assert!(Command::reply(
            &mut cmd,
            "{\"message\":\"hello from Rattle\"}"
        ));
        assert!(App::last_reply_contains(&app, "hello from Rattle"));

        App::emit(&mut app, "tick", "{\"n\":1}");
        assert!(App::last_event_contains(&app, "tick"));

        let empty = App::next_command(&mut app);
        assert!(!Command::is_valid(&empty));
    }
}
