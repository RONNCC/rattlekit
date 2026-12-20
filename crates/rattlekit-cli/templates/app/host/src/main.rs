//! Host binary: opens the window and serves the UI over the RattleKit protocol.

use rattlekit::ipc::{Invoke, InvokeError, InvokeResponse};
use rattlekit::{generate_context, Builder};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct GreetArgs {
    name: String,
}

fn greet(invoke: Invoke) -> InvokeResponse {
    let args: GreetArgs = serde_json::from_value(invoke.payload().clone())
        .map_err(|e| InvokeError::InvalidPayload(e.to_string()))?;
    Ok(json!({ "message": format!("Hello, {}!", args.name) }))
}

fn main() {
    let result = Builder::new()
        .invoke_handler(|invoke: Invoke| match invoke.command() {
            "greet" => greet(invoke),
            _ => Err(InvokeError::CommandNotFound),
        })
        .run(generate_context!());
    if let Err(error) = result {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
