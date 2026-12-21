//! Notes app host: a small persisted note store behind the RattleKit IPC bridge.
//!
//! State lives in one `Mutex` and is written to `notes.json` in the working
//! directory after every change, so notes survive a restart. Writes go through
//! `notes.json.tmp` and a rename, so a crash never leaves half a file behind.

use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rattlekit::ipc::{Invoke, InvokeError, InvokeResponse};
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

static STORE: Mutex<Store> = Mutex::new(Store {
    next_id: 1,
    notes: Vec::new(),
});

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The data file lives in the working directory: the `dirs` crate is not a
/// dependency here, so there is no per-user data directory to fall back to.
fn data_file() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_default()
        .join("notes.json")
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

fn parse_store(v: &Value) -> (Store, usize) {
    let entries = v
        .get("notes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let notes: Vec<Note> = entries.iter().filter_map(parse_note).collect();
    let skipped = entries.len() - notes.len();
    let max = notes.iter().map(|n: &Note| n.id).max().unwrap_or(0);
    let next_id = v
        .get("next_id")
        .and_then(Value::as_u64)
        .unwrap_or(max + 1)
        .max(max + 1);
    (Store { next_id, notes }, skipped)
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
    let path = data_file();
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)
        .and_then(|()| fs::rename(&tmp, &path))
        .map_err(|e| InvokeError::InvalidPayload(format!("cannot write notes: {e}")))
}

/// Loads the store from disk, seeding three notes only when there is no file
/// yet. A file that exists but does not parse is moved to `notes.json.bak` and
/// reported; it is never overwritten. Runs once at startup.
fn load() -> Result<(), String> {
    let path = data_file();
    let mut guard = STORE
        .lock()
        .map_err(|_| "notes store is poisoned".to_string())?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            seed(&mut guard);
            return Ok(());
        }
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let parsed = serde_json::from_str::<Value>(&text)
        .ok()
        .filter(|v| v.get("notes").and_then(Value::as_array).is_some());
    match parsed {
        Some(v) => {
            let (store, skipped) = parse_store(&v);
            if skipped > 0 {
                eprintln!(
                    "notes: skipped {skipped} unreadable entries in {}",
                    path.display()
                );
            }
            *guard = store;
            Ok(())
        }
        None => {
            let backup = path.with_extension("json.bak");
            fs::rename(&path, &backup).map_err(|e| {
                format!(
                    "cannot move {} to {}: {e}",
                    path.display(),
                    backup.display()
                )
            })?;
            Err(format!(
                "{} is not valid notes data; moved it to {}",
                path.display(),
                backup.display()
            ))
        }
    }
}

/// Three starter notes, stamped a minute apart so the list has an order.
fn seed(store: &mut Store) {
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
    if write_file(store).is_err() {
        // Keep the seeds in memory even if they could not be written.
        eprintln!("notes: could not write the starter notes");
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
    invoke
        .payload()
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn id_of(invoke: &Invoke) -> Result<u64, InvokeError> {
    invoke
        .payload()
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| InvokeError::InvalidPayload("missing note id".into()))
}

#[rattlekit::command(raw)]
fn notes_list(_invoke: Invoke) -> InvokeResponse {
    let store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    Ok(json!(listing(&store.notes, "")))
}

#[rattlekit::command(raw)]
fn notes_search(invoke: Invoke) -> InvokeResponse {
    let query = field(&invoke, "query");
    let store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    Ok(json!(listing(&store.notes, &query)))
}

#[rattlekit::command(raw)]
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

#[rattlekit::command(raw)]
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
    if let Err(e) = write_file(&store) {
        store.notes.pop();
        store.next_id = id;
        return Err(e);
    }
    Ok(detail(&created))
}

#[rattlekit::command(raw)]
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
    let previous = (note.title.clone(), note.body.clone(), note.updated);
    note.title = title;
    note.body = body;
    note.updated = now_ms();
    let saved = note.clone();
    if let Err(e) = write_file(&store) {
        if let Some(n) = store.notes.iter_mut().find(|n| n.id == id) {
            n.title = previous.0;
            n.body = previous.1;
            n.updated = previous.2;
        }
        return Err(e);
    }
    Ok(json!({ "saved": true, "updated": saved.updated }))
}

#[rattlekit::command(raw)]
fn note_delete(invoke: Invoke) -> InvokeResponse {
    let id = id_of(&invoke)?;
    let mut store = STORE.lock().map_err(|_| InvokeError::Backend)?;
    let index = store
        .notes
        .iter()
        .position(|n| n.id == id)
        .ok_or_else(|| InvokeError::InvalidPayload(format!("no note {id}")))?;
    let removed = store.notes.remove(index);
    if let Err(e) = write_file(&store) {
        store.notes.insert(index, removed);
        return Err(e);
    }
    Ok(json!({ "deleted": id }))
}

fn main() -> rattlekit::Result<()> {
    if let Err(error) = load() {
        eprintln!("notes: {error}");
    }
    rattlekit::Builder::new()
        .invoke_handler(rattlekit::generate_handler![
            notes_list,
            note_get,
            note_create,
            note_save,
            note_delete,
            notes_search
        ])
        .run(rattlekit::generate_context!())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_store_counts_unreadable_entries() {
        let v = json!({
            "next_id": 3,
            "notes": [
                { "id": 1, "title": "a", "body": "b", "created": 1, "updated": 2 },
                { "id": "not a number" },
                { "title": "no id" }
            ]
        });
        let (store, skipped) = parse_store(&v);
        assert_eq!(store.notes.len(), 1);
        assert_eq!(skipped, 2);
        assert_eq!(store.next_id, 3);
    }
}
