#[rattlekit::command(payload = "object")]
fn greet(name: String) -> Result<String, String> {
    // measure.py waits for this line: the page has loaded and IPC works.
    eprintln!("BENCH_GREET {name}");
    Ok(format!("Hello, {name}!"))
}

fn main() -> rattlekit::Result<()> {
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![greet])
        .run(rattlekit::generate_context!())
}
