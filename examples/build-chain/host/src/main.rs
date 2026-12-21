#[rattlekit::command]
fn ping(at: Option<u64>) -> Result<rattlekit::serde_json::Value, String> {
    Ok(rattlekit::serde_json::json!({ "at": at }))
}

fn main() -> rattlekit::Result<()> {
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![ping])
        .run(rattlekit::generate_context!())
}
