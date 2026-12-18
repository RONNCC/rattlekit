use rattler::ipc::{Invoke, InvokeResponse};

fn ping(invoke: Invoke) -> InvokeResponse {
    Ok(invoke.payload().clone())
}

fn main() -> rattler::Result<()> {
    rattler::Builder::new()
        .invoke_handler(rattler::generate_handler![ping])
        .run(rattler::generate_context!())
}
