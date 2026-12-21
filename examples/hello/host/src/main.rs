use std::sync::atomic::{AtomicU64, Ordering};

use rattlekit::Manager;

/// App state, registered with `Builder::manage` and injected into `greet`.
struct Greeting {
    prefix: &'static str,
}

static TICKS: AtomicU64 = AtomicU64::new(0);

// `state` is injected, not read from the payload: only `name` is payload, so
// the UI's `{ name }` object is the payload (one argument would be the bare
// value, hence the explicit shape).
#[rattlekit::command(payload = "object")]
fn greet(state: &Manager, name: Option<String>) -> Result<serde_json::Value, String> {
    let name = name.as_deref().unwrap_or("world");
    let greeting = state.state::<Greeting>();
    // One command, one event: every greet pushes one tick to the page.
    let n = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = rattlekit::event::emit_to_frontend("tick", serde_json::json!({ "n": n }));
    Ok(serde_json::json!({ "message": format!("{}, {name}!", greeting.prefix) }))
}

fn main() -> rattlekit::Result<()> {
    rattlekit::Builder::new()
        .manage(Greeting { prefix: "Hello" })
        .invoke_handler(rattlekit::generate_handler![greet])
        .run(rattlekit::generate_context!())
}
