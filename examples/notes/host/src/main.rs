//! Notes app host: a small persisted note store behind the RattleKit IPC bridge.
//!
//! State lives in one `Mutex` and is written to `notes.json` in the working
//! directory after every change, so notes survive a restart.

use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rattler::ipc::{Invoke, InvokeError, InvokeResponse};
use serde_json::{json, Value};

#[derive(Clone)]
struct Note {
    id: u64,
    title: String,
    body: String,
    /// Milliseconds since the Unix epoch.
    created: u64,
    updated: u64,
}

struct Store {
    next_id: u64,
    notes: Vec<Note>,
}

static STORE: Mutex<Store> = Mutex::new(Store { next_id: 1, notes: Vec::new() });

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn data_file() -> PathBuf {
    std::env::current_dir().unwrap_or_default().join("notes.json")
}

fn parse_note(v: &Value) -> Option<Note> {
    Some(Note {
        id: v.get("id")?.as_u64()?,
        title: v.get("title")?.as_str()?.to_string(),
        body: v.get("body")?.as_str()?.to_string(),
        created: v.get("created")?.as_u64()?,
        updated: v.get("updated")?.as_u64()?,
    })
}

fn parse_store(v: &Value) -> Store {
    let notes: Vec<Note> = v
        .get("notes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_note).collect())
        .unwrap_or_default();
    let max = notes.iter().map(|n: &Note| n.id).max().unwrap_or(0);
    let next_id = v.get("next_id").and_then(Value::as_u64).unwrap_or(max + 1).max(max + 1);
    Store { next_id, notes }
}

fn write_file(store: &Store) -> Result<(), InvokeError> {
    let notes: Vec<Value> = store
        .notes
        .iter()
        .map(|n| {
            json!({
                "id": n.id,
                "title": n.title,
                "body": n.body,
                "created": n.created,
                "updated": n.updated,
            })
        })
        .collect();
    let text = json!({ "next_id": store.next_id, "notes": notes }).to_string();
    fs::write(data_file(), text)
        .map_err(|e| InvokeError::InvalidPayload(format!("cannot write notes: {e}")))
}

/// Loads the store from disk, seeding three notes when there is no file yet.
/// Runs once at startup; later failures keep the in-memory store.
fn load() {
    let Ok(mut guard) = STORE.lock() else { return };
    if let Ok(text) = fs::read_to_string(data_file()) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            *guard = parse_store(&v);
            return;
        }
    }
    let t = now_ms();
    let seeds = [
        (
            "Welcome to Notes",
            "Everything you write is saved to notes.json in the folder the app runs from.\n\nType in the editor and the dot in the header tells you when it is on disk.",
        ),
        (
            "Reading list",
            "Things to look at this week:\n\n- the RattleKit docs\n- examples/instrument\n- the window resize notes",
        ),
        (
            "Groceries",
            "oat milk\nlemons\nrye bread\ncoffee beans",
        ),
    ];
    let mut store = Store { next_id: 1, notes: Vec::new() };
    for (i, (title, body)) in seeds.iter().enumerate() {
        let id = store.next_id;
        store.next_id += 1;
        let stamp = t.saturating_sub((seeds.len() - i) as u64 * 60_000);
        store.notes.push(Note {
            id,
            title: title.to_string(),
            body: body.to_string(),
            created: stamp,
            updated: stamp,
        });
    }
    if write_file(&store).is_ok() {
        *guard = store;
    }
}

fn summary(n: &Note) -> Value {
    json!({
        "id": n.id,
        "title": n.title,
        "snippet": n.body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect::<String>(),
        "updated": n.updated,
    })
}

fn detail(n: &Note) -> Value {
    json!({ "id": n.id, "title": n.title, "body": n.body, "created": n.created, "updated": n.updated })
}

/// Sorted newest first, optionally filtered by query over title and body.
fn listing(notes: &[Note], query: &str) -> Vec<Value> {
    let q = query.to_lowercase();
    let mut hits: Vec<&Note> = notes
        .iter()
        .filter(|n| {
            q.is_empty()
                || n.title.to_lowercase().contains(&q)
                || n.body.to_lowercase().contains(&q)
        })
        .collect();
    hits.sort_by(|a, b| b.updated.cmp(&a.updated));
    hits.iter().map(|n| summary(n)).collect()
}

fn field(invoke: &Invoke, key: &str) -> String {
    invoke.payload().get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn id_of(invoke: &Invoke) -> Result<u64, InvokeError> {
    invoke
        .payload()
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| InvokeError::InvalidPayload("missing note id".into()))
}

fn notes_list(_invoke: Invoke) -> InvokeResponse {
    let store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    Ok(json!(listing(&store.notes, "")))
}

fn notes_search(invoke: Invoke) -> InvokeResponse {
    let query = field(&invoke, "query");
    let store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    Ok(json!(listing(&store.notes, &query)))
}

fn note_get(invoke: Invoke) -> InvokeResponse {
    let id = id_of(&invoke)?;
    let store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    store
        .notes
        .iter()
        .find(|n| n.id == id)
        .map(detail)
        .ok_or_else(|| InvokeError::InvalidPayload(format!("no note {id}")))
}

fn note_create(_invoke: Invoke) -> InvokeResponse {
    let mut store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    let id = store.next_id;
    store.next_id += 1;
    let t = now_ms();
    store.notes.push(Note {
        id,
        title: String::new(),
        body: String::new(),
        created: t,
        updated: t,
    });
    let created = store.notes.last().cloned().expect("just pushed");
    write_file(&store)?;
    Ok(detail(&created))
}

fn note_save(invoke: Invoke) -> InvokeResponse {
    let id = id_of(&invoke)?;
    let title = field(&invoke, "title");
    let body = field(&invoke, "body");
    let mut store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    let note = store
        .notes
        .iter_mut()
        .find(|n| n.id == id)
        .ok_or_else(|| InvokeError::InvalidPayload(format!("no note {id}")))?;
    note.title = title;
    note.body = body;
    note.updated = now_ms();
    let saved = note.clone();
    write_file(&store)?;
    Ok(json!({ "saved": true, "updated": saved.updated }))
}

fn note_delete(invoke: Invoke) -> InvokeResponse {
    let id = id_of(&invoke)?;
    let mut store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    let before = store.notes.len();
    store.notes.retain(|n| n.id != id);
    if store.notes.len() == before {
        return Err(InvokeError::InvalidPayload(format!("no note {id}")));
    }
    write_file(&store)?;
    Ok(json!({ "deleted": id }))
}

fn main() -> rattler::Result<()> {
    load();
    rattler::Builder::new()
        .invoke_handler(rattler::generate_handler![
            notes_list,
            note_get,
            note_create,
            note_save,
            note_delete,
            notes_search
        ])
        .run(rattler::generate_context!())
}
