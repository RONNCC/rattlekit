use rattlekit::abi::Backend;
use rattlekit::ipc::CommandHandler;
use rattlekit::{serde_json::json, Invoke};

fn main() {
    let backend = Backend::new();
    let invoke = Invoke::new(1, "greet", json!({ "name": "world" }));
    let response = backend.handle(invoke);
    match response {
        Ok(value) => println!("{value}"),
        Err(err) => {
            eprintln!("backend error: {err:?}");
            backend.shutdown();
            std::process::exit(1);
        }
    }
    backend.shutdown();
}
