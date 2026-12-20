use rattlekit::ipc::{Invoke, InvokeResponse};

#[rattlekit::command(raw)]
fn ping(invoke: Invoke) -> InvokeResponse {
    Ok(invoke.payload().clone())
}

fn main() -> rattlekit::Result<()> {
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![ping])
        .run(rattlekit::generate_context!())
}
