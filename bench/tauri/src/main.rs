#[tauri::command]
fn greet(name: String) -> String {
    // measure.py waits for this line: the page has loaded and IPC works.
    eprintln!("BENCH_GREET {name}");
    format!("Hello, {name}!")
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![greet])
        .run(tauri::generate_context!())
        .expect("run tauri app");
}
