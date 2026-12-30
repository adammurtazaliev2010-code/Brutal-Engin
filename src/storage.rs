//! Persistent key-value storage for saves, high scores and settings.
//!
//! Values are anything `serde` can serialise; the file is plain JSON.
//!
//! ```ignore
//! let mut store = Storage::open("my_game");
//! store.set("highscore", &1200u32);
//! store.save().ok();
//! let best: u32 = store.get("highscore").unwrap_or(0);
//! ```

use serde::{de::DeserializeOwned, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static PLATFORM_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Set by the engine on Android to the app's private data directory.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn set_platform_dir(p: PathBuf) {
    let _ = PLATFORM_DIR.set(p);
}

/// Per-user data directory for the current OS (best effort, from environment variables).
pub fn data_dir(app_name: &str) -> PathBuf {
    if let Some(p) = PLATFORM_DIR.get() {
        return p.clone();
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")))
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join(app_name)
}

/// JSON key-value store backed by one file.
pub struct Storage {
    path: PathBuf,
    values: BTreeMap<String, serde_json::Value>,
}

impl Storage {
    /// Open (or start empty) the store `save.json` in the per-user data directory of `app_name`.
    pub fn open(app_name: &str) -> Self {
        Self::open_file(data_dir(app_name).join("save.json"))
    }

    /// Open a store at an explicit path. A missing or corrupt file gives an empty store.
    pub fn open_file(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let values = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, values }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Store a value in memory. Call [`Storage::save`] to write it to disk.
    pub fn set<T: Serialize>(&mut self, key: &str, value: &T) {
        if let Ok(v) = serde_json::to_value(value) {
            self.values.insert(key.to_owned(), v);
        }
    }

    /// Read a value; `None` if missing or of a different type.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_value(self.values.get(key)?.clone()).ok()
    }

    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    /// Write to disk. The file is replaced atomically so a crash cannot corrupt it.
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.values).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Player {
        name: String,
        level: u32,
        pos: (f32, f32),
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("brutal_storage_{}_{name}", std::process::id())).join("save.json")
    }

    #[test]
    fn roundtrip_through_disk() {
        let path = temp_path("roundtrip");
        let mut s = Storage::open_file(&path);
        s.set("score", &42u32);
        s.set("player", &Player { name: "Аня".into(), level: 3, pos: (1.5, -2.0) });
        s.save().unwrap();

        let s2 = Storage::open_file(&path);
        assert_eq!(s2.get::<u32>("score"), Some(42));
        assert_eq!(s2.get::<Player>("player"), Some(Player { name: "Аня".into(), level: 3, pos: (1.5, -2.0) }));
        assert_eq!(s2.get::<u32>("missing"), None);
        assert_eq!(s2.get::<String>("score"), None); // wrong type
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupt_file_gives_empty_store() {
        let path = temp_path("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ this is not json").unwrap();
        let s = Storage::open_file(&path);
        assert_eq!(s.get::<u32>("x"), None);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn remove_deletes_key() {
        let mut s = Storage::open_file(temp_path("remove"));
        s.set("a", &1);
        s.remove("a");
        assert_eq!(s.get::<i32>("a"), None);
    }
}
