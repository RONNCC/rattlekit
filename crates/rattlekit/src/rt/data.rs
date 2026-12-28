//! JSON values and a persisted key-value store for Rattle apps, which have no
//! serialization library of their own.

use std::path::PathBuf;

use crate::serde_json::{self, Map, Value};

/// A JSON value Rattle code can build or read.
#[derive(Debug, Clone, Default)]
pub struct Json(pub(super) Value);

pub(super) fn text_at<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Numbers typed into a field arrive as strings, so both forms parse.
pub(super) fn int_at(value: &Value, key: &str, default: i64) -> i64 {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

pub(super) fn float_at(value: &Value, key: &str, default: f64) -> f64 {
    match value.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

pub(super) fn flag_at(value: &Value, key: &str) -> bool {
    matches!(value.get(key), Some(Value::Bool(true)))
}

impl Json {
    /// An empty object.
    pub fn object() -> Self {
        Self(Value::Object(Map::new()))
    }

    /// An empty array.
    pub fn array() -> Self {
        Self(Value::Array(Vec::new()))
    }

    /// Parses `text`; anything that is not JSON becomes `null`.
    pub fn parse(text: &str) -> Self {
        Self(serde_json::from_str(text).unwrap_or(Value::Null))
    }

    fn set(json: &mut Self, key: &str, value: Value) {
        if let Value::Object(map) = &mut json.0 {
            map.insert(key.to_owned(), value);
        }
    }

    fn push(json: &mut Self, value: Value) {
        if let Value::Array(items) = &mut json.0 {
            items.push(value);
        }
    }

    pub fn set_text(json: &mut Self, key: &str, value: &str) {
        Self::set(json, key, value.into());
    }

    pub fn set_int(json: &mut Self, key: &str, value: i64) {
        Self::set(json, key, value.into());
    }

    pub fn set_flag(json: &mut Self, key: &str, value: bool) {
        Self::set(json, key, value.into());
    }

    pub fn set_json(json: &mut Self, key: &str, value: Self) {
        Self::set(json, key, value.0);
    }

    pub fn push_text(json: &mut Self, value: &str) {
        Self::push(json, value.into());
    }

    pub fn push_int(json: &mut Self, value: i64) {
        Self::push(json, value.into());
    }

    pub fn push_json(json: &mut Self, value: Self) {
        Self::push(json, value.0);
    }

    /// The string at `key`, or `""`.
    pub fn text<'a>(json: &'a Self, key: &str) -> &'a str {
        text_at(&json.0, key)
    }

    /// The whole number at `key`, or `default`.
    pub fn int(json: &Self, key: &str, default: i64) -> i64 {
        int_at(&json.0, key, default)
    }

    /// Whether `key` is `true`.
    pub fn flag(json: &Self, key: &str) -> bool {
        flag_at(&json.0, key)
    }

    /// The value under `key`, to walk into nested objects; `null` if there is
    /// none.
    pub fn get(json: &Self, key: &str) -> Self {
        Json(json.0.get(key).cloned().unwrap_or(Value::Null))
    }

    /// The number of items in an array or keys in an object.
    pub fn len(json: &Self) -> usize {
        match &json.0 {
            Value::Array(items) => items.len(),
            Value::Object(map) => map.len(),
            _ => 0,
        }
    }

    /// A copy of item `index` of an array, or `null`.
    pub fn item(json: &Self, index: usize) -> Self {
        Self(json.0.get(index).cloned().unwrap_or(Value::Null))
    }
}

/// Strings saved to `store.json` in the app's data directory on every change.
/// Lists are numbered keys, or a JSON array kept in one value.
#[derive(Debug, Default)]
pub struct Store {
    path: Option<PathBuf>,
    values: Map<String, Value>,
}

impl Store {
    /// Opens the store for `app_id` (for example `com.example.todo`). A store
    /// that cannot be located or read still works, in memory only.
    pub fn open(app_id: &str) -> Self {
        let safe =
            !app_id.is_empty() && app_id != "." && app_id != ".." && !app_id.contains(['/', '\\']);
        let path = safe
            .then(|| crate::app::data_dir(app_id))
            .flatten()
            .map(|dir| dir.join("store.json"));
        if path.is_none() {
            eprintln!("rattlekit: no data directory for {app_id:?}; values will not be saved");
        }
        Self::at(path)
    }

    fn at(path: Option<PathBuf>) -> Self {
        let values = match path.as_ref().map(std::fs::read_to_string) {
            Some(Ok(text)) => match serde_json::from_str::<Map<String, Value>>(&text) {
                Ok(values) => values,
                Err(error) => {
                    // Keep the unreadable file: the next write would erase it.
                    let from = path.as_ref().expect("read from a path");
                    let backup = from.with_extension("json.bak");
                    eprintln!(
                        "rattlekit: {} is not a store ({error}); moving it to {}",
                        from.display(),
                        backup.display()
                    );
                    let _ = std::fs::rename(from, backup);
                    Map::new()
                }
            },
            _ => Map::new(),
        };
        Self { path, values }
    }

    /// Writes through a temporary file, so a crash leaves the old data.
    fn save(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let temporary = path.with_extension("json.tmp");
            std::fs::write(&temporary, Value::Object(self.values.clone()).to_string())?;
            std::fs::rename(temporary, path)
        };
        match write() {
            Ok(()) => true,
            Err(error) => {
                eprintln!("rattlekit: cannot save {}: {error}", path.display());
                false
            }
        }
    }

    /// The value at `key`, or `""`.
    pub fn get<'a>(store: &'a Self, key: &str) -> &'a str {
        store.values.get(key).and_then(Value::as_str).unwrap_or("")
    }

    pub fn has(store: &Self, key: &str) -> bool {
        store.values.contains_key(key)
    }

    /// Saves `value`; `false` if it could not be written to disk.
    pub fn set(store: &mut Self, key: &str, value: &str) -> bool {
        store.values.insert(key.to_owned(), value.into());
        store.save()
    }

    /// The whole number at `key`, or `default`.
    pub fn get_int(store: &Self, key: &str, default: i64) -> i64 {
        Self::get(store, key).parse().unwrap_or(default)
    }

    pub fn set_int(store: &mut Self, key: &str, value: i64) -> bool {
        Self::set(store, key, &value.to_string())
    }

    /// The JSON saved at `key`, or `null`.
    pub fn get_json(store: &Self, key: &str) -> Json {
        Json(store.values.get(key).cloned().unwrap_or(Value::Null))
    }

    /// Saves a list or an object under one key.
    pub fn set_json(store: &mut Self, key: &str, value: &Json) -> bool {
        store.values.insert(key.to_owned(), value.0.clone());
        store.save()
    }

    pub fn remove(store: &mut Self, key: &str) -> bool {
        store.values.remove(key);
        store.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_reads_json() {
        let mut item = Json::object();
        Json::set_text(&mut item, "title", "a \"quoted\" one");
        Json::set_int(&mut item, "n", 3);
        let mut list = Json::array();
        Json::push_json(&mut list, item);
        let parsed = Json::parse(&list.0.to_string());
        assert_eq!(Json::len(&parsed), 1);
        let first = Json::item(&parsed, 0);
        assert_eq!(Json::text(&first, "title"), "a \"quoted\" one");
        assert_eq!(Json::int(&first, "n", 0), 3);
        assert_eq!(Json::int(&first, "missing", 7), 7);
        assert_eq!(Json::len(&Json::parse("not json")), 0);
    }

    #[test]
    fn a_store_survives_reopening_and_keeps_a_broken_file() {
        let dir = std::env::temp_dir().join(format!("rattlekit-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("store.json");
        let mut store = Store::at(Some(path.clone()));
        assert!(Store::set(&mut store, "name", "Ada"));
        assert!(Store::set_int(&mut store, "count", 4));
        let mut list = Json::array();
        Json::push_int(&mut list, 5);
        assert!(Store::set_json(&mut store, "list", &list));
        let store = Store::at(Some(path.clone()));
        assert_eq!(Json::len(&Store::get_json(&store, "list")), 1);
        assert_eq!(Store::get(&store, "name"), "Ada");
        assert_eq!(Store::get_int(&store, "count", 0), 4);

        std::fs::write(&path, "{ broken").unwrap();
        let store = Store::at(Some(path.clone()));
        assert!(!Store::has(&store, "name"));
        assert_eq!(
            std::fs::read_to_string(path.with_extension("json.bak")).unwrap(),
            "{ broken"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
