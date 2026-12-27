//! Notes app host: a small persisted note store behind the RattleKit IPC bridge.
//!
//! State lives in one `Mutex` and is written to `notes.json` in the app data
//! directory after every change, so notes survive a restart. Writes go through
//! `notes.json.tmp` and a rename, so a crash never leaves half a file behind.

use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rattlekit::serde_json::{json, Value};
use rattlekit::Manager;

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

/// The notes, managed by the app and injected into every command, plus the
/// data directory they persist to (resolved once the app handle exists).
struct Notes(Mutex<Store>, std::sync::OnceLock<PathBuf>);

impl Notes {
    fn new() -> Self {
        Self(
            Mutex::new(Store {
                next_id: 1,
                notes: Vec::new(),
            }),
            std::sync::OnceLock::new(),
        )
    }

    /// The data directory, resolved once from the app handle in `on_setup`.
    fn dir(&self) -> &PathBuf {
        self.1.get().expect("on_setup resolves the data dir")
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Store>, String> {
        self.0
            .lock()
            .map_err(|_| "notes store is poisoned".to_string())
    }
}

fn store(manager: &Manager) -> std::sync::Arc<Notes> {
    manager.state::<Notes>()
}

/// Resolves the data directory once the app handle exists, then loads.
fn prepare(handle: &rattlekit::AppHandle, notes: std::sync::Arc<Notes>) {
    match handle.app_data_dir() {
        Ok(dir) => {
            let _ = notes.1.set(dir);
        }
        Err(error) => eprintln!("notes: cannot resolve the data directory: {error}"),
    }
    if let Err(error) = load(&notes) {
        eprintln!("notes: {error}");
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The data file lives in the app's data directory, keyed by its identifier:
/// the host resolves it from `AppHandle::app_data_dir()` before loading.
fn data_file(notes: &Notes) -> PathBuf {
    notes.dir().join("notes.json")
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

fn write_file(notes: &Notes, store: &Store) -> Result<(), String> {
    let entries: Vec<Value> = store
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
    let text = json!({ "next_id": store.next_id, "notes": entries }).to_string();
    let path = data_file(notes);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)
        .and_then(|()| fs::rename(&tmp, &path))
        .map_err(|e| format!("cannot write notes: {e}"))
}

/// Loads the store from disk, seeding three notes only when there is no file
/// yet. A file that exists but does not parse is moved to `notes.json.bak` and
/// reported; it is never overwritten. Runs once at startup, before the app
/// dispatches any command.
fn load(notes: &Notes) -> Result<(), String> {
    let path = data_file(notes);
    let mut guard = notes
        .0
        .lock()
        .map_err(|_| "notes store is poisoned".to_string())?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            seed(notes, &mut guard);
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
fn seed(notes: &Notes, store: &mut Store) {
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
    if write_file(notes, store).is_err() {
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

#[rattlekit::command]
fn notes_list(state: &Manager) -> Result<Value, String> {
    let shared = store(state);
    let store = shared.lock()?;
    Ok(json!(listing(&store.notes, "")))
}

#[rattlekit::command]
fn notes_search(state: &Manager, query: Option<String>) -> Result<Value, String> {
    let query = query.unwrap_or_default();
    let shared = store(state);
    let store = shared.lock()?;
    Ok(json!(listing(&store.notes, &query)))
}

#[rattlekit::command]
fn note_get(state: &Manager, id: u64) -> Result<Value, String> {
    let shared = store(state);
    let store = shared.lock()?;
    store
        .notes
        .iter()
        .find(|n| n.id == id)
        .map(detail)
        .ok_or_else(|| format!("no note {id}"))
}

#[rattlekit::command]
fn note_create(state: &Manager) -> Result<Value, String> {
    let shared = store(state);
    let mut store = shared.lock()?;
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
    if let Err(e) = write_file(&shared, &store) {
        store.notes.pop();
        store.next_id = id;
        return Err(e);
    }
    Ok(detail(&created))
}

#[rattlekit::command]
fn note_save(state: &Manager, id: u64, title: String, body: String) -> Result<Value, String> {
    let shared = store(state);
    let mut store = shared.lock()?;
    let note = store
        .notes
        .iter_mut()
        .find(|n| n.id == id)
        .ok_or_else(|| format!("no note {id}"))?;
    let previous = (note.title.clone(), note.body.clone(), note.updated);
    note.title = title;
    note.body = body;
    note.updated = now_ms();
    let saved = note.clone();
    if let Err(e) = write_file(&shared, &store) {
        if let Some(n) = store.notes.iter_mut().find(|n| n.id == id) {
            n.title = previous.0;
            n.body = previous.1;
            n.updated = previous.2;
        }
        return Err(e);
    }
    Ok(json!({ "saved": true, "updated": saved.updated }))
}

#[rattlekit::command]
fn note_delete(state: &Manager, id: u64) -> Result<Value, String> {
    let shared = store(state);
    let mut store = shared.lock()?;
    let index = store
        .notes
        .iter()
        .position(|n| n.id == id)
        .ok_or_else(|| format!("no note {id}"))?;
    let removed = store.notes.remove(index);
    if let Err(e) = write_file(&shared, &store) {
        store.notes.insert(index, removed);
        return Err(e);
    }
    Ok(json!({ "deleted": id }))
}

fn main() -> rattlekit::Result<()> {
    rattlekit::Builder::new()
        // Managed by value: commands look the store up as `state::<Notes>()`.
        .manage(Notes::new())
        .on_setup(|handle, manager| prepare(handle, manager.state::<Notes>()))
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
