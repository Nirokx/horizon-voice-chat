//! The voice chat's settings in its own file, `voicechat.txt` in the mod's data folder
//! (`horizon-mods/.horizon-mod-data/voicechat/`), one `key=value` a line.
//!
//! 1.0.1 kept them through the game's old `native_setting`/`native_set_setting` helpers, which
//! Horizon removed after 2026-11-08; the mod API's settings need a registered mod, which a
//! mixin-only build has not. So the engine keeps them itself.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

struct Store {
    path: Option<PathBuf>,
    values: BTreeMap<String, String>,
}

static STORE: LazyLock<Mutex<Store>> =
    LazyLock::new(|| Mutex::new(Store { path: None, values: BTreeMap::new() }));

/// Where the file is: `<dir>/voicechat.txt`. Read once; later calls are ignored.
pub fn open(dir: PathBuf) {
    let mut s = STORE.lock().unwrap();
    if s.path.is_some() {
        return;
    }
    let path = dir.join("voicechat.txt");
    if let Ok(text) = std::fs::read_to_string(&path) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                s.values.insert(k.trim().to_owned(), v.trim().to_owned());
            }
        }
    }
    s.path = Some(path);
    let pick = |k: &str| s.values.get(k).filter(|v| !v.is_empty()).cloned();
    *crate::audio::CHOSEN.lock().unwrap() = [pick("input_device"), pick("output_device")];
}

/// The folder `open` was given (the mod's data folder), once it was.
pub fn dir() -> Option<PathBuf> {
    STORE.lock().unwrap().path.as_ref().and_then(|p| p.parent().map(PathBuf::from))
}

/// A setting's text, as the engine reads it.
pub fn get(key: &str) -> Option<String> {
    STORE.lock().unwrap().values.get(key).cloned()
}

/// Keeps a setting and writes the file.
pub fn set(key: &str, value: &str) {
    let mut s = STORE.lock().unwrap();
    if s.values.get(key).map(String::as_str) == Some(value) {
        return;
    }
    s.values.insert(key.to_owned(), value.to_owned());
    if let Some(path) = &s.path {
        let text: String = s.values.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

/// `load` with the stored settings.
pub fn load() {
    super::load(&get);
}

/// Writes what the engine asked to keep.
pub fn save() {
    for (k, v) in super::take_store() {
        set(&k, &v);
    }
}
