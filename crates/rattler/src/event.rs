//! Event bus between backend and webview.

use std::sync::OnceLock;

use serde_json::Value;

use crate::error::Error;

/// Where an event is delivered. 0.0.1 has no window addressing, so only `Any`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventTarget {
    #[default]
    Any,
}

/// An event emitted to the frontend.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    name: String,
    payload: Value,
    target: EventTarget,
}

impl Event {
    pub fn new(name: impl Into<String>, payload: Value) -> Self {
        Self {
            name: name.into(),
            payload,
            target: EventTarget::Any,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }

    pub fn target(&self) -> EventTarget {
        self.target
    }

    /// The JS that delivers this event: `window.__RATTLER__.emit(name, payload)`.
    pub fn to_js(&self) -> String {
        format!(
            "window.__RATTLER__.emit({}, {})",
            Value::String(self.name.clone()),
            self.payload
        )
    }
}

/// Delivers an event to the webview. Installed by the app runtime.
type Emitter = Box<dyn Fn(&Event) -> Result<(), Error> + Send + Sync>;

static EMITTER: OnceLock<Emitter> = OnceLock::new();

/// Installs the process-wide emitter. Only the first call is kept.
pub fn set_emitter(emitter: Emitter) {
    let _ = EMITTER.set(emitter);
}

/// Emits an event to the frontend from anywhere in the app: a command
/// handler, a background thread, or the Rattle backend.
///
/// Returns an error when no webview is connected yet.
pub fn emit_to_frontend(name: impl Into<String>, payload: Value) -> Result<(), Error> {
    deliver(EMITTER.get(), &Event::new(name, payload))
}

fn deliver(emitter: Option<&Emitter>, event: &Event) -> Result<(), Error> {
    match emitter {
        Some(emitter) => emitter(event),
        None => Err(Error::Ipc("no frontend connected".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[test]
    fn delivers_to_emitter_or_errors() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let emitter: Emitter = Box::new(move |event: &Event| {
            sink.lock().unwrap().push(event.to_js());
            Ok(())
        });
        let event = Event::new("tick", json!({"n": 1}));
        deliver(Some(&emitter), &event).unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(deliver(None, &event).is_err());
    }

    #[test]
    fn emitter_error_is_returned() {
        let emitter: Emitter = Box::new(|_: &Event| Err(Error::Ipc("webview gone".into())));
        let error = deliver(Some(&emitter), &Event::new("x", Value::Null)).unwrap_err();
        assert!(error.to_string().contains("webview gone"), "{error}");
    }

    #[test]
    fn formats_event() {
        let event = Event::new("note-saved", json!({"id": 3}));
        assert_eq!(
            event.to_js(),
            r#"window.__RATTLER__.emit("note-saved", {"id":3})"#
        );
    }

    #[test]
    fn escapes_quotes_in_name() {
        let event = Event::new(r#"say "hi""#, Value::Null);
        assert_eq!(
            event.to_js(),
            r#"window.__RATTLER__.emit("say \"hi\"", null)"#
        );
    }
}
