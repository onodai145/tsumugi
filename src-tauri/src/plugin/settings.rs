//! プラグインの状態(Issue #559)。`SettingsData.plugins` に置く。
//! **エクスポートには含めない**。インポートでは現在の値を維持する(取り込みで追加や有効化をしない)。

use super::manifest::PluginPermission;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginsSettings {
    /// 実験的機能の全体スイッチ。既定はオフ。
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub installed: BTreeMap<String, InstalledPlugin>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPlugin {
    #[serde(default)]
    pub enabled: bool,
    /// 利用者が承認した端末の権限。
    #[serde(default)]
    pub permissions: Vec<PluginPermission>,
    /// 利用者が承認した API。
    #[serde(default)]
    pub api: Vec<String>,
}
