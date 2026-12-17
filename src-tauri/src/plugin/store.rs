//! プラグインのコードと保存領域のファイル(Issue #559)。`<dir>/<id>.js` と `<dir>/<id>.storage.json`。

use super::engine::Cancel;
use super::manifest::valid_id;
use serde_json::{Map, Value};
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX_STORAGE_BYTES: usize = 64 * 1024;

pub struct PluginFiles {
    dir: PathBuf,
    /// 保存領域の読み書きと削除を直列にする。
    lock: Mutex<()>,
}

impl PluginFiles {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::new(()),
        }
    }

    fn path(&self, id: &str, suffix: &str) -> io::Result<PathBuf> {
        if !valid_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad plugin id"));
        }
        Ok(self.dir.join(format!("{id}.{suffix}")))
    }

    /// 途中で切れたファイルが残らないように、別名に書いてから置き換える。
    fn replace(&self, path: PathBuf, bytes: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)
    }

    pub fn read_source(&self, id: &str) -> io::Result<String> {
        std::fs::read_to_string(self.path(id, "js")?)
    }

    pub fn write_source(&self, id: &str, source: &str) -> io::Result<()> {
        let path = self.path(id, "js")?;
        self.replace(path, source.as_bytes())
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        let paths = [self.path(id, "js")?, self.path(id, "storage.json")?];
        let _guard = self.lock.lock().unwrap();
        for path in paths {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    fn load_storage(&self, id: &str) -> Result<Map<String, Value>, String> {
        let path = self.path(id, "storage.json").map_err(|e| e.to_string())?;
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn storage_get(&self, id: &str, key: &str) -> Result<Value, String> {
        let _guard = self.lock.lock().unwrap();
        Ok(self.load_storage(id)?.remove(key).unwrap_or(Value::Null))
    }

    pub fn storage_set(
        &self,
        id: &str,
        key: &str,
        value: Value,
        cancel: &Cancel,
    ) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        // ロックを取ってから確かめる: 中断(無効化・削除)の後に書いて、消したファイルを作り直さない。
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let mut map = self.load_storage(id)?;
        map.insert(key.to_string(), value);
        let bytes = serde_json::to_vec(&map).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_STORAGE_BYTES {
            return Err("storage limit exceeded".into());
        }
        let path = self.path(id, "storage.json").map_err(|e| e.to_string())?;
        self.replace(path, &bytes).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files() -> PluginFiles {
        PluginFiles::new(
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4())),
        )
    }

    #[test]
    fn source_round_trip_and_remove() {
        let f = files();
        f.write_source("a", "one").unwrap();
        f.write_source("a", "two").unwrap();
        assert_eq!(f.read_source("a").unwrap(), "two");
        f.storage_set("a", "k", json!(1), &Cancel::default())
            .unwrap();
        f.remove("a").unwrap();
        assert!(f.read_source("a").is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!(null));
        f.remove("a").unwrap();
    }

    #[test]
    fn storage_keeps_values_per_plugin() {
        let f = files();
        let c = Cancel::default();
        f.storage_set("a", "k", json!({ "n": 1 }), &c).unwrap();
        f.storage_set("b", "k", json!(2), &c).unwrap();
        assert_eq!(f.storage_get("a", "k").unwrap(), json!({ "n": 1 }));
        assert_eq!(f.storage_get("a", "none").unwrap(), json!(null));
    }

    #[test]
    fn storage_is_limited_and_keeps_the_old_value_on_failure() {
        let f = files();
        let c = Cancel::default();
        f.storage_set("a", "k", json!("small"), &c).unwrap();
        assert!(f
            .storage_set("a", "k", json!("x".repeat(MAX_STORAGE_BYTES)), &c)
            .is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!("small"));
    }

    /// 削除したプラグインの、実行中だった呼び出しがファイルを作り直さない。
    #[test]
    fn a_cancelled_run_cannot_write_storage() {
        let f = files();
        let c = Cancel::default();
        c.cancel();
        assert!(f.storage_set("a", "k", json!(1), &c).is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!(null));
    }

    #[test]
    fn rejects_ids_that_leave_the_directory() {
        let f = files();
        for id in ["../a", "a/b", "", ".."] {
            assert!(f.write_source(id, "x").is_err(), "{id:?}");
            assert!(f.read_source(id).is_err(), "{id:?}");
            assert!(f.remove(id).is_err(), "{id:?}");
        }
    }
}
