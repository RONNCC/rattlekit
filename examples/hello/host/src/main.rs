use std::sync::atomic::{AtomicU64, Ordering};

use rattlekit::ipc::{Invoke, InvokeResponse};
use rattlekit::Manager;

/// App state, registered with `Builder::manage` and read inside `greet`.
struct Greeting {
    prefix: &'static str,
}

static TICKS: AtomicU64 = AtomicU64::new(0);

fn greet(invoke: Invoke, state: &Manager) -> InvokeResponse {
    let name = invoke
        .payload()
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("world");
    let greeting = state.state::<Greeting>();
    // One command, one event: every greet pushes one tick to the page.
    let n = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = rattlekit::event::emit_to_frontend("tick", serde_json::json!({ "n": n }));
    Ok(serde_json::json!({ "message": format!("{}, {name}!", greeting.prefix) }))
}

fn main() -> rattlekit::Result<()> {
    // One store, cloned into the handler so `greet` reads what `manage` inserted.
    let state = Manager::new();
    state.add_state(Greeting { prefix: "Hello" });
    rattlekit::Builder::new()
        .manager(state.clone())
        .invoke_handler(move |invoke: Invoke| greet(invoke, &state))
        .run(rattlekit::generate_context!())
}
