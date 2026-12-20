use rattlekit::ipc::{Invoke, InvokeResponse};
use rattlekit::Manager;

/// App state, registered with `Builder::manage` and read inside `greet`.
struct Greeting {
    prefix: &'static str,
}

fn greet(invoke: Invoke, state: &Manager) -> InvokeResponse {
    let name = invoke
        .payload()
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("world");
    let greeting = state.state::<Greeting>();
    Ok(serde_json::json!({ "message": format!("{}, {name}!", greeting.prefix) }))
}

fn main() -> rattlekit::Result<()> {
    // One store, cloned into the handler so `greet` reads what `manage` inserted.
    let state = Manager::new();
    state.add_state(Greeting {
        prefix: "Hello",
    });
    rattlekit::Builder::new()
        .manager(state.clone())
        .invoke_handler(move |invoke: Invoke| greet(invoke, &state))
        .run(rattlekit::generate_context!())
}
