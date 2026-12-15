//! プラグインの追加・編集・削除(Issue #559)。ヘッダーの検証と承認を通ったものだけを保存する。
//! コードは実行しない。

use super::approval::{self, ApprovalRequest};
use super::manifest::{self, HeaderProblem};
use super::settings::InstalledPlugin;
use super::store::PluginFiles;
use crate::store::SettingsStore;

#[derive(Debug)]
pub enum InstallError {
    Header(HeaderProblem),
    File,
    Settings(crate::error::Error),
}

pub fn install(
    files: &PluginFiles,
    settings: &SettingsStore,
    source: &str,
    original: Option<&str>,
    approve: impl FnOnce(&ApprovalRequest) -> bool,
) -> Result<Option<String>, InstallError> {
    let m = manifest::parse(source).map_err(InstallError::Header)?;
    let current = settings.load_plugins();
    if let Some(kind) = approval::required(&current, original, &m) {
        // 置き換えは、何を置き換えるかを見せる(既存のコードのヘッダーから読む)。
        let replaces = (kind == approval::ApprovalKind::Replace)
            .then(|| files.read_source(&m.id).ok())
            .flatten()
            .and_then(|src| manifest::parse(&src).ok())
            .map(|old| format!("{} ({})", old.name, old.version));
        let request = approval::request(kind, &m, current.installed.get(&m.id), replaces);
        if !approve(&request) {
            return Ok(None);
        }
    }
    // 編集は有効・無効を変えない。追加(置き換えを含む)は有効にする。
    let enabled = if original == Some(m.id.as_str()) {
        current.installed.get(&m.id).is_none_or(|p| p.enabled)
    } else {
        true
    };
    // コードを先に書く。設定の保存に失敗しても、実行できる範囲は「ヘッダーと承認の両方にあるもの」。
    files.write_source(&m.id, source).map_err(|e| {
        log::warn!("plugin: failed to write {}: {e}", m.id);
        InstallError::File
    })?;
    settings
        .put_plugin(
            &m.id,
            InstalledPlugin {
                enabled,
                permissions: m.permissions.clone(),
                api: m.api.clone(),
            },
        )
        .map_err(InstallError::Settings)?;
    Ok(Some(m.id))
}

/// `stop` は、状態を消したあと、ファイルを消す前に呼ぶ(実行中の操作の中断)。
pub fn uninstall(
    files: &PluginFiles,
    settings: &SettingsStore,
    id: &str,
    stop: impl FnOnce(),
) -> Result<(), InstallError> {
    // 確定点は設定の保存。ファイルの削除に失敗しても、実行はできない。
    settings.remove_plugin(id).map_err(InstallError::Settings)?;
    stop();
    if let Err(e) = files.remove(id) {
        log::warn!("plugin: failed to remove the files of {id}: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::approval::ApprovalKind;
    use std::cell::RefCell;

    fn env() -> (PluginFiles, SettingsStore) {
        let dir =
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4()));
        (PluginFiles::new(dir), SettingsStore::new_in_memory())
    }

    fn source(id: &str, api: &str) -> String {
        format!(
            "/* @tsumugi {{\"apiVersion\":1,\"id\":\"{id}\",\"name\":\"N\",\"version\":\"1\",\"api\":[{api}]}} */\n"
        )
    }

    /// 置き換えの承認では、置き換えられる既存のプラグインの名前とバージョンを見せる。
    #[test]
    fn replacing_asks_with_the_name_of_the_installed_plugin() {
        let (files, settings) = env();
        let old = "/* @tsumugi {\"apiVersion\":1,\"id\":\"a\",\"name\":\"Old name\",\"version\":\"0.9\"} */\n";
        install(&files, &settings, old, None, |_| true).unwrap();
        let mut seen = None;
        install(&files, &settings, &source("a", ""), None, |req| {
            seen = req.replaces.clone();
            true
        })
        .unwrap();
        let seen = seen.unwrap();
        assert!(seen.contains("Old name") && seen.contains("0.9"), "{seen}");
    }

    #[test]
    fn denying_saves_nothing() {
        let (files, settings) = env();
        let r = install(&files, &settings, &source("a", ""), None, |_| false).unwrap();
        assert_eq!(r, None);
        assert!(files.read_source("a").is_err());
        assert!(settings.load_plugins().installed.is_empty());
    }

    #[test]
    fn a_bad_header_never_asks() {
        let (files, settings) = env();
        let r = install(&files, &settings, "nope", None, |_| panic!("asked"));
        assert!(matches!(r, Err(InstallError::Header(_))));
    }

    #[test]
    fn adds_enabled_with_the_approved_scope_and_shrinks_on_edit() {
        let (files, settings) = env();
        let asked = RefCell::new(Vec::new());
        let approve = |r: &ApprovalRequest| {
            asked.borrow_mut().push(r.kind);
            true
        };
        let two = source("a", "\"notes/show\",\"notes/create\"");
        assert_eq!(
            install(&files, &settings, &two, None, approve).unwrap(),
            Some("a".into())
        );
        assert!(settings.load_plugins().installed["a"].enabled);
        settings.set_plugin_enabled("a", false).unwrap();

        let one = source("a", "\"notes/show\"");
        install(&files, &settings, &one, Some("a"), approve).unwrap();
        let p = settings.load_plugins().installed["a"].clone();
        assert_eq!(p.api, vec!["notes/show".to_string()]);
        assert!(!p.enabled, "編集は、無効のままにする");

        install(&files, &settings, &two, Some("a"), approve).unwrap();
        assert_eq!(*asked.borrow(), vec![ApprovalKind::Add, ApprovalKind::More]);
        assert_eq!(files.read_source("a").unwrap(), two);
    }

    #[test]
    fn replacing_by_add_keeps_storage_and_enables() {
        let (files, settings) = env();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        files
            .storage_set("a", "k", serde_json::json!(1), &Default::default())
            .unwrap();
        settings.set_plugin_enabled("a", false).unwrap();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        assert!(settings.load_plugins().installed["a"].enabled);
        assert_eq!(files.storage_get("a", "k").unwrap(), serde_json::json!(1));
    }

    #[test]
    fn uninstall_removes_code_storage_and_state() {
        let (files, settings) = env();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        uninstall(&files, &settings, "a", || {}).unwrap();
        assert!(files.read_source("a").is_err());
        assert!(settings.load_plugins().installed.is_empty());
    }

    /// 実行中の操作の中断は、状態を消したあと、ファイルを消す前に行う(設定の保存は 1 回だけ)。
    #[test]
    fn uninstall_stops_running_calls_between_the_state_and_the_files() {
        let (files, settings) = env();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        let mut stopped = false;
        uninstall(&files, &settings, "a", || {
            stopped = true;
            assert!(settings.load_plugins().installed.is_empty());
            assert!(files.read_source("a").is_ok());
        })
        .unwrap();
        assert!(stopped);
        assert!(files.read_source("a").is_err());
    }
}
