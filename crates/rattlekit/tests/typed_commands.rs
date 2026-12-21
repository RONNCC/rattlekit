//! End-to-end test of `#[rattlekit::command]` with `generate_handler!`:
//! typed functions, a JSON payload, and the error mapping.

use rattlekit::command;
use rattlekit::ipc::handle_raw;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[command]
fn add(a: u32, b: u32) -> Result<u32, String> {
    Ok(a + b)
}

#[command]
fn ping() -> Result<&'static str, String> {
    Ok("pong")
}

#[command]
fn inc(n: u32) -> Result<u32, String> {
    Ok(n + 1)
}

#[command]
fn maybe(flag: Option<bool>) -> Result<String, String> {
    Ok(format!("{flag:?}"))
}

#[command]
fn total(values: Vec<u32>) -> Result<u32, String> {
    Ok(values.iter().sum())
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

#[derive(Debug, Error, Serialize)]
#[error("note not found")]
struct NotFound;

#[command(code = "note_not_found")]
fn load(_id: String) -> Result<String, NotFound> {
    Err(NotFound)
}

// Same short name as `NotFound`, different module: only the override tells them apart.
#[command]
fn load_plain(_id: String) -> Result<String, NotFound> {
    Err(NotFound)
}

/// The error type of a one-argument alias is invisible to the macro; the
/// `code` attribute is how such a command names its error.
#[command(code = "alias_error")]
fn from_alias() -> rattlekit::Result<&'static str> {
    Ok("via alias")
}

fn call(raw: &str) -> String {
    handle_raw(
        &rattlekit::generate_handler![
            add, ping, inc, maybe, total, save, load, load_plain, from_alias
        ],
        raw,
    )
    .unwrap()
}

#[test]
fn the_function_keeps_its_name_and_is_callable_as_rust() {
    // `add` is the user's function, not the IPC wrapper.
    assert_eq!(add(2, 3), Ok(5));
    assert_eq!(ping(), Ok("pong"));
    assert_eq!(inc(41), Ok(42));
}

#[test]
fn multi_arg_command_gets_an_object_payload() {
    assert_eq!(
        call(r#"{"id":1,"command":"add","payload":{"a":2,"b":3}}"#),
        r#"window.__RATTLEKIT__.resolve(1, true, JSON.parse("5"))"#
    );
}

#[test]
fn no_arg_command_ignores_the_payload() {
    assert_eq!(
        call(r#"{"id":2,"command":"ping","payload":null}"#),
        r#"window.__RATTLEKIT__.resolve(2, true, JSON.parse("\"pong\""))"#
    );
}

#[test]
fn no_arg_command_ignores_a_non_null_payload() {
    assert_eq!(
        call(r#"{"id":7,"command":"ping","payload":{"ignored":true}}"#),
        r#"window.__RATTLEKIT__.resolve(7, true, JSON.parse("\"pong\""))"#
    );
}

#[test]
fn single_struct_arg_is_the_payload() {
    assert_eq!(
        call(r#"{"id":3,"command":"save","payload":{"title":"hello"}}"#),
        r#"window.__RATTLEKIT__.resolve(3, true, JSON.parse("\"hello\""))"#
    );
}

#[test]
fn single_primitive_arg_is_the_bare_payload() {
    assert_eq!(
        call(r#"{"id":8,"command":"inc","payload":41}"#),
        r#"window.__RATTLEKIT__.resolve(8, true, JSON.parse("42"))"#
    );
}

#[test]
fn single_primitive_arg_rejects_an_object_payload() {
    let response = call(r#"{"id":9,"command":"inc","payload":{"n":41}}"#);
    assert!(response.contains("invalid payload"), "{response}");
}

#[test]
fn option_arg_accepts_null_and_a_value() {
    assert_eq!(
        call(r#"{"id":10,"command":"maybe","payload":null}"#),
        r#"window.__RATTLEKIT__.resolve(10, true, JSON.parse("\"None\""))"#
    );
    assert_eq!(
        call(r#"{"id":11,"command":"maybe","payload":true}"#),
        r#"window.__RATTLEKIT__.resolve(11, true, JSON.parse("\"Some(true)\""))"#
    );
}

#[test]
fn vec_arg_is_the_payload() {
    assert_eq!(
        call(r#"{"id":12,"command":"total","payload":[1,2,3]}"#),
        r#"window.__RATTLEKIT__.resolve(12, true, JSON.parse("6"))"#
    );
}

#[test]
fn wrong_shape_payload_is_an_invalid_payload() {
    let response = call(r#"{"id":13,"command":"total","payload":{"values":[1]}}"#);
    assert!(response.contains("invalid payload"), "{response}");

    let response = call(r#"{"id":14,"command":"add","payload":"nope"}"#);
    assert!(response.contains("invalid payload"), "{response}");
}

#[test]
fn missing_field_is_an_invalid_payload() {
    let response = call(r#"{"id":4,"command":"add","payload":{"a":1}}"#);
    assert!(response.starts_with(
        r##"window.__RATTLEKIT__.resolve(4, false, JSON.parse("{\"code\":\"invalid_payload\",\"error\":\"invalid payload: "##
    ));
    assert!(response.contains("missing field `b`"), "{response}");
}

#[test]
fn wrong_type_is_an_invalid_payload() {
    let response = call(r#"{"id":5,"command":"add","payload":{"a":1,"b":"two"}}"#);
    assert!(response.contains("invalid payload"), "{response}");
    assert!(response.contains("invalid type"), "{response}");
}

/// The JSON as the escaped JS string literal the host splices in
/// (see `js_str` in the crate): quotes and backslashes escaped.
fn js_literal(value: &serde_json::Value) -> String {
    value.to_string().replace('\\', "\\\\").replace('"', "\\\"")
}

#[test]
fn err_maps_to_an_app_error() {
    let response = call(r#"{"id":6,"command":"save","payload":{"title":""}}"#);
    let payload = serde_json::json!({
        "error": "title is empty",
        "code": "String",
        "data": "title is empty",
    });
    assert_eq!(
        response,
        format!(
            r##"window.__RATTLEKIT__.resolve(6, false, JSON.parse("{}"))"##,
            js_literal(&payload)
        )
    );
}

#[test]
fn code_attribute_overrides_the_error_code() {
    let response = call(r#"{"id":15,"command":"load","payload":"x"}"#);
    let payload = serde_json::json!({
        "error": "note not found",
        "code": "note_not_found",
        "data": null,
    });
    assert_eq!(
        response,
        format!(
            r##"window.__RATTLEKIT__.resolve(15, false, JSON.parse("{}"))"##,
            js_literal(&payload)
        )
    );
}

#[test]
fn a_result_alias_is_accepted() {
    assert_eq!(
        call(r#"{"id":17,"command":"from_alias","payload":null}"#),
        r#"window.__RATTLEKIT__.resolve(17, true, JSON.parse("\"via alias\""))"#
    );
}

#[test]
fn without_the_attribute_the_code_is_the_short_type_name() {
    let response = call(r#"{"id":16,"command":"load_plain","payload":"x"}"#);
    // The payload is an escaped JSON string literal; decode it before matching.
    let literal = response
        .split_once(", false, JSON.parse(")
        .and_then(|(_, rest)| rest.strip_suffix("))"))
        .unwrap();
    let payload: String = serde_json::from_str(literal).unwrap();
    assert!(payload.contains(r#""code":"NotFound""#), "{response}");
}
