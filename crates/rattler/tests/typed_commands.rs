//! End-to-end test of `#[rattler::command]` with `generate_handler!`:
//! typed functions, a JSON payload, and the error mapping.

use rattler::ipc::handle_raw;
use rattler::command;
use serde::Deserialize;

#[command]
fn add(a: u32, b: u32) -> Result<u32, String> {
    Ok(a + b)
}

#[command]
fn ping() -> Result<&'static str, String> {
    Ok("pong")
}

#[derive(Deserialize)]
struct Note {
    title: String,
}

#[command]
fn save(note: Note) -> Result<String, String> {
    if note.title.is_empty() {
        return Err("title is empty".to_string());
    }
    Ok(note.title)
}

fn call(raw: &str) -> String {
    handle_raw(&rattler::generate_handler![add, ping, save], raw).unwrap()
}

#[test]
fn multi_arg_command_gets_an_object_payload() {
    assert_eq!(
        call(r#"{"id":1,"command":"add","payload":{"a":2,"b":3}}"#),
        r#"window.__RATTLER__.resolve(1, true, 5)"#
    );
}

#[test]
fn no_arg_command_ignores_the_payload() {
    assert_eq!(
        call(r#"{"id":2,"command":"ping","payload":null}"#),
        r#"window.__RATTLER__.resolve(2, true, "pong")"#
    );
}

#[test]
fn single_struct_arg_is_the_payload() {
    assert_eq!(
        call(r#"{"id":3,"command":"save","payload":{"title":"hello"}}"#),
        r#"window.__RATTLER__.resolve(3, true, "hello")"#
    );
}

#[test]
fn missing_field_is_an_invalid_payload() {
    let response = call(r#"{"id":4,"command":"add","payload":{"a":1}}"#);
    assert!(response.starts_with(r#"window.__RATTLER__.resolve(4, false, {"error":"invalid payload: "#));
    assert!(response.contains("missing field `b`"), "{response}");
}

#[test]
fn wrong_type_is_an_invalid_payload() {
    let response = call(r#"{"id":5,"command":"add","payload":{"a":1,"b":"two"}}"#);
    assert!(response.contains("invalid payload"), "{response}");
    assert!(response.contains("invalid type"), "{response}");
}

#[test]
fn err_maps_to_an_app_error() {
    let response = call(r#"{"id":6,"command":"save","payload":{"title":""}}"#);
    assert_eq!(
        response,
        format!(
            "window.__RATTLER__.resolve(6, false, {})",
            serde_json::json!({
                "error": "title is empty",
                "code": "String",
                "data": "title is empty",
            })
        )
    );
}
