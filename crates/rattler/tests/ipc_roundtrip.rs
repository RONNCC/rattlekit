//! Drives the IPC parse -> dispatch -> format path through a built `App`,
//! without a webview.

use rattler::app::Context;
use rattler::ipc::{handle_raw, Invoke, InvokeError, InvokeResponse};
use rattler::Builder;
use rattler_config::config::Config;
use serde_json::{json, Value};

static ASSETS: &[(&str, &[u8])] = &[("/index.html", b"<html></html>")];

fn context() -> Context {
    let config: Config = serde_json::from_str(
        r#"{"productName":"t","version":"0.0.1","identifier":"com.example.t"}"#,
    )
    .unwrap();
    Context::new(config, ASSETS)
}

fn handler(invoke: Invoke) -> InvokeResponse {
    match invoke.command() {
        "echo" => Ok(invoke.payload().clone()),
        "fail" => Err(InvokeError::Backend),
        _ => Err(InvokeError::CommandNotFound),
    }
}

#[test]
fn ipc_roundtrip_through_app() {
    let app = Builder::new()
        .invoke_handler(handler)
        .build(context())
        .unwrap();

    let raw = r#"{"id":7,"command":"echo","payload":{"nested":[1,"two"]}}"#;
    let response = handle_raw(app.invoke_handler(), raw).unwrap();
    assert_eq!(
        response,
        r#"window.__RATTLER__.resolve(7, true, {"nested":[1,"two"]})"#
    );

    // The response script is JS with a JSON payload: the payload parses back.
    let payload = response
        .split_once(", true, ")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(payload).unwrap(),
        json!({"nested": [1, "two"]})
    );

    let err = handle_raw(
        app.invoke_handler(),
        r#"{"id":8,"command":"fail","payload":null}"#,
    )
    .unwrap();
    assert_eq!(
        err,
        r#"window.__RATTLER__.resolve(8, false, {"error":"backend error"})"#
    );

    let missing = handle_raw(
        app.invoke_handler(),
        r#"{"id":9,"command":"nope","payload":null}"#,
    )
    .unwrap();
    assert_eq!(
        missing,
        r#"window.__RATTLER__.resolve(9, false, {"error":"command not found"})"#
    );

    // Malformed envelopes get no response.
    assert_eq!(handle_raw(app.invoke_handler(), "{not json"), None);
    assert_eq!(
        handle_raw(app.invoke_handler(), r#"{"id":1,"command":"echo"}"#),
        None
    );
}

#[test]
fn default_handler_denies_everything() {
    let app = Builder::new().build(context()).unwrap();
    let raw = r#"{"id":1,"command":"anything","payload":null}"#;
    assert_eq!(
        handle_raw(app.invoke_handler(), raw).unwrap(),
        r#"window.__RATTLER__.resolve(1, false, {"error":"command not found"})"#
    );
}
