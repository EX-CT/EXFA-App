//! What the app remembers for itself, outside the library folder: where that folder is, and the language.
use crate::lang::Lang;
use serde_json::{json, Map, Value};
use std::{fs, path::{Path, PathBuf}};

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("EXFA").join("desktop.json"))
}

fn read() -> Map<String, Value> {
    file().and_then(|file| fs::read_to_string(file).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Not being able to remember is no reason to stop; the app then asks again next time.
fn remember(key: &str, value: Value) {
    let mut settings = read();
    settings.insert(key.to_owned(), value);
    if let Some(file) = file() {
        let _ = file.parent().map(fs::create_dir_all);
        let _ = fs::write(file, Value::Object(settings).to_string());
    }
}

pub fn library_path() -> Option<PathBuf> {
    read().get("library")?.as_str().map(PathBuf::from)
}
pub fn remember_library(path: &Path) {
    remember("library", json!(path));
}

pub fn lang() -> Lang {
    Lang::from_code(read().get("language").and_then(Value::as_str).unwrap_or_default())
}
pub fn remember_lang(lang: Lang) {
    remember("language", json!(lang.code()));
}

pub fn suggested_path() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("EXFA")
}
