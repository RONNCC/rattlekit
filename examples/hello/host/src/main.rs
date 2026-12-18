use rattler::ipc::{Invoke, InvokeResponse};

fn greet(invoke: Invoke) -> InvokeResponse {
    let name = invoke
        .payload()
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("world");
    Ok(serde_json::json!({ "message": format!("Hello, {name}!") }))
}

fn main() -> rattler::Result<()> {
    rattler::Builder::new()
        .invoke_handler(rattler::generate_handler![greet])
        .run(rattler::generate_context!())
}
