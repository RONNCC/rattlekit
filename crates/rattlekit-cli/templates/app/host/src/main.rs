//! Host binary: opens the window and serves the UI over the RattleKit protocol.

use rattlekit::{generate_context, Builder};

// The payload is deserialized into the arguments and injected state is not
// part of it: `name` is the whole payload, `{"name": "..."}`.
#[rattlekit::command]
fn greet(name: String) -> Result<rattlekit::serde_json::Value, String> {
    Ok(rattlekit::serde_json::json!({ "message": format!("Hello, {name}!") }))
}

fn main() {
    let result = Builder::new()
        .invoke_handler(rattlekit::generate_handler![greet])
        .run(generate_context!());
    if let Err(error) = result {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
