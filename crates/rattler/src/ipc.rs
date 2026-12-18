//! Command dispatch between frontend and backend.

use serde::ser::{Serialize, Serializer};
use serde::Deserialize;
use serde_json::Value;

/// One message from the frontend: `{id, command, payload}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invoke {
    id: u32,
    command: String,
    payload: Value,
}

impl Invoke {
    pub fn new(id: u32, command: impl Into<String>, payload: Value) -> Self {
        Self {
            id,
            command: command.into(),
            payload,
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn payload(&self) -> &Value {
        &self.payload
    }
}

/// What a command returns to the frontend.
pub type InvokeResponse = Result<Value, InvokeError>;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvokeError {
    #[error("command not found")]
    CommandNotFound,
    #[error("command not allowed")]
    Denied,
    #[error("backend error")]
    Backend,
    #[error("invalid payload: {0}")]
    InvalidPayload(String),
}

impl InvokeError {
    pub fn to_json(&self) -> Value {
        serde_json::json!({ "error": self.to_string() })
    }
}

impl Serialize for InvokeError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// A command the frontend can call.
pub trait CommandHandler {
    fn handle(&self, invoke: Invoke) -> InvokeResponse;
}

impl<F> CommandHandler for F
where
    F: Fn(Invoke) -> InvokeResponse,
{
    fn handle(&self, invoke: Invoke) -> InvokeResponse {
        self(invoke)
    }
}

/// Parse an IPC envelope. `None` for malformed input (bad JSON, missing or unknown fields).
pub fn parse_invoke(raw: &str) -> Option<Invoke> {
    serde_json::from_str(raw).ok()
}

/// Format the host -> JS response: `window.__RATTLER__.resolve(id, ok, payload)`.
pub fn format_response(id: u32, response: &InvokeResponse) -> String {
    match response {
        Ok(payload) => format!("window.__RATTLER__.resolve({id}, true, {payload})"),
        Err(error) => format!(
            "window.__RATTLER__.resolve({id}, false, {})",
            error.to_json()
        ),
    }
}

/// Dispatch one invoke and format its response.
pub fn wrap_command<H: CommandHandler + ?Sized>(handler: &H, invoke: Invoke) -> String {
    let id = invoke.id();
    format_response(id, &handler.handle(invoke))
}

/// Parse a raw IPC string, dispatch it, and return the response script.
/// Malformed input is logged to stderr and gets no response.
pub fn handle_raw<H: CommandHandler + ?Sized>(handler: &H, raw: &str) -> Option<String> {
    match parse_invoke(raw) {
        Some(invoke) => Some(wrap_command(handler, invoke)),
        None => {
            eprintln!("rattler: dropping malformed IPC message");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn handler(invoke: Invoke) -> InvokeResponse {
        match invoke.command() {
            "echo" => Ok(invoke.payload().clone()),
            _ => Err(InvokeError::CommandNotFound),
        }
    }

    #[test]
    fn parses_valid_envelope() {
        let invoke = parse_invoke(r#"{"id":3,"command":"echo","payload":{"a":1}}"#).unwrap();
        assert_eq!(invoke.id(), 3);
        assert_eq!(invoke.command(), "echo");
        assert_eq!(invoke.payload(), &json!({"a": 1}));
    }

    #[test]
    fn rejects_missing_field() {
        assert_eq!(parse_invoke(r#"{"id":3,"command":"echo"}"#), None);
    }

    #[test]
    fn rejects_unknown_field() {
        assert_eq!(
            parse_invoke(r#"{"id":3,"command":"echo","payload":null,"extra":true}"#),
            None
        );
    }

    #[test]
    fn rejects_bad_json() {
        assert_eq!(parse_invoke("{not json"), None);
    }

    #[test]
    fn formats_response_with_id_7() {
        assert_eq!(
            format_response(7, &Ok(json!({"ok": true}))),
            r#"window.__RATTLER__.resolve(7, true, {"ok":true})"#
        );
        assert_eq!(
            format_response(7, &Err(InvokeError::Denied)),
            r#"window.__RATTLER__.resolve(7, false, {"error":"command not allowed"})"#
        );
    }

    #[test]
    fn wrap_command_dispatches() {
        let ok = wrap_command(&handler, Invoke::new(1, "echo", json!("hi")));
        assert_eq!(ok, r#"window.__RATTLER__.resolve(1, true, "hi")"#);

        let err = wrap_command(&handler, Invoke::new(1, "missing", Value::Null));
        assert_eq!(
            err,
            r#"window.__RATTLER__.resolve(1, false, {"error":"command not found"})"#
        );
    }

    #[test]
    fn handle_raw_drops_malformed() {
        assert_eq!(handle_raw(&handler, "nope"), None);
        assert_eq!(
            handle_raw(&handler, r#"{"id":2,"command":"echo","payload":null}"#).as_deref(),
            Some("window.__RATTLER__.resolve(2, true, null)")
        );
    }
}
