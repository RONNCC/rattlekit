//! Event bus between backend and webview.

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

/// Evaluates JavaScript in the webview. Implemented by the runtime; mocked in tests.
pub trait EventSink {
    fn evaluate(&self, js: &str) -> Result<(), Error>;
}

/// Emit an event to the frontend.
pub fn emit(sink: &impl EventSink, event: &Event) -> Result<(), Error> {
    sink.evaluate(&event.to_js())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Capture(RefCell<Vec<String>>);

    impl EventSink for Capture {
        fn evaluate(&self, js: &str) -> Result<(), Error> {
            self.0.borrow_mut().push(js.to_string());
            Ok(())
        }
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

    #[test]
    fn emit_calls_sink() {
        let sink = Capture::default();
        emit(&sink, &Event::new("ping", json!(1))).unwrap();
        assert_eq!(
            sink.0.borrow().as_slice(),
            [r#"window.__RATTLER__.emit("ping", 1)"#]
        );
    }
}
