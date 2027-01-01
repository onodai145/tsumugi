//! Tauri が管理するアプリ状態（command から `State<AppState>` で参照）。

use crate::domain::{Account, EmojiDef, MuteConfig, Note, Notification};
use crate::fence::ColumnFence;
use crate::filter::mute::WordMuteRule;
use crate::session::{AccountManager, SecretStore};
use crate::sound::SoundPlayer;
use crate::store::{DraftStore, NoteCacheStore, SettingsStore};
use crate::stream::ConnectionManager;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// REST/WebSocket 双方で送る User-Agent。
pub const USER_AGENT: &str = concat!(
    "tsumugi/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/onodai145/tsumugi)"
);

/// 認可待ちの MiAuth セッション（session_id -> 発行先 host）。
pub struct PendingMiAuth {
    pub host: String,
}

/// `fetch_backfill`のキャッシュhit/fallback理由(Issue #241)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillOutcome {
    Hit,
    /// cache_eligibleだがいずれかのソースのbackfill境界(get_fetch_boundaries)が未確定でAPIへ。
    /// Issue #228のPR #237で残課題として記載された「実は機能が働いていない」ケースを可視化する。
    /// 注意: 取得に失敗(`Failed`)し続けるソースの境界は確定しないため、このカウンタが増え続ける。
    /// 例えばTQLにREST非対応のソースが入った場合。現状は全ソースがREST対応なので起きない(Issue #429)。
    FallbackBoundaryUnset,
    /// cache_eligibleだが境界は確定済み、範囲外/件数不足でAPIへ。
    /// 境界の読み出し自体がDBエラーで失敗した場合もここに数える(「未確定」とは区別する)。
    FallbackOther,
}

/// キャッシュhit/fallback回数のプロセス内カウンタ(Issue #241)。DB永続化はせず、
/// アプリ再起動でリセットされるセッション単位の統計という位置付け。
#[derive(Default)]
pub struct CacheMetrics {
    backfill_hit: AtomicU64,
    backfill_fallback_boundary: AtomicU64,
    backfill_fallback_other: AtomicU64,
    resume_hit: AtomicU64,
    resume_fallback: AtomicU64,
    /// 起動時の復元で、境界の無いカラムの初回取得をやり直して境界を再確定した回数(Issue #555)。
    resume_boundary_refetch: AtomicU64,
}

impl CacheMetrics {
    pub fn record_backfill(&self, outcome: BackfillOutcome) {
        let counter = match outcome {
            BackfillOutcome::Hit => &self.backfill_hit,
            BackfillOutcome::FallbackBoundaryUnset => &self.backfill_fallback_boundary,
            BackfillOutcome::FallbackOther => &self.backfill_fallback_other,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_resume(&self, hit: bool) {
        let counter = if hit {
            &self.resume_hit
        } else {
            &self.resume_fallback
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// 起動時の復元で、境界の無いカラムの初回取得をやり直し、その結果を反映して画面に返した。
    /// 取得に失敗してキャッシュ表示にフォールバックしたときは数えない(そちらは `record_resume(true)`)。
    pub fn record_resume_boundary_refetch(&self) {
        self.resume_boundary_refetch.fetch_add(1, Ordering::Relaxed);
    }

    pub fn backfill_hit(&self) -> i32 {
        self.backfill_hit
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }

    pub fn backfill_fallback_boundary(&self) -> i32 {
        self.backfill_fallback_boundary
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }

    pub fn backfill_fallback_other(&self) -> i32 {
        self.backfill_fallback_other
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }

    pub fn resume_hit(&self) -> i32 {
        self.resume_hit
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }

    pub fn resume_fallback(&self) -> i32 {
        self.resume_fallback
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }

    pub fn resume_boundary_refetch(&self) -> i32 {
        self.resume_boundary_refetch
            .load(Ordering::Relaxed)
            .try_into()
            .unwrap_or(i32::MAX)
    }
}

pub struct AppState {
    pub http: reqwest::Client,
    /// WebViewから渡された任意URLを取得するコマンド専用のHTTPクライアント(Issue #377)。
    /// 禁止IP(loopback/private/link-local等)への接続を `net_guard` が拒否する。API通信は `http` を使う。
    pub fetch_http: reqwest::Client,
    /// `fetch_http` が例外として許可するホスト(登録アカウントのホスト)。`accounts` が変わったら
    /// `refresh_fetch_allowlist` で差し替える。
    pub fetch_allowlist: crate::net_guard::FetchAllowlist,
    /// URLプレビュー(`fetch_url_preview`)専用の取得クライアント(Issue #549)。`fetch_http` と同じく
    /// 禁止IPへの接続を `net_guard` が拒否するが、許可リストは `preview_allowlist` を使う。
    pub preview_http: reqwest::Client,
    /// `preview_http` が例外として許可するホスト: 登録アカウントのホスト(取得先が空のときの
    /// `https://{host}/url` に必要)と、利用者が設定した取得先。メディア取得の `fetch_allowlist` には
    /// 取得先を入れない(手入力した取得先のホストで、他の取得の保護まで弱めないため)。
    pub preview_allowlist: crate::net_guard::FetchAllowlist,
    pub accounts: Mutex<AccountManager>,
    pub secrets: Box<dyn SecretStore>,
    pub pending: Mutex<HashMap<String, PendingMiAuth>>,
    pub connections: ConnectionManager,
    /// host -> カスタム絵文字一覧（インスタンス単位でキャッシュ）
    pub emoji_cache: Mutex<HashMap<String, Vec<EmojiDef>>>,
    /// account_id -> 接続先サーバーの Misskey バージョン文字列(`/api/meta`)。サーバーサイド検索
    /// (Issue #430)の対応機能判定に使う。取得に成功した値だけ保存し、アプリ再起動まで再取得しない。
    pub server_versions: Mutex<HashMap<String, String>>,
    /// account_id -> 接続先サーバーでノート翻訳が使えるか(`/api/meta` の `translatorAvailable`、Issue #440)。
    /// 取得に成功した値だけ保存し、アプリ再起動まで再取得しない。
    pub translator_available: Mutex<HashMap<String, bool>>,
    /// ローカル NG（ミュート）設定。ストリーム/REST の受信ノートに適用する
    pub mute: Mutex<MuteConfig>,
    /// account_id -> サーバ側でミュート/ブロックしているユーザの userId 集合。
    /// 起動時/アカウント追加時に同期し、受信ノート・通知の抑制に使う（Krile MuteBlockManager 相当）。
    pub server_mutes: Mutex<HashMap<String, HashSet<String>>>,
    /// account_id -> サーバ側ワードミュート(mutedWords)のルール一覧。
    /// server_mutes と同じタイミングで同期し、ノート本文/CWの追加フィルタに使う(Issue #11)。
    pub server_word_mutes: Mutex<HashMap<String, Vec<WordMuteRule>>>,
    /// account_id -> サーバー側ミュート同期の排他ロック。同じアカウントの `sync_server_mutes_core` を、
    /// 取得から保存値の書き込みまで直列にする(Issue #456)。必要になったときに作る。
    /// ロックの順序は「このロック → 境界の書きロック(`ColumnFence::invalidate_boundaries`)」のみ。
    server_mute_sync_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// テスト専用: `client_for` が返すクライアントの API ベースの上書き(`wiremock` の `uri()`)。
    /// 本番のクライアントは `https://{host}/api` 固定で、モック HTTP に向けられないため。
    /// 設定は `set_test_api_base` 経由だけ。全アカウント共通の上書きで、アカウントごとに別のモックは使えない。
    #[cfg(test)]
    test_api_base: Mutex<Option<String>>,
    pub settings: SettingsStore,
    pub drafts: DraftStore,
    /// クライアント側の予約投稿(Issue #60 B)。`AppState::new*` のシグネチャを変えずに済むよう、
    /// 既定はメモリ版で、起動時に `with_scheduled_posts` で永続版へ差し替える。
    pub scheduled_posts: crate::store::ScheduledPostStore,
    /// スケジューラを起こす通知。予約の追加・取り消し・「今すぐ投稿」の後に `notify_one` する。
    pub scheduler_wakeup: std::sync::Arc<tokio::sync::Notify>,
    /// ローカル翻訳（PLaMo 3 Translate、Issue #603）。モデルの置き場は起動時に `with_local_translate` で渡す。
    /// `AppState::new*` のシグネチャを変えずに済むよう、既定は「非対応」。
    pub local_translate: std::sync::Arc<crate::translate::LocalTranslate>,
    /// ローカル翻訳のモデルの取得・状態・削除（Issue #603）。既定は非対応（`unconfigured`）で、起動時に `with_local_models` で差し替える。
    pub local_models: std::sync::Arc<crate::translate::LocalModels>,
    /// 読み上げのキューと状態(Issue #625)。依存を持たないので、`AppState::new*` のシグネチャは変えずに
    /// 既定値で作る。ワーカーは起動時に `tts::runtime::spawn` が走らせる。
    pub speech: std::sync::Arc<crate::tts::manager::SpeechManager>,
    /// 内蔵 VOICEVOX CORE(Issue #625 段階2)。既定は非対応(`unconfigured`)で、起動時に `with_speech_core` で差し替える。
    pub speech_core: std::sync::Arc<crate::tts::voicevox::SpeechCore>,
    /// OS 標準の音声合成(Issue #837)。既定は非対応(`unsupported`)で、起動時に `with_speech_os` で差し替える。
    pub speech_os: std::sync::Arc<crate::tts::os::OsSpeech>,
    /// 画面に渡さないファイルの許可の表(Issue #612 2本目)。画面はここの識別子でしかファイルを指せない。
    pub file_grants: crate::file_grants::FileGrants,
    /// MCPサーバーの実行状態と、実行中のサーバーが読むトークン(Issue #557)。デスクトップのみ。
    #[cfg(desktop)]
    pub mcp: crate::mcp::server::McpRuntime,
    pub cache: NoteCacheStore,
    /// ノートキャッシュDB(`cache.db`)を置くディレクトリ。`set_cache_backend`がSqliteへ
    /// 切り替える際に`cache_dir.join("cache.db")`を再度開くために保持する(Issue #115 Phase 2)。
    pub cache_dir: std::path::PathBuf,
    /// カラムごとの、ギャップ埋め・追いかけ取得の実行中の管理(Issue #147 / #648)。
    pub gap_fill_in_flight: Mutex<crate::stream::catch_up::InFlight>,
    /// 通知音のネイティブ再生(Issue #12)。
    pub sound: SoundPlayer,
    /// キャッシュhit/fallback回数の集計(Issue #241)。Backstageの「メトリクス」タブ用。
    pub cache_metrics: CacheMetrics,
    /// カラムごとの世代とロック。`update_column` / `close_column` と、実行中の REST 取得の
    /// キャッシュ書き込みの競合を防ぐ(Issue #446)。
    pub column_fence: ColumnFence,
    /// アカウント削除が、トークンを消してから確定する(または書き戻す)までの間、書きロックを持つ。
    /// トークンの読み取り失敗を状態として記録する処理(予約投稿のスケジューラ)は、読みロックを取ってから読む(Issue #694)。
    /// ログインの保存(`persist_login`)も、token を控えてから書き戻すまで読みロックを持つ(Issue #696)。
    pub(crate) token_removal: std::sync::RwLock<()>,
    /// プラグイン(Issue #559)の実行スレッドと、コード・保存領域の置き場。
    pub plugin_runtime: Arc<crate::plugin::runtime::PluginRuntime>,
    pub plugin_files: Arc<crate::plugin::store::PluginFiles>,
}

impl AppState {
    /// 永続化済みアカウントを読み込んで初期化する。
    pub fn new(
        secrets: Box<dyn SecretStore>,
        settings: SettingsStore,
        drafts: DraftStore,
        cache: NoteCacheStore,
        cache_dir: std::path::PathBuf,
    ) -> Self {
        Self::new_with_sound(
            secrets,
            settings,
            drafts,
            cache,
            cache_dir,
            SoundPlayer::spawn(),
        )
    }

    /// 予約投稿のストアを差し替える(起動時に永続版へ)。
    pub fn with_scheduled_posts(mut self, store: crate::store::ScheduledPostStore) -> Self {
        self.scheduled_posts = store;
        self
    }

    /// ローカル翻訳のマネージャーを差し替える(起動時にモデルの置き場つきのものへ)。
    pub fn with_local_translate(
        mut self,
        local_translate: std::sync::Arc<crate::translate::LocalTranslate>,
    ) -> Self {
        self.local_translate = local_translate;
        self
    }

    /// ローカル翻訳のモデル管理を差し替える(起動時にモデルの置き場つきのものへ)。
    pub fn with_local_models(
        mut self,
        local_models: std::sync::Arc<crate::translate::LocalModels>,
    ) -> Self {
        self.local_models = local_models;
        self
    }

    pub fn with_speech_core(
        mut self,
        speech_core: std::sync::Arc<crate::tts::voicevox::SpeechCore>,
    ) -> Self {
        self.speech_core = speech_core;
        self
    }

    pub fn with_speech_os(mut self, speech_os: std::sync::Arc<crate::tts::os::OsSpeech>) -> Self {
        self.speech_os = speech_os;
        self
    }

    /// プラグインの置き場(app_data_dir/plugins)。
    pub fn with_plugins_dir(mut self, dir: std::path::PathBuf) -> Self {
        self.plugin_files = Arc::new(crate::plugin::store::PluginFiles::new(dir));
        self
    }

    /// `sound` フィールドの構築方法を差し替え可能にした内部コンストラクタ。
    /// 本番経路は `new`(実デバイスを開くスレッドを立てる)、テスト経路は
    /// `new_for_test`(何も立てない `SoundPlayer::new_for_test`)から呼ばれる。
    fn new_with_sound(
        secrets: Box<dyn SecretStore>,
        settings: SettingsStore,
        drafts: DraftStore,
        cache: NoteCacheStore,
        cache_dir: std::path::PathBuf,
        sound: SoundPlayer,
    ) -> Self {
        let accounts = settings.load_accounts().unwrap_or_else(|e| {
            log::error!("failed to load accounts: {e}");
            Vec::new()
        });
        let mute = settings.load_mute().unwrap_or_default();
        let fetch_allowlist = crate::net_guard::FetchAllowlist::default();
        fetch_allowlist.replace(hosts_with_token(&accounts, secrets.as_ref()));
        let preview_allowlist = crate::net_guard::FetchAllowlist::default();
        preview_allowlist.replace(preview_allowlist_hosts(
            &accounts,
            secrets.as_ref(),
            &settings,
        ));
        Self {
            http: crate::api::client::build_http_client(USER_AGENT)
                .expect("failed to build reqwest client"),
            fetch_http: crate::net_guard::build_fetch_client(USER_AGENT, fetch_allowlist.clone())
                .expect("failed to build fetch client"),
            fetch_allowlist,
            preview_http: crate::net_guard::build_fetch_client(
                USER_AGENT,
                preview_allowlist.clone(),
            )
            .expect("failed to build preview client"),
            preview_allowlist,
            accounts: Mutex::new(AccountManager::with_accounts(accounts)),
            secrets,
            pending: Mutex::new(HashMap::new()),
            connections: ConnectionManager::default(),
            emoji_cache: Mutex::new(HashMap::new()),
            server_versions: Mutex::new(HashMap::new()),
            translator_available: Mutex::new(HashMap::new()),
            mute: Mutex::new(mute),
            server_mutes: Mutex::new(HashMap::new()),
            server_word_mutes: Mutex::new(HashMap::new()),
            server_mute_sync_locks: Mutex::new(HashMap::new()),
            #[cfg(test)]
            test_api_base: Mutex::new(None),
            settings,
            drafts,
            scheduled_posts: crate::store::ScheduledPostStore::new_in_memory(),
            scheduler_wakeup: std::sync::Arc::new(tokio::sync::Notify::new()),
            local_translate: std::sync::Arc::new(crate::translate::LocalTranslate::unconfigured()),
            local_models: std::sync::Arc::new(crate::translate::LocalModels::unconfigured()),
            speech: std::sync::Arc::new(crate::tts::manager::SpeechManager::new()),
            speech_core: std::sync::Arc::new(crate::tts::voicevox::SpeechCore::unconfigured()),
            speech_os: std::sync::Arc::new(crate::tts::os::OsSpeech::unsupported()),
            file_grants: Default::default(),
            #[cfg(desktop)]
            mcp: Default::default(),
            plugin_runtime: Default::default(),
            plugin_files: Arc::new(crate::plugin::store::PluginFiles::new(
                cache_dir.join("plugins"),
            )),
            cache,
            cache_dir,
            gap_fill_in_flight: Mutex::new(Default::default()),
            sound,
            cache_metrics: CacheMetrics::default(),
            column_fence: ColumnFence::default(),
            token_removal: Default::default(),
        }
    }

    /// account の user_id がサーバ側ミュート/ブロック対象か。
    pub fn is_server_muted(&self, account_id: &str, user_id: &str) -> bool {
        self.server_mutes
            .lock()
            .unwrap()
            .get(account_id)
            .is_some_and(|s| s.contains(user_id))
    }

    /// account のサーバ側ミュート/ブロック集合を差し替える。
    pub fn set_server_mutes(&self, account_id: &str, ids: HashSet<String>) {
        self.server_mutes
            .lock()
            .unwrap()
            .insert(account_id.to_string(), ids);
    }

    /// account の note が サーバ側ワードミュート(mutedWords)に該当するか。
    pub fn is_word_muted(&self, account_id: &str, note: &Note) -> bool {
        self.server_word_mutes
            .lock()
            .unwrap()
            .get(account_id)
            .is_some_and(|rules| crate::filter::mute::is_word_note_muted(note, rules))
    }

    /// account のサーバ側ワードミュートルールを差し替える。
    pub fn set_server_word_mutes(&self, account_id: &str, rules: Vec<WordMuteRule>) {
        self.server_word_mutes
            .lock()
            .unwrap()
            .insert(account_id.to_string(), rules);
    }

    /// 返信先ノートがミュート対象か(ローカルNG・サーバーミュート・サーバーワードミュート)。
    fn is_reply_muted(&self, account_id: &str, mute: &MuteConfig, reply: &Note) -> bool {
        let server_muted = self.is_server_muted(account_id, &reply.user.id);
        let word_rules = self.server_word_mutes.lock().unwrap();
        let rules = word_rules.get(account_id).map(Vec::as_slice).unwrap_or(&[]);
        crate::filter::mute::is_reply_target_muted(reply, mute, server_muted, rules)
    }

    /// 返信先(`reply`)がミュート対象なら表示用に `None` にする(Issue #486)。Renote 先の `reply` も同様。
    /// `reply_id` / `reply_user_id` は残すので、UI は従来の「↩ 返信」だけを出す。
    /// キャッシュへ書いた後、画面・イベントへ出す直前のコピーに対して呼ぶこと。
    pub fn strip_muted_reply(&self, account_id: &str, note: &mut Note) {
        let mute = self.mute.lock().unwrap().clone();
        self.strip_muted_reply_with(account_id, &mute, note);
    }

    /// `strip_muted_reply` を複数ノートに適用する(NG 設定のコピーは1回だけ)。
    pub fn strip_muted_replies(&self, account_id: &str, notes: &mut [Note]) {
        let mute = self.mute.lock().unwrap().clone();
        for note in notes {
            self.strip_muted_reply_with(account_id, &mute, note);
        }
    }

    /// 通知の対象ノートの返信先を `strip_muted_reply` と同様に外す。`note` が無い通知は何もしない。
    pub fn strip_muted_reply_in_notification(&self, account_id: &str, n: &mut Notification) {
        if let Some(note) = n.note.as_mut() {
            self.strip_muted_reply(account_id, note);
        }
    }

    pub(crate) fn strip_muted_reply_with(
        &self,
        account_id: &str,
        mute: &MuteConfig,
        note: &mut Note,
    ) {
        if note
            .reply
            .as_deref()
            .is_some_and(|r| self.is_reply_muted(account_id, mute, r))
        {
            note.reply = None;
        }
        if let Some(inner) = note.renote.as_deref_mut() {
            if inner
                .reply
                .as_deref()
                .is_some_and(|r| self.is_reply_muted(account_id, mute, r))
            {
                inner.reply = None;
            }
        }
    }

    /// account のサーバー側ミュート同期の排他ロック。同じアカウントには同じ `Arc` を返す。
    pub fn server_mute_sync_lock(&self, account_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(
            self.server_mute_sync_locks
                .lock()
                .unwrap()
                .entry(account_id.to_string())
                .or_default(),
        )
    }

    /// account の同期ロックのエントリを破棄する(アカウント削除時)。実行中の同期は `Arc` を持つので、
    /// そのまま完了する。
    pub fn forget_server_mute_sync_lock(&self, account_id: &str) {
        self.server_mute_sync_locks
            .lock()
            .unwrap()
            .remove(account_id);
    }

    /// account の接続先サーバーのバージョン（取得済みの場合のみ）。
    pub fn server_version(&self, account_id: &str) -> Option<String> {
        self.server_versions
            .lock()
            .unwrap()
            .get(account_id)
            .cloned()
    }

    /// account の接続先サーバーのバージョンを保存する。
    pub fn set_server_version(&self, account_id: &str, version: String) {
        self.server_versions
            .lock()
            .unwrap()
            .insert(account_id.to_string(), version);
    }

    /// account のバージョンキャッシュを破棄する（アカウント削除時）。
    pub fn forget_server_version(&self, account_id: &str) {
        self.server_versions.lock().unwrap().remove(account_id);
    }

    /// account の接続先サーバーでノート翻訳が使えるか（取得済みの場合のみ）。
    pub fn translator_available(&self, account_id: &str) -> Option<bool> {
        self.translator_available
            .lock()
            .unwrap()
            .get(account_id)
            .copied()
    }

    /// account の翻訳可否を保存する。
    pub fn set_translator_available(&self, account_id: &str, available: bool) {
        self.translator_available
            .lock()
            .unwrap()
            .insert(account_id.to_string(), available);
    }

    /// account の翻訳可否キャッシュを破棄する（アカウント削除時）。
    pub fn forget_translator_available(&self, account_id: &str) {
        self.translator_available.lock().unwrap().remove(account_id);
    }

    #[cfg(test)]
    /// テスト用: keyring を使わずインメモリ DB で構築する。他モジュールのテストからも使う。
    /// `sound` は実デバイスを開くスレッドを立てない `SoundPlayer::new_for_test` を使う
    /// (ヘッドレス CI でのテストごとのデバイスプローブ/ALSA ノイズを避けるため)。
    pub(crate) fn new_for_test(settings: SettingsStore) -> Self {
        let cache = NoteCacheStore::new(crate::store::SqliteBackend::new(
            crate::store::db::open_cache_in_memory().unwrap(),
        ));
        Self::new_with_sound(
            Box::new(crate::session::MemoryStore::default()),
            settings,
            DraftStore::new_in_memory(),
            cache,
            std::env::temp_dir(),
            SoundPlayer::new_for_test(),
        )
    }

    /// 取得先の許可リストを差し替える。`fetch_allowlist` は、トークンを持つアカウントの全ホスト。
    /// `preview_allowlist` は、それに加えて利用者が設定したURLプレビューの取得先(Issue #549)。
    /// アカウントの追加・削除・再認証の直後と、取得先を変えた・信頼した・インポートした直後に呼ぶ。
    pub fn refresh_fetch_allowlist(&self) {
        let accounts = self.accounts.lock().unwrap().list();
        self.fetch_allowlist
            .replace(hosts_with_token(&accounts, self.secrets.as_ref()));
        self.preview_allowlist.replace(preview_allowlist_hosts(
            &accounts,
            self.secrets.as_ref(),
            &self.settings,
        ));
    }

    /// そのアカウントのトークンがキーリングにあるか。読み取りの失敗は、「トークンなし」とは区別してエラーにする。
    /// 呼び出し側が、失敗を安全側(拒否・ホストを入れない)と危険側(素通り)のどちらに倒すかを決める。
    /// 許可リストの構築は、失敗を「トークンなし」として扱う(`token_present`)。
    pub fn has_token(&self, account_id: &str) -> crate::error::Result<bool> {
        Ok(self.secrets.get(account_id)?.is_some())
    }

    /// account_id から (host, token) を引く。未登録なら Invalid、token 欠落なら Unauthorized。
    pub fn host_token(&self, account_id: &str) -> crate::error::Result<(String, String)> {
        use crate::error::Error;
        let host = {
            let accounts = self.accounts.lock().unwrap();
            accounts
                .get(account_id)
                .map(|a| a.host.clone())
                .ok_or_else(|| Error::Invalid(format!("unknown account: {account_id}")))?
        };
        let token = self
            .secrets
            .get(account_id)?
            .ok_or_else(|| Error::Unauthorized(format!("no token for account: {account_id}")))?;
        Ok((host, token))
    }

    /// フィルタ評価に使う文脈（全ログインアカウントの userId）を構築する。
    pub fn eval_context(&self) -> crate::filter::eval::EvalContext {
        let my_user_ids = self
            .accounts
            .lock()
            .unwrap()
            .list()
            .iter()
            .map(|a| a.user_id.clone())
            .collect();
        crate::filter::eval::EvalContext {
            my_user_ids,
            following_ids: None,
            local_host: None,
        }
    }

    /// account_id から host + token を引き、REST クライアントを構築する。
    pub fn client_for(&self, account_id: &str) -> crate::error::Result<crate::api::MisskeyClient> {
        let (host, token) = self.host_token(account_id)?;
        #[cfg(test)]
        if let Some(base) = self.test_api_base.lock().unwrap().clone() {
            return Ok(crate::api::MisskeyClient::new_with_api_base(
                self.http.clone(),
                base,
                Some(token),
            ));
        }
        Ok(crate::api::MisskeyClient::new(
            self.http.clone(),
            host,
            Some(token),
        ))
    }

    /// テスト用: 以降の `client_for` を、指定の API ベース(`wiremock` の `uri()`)へ向ける。
    /// 全アカウント共通の上書き。呼び忘れると、`client_for` は実際の `https://{host}/api`(実 DNS)へ向かう。
    #[cfg(test)]
    pub(crate) fn set_test_api_base(&self, base: String) {
        *self.test_api_base.lock().unwrap() = Some(base);
    }

    /// テスト用: アカウント(host は固定で `misskey.test`)とトークンを登録し、`host_token` /
    /// `client_for` が通る状態にする。HTTP をモックに向けるには、`set_test_api_base` も呼ぶこと
    /// (呼ばないと、`client_for` は `https://misskey.test/api` へ向かう)。
    #[cfg(test)]
    pub(crate) fn register_test_account(&self, account_id: &str) {
        self.accounts
            .lock()
            .unwrap()
            .upsert(crate::domain::Account {
                id: account_id.into(),
                host: "misskey.test".into(),
                username: "me".into(),
                user_id: "u1".into(),
                display_name: "Me".into(),
                avatar_url: None,
                instance: None,
                is_cat: false,
                avatar_blurhash: None,
            });
        self.secrets.set(account_id, "token").unwrap();
        self.refresh_fetch_allowlist();
    }
}

/// URLプレビュー専用の許可リストに入れるホストの全体: トークンを持つアカウントのホストと、利用者が設定した
/// 取得先(Issue #549。インポート由来の取得先は入れない)。
fn preview_allowlist_hosts(
    accounts: &[Account],
    secrets: &dyn SecretStore,
    settings: &SettingsStore,
) -> Vec<String> {
    let mut hosts = hosts_with_token(accounts, secrets);
    hosts.extend(settings.trusted_summaly_allowlist_entry());
    hosts
}

/// 許可リストに入れるホスト。**トークンを持つアカウントのものだけ**(Issue #544)。
/// トークンなしのアカウント(設定インポート直後など)のホストを入れると、細工した設定ファイルで
/// `127.0.0.1` などをSSRFガード(Issue #377)の除外対象にできてしまう。キーリングの読み取り失敗は
/// 「トークンなし」として扱う。アカウントIDはログに出さない。
fn hosts_with_token(accounts: &[Account], secrets: &dyn SecretStore) -> Vec<String> {
    accounts
        .iter()
        .filter(|a| token_present(secrets, &a.id))
        .map(|a| a.host.clone())
        .collect()
}

fn token_present(secrets: &dyn SecretStore, account_id: &str) -> bool {
    match secrets.get(account_id) {
        Ok(token) => token.is_some(),
        Err(e) => {
            log::warn!("failed to read a token from the secret store: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_version_is_remembered_per_account_and_forgettable() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        assert_eq!(state.server_version("a1"), None);

        state.set_server_version("a1", "2026.9.1".into());
        assert_eq!(state.server_version("a1").as_deref(), Some("2026.9.1"));
        assert_eq!(state.server_version("a2"), None);

        state.forget_server_version("a1");
        assert_eq!(state.server_version("a1"), None);
    }

    #[test]
    fn translator_available_is_remembered_per_account_and_forgettable() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        assert_eq!(state.translator_available("a1"), None);

        state.set_translator_available("a1", true);
        state.set_translator_available("a2", false);
        assert_eq!(state.translator_available("a1"), Some(true));
        assert_eq!(state.translator_available("a2"), Some(false));

        state.forget_translator_available("a1");
        assert_eq!(state.translator_available("a1"), None);
        assert_eq!(state.translator_available("a2"), Some(false));
    }

    #[test]
    fn preview_allowlist_includes_the_summaly_host_only_when_the_user_saved_it() {
        let settings = SettingsStore::new_in_memory();
        let mut ui = crate::domain::UiPrefs::default();
        ui.summaly_proxy_url = "http://192.168.1.10:3030/url".into();
        settings.save_ui(&ui).unwrap();
        let state = AppState::new_for_test(settings);
        assert!(
            state.preview_allowlist.allows("192.168.1.10", 3030),
            "起動時の初期値に入る"
        );
        assert!(
            !state.preview_allowlist.allows("192.168.1.10", 80),
            "ポートは明示されたものだけ"
        );

        // インポート直後相当: 許可リストから外れる
        let mut data = state.settings.snapshot();
        data.summaly_proxy_imported = true;
        state.settings.replace(data).unwrap();
        state.refresh_fetch_allowlist();
        assert!(!state.preview_allowlist.contains_host("192.168.1.10"));

        // 設定画面で保存し直す(信頼する)と入る
        state
            .settings
            .trust_summaly_proxy("http://192.168.1.10:3030/url")
            .unwrap();
        state.refresh_fetch_allowlist();
        assert!(state.preview_allowlist.allows("192.168.1.10", 3030));
    }

    #[test]
    fn the_summaly_host_never_enters_the_media_fetch_allowlist() {
        let settings = SettingsStore::new_in_memory();
        let mut ui = crate::domain::UiPrefs::default();
        ui.summaly_proxy_url = "http://proxy.example.com:3030/url".into();
        settings.save_ui(&ui).unwrap();
        let state = AppState::new_for_test(settings);
        assert!(state.preview_allowlist.contains_host("proxy.example.com"));
        assert!(
            !state.fetch_allowlist.contains_host("proxy.example.com"),
            "起動時"
        );

        state.refresh_fetch_allowlist();
        assert!(
            !state.fetch_allowlist.contains_host("proxy.example.com"),
            "更新後"
        );

        state
            .settings
            .trust_summaly_proxy("http://proxy.example.com:3030/url")
            .unwrap();
        state.refresh_fetch_allowlist();
        assert!(
            !state.fetch_allowlist.contains_host("proxy.example.com"),
            "信頼後"
        );
    }

    #[test]
    fn preview_allowlist_keeps_account_hosts_with_token_and_skips_those_without() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.register_test_account("acc1"); // host=misskey.test、トークンあり
        state
            .accounts
            .lock()
            .unwrap()
            .upsert(test_account("acc2", "internal.example")); // トークンなし
        state.refresh_fetch_allowlist();

        // 取得先が空のときの既定経路(`https://{host}/url`)に必要
        assert!(state.preview_allowlist.contains_host("misskey.test"));
        assert!(!state.preview_allowlist.contains_host("internal.example"));

        state.accounts.lock().unwrap().remove("acc1").unwrap();
        state.refresh_fetch_allowlist();
        assert!(
            !state.preview_allowlist.contains_host("misskey.test"),
            "削除したら、2つとも外れる"
        );
        assert!(!state.fetch_allowlist.contains_host("misskey.test"));
    }

    #[test]
    fn allowlists_have_no_summaly_host_when_the_url_is_empty() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.refresh_fetch_allowlist();
        assert!(!state.preview_allowlist.contains_host(""));
        assert!(!state.fetch_allowlist.contains_host(""));
    }

    #[test]
    fn restores_persisted_accounts_on_construction() {
        let settings = SettingsStore::new_in_memory();
        settings
            .upsert_account(&Account {
                id: "acc1".into(),
                host: "misskey.io".into(),
                username: "me".into(),
                user_id: "u1".into(),
                display_name: "Me".into(),
                avatar_url: None,
                instance: None,
                is_cat: false,
                avatar_blurhash: None,
            })
            .unwrap();

        // 「再起動」相当: 既存 DB から AppState を作り直す
        let state = AppState::new_for_test(settings);
        let mgr = state.accounts.lock().unwrap();
        assert_eq!(mgr.list().len(), 1);
        assert_eq!(mgr.active_id(), Some("acc1")); // 先頭が active
    }

    #[test]
    fn refresh_fetch_allowlist_follows_registered_accounts() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        assert!(!state.fetch_allowlist.contains_host("misskey.test"));

        state.register_test_account("acc1");
        assert!(state.fetch_allowlist.contains_host("misskey.test"));

        state.accounts.lock().unwrap().remove("acc1").unwrap();
        state.refresh_fetch_allowlist();
        assert!(!state.fetch_allowlist.contains_host("misskey.test"));
    }

    fn test_account(id: &str, host: &str) -> Account {
        Account {
            id: id.into(),
            host: host.into(),
            username: "me".into(),
            user_id: format!("u-{id}"),
            display_name: "Me".into(),
            avatar_url: None,
            instance: None,
            is_cat: false,
            avatar_blurhash: None,
        }
    }

    #[test]
    fn refresh_fetch_allowlist_skips_accounts_without_token() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.register_test_account("acc1"); // host=misskey.test、トークンあり
        state
            .accounts
            .lock()
            .unwrap()
            .upsert(test_account("acc2", "internal.example")); // トークンなし
        state.refresh_fetch_allowlist();

        assert!(state.fetch_allowlist.contains_host("misskey.test"));
        assert!(!state.fetch_allowlist.contains_host("internal.example"));
    }

    #[test]
    fn startup_allowlist_excludes_accounts_without_token() {
        let settings = SettingsStore::new_in_memory();
        settings
            .upsert_account(&test_account("with", "misskey.test"))
            .unwrap();
        settings
            .upsert_account(&test_account("without", "internal.example"))
            .unwrap();
        let secrets = crate::session::MemoryStore::default();
        secrets.set("with", "tok").unwrap();
        let cache = NoteCacheStore::new(crate::store::SqliteBackend::new(
            crate::store::db::open_cache_in_memory().unwrap(),
        ));

        let state = AppState::new_with_sound(
            Box::new(secrets),
            settings,
            DraftStore::new_in_memory(),
            cache,
            std::env::temp_dir(),
            SoundPlayer::new_for_test(),
        );

        assert!(state.fetch_allowlist.contains_host("misskey.test"));
        assert!(!state.fetch_allowlist.contains_host("internal.example"));
    }

    #[test]
    fn has_token_reflects_the_secret_store() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.register_test_account("acc1");
        assert!(state.has_token("acc1").unwrap());
        assert!(!state.has_token("nobody").unwrap());
    }

    /// 読み出しがいつも失敗するシークレットストア(keyring/Secret Service の障害を模す)。
    struct FailingStore;
    impl SecretStore for FailingStore {
        fn set(&self, _: &str, _: &str) -> crate::error::Result<()> {
            Err(crate::error::Error::Secret("locked".into()))
        }
        fn get(&self, _: &str) -> crate::error::Result<Option<String>> {
            Err(crate::error::Error::Secret("locked".into()))
        }
        fn delete(&self, _: &str) -> crate::error::Result<()> {
            Err(crate::error::Error::Secret("locked".into()))
        }
    }

    #[test]
    fn has_token_surfaces_a_read_failure_instead_of_reporting_no_token() {
        // 衝突検査(Issue #552)は、読めなかったことを「トークンなし」と区別できなければならない。
        let mut state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.register_test_account("acc1");
        state.secrets = Box::new(FailingStore);

        assert!(matches!(
            state.has_token("acc1"),
            Err(crate::error::Error::Secret(_))
        ));
    }

    #[test]
    fn allowlists_exclude_accounts_whose_token_cannot_be_read() {
        // 許可リスト側は安全側(Issue #544): 読み取り失敗はトークンなしとして、ホストを入れない。
        let mut state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.register_test_account("acc1"); // host=misskey.test
        assert!(state.fetch_allowlist.contains_host("misskey.test"));
        state.secrets = Box::new(FailingStore);

        state.refresh_fetch_allowlist();

        assert!(!state.fetch_allowlist.contains_host("misskey.test"));
        assert!(!state.preview_allowlist.contains_host("misskey.test"));
    }

    #[test]
    fn is_word_muted_false_before_sync_and_true_after() {
        use crate::domain::{User, Visibility};
        use crate::filter::mute::WordMuteRule;

        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        let note = crate::domain::Note {
            id: "n1".into(),
            created_at: 0,
            text: Some("spoiler here".into()),
            cw: None,
            visibility: Visibility::Public,
            local_only: false,
            user: User {
                id: "u1".into(),
                username: "alice".into(),
                host: None,
                name: None,
                avatar_url: None,
                is_bot: false,
                is_cat: false,
                followers_count: 0,
                following_count: 0,
                notes_count: 0,
                emojis: std::collections::HashMap::new(),
                bio: None,
                banner_url: None,
                avatar_blurhash: None,
                instance: None,
            },
            reply_id: None,
            reply_user_id: None,
            renote_id: None,
            reply: None,
            renote: None,
            files: vec![],
            poll: None,
            tags: vec![],
            mentions: vec![],
            emojis: std::collections::HashMap::new(),
            channel_id: None,
            via: None,
            lang: None,
            reactions: std::collections::HashMap::new(),
            reaction_count: 0,
            renote_count: 0,
            reply_count: 0,
            my_reaction: None,
            is_renoted_by_me: false,
            is_favorited_by_me: false,
            is_pinned: false,
        };

        assert!(!state.is_word_muted("acc1", &note)); // 未同期なら常に false
        state.set_server_word_mutes("acc1", vec![WordMuteRule::Words(vec!["spoiler".into()])]);
        assert!(state.is_word_muted("acc1", &note));
        assert!(!state.is_word_muted("other-acc", &note)); // 別アカウントには影響しない
    }

    #[test]
    fn cache_metrics_record_backfill_increments_the_matching_counter() {
        let m = CacheMetrics::default();
        m.record_backfill(BackfillOutcome::Hit);
        m.record_backfill(BackfillOutcome::Hit);
        m.record_backfill(BackfillOutcome::FallbackBoundaryUnset);
        m.record_backfill(BackfillOutcome::FallbackOther);

        assert_eq!(m.backfill_hit(), 2);
        assert_eq!(m.backfill_fallback_boundary(), 1);
        assert_eq!(m.backfill_fallback_other(), 1);
    }

    #[test]
    fn cache_metrics_record_resume_increments_hit_or_fallback() {
        let m = CacheMetrics::default();
        m.record_resume(true);
        m.record_resume(true);
        m.record_resume(false);

        assert_eq!(m.resume_hit(), 2);
        assert_eq!(m.resume_fallback(), 1);
    }

    #[test]
    fn cache_metrics_record_resume_boundary_refetch_increments_its_own_counter() {
        let m = CacheMetrics::default();
        assert_eq!(m.resume_boundary_refetch(), 0);

        m.record_resume_boundary_refetch();
        m.record_resume_boundary_refetch();

        assert_eq!(m.resume_boundary_refetch(), 2);
        assert_eq!(m.resume_hit(), 0, "resume hit / fallback とは別のカウンタ");
        assert_eq!(m.resume_fallback(), 0);
    }

    #[test]
    fn server_mute_sync_lock_is_shared_per_account_and_separate_across_accounts() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());

        let a1 = state.server_mute_sync_lock("a1");
        let a1_again = state.server_mute_sync_lock("a1");
        let a2 = state.server_mute_sync_lock("a2");

        assert!(std::sync::Arc::ptr_eq(&a1, &a1_again));
        assert!(!std::sync::Arc::ptr_eq(&a1, &a2));
    }

    #[test]
    fn forget_server_mute_sync_lock_drops_the_entry() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        let before = state.server_mute_sync_lock("a1");

        state.forget_server_mute_sync_lock("a1");

        assert!(!std::sync::Arc::ptr_eq(
            &before,
            &state.server_mute_sync_lock("a1")
        ));
    }

    fn reply_test_note(id: &str, user_id: &str, username: &str, text: &str) -> crate::domain::Note {
        use crate::domain::{User, Visibility};
        crate::domain::Note {
            id: id.into(),
            created_at: 0,
            text: Some(text.into()),
            cw: None,
            visibility: Visibility::Public,
            local_only: false,
            user: User {
                id: user_id.into(),
                username: username.into(),
                host: None,
                name: None,
                avatar_url: None,
                is_bot: false,
                is_cat: false,
                followers_count: 0,
                following_count: 0,
                notes_count: 0,
                emojis: std::collections::HashMap::new(),
                bio: None,
                banner_url: None,
                avatar_blurhash: None,
                instance: None,
            },
            reply_id: None,
            reply_user_id: None,
            renote_id: None,
            reply: None,
            renote: None,
            files: vec![],
            poll: None,
            tags: vec![],
            mentions: vec![],
            emojis: std::collections::HashMap::new(),
            channel_id: None,
            via: None,
            lang: None,
            reactions: std::collections::HashMap::new(),
            reaction_count: 0,
            renote_count: 0,
            reply_count: 0,
            my_reaction: None,
            is_renoted_by_me: false,
            is_favorited_by_me: false,
            is_pinned: false,
        }
    }

    /// 返信先 r1 つきの返信ノート n1 を作る。
    fn reply_with_target(
        target_user_id: &str,
        target_username: &str,
        target_text: &str,
    ) -> crate::domain::Note {
        let mut n = reply_test_note("n1", "u1", "alice", "my reply");
        n.reply_id = Some("r1".into());
        n.reply_user_id = Some(target_user_id.into());
        n.reply = Some(Box::new(reply_test_note(
            "r1",
            target_user_id,
            target_username,
            target_text,
        )));
        n
    }

    #[test]
    fn strip_muted_reply_removes_target_muted_by_local_ng_user() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        *state.mute.lock().unwrap() = crate::domain::MuteConfig {
            ng_users: vec!["@bob".into()],
            ..Default::default()
        };
        let mut n = reply_with_target("u2", "bob", "hi");

        state.strip_muted_reply("acc1", &mut n);

        assert!(n.reply.is_none());
        assert_eq!(n.reply_id.as_deref(), Some("r1"), "reply_id は残す");
        assert_eq!(
            n.reply_user_id.as_deref(),
            Some("u2"),
            "reply_user_id は残す"
        );
        assert_eq!(n.text.as_deref(), Some("my reply"), "本体は変えない");
    }

    #[test]
    fn strip_muted_reply_removes_target_muted_by_local_ng_word() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        *state.mute.lock().unwrap() = crate::domain::MuteConfig {
            ng_words: vec!["spoiler".into()],
            ..Default::default()
        };
        let mut n = reply_with_target("u2", "bob", "big SPOILER here");

        state.strip_muted_reply("acc1", &mut n);

        assert!(n.reply.is_none());
    }

    #[test]
    fn strip_muted_reply_removes_target_muted_by_server_mute() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc1", HashSet::from(["u2".to_string()]));
        let mut n = reply_with_target("u2", "bob", "hi");

        state.strip_muted_reply("acc1", &mut n);

        assert!(n.reply.is_none());
    }

    #[test]
    fn strip_muted_reply_removes_target_muted_by_server_word_mute() {
        use crate::filter::mute::WordMuteRule;
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_word_mutes("acc1", vec![WordMuteRule::Words(vec!["secret".into()])]);
        let mut n = reply_with_target("u2", "bob", "a secret b");

        state.strip_muted_reply("acc1", &mut n);

        assert!(n.reply.is_none());
    }

    #[test]
    fn strip_muted_reply_keeps_target_when_nothing_matches() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc1", HashSet::from(["someone-else".to_string()]));
        let mut n = reply_with_target("u2", "bob", "hi");
        let before = n.clone();

        state.strip_muted_reply("acc1", &mut n);

        assert_eq!(n, before);
    }

    #[test]
    fn strip_muted_reply_uses_the_given_accounts_server_mutes_only() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc2", HashSet::from(["u2".to_string()]));
        let mut n = reply_with_target("u2", "bob", "hi");

        state.strip_muted_reply("acc1", &mut n);

        assert!(
            n.reply.is_some(),
            "別アカウントのサーバーミュートは効かない"
        );
    }

    #[test]
    fn strip_muted_reply_also_strips_the_reply_of_a_renote_target() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc1", HashSet::from(["u2".to_string()]));
        let inner = reply_with_target("u2", "bob", "hi");
        let mut wrapper = reply_test_note("rn", "u3", "carol", "");
        wrapper.text = None;
        wrapper.renote_id = Some("n1".into());
        wrapper.renote = Some(Box::new(inner));

        state.strip_muted_reply("acc1", &mut wrapper);

        let inner = wrapper.renote.as_ref().expect("Renote 先は残る");
        assert!(inner.reply.is_none());
        assert_eq!(inner.reply_id.as_deref(), Some("r1"));
    }

    #[test]
    fn strip_muted_replies_handles_a_batch_and_leaves_notes_without_reply_alone() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc1", HashSet::from(["u2".to_string()]));
        let plain = reply_test_note("p", "u1", "alice", "no reply");
        let mut notes = vec![reply_with_target("u2", "bob", "hi"), plain.clone()];

        state.strip_muted_replies("acc1", &mut notes);

        assert!(notes[0].reply.is_none());
        assert_eq!(notes[1], plain);
    }

    #[test]
    fn strip_muted_reply_in_notification_strips_the_note_and_tolerates_no_note() {
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state.set_server_mutes("acc1", HashSet::from(["u2".to_string()]));
        let mut with_note = crate::domain::Notification {
            id: "x1".into(),
            created_at: 0,
            kind: "reply".into(),
            user: None,
            note: Some(reply_with_target("u2", "bob", "hi")),
            reaction: None,
        };
        let mut without_note = crate::domain::Notification {
            id: "x2".into(),
            created_at: 0,
            kind: "follow".into(),
            user: None,
            note: None,
            reaction: None,
        };

        state.strip_muted_reply_in_notification("acc1", &mut with_note);
        state.strip_muted_reply_in_notification("acc1", &mut without_note);

        assert!(with_note.note.as_ref().unwrap().reply.is_none());
        assert!(without_note.note.is_none());
    }
}
