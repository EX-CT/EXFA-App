//! What the app remembers for itself, outside the library folder: where that folder is.
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("EXFA").join("desktop.json"))
}

pub fn library_path() -> Option<PathBuf> {
    let settings: Value = serde_json::from_str(&fs::read_to_string(file()?).ok()?).ok()?;
    settings["library"].as_str().map(PathBuf::from)
}

/// Not being able to remember is no reason to stop; the app then asks again next time.
pub fn remember_library(path: &std::path::Path) {
    if let Some(file) = file() {
        let _ = file.parent().map(fs::create_dir_all);
        let _ = fs::write(file, json!({ "library": path }).to_string());
    }
}

pub fn suggested_path() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("EXFA")
}
