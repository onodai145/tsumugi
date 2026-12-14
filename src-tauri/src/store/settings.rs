//! 設定データ（Account / Column）の永続化。token は含めない（keyring 管轄）。
//! プレーンテキスト(JSON)で1ファイルに保存する。変更のたびに全体を書き出す
//! （書き込み頻度は低いため、SQLiteのようなインクリメンタル更新は不要）。
//! 書き込みは一時ファイル→rename で行い、途中でクラッシュしても壊れないようにする。

use crate::domain::{
    Account, CacheBackendConfig, Column, ColumnGroup, MuteConfig, NotifyConfig, PaneNode, UiPrefs,
};
use crate::error::Result;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// サーバー側ミュートの前回の同期時点の集合(Issue #454)。ミュートの**解除**を検出して、
/// キャッシュ優先の backfill の境界を捨てるために、アカウントごとに保存する。
/// TS には出力しない(`Account` に足すとバインディングが変わるため、`SettingsData` の別マップに置く)。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerMuteSnapshot {
    /// ミュート/ブロックしているユーザーID(ソート済み・重複なし)。
    pub users: Vec<String>,
    /// ワードミュートの要素を表すキー(`api::mutes::MutedWordEntry::key`。ソート済み・重複なし)。
    pub words: Vec<String>,
}

impl ServerMuteSnapshot {
    pub fn new<U, W>(users: U, words: W) -> Self
    where
        U: IntoIterator<Item = String>,
        W: IntoIterator<Item = String>,
    {
        Self {
            users: users
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            words: words
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        }
    }

    /// `previous` にあって、`self` に無い要素(=ミュートの解除)があるか。追加だけなら偽。
    /// 編集された1つのルールは「古いキーが消えた」ので、真になる(安全側)。
    pub fn removed_any_since(&self, previous: &ServerMuteSnapshot) -> bool {
        previous.users.iter().any(|u| !self.users.contains(u))
            || previous.words.iter().any(|w| !self.words.contains(w))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct SettingsData {
    #[serde(default)]
    pub(crate) accounts: Vec<Account>,
    #[serde(default)]
    pub(crate) groups: Vec<ColumnGroup>,
    #[serde(default)]
    pub(crate) columns: Vec<Column>,
    #[serde(default)]
    pub(crate) mute: MuteConfig,
    #[serde(default)]
    pub(crate) notify: NotifyConfig,
    #[serde(default)]
    pub(crate) ui: UiPrefs,
    #[serde(default)]
    pub(crate) pane_layout: Option<PaneNode>,
    #[serde(default)]
    pub(crate) cache_backend: CacheBackendConfig,
    /// アカウントID -> サーバー側ミュートの前回の同期時点の集合(Issue #454)。
    #[serde(default)]
    pub(crate) server_mute_snapshots: HashMap<String, ServerMuteSnapshot>,
    /// `ui.summaly_proxy_url` が設定ファイルのインポートで入った値か(Issue #549)。真の間は、取得先を
    /// `fetch_http` の許可リストに入れない(プライベート宛へ接続できない)。偽は「利用者が設定画面で
    /// 保存した値」か、取得先が空であること。エクスポートには含めない。
    #[serde(default)]
    pub(crate) summaly_proxy_imported: bool,
    /// MCPサーバーの設定(Issue #557)。**エクスポートには含めない**。インポートでは現在の値を引き継ぐ
    /// (ファイルでMCPの公開が勝手にオンにならないようにするため)。
    #[serde(default)]
    pub(crate) mcp: crate::mcp::settings::McpSettings,
    /// 同意した PLaMo Community License の版（Issue #603）。未同意は `None`。**エクスポートには含めない**。
    /// インポートでは現在の値を維持する（同意は端末ごとの行為で、ファイルで同意済みにならないようにする）。
    #[serde(default)]
    pub(crate) local_model_license_version: Option<String>,
    /// 読み上げの全体設定(Issue #625)。**エクスポートには含めない**。インポートでは現在の値を維持する
    /// (ファイルで勝手に接続先が変わらないようにするため)。
    #[serde(default)]
    pub(crate) speech: crate::domain::SpeechSettings,
    /// 内蔵 VOICEVOX CORE の規約(VOICEVOX 音声モデル・ONNX Runtime)に同意した版(Issue #625 段階2)。
    /// **エクスポートには含めない**。インポートでは現在の値を維持する(取り込みで同意済みにならない)。
    #[serde(default)]
    pub(crate) speech_core_terms_version: Option<String>,
    /// プラグイン(Issue #559)。**エクスポートには含めない**。インポートでは現在の値を維持する。
    #[serde(default)]
    pub(crate) plugins: crate::plugin::settings::PluginsSettings,
}

/// 保存先。テスト用に `Memory`(ディスクI/Oなし)を持つ。
enum Backing {
    File(PathBuf),
    #[cfg(test)]
    Memory,
}

pub struct SettingsStore {
    backing: Backing,
    data: Mutex<SettingsData>,
}

impl SettingsStore {
    /// 指定パスの設定ファイル(JSON)を読み込む。存在しなければ空の設定から始める。
    /// `backgrounds_dir` は旧形式(Base64背景画像)からの自動移行時にファイルを書き出す先。
    pub fn new(path: PathBuf, backgrounds_dir: PathBuf) -> Result<Self> {
        let data = load_json_or_default(&path, &backgrounds_dir)?;
        Ok(Self {
            backing: Backing::File(path),
            data: Mutex::new(data),
        })
    }

    #[cfg(test)]
    pub(crate) fn new_in_memory() -> Self {
        Self {
            backing: Backing::Memory,
            data: Mutex::new(SettingsData::default()),
        }
    }

    // release ビルドでは Backing::Memory(テスト専用)が存在せず if let が irrefutable になるため許容する。
    #[allow(irrefutable_let_patterns)]
    fn save(&self, data: &SettingsData) -> Result<()> {
        if let Backing::File(path) = &self.backing {
            let json = serde_json::to_string_pretty(data)?;
            let tmp_path = path.with_extension("json.tmp");
            std::fs::write(&tmp_path, json)?;
            std::fs::rename(&tmp_path, path)?;
        }
        Ok(())
    }

    /// 設定全体の複製(設定のエクスポート/インポート用、Issue #544)。
    pub(crate) fn snapshot(&self) -> SettingsData {
        self.data.lock().unwrap().clone()
    }

    /// 保存に成功してから、メモリを `next` に差し替える。失敗したときは何も変わらない(Issue #696)。
    fn commit(&self, guard: &mut SettingsData, next: SettingsData) -> Result<()> {
        self.save(&next)?;
        *guard = next;
        Ok(())
    }

    /// 複製を `change` で書き換えて `commit` する。更新メソッドは、メモリを直接書き換えずにこれを使う。
    fn update<T>(&self, change: impl FnOnce(&mut SettingsData) -> T) -> Result<T> {
        let mut guard = self.data.lock().unwrap();
        let mut next = guard.clone();
        let out = change(&mut next);
        self.commit(&mut guard, next)?;
        Ok(out)
    }

    /// 設定全体を差し替える(設定のインポート用、Issue #544)。保存に失敗したときは何も変わらない。
    pub(crate) fn replace(&self, new: SettingsData) -> Result<()> {
        let mut guard = self.data.lock().unwrap();
        self.commit(&mut guard, new)
    }

    // ---- Account ----

    pub fn load_accounts(&self) -> Result<Vec<Account>> {
        Ok(self.data.lock().unwrap().accounts.clone())
    }

    pub fn upsert_account(&self, a: &Account) -> Result<()> {
        self.update(
            |data| match data.accounts.iter_mut().find(|x| x.id == a.id) {
                Some(existing) => *existing = a.clone(),
                None => data.accounts.push(a.clone()),
            },
        )
    }

    /// アカウント削除。紐づくカラムも消す。保存に成功してからメモリを差し替えるので、
    /// 失敗したときは何も変わらない(アカウント削除の確定点。Issue #694)。
    pub fn delete_account(&self, account_id: &str) -> Result<()> {
        self.update(|data| {
            data.accounts.retain(|a| a.id != account_id);
            data.columns.retain(|c| c.account_id != account_id);
            data.server_mute_snapshots.remove(account_id);
            data.mcp.exposed_account_ids.retain(|id| id != account_id);
        })
    }

    // ---- ColumnGroup（視覚カラム） ----

    pub fn load_groups(&self) -> Result<Vec<ColumnGroup>> {
        let mut list = self.data.lock().unwrap().groups.clone();
        list.sort_by_key(|g| g.order);
        Ok(list)
    }

    pub fn upsert_group(&self, g: &ColumnGroup) -> Result<()> {
        self.update(|data| match data.groups.iter_mut().find(|x| x.id == g.id) {
            Some(existing) => *existing = g.clone(),
            None => data.groups.push(g.clone()),
        })
    }

    pub fn set_group_width(&self, group_id: &str, width: i32) -> Result<()> {
        self.update(|data| {
            if let Some(g) = data.groups.iter_mut().find(|x| x.id == group_id) {
                g.width = width;
            }
        })
    }

    pub fn set_group_auto(&self, group_id: &str, auto: bool) -> Result<()> {
        self.update(|data| {
            if let Some(g) = data.groups.iter_mut().find(|x| x.id == group_id) {
                g.auto = auto;
            }
        })
    }

    /// グループの並び順を id 順に振り直す。
    pub fn reorder_groups(&self, ordered_ids: &[String]) -> Result<()> {
        self.update(|data| {
            for (i, id) in ordered_ids.iter().enumerate() {
                if let Some(g) = data.groups.iter_mut().find(|x| &x.id == id) {
                    g.order = i as i32;
                }
            }
        })
    }

    /// 空になったグループを削除する（タブが 0 のもの）。木構造(pane_layout)からも
    /// 該当Leafを取り除く(唯一のルートだった場合はツリーをリセットする)。
    pub fn delete_empty_groups(&self) -> Result<()> {
        self.update(|data| {
            let used: std::collections::HashSet<String> =
                data.columns.iter().map(|c| c.group_id.clone()).collect();
            let removed_ids: Vec<String> = data
                .groups
                .iter()
                .filter(|g| !used.contains(&g.id))
                .map(|g| g.id.clone())
                .collect();
            data.groups.retain(|g| used.contains(&g.id));
            for gid in &removed_ids {
                if let Some(root) = &mut data.pane_layout {
                    let is_root_leaf_target =
                        matches!(root, PaneNode::Leaf { group_id, .. } if group_id == gid);
                    if is_root_leaf_target {
                        data.pane_layout = None;
                    } else {
                        root.remove_group(gid);
                    }
                }
            }
        })
    }

    // ---- Column（タブ） ----

    pub fn load_columns(&self) -> Result<Vec<Column>> {
        let mut list = self.data.lock().unwrap().columns.clone();
        list.sort_by_key(|c| c.order);
        Ok(list)
    }

    /// タブのカスタム名を設定/解除（None で自動生成名に戻す）。
    pub fn set_column_title(&self, column_id: &str, title: Option<&str>) -> Result<()> {
        self.update(|data| {
            if let Some(c) = data.columns.iter_mut().find(|x| x.id == column_id) {
                c.title = title.map(|s| s.to_string());
            }
        })
    }

    /// タブごとの通知可否（デスクトップ/音/通知音の選択）を更新する。
    /// ストリーム/キャッシュには影響しない軽量操作。
    pub fn set_column_notify(
        &self,
        column_id: &str,
        notify_desktop: bool,
        notify_sound: bool,
        notify_sound_choice: &str,
    ) -> Result<()> {
        self.update(|data| {
            if let Some(c) = data.columns.iter_mut().find(|x| x.id == column_id) {
                c.notify_desktop = notify_desktop;
                c.notify_sound = notify_sound;
                c.notify_sound_choice = notify_sound_choice.to_string();
            }
        })
    }

    pub fn upsert_column(&self, c: &Column) -> Result<()> {
        self.update(
            |data| match data.columns.iter_mut().find(|x| x.id == c.id) {
                Some(existing) => *existing = c.clone(),
                None => data.columns.push(c.clone()),
            },
        )
    }

    pub fn delete_column(&self, column_id: &str) -> Result<()> {
        self.update(|data| data.columns.retain(|c| c.id != column_id))
    }

    // ---- NG（ミュート）設定 ----

    pub fn load_mute(&self) -> Result<MuteConfig> {
        Ok(self.data.lock().unwrap().mute.clone())
    }

    pub fn save_mute(&self, cfg: &MuteConfig) -> Result<()> {
        self.update(|data| data.mute = cfg.clone())
    }

    // ---- サーバー側ミュートの前回の集合(Issue #454) ----

    pub fn load_server_mute_snapshot(
        &self,
        account_id: &str,
    ) -> Result<Option<ServerMuteSnapshot>> {
        Ok(self
            .data
            .lock()
            .unwrap()
            .server_mute_snapshots
            .get(account_id)
            .cloned())
    }

    pub fn save_server_mute_snapshot(
        &self,
        account_id: &str,
        snapshot: &ServerMuteSnapshot,
    ) -> Result<()> {
        self.update(|data| {
            data.server_mute_snapshots
                .insert(account_id.to_string(), snapshot.clone());
        })
    }

    // ---- note cacheバックエンド設定(Issue #115 Phase 2) ----

    pub fn load_cache_backend(&self) -> Result<CacheBackendConfig> {
        Ok(self.data.lock().unwrap().cache_backend.clone())
    }

    pub fn save_cache_backend(&self, cfg: &CacheBackendConfig) -> Result<()> {
        self.update(|data| data.cache_backend = cfg.clone())
    }

    pub fn load_plugins(&self) -> crate::plugin::settings::PluginsSettings {
        self.data.lock().unwrap().plugins.clone()
    }

    pub fn set_plugins_enabled(&self, enabled: bool) -> Result<()> {
        self.update(|d| d.plugins.enabled = enabled)
    }

    pub fn put_plugin(
        &self,
        id: &str,
        plugin: crate::plugin::settings::InstalledPlugin,
    ) -> Result<()> {
        self.update(|d| {
            d.plugins.installed.insert(id.to_string(), plugin);
        })
    }

    pub fn set_plugin_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.update(|d| {
            if let Some(p) = d.plugins.installed.get_mut(id) {
                p.enabled = enabled;
            }
        })
    }

    pub fn remove_plugin(&self, id: &str) -> Result<()> {
        self.update(|d| {
            d.plugins.installed.remove(id);
        })
    }

    pub fn load_mcp(&self) -> crate::mcp::settings::McpSettings {
        self.data.lock().unwrap().mcp.clone()
    }

    /// MCP設定を書き換えて保存し、新しい値を返す。
    #[cfg(any(desktop, test))]
    pub fn update_mcp(
        &self,
        f: impl FnOnce(&mut crate::mcp::settings::McpSettings),
    ) -> Result<crate::mcp::settings::McpSettings> {
        self.update(|data| {
            f(&mut data.mcp);
            data.mcp.clone()
        })
    }

    /// 読み上げの全体設定(Issue #625)。
    pub fn load_speech(&self) -> crate::domain::SpeechSettings {
        self.data.lock().unwrap().speech.clone()
    }

    /// 読み上げの全体設定を更新して保存し、新しい値を返す。
    pub fn update_speech(
        &self,
        f: impl FnOnce(&mut crate::domain::SpeechSettings),
    ) -> Result<crate::domain::SpeechSettings> {
        self.update(|data| {
            f(&mut data.speech);
            data.speech.clone()
        })
    }

    /// 1つのカラムを返す(無ければ `None`)。
    pub fn load_column(&self, column_id: &str) -> Option<Column> {
        self.data
            .lock()
            .unwrap()
            .columns
            .iter()
            .find(|c| c.id == column_id)
            .cloned()
    }

    /// カラムの読み上げ設定を更新する。カラムが無ければ何もせず `Ok(false)`。
    pub fn set_column_speech(
        &self,
        column_id: &str,
        speech: crate::domain::ColumnSpeech,
    ) -> Result<bool> {
        let mut guard = self.data.lock().unwrap();
        let mut next = guard.clone();
        let Some(c) = next.columns.iter_mut().find(|x| x.id == column_id) else {
            return Ok(false);
        };
        c.speech = speech;
        self.commit(&mut guard, next)?;
        Ok(true)
    }

    pub fn local_model_license_version(&self) -> Option<String> {
        self.data
            .lock()
            .unwrap()
            .local_model_license_version
            .clone()
    }

    pub fn set_local_model_license_version(&self, version: &str) -> Result<()> {
        self.update(|data| data.local_model_license_version = Some(version.to_string()))
    }

    pub fn speech_core_terms_version(&self) -> Option<String> {
        self.data.lock().unwrap().speech_core_terms_version.clone()
    }

    pub fn set_speech_core_terms_version(&self, version: &str) -> Result<()> {
        self.update(|data| data.speech_core_terms_version = Some(version.to_string()))
    }

    pub fn load_notify(&self) -> Result<NotifyConfig> {
        Ok(self.data.lock().unwrap().notify.clone())
    }

    pub fn save_notify(&self, cfg: &NotifyConfig) -> Result<()> {
        self.update(|data| data.notify = cfg.clone())
    }

    pub fn load_ui(&self) -> Result<UiPrefs> {
        Ok(self.data.lock().unwrap().ui.clone())
    }

    /// 表示設定を保存する。外部サービスのURLが不正なら `UiMessage::ExternalUrl` で何も変えない(Issue #549)。
    /// URLプレビューの取得先が保存済みの値と違うときは、利用者が入力した値として扱う
    /// (`summaly_proxy_imported` を偽にする)。
    pub fn save_ui(&self, prefs: &UiPrefs) -> Result<()> {
        prefs.validate_external_urls()?;
        self.update(|data| {
            if prefs.summaly_proxy_url != data.ui.summaly_proxy_url {
                data.summaly_proxy_imported = false;
            }
            data.ui = prefs.clone();
        })
    }

    /// 取得先が設定されていて、かつインポート由来(まだ利用者が保存し直していない)か。
    pub fn summaly_proxy_imported(&self) -> bool {
        let g = self.data.lock().unwrap();
        g.summaly_proxy_imported && !g.ui.summaly_proxy_url.trim().is_empty()
    }

    /// インポート由来の取得先を、利用者が設定した値として扱う。`expected_url` は呼び出し側(設定画面)が
    /// 保存した取得先で、いま保存されている値と違うときは信頼しない(古い画面が、別の値を信頼してしまうのを防ぐ)。
    pub fn trust_summaly_proxy(&self, expected_url: &str) -> Result<()> {
        let mut guard = self.data.lock().unwrap();
        if guard.ui.summaly_proxy_url != expected_url {
            return Err(crate::domain::UiMessage::ProxyUrlChanged.into());
        }
        if !guard.summaly_proxy_imported {
            return Ok(());
        }
        let mut next = guard.clone();
        next.summaly_proxy_imported = false;
        self.commit(&mut guard, next)
    }

    /// `fetch_http` の許可リストに入れる、利用者が設定した取得先の `host[:port]`。
    /// 取得先が空、インポート由来、またはURLとして読めないときは `None`。
    pub fn trusted_summaly_allowlist_entry(&self) -> Option<String> {
        let g = self.data.lock().unwrap();
        // 検証を通らない経路(旧SQLiteからの移行など)で入った値は、許可リストに入れない。
        if g.summaly_proxy_imported || !g.ui.summaly_proxy_url_is_valid() {
            return None;
        }
        let raw = g.ui.summaly_proxy_url.trim();
        if raw.is_empty() {
            return None;
        }
        let parsed = url::Url::parse(raw).ok()?;
        crate::net_guard::allowlist_entry_for_url(&parsed)
    }

    // ---- PaneNode（ペイン分割ツリー） ----

    /// 保存済みツリーがあればそれを返す。無ければ(旧バージョンからの移行)、既存の
    /// groups を order 順に並べた Row 分割としてその場で組み立てて返す
    /// (ファイルへの書き込みは行わない。実体化は次の分割/保存操作まで遅延する)。
    ///
    /// 保存済みツリーに、既に groups から消えたグループを指す Leaf(孤児)が残っている
    /// 場合は、返す前にその場で取り除く(木からも畳む)。`delete_account` 等、
    /// `delete_empty_groups` を経由しない経路でグループが消えた際の後始末を毎回の
    /// 読み込みで自己修復するため(Issue #31)。同じgroup_idが木の中に複数回登場する
    /// 場合(add_columnとsplit_paneに一時期あった二重挿入バグの後始末)は1つだけ残す。
    /// 逆に、木の中に一切登場しない groups(旧バージョンで作られたグループ等)があれば、
    /// ルートのRow末尾に追加して補う。ディスクへの書き戻しはしない(読むたびに同じ
    /// 掃除/補完を繰り返すだけで実害が無いため)。
    pub fn load_pane_layout(&self) -> Result<PaneNode> {
        let guard = self.data.lock().unwrap();
        let known: std::collections::HashSet<&str> =
            guard.groups.iter().map(|g| g.id.as_str()).collect();
        if let Some(root) = &guard.pane_layout {
            let mut all_ids = Vec::new();
            collect_group_ids(root, &mut all_ids);
            let present: std::collections::HashSet<String> = all_ids.iter().cloned().collect();

            let mut cleaned = root.clone();

            let orphan_ids: Vec<&String> = all_ids
                .iter()
                .filter(|id| !known.contains(id.as_str()))
                .collect();
            for gid in orphan_ids {
                cleaned.remove_group(gid);
            }

            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for id in &all_ids {
                if !known.contains(id.as_str()) {
                    continue; // 孤児は上ですでに除去済み
                }
                if !seen.insert(id.as_str()) {
                    // 2回目以降の出現(重複)を1つ取り除く
                    cleaned.remove_group(id);
                }
            }

            let root_is_valid = match &cleaned {
                PaneNode::Leaf { group_id, .. } => known.contains(group_id.as_str()),
                PaneNode::Split { .. } => true,
            };
            if root_is_valid {
                let mut missing: Vec<&ColumnGroup> = guard
                    .groups
                    .iter()
                    .filter(|g| !present.contains(&g.id))
                    .collect();
                missing.sort_by_key(|g| g.order);
                for g in missing {
                    cleaned.append_row_leaf(&g.id, g.width as f32);
                }
                return Ok(cleaned);
            }
            // ルート自体が孤児のLeafで自己削除できない(全グループが入れ替わった等)場合は
            // 下の再構築ロジックへフォールバックする。
        }
        let mut groups = guard.groups.clone();
        groups.sort_by_key(|g| g.order);
        if groups.len() == 1 {
            return Ok(PaneNode::new_leaf(groups[0].id.clone()));
        }
        Ok(PaneNode::Split {
            id: uuid::Uuid::new_v4().to_string(),
            direction: crate::domain::SplitDirection::Row,
            children: groups
                .iter()
                .map(|g| crate::domain::PaneChild {
                    node: PaneNode::new_leaf(g.id.clone()),
                    size: g.width as f32,
                    auto: g.auto,
                })
                .collect(),
        })
    }

    pub fn save_pane_layout(&self, root: &PaneNode) -> Result<()> {
        self.update(|data| data.pane_layout = Some(root.clone()))
    }

    /// タブを別グループへ移動し、そのグループ内での順序を id 順に振り直す。
    pub fn move_tab(&self, tab_id: &str, group_id: &str, ordered_tab_ids: &[String]) -> Result<()> {
        self.update(|data| {
            if let Some(c) = data.columns.iter_mut().find(|x| x.id == tab_id) {
                c.group_id = group_id.to_string();
            }
            for (i, id) in ordered_tab_ids.iter().enumerate() {
                if let Some(c) = data.columns.iter_mut().find(|x| &x.id == id) {
                    c.order = i as i32;
                }
            }
        })
    }
}

/// 木の中に出現する group_id を(順不同で)全て集める。
fn collect_group_ids(node: &PaneNode, out: &mut Vec<String>) {
    match node {
        PaneNode::Leaf { group_id, .. } => out.push(group_id.clone()),
        PaneNode::Split { children, .. } => {
            for c in children {
                collect_group_ids(&c.node, out);
            }
        }
    }
}

fn load_json_or_default(path: &Path, backgrounds_dir: &Path) -> Result<SettingsData> {
    if !path.exists() {
        return Ok(SettingsData::default());
    }
    let s = std::fs::read_to_string(path)?;
    let mut value: serde_json::Value = serde_json::from_str(&s)?;
    migrate_legacy_pane_group_id(&mut value);
    let migrated = if let Some(ui) = value.get_mut("ui") {
        migrate_legacy_background_image(ui, backgrounds_dir)?
    } else {
        false
    };
    // 一時的なI/O失敗でキーを残したとき、`UiPrefs` は backgroundImage を持たないので、この起動中に
    // 設定を1回でも保存するとキーが消える。書き直される前に元のファイルを退避しておく(Issue #687)。
    if value
        .get("ui")
        .is_some_and(|ui| ui.get("backgroundImage").is_some())
    {
        backup_settings_before_background_retry(path);
    }
    let mut data: SettingsData = serde_json::from_value(value)?;
    // 不正な外部サービスURLは既定値に戻す(Issue #549)。ファイルは書き換えない(次の保存で反映される)。
    data.ui.reset_invalid_external_urls();
    if migrated {
        let tmp_path = path.with_extension("json.tmp");
        std::fs::write(&tmp_path, serde_json::to_string_pretty(&data)?)?;
        std::fs::rename(&tmp_path, path)?;
    }
    Ok(data)
}

/// 旧 `backgroundImage` の移行を再試行する起動のために、設定ファイルを退避する(Issue #687)。
/// 退避先がすでにあれば上書きしない(最初に残したものが元のデータ)。失敗しても起動は止めない。
fn backup_settings_before_background_retry(path: &Path) {
    let backup = path.with_extension("json.bak-legacy-background");
    if backup.exists() {
        return;
    }
    match std::fs::copy(path, &backup) {
        Ok(_) => log::warn!(
            "legacy backgroundImage migration did not complete; backed up settings to {}",
            backup.display()
        ),
        Err(e) => log::warn!(
            "legacy backgroundImage migration did not complete, and backing up settings to {} failed: {e}",
            backup.display()
        ),
    }
}

/// 旧バージョンが `UiPrefs.backgroundImage` に Base64 data URL として保存していた背景画像を、
/// `backgrounds_dir` 配下にファイルとして書き出し、`backgroundKind`/`backgroundPath` へ移行する。
/// `backgroundImage` が存在しない/空文字なら何もしない。移行を行った場合は true を返す。
///
/// 復元できないデータ(形式不正・デコード失敗)は再試行しても直らないので、キーごと捨てて true を返す。
/// 一時的なI/O失敗(ディレクトリ作成・書き込み)ではキーを残して false を返し、次回起動で再試行する(Issue #623)。
fn migrate_legacy_background_image(
    ui: &mut serde_json::Value,
    backgrounds_dir: &Path,
) -> Result<bool> {
    let Some(map) = ui.as_object_mut() else {
        return Ok(false);
    };
    let Some(data_url) = map
        .get("backgroundImage")
        .and_then(|v| v.as_str().map(str::to_string))
    else {
        return Ok(false);
    };
    if data_url.is_empty() {
        map.remove("backgroundImage");
        return Ok(true);
    }
    let Some((mime, b64)) = data_url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(";base64,"))
    else {
        map.remove("backgroundImage");
        return Ok(true);
    };

    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        _ => "bin",
    };
    let bytes = match STANDARD.decode(b64) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("legacy backgroundImage base64 decode failed, dropping: {e}");
            // デコードできないデータは再試行しても直らないので、キーを捨てて migrated 扱いで返す
            map.remove("backgroundImage");
            return Ok(true);
        }
    };
    if let Err(e) = std::fs::create_dir_all(backgrounds_dir) {
        log::warn!("legacy backgroundImage migration: failed to create backgrounds dir, will retry on next start: {e}");
        return Ok(false);
    }
    let file_path = backgrounds_dir.join(format!("{}.{ext}", uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::write(&file_path, bytes) {
        log::warn!(
            "legacy backgroundImage migration: failed to write file, will retry on next start: {e}"
        );
        return Ok(false);
    }

    // 書き出しに成功してから元のキーを消す。
    map.remove("backgroundImage");
    map.insert("backgroundKind".into(), serde_json::json!("image"));
    map.insert(
        "backgroundPath".into(),
        serde_json::json!(file_path.to_string_lossy()),
    );
    Ok(true)
}

/// pane_layout(Issue #31)は当初 PaneNode::Leaf.group_id を "group_id" で書き出していたが、
/// 他フィールドとの camelCase 一貫性のため後から "groupId" にリネームした。この変更前の
/// ビルドで既に実データを永続化した既存ユーザ(開発者自身の環境含む)が起動不能になるのを防ぐため、
/// pane_layout 部分木内の "group_id" キーを "groupId" に読み替えてから型付きデシリアライズする。
fn migrate_legacy_pane_group_id(root: &mut serde_json::Value) {
    if let Some(pane_layout) = root.get_mut("pane_layout") {
        rename_key_recursive(pane_layout, "group_id", "groupId");
    }
}

fn rename_key_recursive(value: &mut serde_json::Value, from: &str, to: &str) {
    match value {
        serde_json::Value::Object(map) => {
            if !map.contains_key(to) {
                if let Some(v) = map.remove(from) {
                    map.insert(to.to_string(), v);
                }
            }
            for v in map.values_mut() {
                rename_key_recursive(v, from, to);
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr.iter_mut() {
                rename_key_recursive(v, from, to);
            }
        }
        _ => {}
    }
}

/// 旧バージョン(SQLite一体型 tsumugi.db)からの一回限りの移行。
/// 既存の `db::open_settings`(スキーマ適用＋旧マイグレーション込み)で開いた接続から
/// 設定4テーブルを読み出し、新しい JSON ストアへ書き出す。
pub fn migrate_from_legacy_sqlite(
    json_path: &Path,
    legacy_conn: &rusqlite::Connection,
    backgrounds_dir: &Path,
) -> Result<SettingsStore> {
    use rusqlite::params;

    let mut stmt = legacy_conn.prepare(
        "SELECT id, host, username, user_id, display_name, avatar_url FROM account ORDER BY rowid",
    )?;
    let accounts = stmt
        .query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                host: r.get(1)?,
                username: r.get(2)?,
                user_id: r.get(3)?,
                display_name: r.get(4)?,
                avatar_url: r.get(5)?,
                instance: None,
                is_cat: false,
                avatar_blurhash: None,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut stmt =
        legacy_conn.prepare("SELECT id, ord, width, auto FROM column_group ORDER BY ord, rowid")?;
    let groups = stmt
        .query_map([], |r| {
            Ok(ColumnGroup {
                id: r.get(0)?,
                order: r.get(1)?,
                width: r.get(2)?,
                auto: r.get::<_, i64>(3)? != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut stmt = legacy_conn.prepare(
        "SELECT id, account_id, kind, ord, filter, notify_sound, notify_desktop,
                group_id, title, notify_sound_choice
         FROM column_def ORDER BY ord, rowid",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i32>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5)? != 0,
            r.get::<_, i64>(6)? != 0,
            r.get::<_, Option<String>>(7)?.unwrap_or_default(),
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?.unwrap_or_default(),
        ))
    })?;
    let mut columns = Vec::new();
    for row in rows {
        let (
            id,
            account_id,
            kind_json,
            ord,
            filter_json,
            notify_sound,
            notify_desktop,
            group_id,
            title,
            notify_sound_choice,
        ) = row?;
        columns.push(Column {
            id,
            account_id,
            kind: serde_json::from_str(&kind_json)?,
            order: ord,
            filter: serde_json::from_str(&filter_json)?,
            notify_sound,
            notify_desktop,
            notify_sound_choice,
            group_id,
            title,
            speech: Default::default(),
        });
    }

    let get_kv = |key: &str| -> Result<Option<String>> {
        Ok(legacy_conn
            .query_row(
                "SELECT value FROM app_setting WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .ok())
    };
    let mute = get_kv("mute")?
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default();
    let notify = get_kv("notify")?
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default();
    let ui: UiPrefs = match get_kv("ui")? {
        Some(s) => {
            let mut ui_value: serde_json::Value = serde_json::from_str(&s)?;
            migrate_legacy_background_image(&mut ui_value, backgrounds_dir)?;
            serde_json::from_value(ui_value)?
        }
        None => UiPrefs::default(),
    };

    let store = SettingsStore {
        backing: Backing::File(json_path.to_path_buf()),
        data: Mutex::new(SettingsData {
            accounts,
            groups,
            columns,
            mute,
            notify,
            ui,
            pane_layout: None,
            cache_backend: CacheBackendConfig::default(),
            server_mute_snapshots: HashMap::new(),
            summaly_proxy_imported: false,
            mcp: Default::default(),
            local_model_license_version: None,
            speech: Default::default(),
            speech_core_terms_version: None,
            plugins: Default::default(),
        }),
    };
    store.save(&store.data.lock().unwrap())?;
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_file_without_mcp_loads_with_mcp_off() {
        let d: SettingsData = serde_json::from_str("{}").unwrap();
        assert_eq!(d.mcp, crate::mcp::settings::McpSettings::default());
    }

    #[test]
    fn old_settings_file_without_local_model_license_loads_as_not_accepted() {
        let d: SettingsData = serde_json::from_str("{}").unwrap();
        assert_eq!(d.local_model_license_version, None);
    }

    #[test]
    fn set_local_model_license_version_is_kept() {
        let s = SettingsStore::new_in_memory();
        assert_eq!(s.local_model_license_version(), None);
        s.set_local_model_license_version("2026-11-09").unwrap();
        assert_eq!(
            s.local_model_license_version().as_deref(),
            Some("2026-11-09")
        );
    }

    #[test]
    fn speech_core_terms_version_is_none_until_set_and_then_kept() {
        let d: SettingsData = serde_json::from_str("{}").unwrap();
        assert_eq!(
            d.speech_core_terms_version, None,
            "旧い設定ファイルは未同意として読む"
        );
        let s = SettingsStore::new_in_memory();
        assert_eq!(s.speech_core_terms_version(), None);
        s.set_speech_core_terms_version("abc").unwrap();
        assert_eq!(s.speech_core_terms_version().as_deref(), Some("abc"));
    }

    #[test]
    fn update_mcp_returns_and_keeps_the_new_value() {
        let s = SettingsStore::new_in_memory();
        let updated = s
            .update_mcp(|m| {
                m.enabled = true;
                m.port = 50000;
            })
            .unwrap();
        assert!(updated.enabled);
        assert_eq!(s.load_mcp().port, 50000);
    }

    #[test]
    fn delete_account_removes_it_from_mcp_exposed_ids() {
        let s = SettingsStore::new_in_memory();
        s.update_mcp(|m| m.exposed_account_ids = vec!["a1".into(), "a2".into()])
            .unwrap();
        s.delete_account("a1").unwrap();
        assert_eq!(s.load_mcp().exposed_account_ids, vec!["a2".to_string()]);
    }

    use crate::domain::{ColumnKind, FilterQuery, PaneChild, SplitDirection};
    use crate::store::testutil::BrokenDisk;

    #[test]
    fn plugins_default_to_off_and_keep_their_state() {
        use crate::plugin::settings::InstalledPlugin;
        let s = store();
        assert!(!s.load_plugins().enabled);
        s.set_plugins_enabled(true).unwrap();
        s.put_plugin(
            "p",
            InstalledPlugin {
                enabled: true,
                permissions: vec![],
                api: vec!["notes/show".into()],
            },
        )
        .unwrap();
        s.set_plugin_enabled("p", false).unwrap();
        s.set_plugin_enabled("unknown", true).unwrap();
        let p = s.load_plugins();
        assert!(p.enabled);
        assert_eq!(p.installed.len(), 1);
        assert!(!p.installed["p"].enabled);
        assert_eq!(p.installed["p"].api, vec!["notes/show".to_string()]);
        s.remove_plugin("p").unwrap();
        assert!(s.load_plugins().installed.is_empty());
    }

    fn store() -> SettingsStore {
        SettingsStore::new_in_memory()
    }

    fn account(id: &str) -> Account {
        Account {
            id: id.into(),
            host: "misskey.io".into(),
            username: "me".into(),
            user_id: "u1".into(),
            display_name: "Me".into(),
            avatar_url: Some("http://x/a.png".into()),
            instance: None,
            is_cat: false,
            avatar_blurhash: None,
        }
    }

    fn column(id: &str, account_id: &str, ord: i32) -> Column {
        Column {
            id: id.into(),
            account_id: account_id.into(),
            kind: ColumnKind::Home,
            order: ord,
            filter: FilterQuery::Keywords(vec!["rust".into()]),
            notify_sound: false,
            notify_desktop: true,
            notify_sound_choice: String::new(),
            speech: Default::default(),
            group_id: "g1".into(),
            title: None,
        }
    }

    #[test]
    fn account_roundtrip_and_upsert() {
        let s = store();
        assert!(s.load_accounts().unwrap().is_empty());
        s.upsert_account(&account("a1")).unwrap();
        let mut a = account("a1");
        a.display_name = "Renamed".into();
        s.upsert_account(&a).unwrap(); // 上書き（増えない）
        let loaded = s.load_accounts().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].display_name, "Renamed");
    }

    #[test]
    fn column_roundtrip_preserves_kind_and_filter() {
        let s = store();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_column(&column("c1", "a1", 0)).unwrap();
        s.upsert_column(&column("c2", "a1", 1)).unwrap();
        let cols = s.load_columns().unwrap();
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0].id, "c1");
        assert!(matches!(cols[0].kind, ColumnKind::Home));
        assert_eq!(cols[0].filter, FilterQuery::Keywords(vec!["rust".into()]));
        assert!(cols[0].notify_desktop);
    }

    #[test]
    fn delete_account_cascades_columns() {
        let s = store();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_column(&column("c1", "a1", 0)).unwrap();
        s.delete_account("a1").unwrap();
        assert!(s.load_accounts().unwrap().is_empty());
        assert!(s.load_columns().unwrap().is_empty());
    }

    /// Issue #694: 保存に失敗した削除は、メモリも変えない。
    #[test]
    fn delete_account_keeps_memory_when_saving_fails() {
        let disk = crate::store::testutil::BrokenDisk::new();
        let s = SettingsStore::new(disk.path("settings.json"), disk.path("backgrounds")).unwrap();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_column(&column("c1", "a1", 0)).unwrap();
        s.save_server_mute_snapshot("a1", &snap(&["u1"], &[]))
            .unwrap();
        s.update_mcp(|m| m.exposed_account_ids = vec!["a1".into()])
            .unwrap();

        disk.break_dir();
        assert!(s.delete_account("a1").is_err());

        assert_eq!(s.load_accounts().unwrap().len(), 1);
        assert_eq!(s.load_columns().unwrap().len(), 1);
        assert!(s.load_server_mute_snapshot("a1").unwrap().is_some());
        assert_eq!(s.load_mcp().exposed_account_ids, vec!["a1".to_string()]);

        disk.repair_dir();
        s.delete_account("a1").unwrap();
        assert!(s.load_accounts().unwrap().is_empty());
        assert!(s.load_columns().unwrap().is_empty());
    }

    #[test]
    fn delete_account_removes_only_that_accounts_server_mute_snapshot() {
        let s = store();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_account(&account("a2")).unwrap();
        s.save_server_mute_snapshot("a1", &snap(&["u1"], &["w:a"]))
            .unwrap();
        s.save_server_mute_snapshot("a2", &snap(&["u9"], &[]))
            .unwrap();

        s.delete_account("a1").unwrap();

        assert_eq!(s.load_server_mute_snapshot("a1").unwrap(), None);
        assert_eq!(
            s.load_server_mute_snapshot("a2").unwrap(),
            Some(snap(&["u9"], &[]))
        );
    }

    #[test]
    fn delete_column_removes_only_target() {
        let s = store();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_column(&column("c1", "a1", 0)).unwrap();
        s.upsert_column(&column("c2", "a1", 1)).unwrap();
        s.delete_column("c1").unwrap();
        let cols = s.load_columns().unwrap();
        assert_eq!(cols.len(), 1);
        assert_eq!(cols[0].id, "c2");
    }

    #[test]
    fn groups_and_move_tab() {
        let s = store();
        s.upsert_account(&account("a1")).unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.upsert_column(&column("c1", "a1", 0)).unwrap(); // g1
                                                          // タブを g2 へ移動
        s.move_tab("c1", "g2", &["c1".into()]).unwrap();
        let cols = s.load_columns().unwrap();
        assert_eq!(cols[0].group_id, "g2");
        // g1 は空 → 掃除
        s.delete_empty_groups().unwrap();
        let groups = s.load_groups().unwrap();
        assert_eq!(
            groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
            ["g2"]
        );
    }

    #[test]
    fn set_group_width_and_reorder() {
        let s = store();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.set_group_width("g1", 420).unwrap();
        s.reorder_groups(&["g2".into(), "g1".into()]).unwrap();
        let groups = s.load_groups().unwrap();
        assert_eq!(groups[0].id, "g2");
        assert_eq!(groups[1].id, "g1");
        assert_eq!(groups[1].width, 420);
    }

    #[test]
    fn pane_layout_defaults_to_row_of_existing_groups_when_unset() {
        let s = SettingsStore::new_in_memory();
        let g1 = ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        };
        let g2 = ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 320,
            auto: false,
        };
        s.upsert_group(&g1).unwrap();
        s.upsert_group(&g2).unwrap();
        let root = s.load_pane_layout().unwrap();
        let PaneNode::Split {
            direction,
            children,
            ..
        } = root
        else {
            panic!("expected Split")
        };
        assert_eq!(direction, SplitDirection::Row);
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].size, 300.0);
        assert_eq!(children[1].size, 320.0);
    }

    #[test]
    fn load_pane_layout_prunes_orphaned_leaf_and_collapses() {
        // delete_account等、delete_empty_groupsを経由しない経路でグループが消えた場合の
        // 自己修復(Issue #31)。g1(存在)とorphan(groupsに無い)の2子Splitは、読み込み時点で
        // orphanが取り除かれ1子になり、g1単体のLeafへ畳まれて返る。
        let s = SettingsStore::new_in_memory();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        let stale = PaneNode::Split {
            id: "root".into(),
            direction: SplitDirection::Column,
            children: vec![
                PaneChild {
                    node: PaneNode::Leaf {
                        id: "l1".into(),
                        group_id: "g1".into(),
                    },
                    size: 1.0,
                    auto: false,
                },
                PaneChild {
                    node: PaneNode::Leaf {
                        id: "l2".into(),
                        group_id: "orphan".into(),
                    },
                    size: 1.0,
                    auto: false,
                },
            ],
        };
        s.save_pane_layout(&stale).unwrap();

        let cleaned = s.load_pane_layout().unwrap();
        let PaneNode::Leaf { group_id, .. } = &cleaned else {
            panic!("expected collapsed Leaf")
        };
        assert_eq!(group_id, "g1");
    }

    #[test]
    fn load_pane_layout_appends_groups_missing_from_saved_tree() {
        // 旧バージョンのadd_column(木への追加を実装する前)が作った、木に一切登場しない
        // グループがある場合、読み込み時点でRowの末尾に補って返す(Issue #31)。
        let s = SettingsStore::new_in_memory();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 400,
            auto: false,
        })
        .unwrap();
        s.save_pane_layout(&PaneNode::new_leaf("g1")).unwrap();

        let root = s.load_pane_layout().unwrap();
        let PaneNode::Split {
            direction,
            children,
            ..
        } = &root
        else {
            panic!("expected Split")
        };
        assert_eq!(*direction, SplitDirection::Row);
        assert_eq!(children.len(), 2);
        let PaneNode::Leaf { group_id, .. } = &children[0].node else {
            panic!("expected leaf")
        };
        assert_eq!(group_id, "g1");
        let PaneNode::Leaf { group_id, .. } = &children[1].node else {
            panic!("expected leaf")
        };
        assert_eq!(group_id, "g2");
        assert_eq!(children[1].size, 400.0);
    }

    #[test]
    fn load_pane_layout_dedupes_group_appearing_twice_in_tree() {
        // add_column/split_paneに一時期あった二重挿入バグの後始末(Issue #31)。
        // 同じgroup_idが木の中に2回登場する場合、読み込み時点で1つだけ残す。
        let s = SettingsStore::new_in_memory();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 300,
            auto: false,
        })
        .unwrap();
        let dup = PaneNode::Split {
            id: "root".into(),
            direction: SplitDirection::Row,
            children: vec![
                PaneChild {
                    node: PaneNode::Leaf {
                        id: "l1".into(),
                        group_id: "g1".into(),
                    },
                    size: 300.0,
                    auto: false,
                },
                PaneChild {
                    node: PaneNode::Leaf {
                        id: "l2".into(),
                        group_id: "g2".into(),
                    },
                    size: 300.0,
                    auto: false,
                },
                PaneChild {
                    node: PaneNode::Leaf {
                        id: "l3".into(),
                        group_id: "g2".into(),
                    },
                    size: 300.0,
                    auto: false,
                },
            ],
        };
        s.save_pane_layout(&dup).unwrap();

        let cleaned = s.load_pane_layout().unwrap();
        let mut ids = Vec::new();
        collect_group_ids(&cleaned, &mut ids);
        ids.sort();
        assert_eq!(ids, vec!["g1".to_string(), "g2".to_string()]);
    }

    #[test]
    fn load_pane_layout_falls_back_to_reconstruction_when_root_itself_is_orphaned() {
        // 全グループが入れ替わった等でルート自体(裸のLeaf)が孤児になった場合は、
        // remove_groupで自己削除できないため、現在のgroupsから素直に再構築する。
        let s = SettingsStore::new_in_memory();
        s.upsert_group(&ColumnGroup {
            id: "g_new".into(),
            order: 0,
            width: 400,
            auto: false,
        })
        .unwrap();
        s.save_pane_layout(&PaneNode::Leaf {
            id: "l1".into(),
            group_id: "g_old_gone".into(),
        })
        .unwrap();

        let root = s.load_pane_layout().unwrap();
        let PaneNode::Leaf { group_id, .. } = &root else {
            panic!("expected Leaf")
        };
        assert_eq!(group_id, "g_new");
    }

    #[test]
    fn pane_layout_round_trips_through_save_and_load() {
        let s = SettingsStore::new_in_memory();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        })
        .unwrap();
        let root = PaneNode::new_leaf("g1");
        s.save_pane_layout(&root).unwrap();
        assert_eq!(s.load_pane_layout().unwrap(), root);
    }

    #[test]
    fn delete_empty_groups_prunes_pane_layout_and_collapses() {
        let s = SettingsStore::new_in_memory();
        let g1 = ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: false,
        };
        let g2 = ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 300,
            auto: false,
        };
        s.upsert_group(&g1).unwrap();
        s.upsert_group(&g2).unwrap();
        // g1をColumn方向に分割してg3を作る(タブは無い状態を模す)
        let mut root = s.load_pane_layout().unwrap();
        assert!(root.insert_sibling("g1", "g3", SplitDirection::Column));
        s.save_pane_layout(&root).unwrap();
        let g3 = ColumnGroup {
            id: "g3".into(),
            order: 2,
            width: 300,
            auto: false,
        };
        s.upsert_group(&g3).unwrap();
        // g3にはタブが無いまま delete_empty_groups を呼ぶ(g1/g2にはタブがある体で columns に積む)
        let c1 = Column {
            id: "c1".into(),
            account_id: "a".into(),
            kind: ColumnKind::Home,
            order: 0,
            filter: FilterQuery::Keywords(vec![]),
            notify_sound: false,
            notify_desktop: false,
            notify_sound_choice: String::new(),
            speech: Default::default(),
            group_id: "g1".into(),
            title: None,
        };
        let c2 = Column {
            id: "c2".into(),
            group_id: "g2".into(),
            ..c1.clone()
        };
        s.upsert_column(&c1).unwrap();
        s.upsert_column(&c2).unwrap();
        s.delete_empty_groups().unwrap();
        // g3(タブ無し)は消え、pane_layoutからも取り除かれてg1側に畳まれている
        let groups = s.load_groups().unwrap();
        assert_eq!(
            groups.iter().map(|g| g.id.clone()).collect::<Vec<_>>(),
            vec!["g1", "g2"]
        );
        let root = s.load_pane_layout().unwrap();
        let PaneNode::Split { children, .. } = root else {
            panic!("expected Split")
        };
        assert_eq!(children.len(), 2);
        let PaneNode::Leaf { group_id, .. } = &children[0].node else {
            panic!("expected leaf")
        };
        assert_eq!(group_id, "g1"); // g3が畳まれ、g1が直接の子に戻っている
    }

    #[test]
    fn cache_backend_defaults_to_sqlite_and_roundtrips_postgres() {
        let store = SettingsStore::new_in_memory();
        assert_eq!(
            store.load_cache_backend().unwrap(),
            CacheBackendConfig::Sqlite
        );

        let cfg = CacheBackendConfig::Postgres {
            host: "db.example".into(),
            port: 5432,
            database: "tsumugi".into(),
            user: "app".into(),
            tls: Default::default(),
        };
        store.save_cache_backend(&cfg).unwrap();
        assert_eq!(store.load_cache_backend().unwrap(), cfg);
    }

    /// `new_in_memory`(`Backing::Memory`)の`save`は実際にはディスクへ書かないため、上の
    /// テストだけでは serde の実際のシリアライズ/デシリアライズ(内部タグ付きenum)を通らない。
    /// ここではファイルへ実際に書き出し、再読み込みでPostgres設定が復元されることを検証する
    /// (実運用での再起動シナリオの回帰テスト)。
    #[test]
    fn cache_backend_postgres_config_persists_across_restart_via_json_file() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-cache-backend-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cfg = CacheBackendConfig::Postgres {
            host: "db.example".into(),
            port: 5432,
            database: "tsumugi".into(),
            user: "app".into(),
            tls: Default::default(),
        };
        {
            let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
            s.save_cache_backend(&cfg).unwrap();
        }

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"postgres\""));
        assert!(raw.contains("\"db.example\""));

        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_cache_backend().unwrap(), cfg);

        std::fs::remove_file(&path).ok();
    }

    /// `tls` を持たない古い設定ファイルを読んでも `Prefer` のまま。保存し直して読み直しても変わらない(Issue #540)。
    #[test]
    fn legacy_settings_file_without_tls_keeps_prefer_after_save_and_reload() {
        use crate::domain::DbTlsMode;
        let path = std::env::temp_dir().join(format!(
            "tsumugi-cache-backend-legacy-{}.json",
            uuid::Uuid::new_v4()
        ));
        let legacy = r#"{"cache_backend":{"type":"postgres","host":"db","port":5432,"database":"t","user":"u"}}"#;
        std::fs::write(&path, legacy).unwrap();

        let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        let loaded = s.load_cache_backend().unwrap();
        assert!(matches!(
            loaded,
            CacheBackendConfig::Postgres { ref tls, .. } if tls.mode == DbTlsMode::Prefer
        ));
        s.save_cache_backend(&loaded).unwrap();
        drop(s);

        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_cache_backend().unwrap(), loaded);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn cache_backend_tls_with_ca_persists_via_json_file() {
        use crate::domain::{DbTls, DbTlsMode};
        let path = std::env::temp_dir().join(format!(
            "tsumugi-cache-backend-tls-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cfg = CacheBackendConfig::MySql {
            host: "db.example".into(),
            port: 3306,
            database: "tsumugi".into(),
            user: "app".into(),
            tls: DbTls {
                mode: DbTlsMode::VerifyFull,
                ca_pem: Some("PEM-TEXT".into()),
            },
        };
        {
            let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
            s.save_cache_backend(&cfg).unwrap();
        }
        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_cache_backend().unwrap(), cfg);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn group_auto_roundtrips_and_set_group_auto_updates() {
        let s = store();
        s.upsert_group(&ColumnGroup {
            id: "g1".into(),
            order: 0,
            width: 300,
            auto: true,
        })
        .unwrap();
        s.upsert_group(&ColumnGroup {
            id: "g2".into(),
            order: 1,
            width: 300,
            auto: false,
        })
        .unwrap();
        let groups = s.load_groups().unwrap();
        assert!(groups.iter().find(|g| g.id == "g1").unwrap().auto);
        assert!(!groups.iter().find(|g| g.id == "g2").unwrap().auto);

        s.set_group_auto("g2", true).unwrap();
        let groups = s.load_groups().unwrap();
        assert!(groups.iter().find(|g| g.id == "g2").unwrap().auto);
    }

    /// JSONファイルへの実書き込み・再読み込みを検証（Memoryバッキングでは検証できない部分）。
    #[test]
    fn persists_to_plain_text_json_file_and_reloads() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-settings-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        {
            let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
            s.upsert_account(&account("a1")).unwrap();
            s.upsert_group(&ColumnGroup {
                id: "g1".into(),
                order: 0,
                width: 300,
                auto: false,
            })
            .unwrap();
            s.upsert_column(&column("c1", "a1", 0)).unwrap();
        }

        // ファイルはプレーンテキスト(JSON)であること
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"a1\""));
        assert!(serde_json::from_str::<serde_json::Value>(&raw).is_ok());

        // 再読み込みでデータが復元される
        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_accounts().unwrap().len(), 1);
        assert_eq!(reloaded.load_columns().unwrap().len(), 1);

        std::fs::remove_file(&path).ok();
    }

    /// backgroundImage(Base64 data URL)を含む旧形式JSONを読み込むと、backgrounds/ にファイルが
    /// 書き出され、backgroundKind/backgroundPath に自動移行されること。
    #[test]
    fn migrates_legacy_base64_background_image_to_file() {
        let path =
            std::env::temp_dir().join(format!("tsumugi-legacy-bg-{}.json", uuid::Uuid::new_v4()));
        let backgrounds_dir =
            std::env::temp_dir().join(format!("tsumugi-legacy-bg-dir-{}", uuid::Uuid::new_v4()));
        // 1x1 の透明PNGのBase64(実データでなくてもデコードできれば十分)。
        let legacy_json = r#"{
            "ui": {
                "theme": "dark",
                "defaultColumnWidth": 300,
                "backgroundImage": "data:image/png;base64,iVBORw0KGgo="
            }
        }"#;
        std::fs::write(&path, legacy_json).unwrap();

        let s = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        let ui = s.load_ui().unwrap();
        assert_eq!(
            ui.background_kind,
            Some(crate::domain::BackgroundKind::Image)
        );
        let bg_path = ui.background_path.expect("background_path should be set");
        assert!(std::path::Path::new(&bg_path).exists());
        assert!(bg_path.starts_with(backgrounds_dir.to_str().unwrap()));

        // 書き戻され、再読込でも同じ結果になること(次回起動時に再移行が走らない)。
        let reloaded = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        assert_eq!(reloaded.load_ui().unwrap().background_path, Some(bg_path));

        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&backgrounds_dir).ok();
    }

    /// backgroundImage のBase64デコードに失敗した場合でも、起動時パニックせず
    /// backgroundImageキーを削除して読み込みが継続すること(background_kind/background_pathはNoneのまま)。
    #[test]
    fn no_panic_on_invalid_legacy_background_image_base64() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-invalid-bg-b64-{}.json",
            uuid::Uuid::new_v4()
        ));
        let backgrounds_dir = std::env::temp_dir().join(format!(
            "tsumugi-invalid-bg-b64-dir-{}",
            uuid::Uuid::new_v4()
        ));
        let legacy_json = r#"{
            "ui": {
                "theme": "dark",
                "defaultColumnWidth": 300,
                "backgroundImage": "data:image/png;base64,not valid base64!!!"
            }
        }"#;
        std::fs::write(&path, legacy_json).unwrap();

        let s = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        let ui = s.load_ui().unwrap();
        assert_eq!(ui.background_kind, None);
        assert_eq!(ui.background_path, None);
        // backgrounds_dir へのファイル書き出しは行われない(create_dir_all前にreturnする)こと。
        assert!(!backgrounds_dir.exists());

        // 不正な backgroundImage キーはファイルから削除され、再移行が走らないこと
        // (次回起動時も同じ警告が無限に出続けない)。
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("backgroundImage"));
        let reloaded = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        let reloaded_ui = reloaded.load_ui().unwrap();
        assert_eq!(reloaded_ui.background_kind, None);
        assert_eq!(reloaded_ui.background_path, None);

        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&backgrounds_dir).ok();
    }

    /// 背景画像の書き出しに失敗(ここでは保存先ディレクトリを作れない)しても、元の
    /// backgroundImage をファイルから消さないこと。次回起動で再試行でき、成功すれば移行されること(Issue #623)。
    #[test]
    fn keeps_legacy_background_image_when_file_write_fails() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-bg-write-fail-{}.json",
            uuid::Uuid::new_v4()
        ));
        // 通常ファイルの配下は create_dir_all が必ず失敗する(権限に依らない)。
        let blocker = std::env::temp_dir().join(format!(
            "tsumugi-bg-write-fail-blocker-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&blocker, b"not a directory").unwrap();
        let broken_dir = blocker.join("backgrounds");
        let data_url = "data:image/png;base64,iVBORw0KGgo=";
        std::fs::write(
            &path,
            format!(
                r#"{{"ui":{{"theme":"dark","defaultColumnWidth":300,"backgroundImage":"{data_url}"}}}}"#
            ),
        )
        .unwrap();

        let s = SettingsStore::new(path.clone(), broken_dir).unwrap();
        let ui = s.load_ui().unwrap();
        assert_eq!(ui.background_kind, None);
        assert_eq!(ui.background_path, None);

        // 元のデータがファイルに残っている。
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["ui"]["backgroundImage"], data_url);

        // 書き込める状態に戻った次の起動で移行できる。
        let backgrounds_dir = std::env::temp_dir().join(format!(
            "tsumugi-bg-write-fail-dir-{}",
            uuid::Uuid::new_v4()
        ));
        let reloaded = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        let bg_path = reloaded
            .load_ui()
            .unwrap()
            .background_path
            .expect("migrated on retry");
        assert!(std::path::Path::new(&bg_path).exists());
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("backgroundImage"));

        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&blocker).ok();
        std::fs::remove_dir_all(&backgrounds_dir).ok();
    }

    /// 移行に失敗した起動中に設定を保存すると settings.json から backgroundImage が消えるが、
    /// その前に退避したファイルには元のデータが残ること(Issue #687)。
    #[test]
    fn backs_up_settings_when_legacy_background_migration_fails() {
        let path =
            std::env::temp_dir().join(format!("tsumugi-bg-backup-{}.json", uuid::Uuid::new_v4()));
        let backup = path.with_extension("json.bak-legacy-background");
        let blocker = std::env::temp_dir().join(format!(
            "tsumugi-bg-backup-blocker-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&blocker, b"not a directory").unwrap();
        let broken_dir = blocker.join("backgrounds");
        let data_url = "data:image/png;base64,iVBORw0KGgo=";
        std::fs::write(
            &path,
            format!(
                r#"{{"ui":{{"theme":"dark","defaultColumnWidth":300,"backgroundImage":"{data_url}"}}}}"#
            ),
        )
        .unwrap();

        let s = SettingsStore::new(path.clone(), broken_dir).unwrap();
        // 失敗した起動中に何か設定を保存する。型付きデータから書き直されるので、キーは消える。
        let mut ui = s.load_ui().unwrap();
        ui.default_column_width = 400;
        s.save_ui(&ui).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("backgroundImage"));

        // 退避ファイルには元の backgroundImage が残っている。
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&backup).unwrap()).unwrap();
        assert_eq!(saved["ui"]["backgroundImage"], data_url);

        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&backup).ok();
        std::fs::remove_file(&blocker).ok();
    }

    /// 退避ファイルがすでにあれば上書きしないこと(最初に残したものが元のデータ)。
    #[test]
    fn does_not_overwrite_existing_legacy_background_backup() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-bg-backup-keep-{}.json",
            uuid::Uuid::new_v4()
        ));
        let backup = path.with_extension("json.bak-legacy-background");
        let blocker = std::env::temp_dir().join(format!(
            "tsumugi-bg-backup-keep-blocker-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&blocker, b"not a directory").unwrap();
        std::fs::write(&backup, b"original backup").unwrap();
        std::fs::write(
            &path,
            r#"{"ui":{"theme":"dark","defaultColumnWidth":300,"backgroundImage":"data:image/png;base64,iVBORw0KGgo="}}"#,
        )
        .unwrap();

        SettingsStore::new(path.clone(), blocker.join("backgrounds")).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), b"original backup");

        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&backup).ok();
        std::fs::remove_file(&blocker).ok();
    }

    /// 移行が成功したとき、または backgroundImage が無いときは退避ファイルを作らないこと。
    #[test]
    fn no_legacy_background_backup_when_migration_succeeds() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-bg-backup-none-{}.json",
            uuid::Uuid::new_v4()
        ));
        let backup = path.with_extension("json.bak-legacy-background");
        let backgrounds_dir = std::env::temp_dir().join(format!(
            "tsumugi-bg-backup-none-dir-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(
            &path,
            r#"{"ui":{"theme":"dark","defaultColumnWidth":300,"backgroundImage":"data:image/png;base64,iVBORw0KGgo="}}"#,
        )
        .unwrap();
        SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        assert!(!backup.exists());

        std::fs::write(&path, r#"{"ui":{"theme":"dark","defaultColumnWidth":300}}"#).unwrap();
        SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        assert!(!backup.exists());

        std::fs::remove_file(&path).ok();
        std::fs::remove_dir_all(&backgrounds_dir).ok();
    }

    /// backgroundImage が空文字/未設定の場合は移行処理が何もしないこと。
    #[test]
    fn no_migration_when_legacy_background_image_absent() {
        let path =
            std::env::temp_dir().join(format!("tsumugi-no-bg-{}.json", uuid::Uuid::new_v4()));
        let backgrounds_dir =
            std::env::temp_dir().join(format!("tsumugi-no-bg-dir-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, r#"{"ui":{"theme":"dark","defaultColumnWidth":300}}"#).unwrap();

        let s = SettingsStore::new(path.clone(), backgrounds_dir.clone()).unwrap();
        let ui = s.load_ui().unwrap();
        assert_eq!(ui.background_kind, None);
        assert_eq!(ui.background_path, None);
        assert!(!backgrounds_dir.exists());

        std::fs::remove_file(&path).ok();
    }

    /// リネーム前のビルドが書き出した旧キー名("group_id")の pane_layout を含む設定ファイルでも
    /// 起動時に読み込めること(Issue #31)。実際にユーザ環境で発生した"missing field groupId"クラッシュの回帰テスト。
    #[test]
    fn loads_settings_with_legacy_snake_case_pane_layout_group_id() {
        let path = std::env::temp_dir().join(format!(
            "tsumugi-legacy-pane-layout-{}.json",
            uuid::Uuid::new_v4()
        ));
        let legacy_json = r#"{
            "groups": [{"id": "g1", "order": 0, "width": 300, "auto": false}],
            "pane_layout": {
                "type": "split",
                "id": "root",
                "direction": "row",
                "children": [
                    {
                        "node": {"type": "leaf", "id": "l1", "group_id": "g1"},
                        "size": 300.0,
                        "auto": false
                    }
                ]
            }
        }"#;
        std::fs::write(&path, legacy_json).unwrap();

        let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        let root = s.load_pane_layout().unwrap();
        let PaneNode::Split { children, .. } = root else {
            panic!("expected Split")
        };
        let PaneNode::Leaf { group_id, .. } = &children[0].node else {
            panic!("expected Leaf")
        };
        assert_eq!(group_id, "g1");

        std::fs::remove_file(&path).ok();
    }

    /// 旧バージョン(SQLite一体型 tsumugi.db)からの移行: 実際に使う
    /// `db::open_settings`(スキーマ+旧マイグレーション適用)経由で開いた接続から、
    /// account/column/column_group/app_setting が新しいJSON設定へ正しく移ることを検証する。
    #[test]
    fn migrates_from_legacy_sqlite_to_json() {
        let legacy_path = std::env::temp_dir().join(format!(
            "tsumugi-legacy-migrate-{}.db",
            uuid::Uuid::new_v4()
        ));
        let json_path = std::env::temp_dir().join(format!(
            "tsumugi-migrated-settings-{}.json",
            uuid::Uuid::new_v4()
        ));

        let legacy_conn = crate::store::db::open_settings(&legacy_path).unwrap();
        legacy_conn
            .execute(
                "INSERT INTO account (id, host, username, user_id, display_name, avatar_url)
                 VALUES ('acc1', 'misskey.io', 'me', 'u1', 'Me', NULL)",
                [],
            )
            .unwrap();
        legacy_conn
            .execute(
                "INSERT INTO column_group (id, ord, width, auto) VALUES ('g1', 0, 300, 0)",
                [],
            )
            .unwrap();
        legacy_conn
            .execute(
                "INSERT INTO column_def (id, account_id, kind, ord, width, filter, notify_sound, notify_desktop, group_id)
                 VALUES ('c1', 'acc1', '{\"type\":\"home\"}', 0, 300, '{\"kind\":\"keywords\",\"value\":[]}', 0, 1, 'g1')",
                [],
            )
            .unwrap();
        legacy_conn
            .execute(
                "INSERT INTO app_setting (key, value) VALUES ('mute', '{\"ngWords\":[\"spam\"],\"ngUsers\":[],\"ngInstances\":[]}')",
                [],
            )
            .unwrap();

        let migrated =
            migrate_from_legacy_sqlite(&json_path, &legacy_conn, &std::env::temp_dir()).unwrap();
        drop(legacy_conn);

        assert_eq!(migrated.load_accounts().unwrap().len(), 1);
        assert_eq!(migrated.load_accounts().unwrap()[0].id, "acc1");
        assert_eq!(migrated.load_columns().unwrap().len(), 1);
        assert_eq!(migrated.load_groups().unwrap().len(), 1);
        assert_eq!(
            migrated.load_mute().unwrap().ng_words,
            vec!["spam".to_string()]
        );

        // JSONファイルとして実際に書き出されている(プレーンテキスト)ことも確認
        let raw = std::fs::read_to_string(&json_path).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&raw).is_ok());
        assert!(raw.contains("acc1"));

        std::fs::remove_file(&legacy_path).ok();
        std::fs::remove_file(&json_path).ok();
    }

    fn snap(users: &[&str], words: &[&str]) -> ServerMuteSnapshot {
        ServerMuteSnapshot::new(
            users.iter().map(|s| s.to_string()),
            words.iter().map(|s| s.to_string()),
        )
    }

    #[test]
    fn server_mute_snapshot_is_sorted_and_deduplicated() {
        let s = snap(&["u2", "u1", "u2"], &["w:b", "w:a"]);

        assert_eq!(s.users, vec!["u1".to_string(), "u2".to_string()]);
        assert_eq!(s.words, vec!["w:a".to_string(), "w:b".to_string()]);
    }

    #[test]
    fn removed_any_since_detects_only_removals() {
        let prev = snap(&["u1", "u2"], &["w:a"]);

        assert!(
            !snap(&["u1", "u2"], &["w:a"]).removed_any_since(&prev),
            "変化なし"
        );
        assert!(
            !snap(&["u1", "u2", "u3"], &["w:a", "w:b"]).removed_any_since(&prev),
            "増えただけ"
        );
        assert!(
            snap(&["u1"], &["w:a"]).removed_any_since(&prev),
            "ユーザーが減った"
        );
        assert!(
            snap(&["u1", "u2"], &[]).removed_any_since(&prev),
            "ワードが減った"
        );
        assert!(
            snap(&["u1", "u3"], &["w:a"]).removed_any_since(&prev),
            "入れ替わりは、古い方が消えた = 解除"
        );
    }

    #[test]
    fn server_mute_snapshot_roundtrip_per_account() {
        let s = store();
        assert_eq!(s.load_server_mute_snapshot("a1").unwrap(), None);

        s.save_server_mute_snapshot("a1", &snap(&["u1"], &["w:a"]))
            .unwrap();
        s.save_server_mute_snapshot("a2", &snap(&["u9"], &[]))
            .unwrap();

        assert_eq!(
            s.load_server_mute_snapshot("a1").unwrap(),
            Some(snap(&["u1"], &["w:a"]))
        );
        assert_eq!(
            s.load_server_mute_snapshot("a2").unwrap(),
            Some(snap(&["u9"], &[]))
        );
    }

    #[test]
    fn settings_json_without_server_mute_snapshots_still_loads() {
        let data: SettingsData = serde_json::from_str(r#"{"accounts":[]}"#).unwrap();

        assert!(data.server_mute_snapshots.is_empty());
    }

    #[test]
    fn replace_swaps_the_whole_settings_and_snapshot_returns_a_copy() {
        let s = SettingsStore::new_in_memory();
        s.upsert_account(&account("old")).unwrap();
        let mut new = s.snapshot();
        new.accounts = vec![account("new")];
        new.mute = MuteConfig {
            ng_words: vec!["x".into()],
            ..MuteConfig::default()
        };

        s.replace(new).unwrap();

        let snap = s.snapshot();
        assert_eq!(snap.accounts, vec![account("new")]);
        assert_eq!(snap.mute.ng_words, vec!["x".to_string()]);
    }

    #[test]
    fn replace_keeps_the_previous_state_when_saving_fails() {
        let dir =
            std::env::temp_dir().join(format!("tsumugi-replace-fail-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = SettingsStore::new(dir.join("settings.json"), dir.join("backgrounds")).unwrap();
        s.upsert_account(&account("old")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap(); // 以後の保存は失敗する

        let mut new = s.snapshot();
        new.accounts = vec![account("new")];

        assert!(s.replace(new).is_err());
        assert_eq!(
            s.snapshot().accounts,
            vec![account("old")],
            "保存に失敗したら、メモリ上の状態は変わらない"
        );
    }

    #[test]
    fn save_ui_rejects_dangerous_external_urls_and_keeps_the_old_value() {
        let s = store();
        let mut ui = UiPrefs::default();
        ui.search_engine_url = "javascript:alert({query})".into();
        assert!(s.save_ui(&ui).is_err());
        assert_eq!(
            s.load_ui().unwrap().search_engine_url,
            UiPrefs::default().search_engine_url
        );

        let mut ui = UiPrefs::default();
        ui.summaly_proxy_url = "ftp://example.com/".into();
        assert!(s.save_ui(&ui).is_err());
        assert_eq!(s.load_ui().unwrap().summaly_proxy_url, "");
    }

    #[test]
    fn changing_the_summaly_url_clears_the_imported_flag_but_other_changes_do_not() {
        let s = store();
        let mut data = SettingsData::default();
        data.ui.summaly_proxy_url = "https://a.example/url".into();
        data.summaly_proxy_imported = true;
        s.replace(data).unwrap();
        assert!(s.summaly_proxy_imported());

        let mut ui = s.load_ui().unwrap();
        ui.theme = "dark".into();
        s.save_ui(&ui).unwrap();
        assert!(
            s.summaly_proxy_imported(),
            "他の項目の保存では、インポート由来のまま"
        );

        ui.summaly_proxy_url = "https://b.example/url".into();
        s.save_ui(&ui).unwrap();
        assert!(!s.summaly_proxy_imported(), "取得先を変えたら手入力扱い");
    }

    #[test]
    fn trust_summaly_proxy_clears_the_flag_and_exposes_the_allowlist_entry() {
        let s = store();
        let mut data = SettingsData::default();
        data.ui.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        data.summaly_proxy_imported = true;
        s.replace(data).unwrap();
        assert_eq!(
            s.trusted_summaly_allowlist_entry(),
            None,
            "インポート由来は許可リストに入れない"
        );

        s.trust_summaly_proxy("http://192.168.1.10:3030/url")
            .unwrap();
        assert!(!s.summaly_proxy_imported());
        assert_eq!(
            s.trusted_summaly_allowlist_entry().as_deref(),
            Some("192.168.1.10:3030")
        );
    }

    #[test]
    fn trust_summaly_proxy_refuses_when_the_stored_url_is_not_the_one_the_caller_saw() {
        let s = store();
        let mut data = SettingsData::default();
        data.ui.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        data.summaly_proxy_imported = true;
        s.replace(data).unwrap();

        // 古い画面が見ていた別の値では、信頼されない。
        assert!(s.trust_summaly_proxy("http://other.example/url").is_err());
        assert!(
            s.summaly_proxy_imported(),
            "拒否したら、インポート由来のまま"
        );
        assert_eq!(s.trusted_summaly_allowlist_entry(), None);
    }

    #[test]
    fn the_allowlist_entry_is_none_for_a_summaly_url_that_is_not_http_or_https() {
        // 検証を通らない経路(旧SQLiteからの移行など)で入った値でも、許可リストには入れない。
        let s = store();
        let mut data = SettingsData::default();
        data.ui.summaly_proxy_url = "ftp://192.168.1.1/".into();
        data.summaly_proxy_imported = false;
        s.replace(data).unwrap();
        assert_eq!(s.trusted_summaly_allowlist_entry(), None);
    }

    #[test]
    fn imported_flag_is_false_and_no_entry_when_no_summaly_url_is_set() {
        let s = store();
        let mut data = SettingsData::default();
        data.summaly_proxy_imported = true; // 取得先が空
        s.replace(data).unwrap();
        assert!(!s.summaly_proxy_imported());
        assert_eq!(s.trusted_summaly_allowlist_entry(), None);
    }

    #[test]
    fn invalid_external_urls_in_the_file_are_reset_on_load_without_rewriting_the_file() {
        let path =
            std::env::temp_dir().join(format!("tsumugi-bad-urls-{}.json", uuid::Uuid::new_v4()));
        let json = r#"{"ui":{"theme":"dark","defaultColumnWidth":300,"searchEngineUrl":"javascript:alert({query})","summalyProxyUrl":"data:text/plain,x"}}"#;
        std::fs::write(&path, json).unwrap();

        let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        let ui = s.load_ui().unwrap();
        assert_eq!(ui.search_engine_url, UiPrefs::default().search_engine_url);
        assert_eq!(ui.summaly_proxy_url, "");
        assert_eq!(ui.theme, "dark", "他の項目はそのまま");
        // 読み込みだけではファイルを書き換えない(次の保存で反映される)。
        assert_eq!(std::fs::read_to_string(&path).unwrap(), json);

        // 無効な値が残っていないので、他の項目の保存は失敗しない。
        let mut ui = s.load_ui().unwrap();
        ui.theme = "light".into();
        s.save_ui(&ui).unwrap();

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn old_settings_file_without_speech_loads_with_speech_off() {
        let d: SettingsData = serde_json::from_str("{}").unwrap();
        assert_eq!(d.speech, crate::domain::SpeechSettings::default());
        let c: Column = serde_json::from_str(
            r#"{"id":"c","accountId":"a","kind":{"type":"home"},"order":0,
                "filter":{"kind":"keywords","value":[]},"notifySound":false,"notifyDesktop":false,
                "notifySoundChoice":"","groupId":"g","title":null}"#,
        )
        .unwrap();
        assert_eq!(c.speech, crate::domain::ColumnSpeech::default());
    }

    #[test]
    fn update_speech_returns_and_keeps_the_new_value() {
        let s = SettingsStore::new_in_memory();
        let got = s
            .update_speech(|v| {
                v.enabled = true;
                v.external_url = "http://h:1".into();
            })
            .unwrap();
        assert!(got.enabled);
        assert_eq!(s.load_speech().external_url, "http://h:1");
    }

    #[test]
    fn set_column_speech_updates_only_that_column_and_reports_missing() {
        let s = SettingsStore::new_in_memory();
        s.upsert_column(&column("c1", "a1", 0)).unwrap();
        s.upsert_column(&column("c2", "a1", 1)).unwrap();
        let on = crate::domain::ColumnSpeech {
            enabled: true,
            queue_limit: 3,
            ..Default::default()
        };
        assert!(s.set_column_speech("c1", on.clone()).unwrap());
        assert_eq!(s.load_column("c1").unwrap().speech, on);
        assert_eq!(
            s.load_column("c2").unwrap().speech,
            crate::domain::ColumnSpeech::default()
        );
        assert!(
            !s.set_column_speech("nope", on).unwrap(),
            "存在しないカラムは false"
        );
        assert!(s.load_column("nope").is_none());
    }

    // ---- 保存の失敗(Issue #696) ----

    /// `break_dir` すると、以後の保存が失敗するストア。`seeded_data` を保存済み。
    fn seeded_file_store() -> (SettingsStore, BrokenDisk) {
        let disk = BrokenDisk::new();
        let s = SettingsStore::new(disk.path("settings.json"), disk.path("backgrounds")).unwrap();
        s.replace(seeded_data()).unwrap();
        (s, disk)
    }

    /// `update_ops` のすべての操作が、何かを変えられる初期データ。
    fn seeded_data() -> SettingsData {
        let group = |id: &str, order: i32| ColumnGroup {
            id: id.into(),
            order,
            width: 300,
            auto: false,
        };
        let mut data = SettingsData::default();
        data.accounts = vec![account("a1")];
        data.groups = vec![group("g1", 0), group("g2", 1), group("g_empty", 2)];
        data.columns = vec![
            column("c1", "a1", 0),
            Column {
                group_id: "g2".into(),
                ..column("c2", "a1", 1)
            },
        ];
        data.pane_layout = Some(PaneNode::new_leaf("g1"));
        data.ui.summaly_proxy_url = "https://a.example/url".into();
        data.summaly_proxy_imported = true;
        data.plugins
            .installed
            .insert("p0".into(), Default::default());
        data
    }

    type UpdateOp = (&'static str, fn(&SettingsStore) -> Result<()>);

    /// `SettingsStore` の更新操作すべて。更新メソッドを足したら、ここにも足す。
    fn update_ops() -> Vec<UpdateOp> {
        vec![
            ("upsert_account", |s| s.upsert_account(&account("a2"))),
            ("delete_account", |s| s.delete_account("a1")),
            ("replace", |s| s.replace(SettingsData::default())),
            ("upsert_group", |s| {
                s.upsert_group(&ColumnGroup {
                    id: "g3".into(),
                    order: 3,
                    width: 300,
                    auto: false,
                })
            }),
            ("set_group_width", |s| s.set_group_width("g1", 420)),
            ("set_group_auto", |s| s.set_group_auto("g1", true)),
            ("reorder_groups", |s| {
                s.reorder_groups(&["g2".into(), "g1".into()])
            }),
            ("delete_empty_groups", |s| s.delete_empty_groups()),
            ("set_column_title", |s| s.set_column_title("c1", Some("t"))),
            ("set_column_notify", |s| {
                s.set_column_notify("c1", false, true, "chime")
            }),
            ("upsert_column", |s| s.upsert_column(&column("c3", "a1", 2))),
            ("delete_column", |s| s.delete_column("c1")),
            ("save_mute", |s| {
                s.save_mute(&MuteConfig {
                    ng_words: vec!["x".into()],
                    ..Default::default()
                })
            }),
            ("save_server_mute_snapshot", |s| {
                s.save_server_mute_snapshot("a1", &snap(&["u1"], &[]))
            }),
            ("save_cache_backend", |s| {
                s.save_cache_backend(&CacheBackendConfig::Postgres {
                    host: "db.example".into(),
                    port: 5432,
                    database: "tsumugi".into(),
                    user: "app".into(),
                    tls: Default::default(),
                })
            }),
            ("update_mcp", |s| {
                s.update_mcp(|m| m.exposed_account_ids = vec!["a1".into()])
                    .map(|_| ())
            }),
            ("update_speech", |s| {
                s.update_speech(|v| v.enabled = true).map(|_| ())
            }),
            ("set_column_speech", |s| {
                let speech = crate::domain::ColumnSpeech {
                    enabled: true,
                    ..Default::default()
                };
                s.set_column_speech("c1", speech).map(|_| ())
            }),
            ("set_local_model_license_version", |s| {
                s.set_local_model_license_version("v1")
            }),
            ("set_plugins_enabled", |s| s.set_plugins_enabled(true)),
            ("put_plugin", |s| s.put_plugin("p", Default::default())),
            ("set_plugin_enabled", |s| s.set_plugin_enabled("p0", true)),
            ("remove_plugin", |s| s.remove_plugin("p0")),
            ("set_speech_core_terms_version", |s| {
                s.set_speech_core_terms_version("v1")
            }),
            ("save_notify", |s| {
                let mut notify = s.load_notify()?;
                notify.sound_choice = "chime".into();
                s.save_notify(&notify)
            }),
            ("save_ui", |s| {
                let mut ui = s.load_ui()?;
                ui.summaly_proxy_url = "https://b.example/url".into();
                s.save_ui(&ui)
            }),
            ("trust_summaly_proxy", |s| {
                s.trust_summaly_proxy("https://a.example/url")
            }),
            ("save_pane_layout", |s| {
                s.save_pane_layout(&PaneNode::new_leaf("g2"))
            }),
            ("move_tab", |s| {
                s.move_tab("c1", "g2", &["c2".into(), "c1".into()])
            }),
        ]
    }

    fn as_json(s: &SettingsStore) -> serde_json::Value {
        serde_json::to_value(s.snapshot()).unwrap()
    }

    /// 下の「保存に失敗したら変わらない」テストが、何も変えない操作で素通りしないことの確認。
    #[test]
    fn every_update_op_in_the_table_changes_data_when_saving_succeeds() {
        for (name, op) in update_ops() {
            let s = store();
            s.replace(seeded_data()).unwrap();
            let before = as_json(&s);
            op(&s).unwrap();
            assert_ne!(as_json(&s), before, "{name} が何も変えていない");
        }
    }

    #[test]
    fn every_update_op_changes_nothing_when_saving_fails() {
        let mut broken = Vec::new();
        for (name, op) in update_ops() {
            let (s, disk) = seeded_file_store();
            disk.break_dir(); // 以後の保存は失敗する
            let before = as_json(&s);
            if op(&s).is_ok() {
                broken.push(format!("{name}: Err にならない"));
            }
            if as_json(&s) != before {
                broken.push(format!("{name}: メモリが変わった"));
            }
        }
        assert!(broken.is_empty(), "{broken:#?}");
    }

    #[test]
    fn a_failed_change_is_not_written_by_the_next_successful_save() {
        let (s, disk) = seeded_file_store();
        disk.break_dir();
        assert!(s
            .update_mcp(|m| m.exposed_account_ids = vec!["a1".into()])
            .is_err());

        disk.repair_dir();
        s.set_group_width("g1", 420).unwrap();

        let reloaded =
            SettingsStore::new(disk.path("settings.json"), disk.path("backgrounds")).unwrap();
        assert!(reloaded.load_mcp().exposed_account_ids.is_empty());
        assert_eq!(reloaded.load_groups().unwrap()[0].width, 420);
    }

    #[test]
    fn a_failed_save_does_not_trust_an_imported_summaly_proxy() {
        let (s, disk) = seeded_file_store();
        disk.break_dir();

        let mut ui = s.load_ui().unwrap();
        ui.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        assert!(s.save_ui(&ui).is_err());
        assert!(s.trust_summaly_proxy("https://a.example/url").is_err());

        assert!(s.summaly_proxy_imported());
        assert_eq!(s.trusted_summaly_allowlist_entry(), None);
    }

    #[test]
    fn branches_that_do_not_save_succeed_even_when_saving_would_fail() {
        let (s, disk) = seeded_file_store();
        s.trust_summaly_proxy("https://a.example/url").unwrap(); // 信頼済みにしておく
        disk.break_dir();

        assert!(!s.set_column_speech("nope", Default::default()).unwrap());
        s.trust_summaly_proxy("https://a.example/url").unwrap();
        assert!(matches!(
            s.trust_summaly_proxy("https://other.example/url"),
            Err(crate::error::Error::Localized(
                crate::domain::UiMessage::ProxyUrlChanged
            ))
        ));
    }
}
