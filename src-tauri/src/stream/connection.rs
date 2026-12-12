//! Connection Manager: アカウント毎に 1 WebSocket を張り、複数カラムを 1 本の接続に
//! チャンネル id で多重化する（設計書§6）。切断は前提として指数バックオフで再接続する。
//!
//! - 1 アカウント = 1 WebSocket。カラム(タブ)を追加/削除すると、その接続上で
//!   `connect`/`disconnect` メッセージを送ってチャンネルを出し入れする。
//!   ただし `main`(通知)は 1 接続に 1 つしか購読できないので、全通知カラムで共有する(Issue #786)。
//! - 各チャンネルは購読ノートを subNote でキャプチャして、他者のリアクション/投票/削除を
//!   `ColumnNoteUpdated` イベントで反映する（TQL§6: 値は更新するが出入りしない）。
//!   subNote は接続単位のため、noteUpdated はそのノートを表示中の全カラムへ配る。

use crate::domain::{Note, Notification};
use crate::events::{
    ColumnConnectionState, ColumnNote, ColumnNoteUpdated, ColumnNotification, ConnectionState,
    NoteUpdate,
};
use crate::filter::eval::EvalContext;
use crate::filter::CompiledFilter;
use crate::state::AppState;
use crate::stream::catch_up::{CatchUpRequest, CatchUpSeed};
use crate::stream::inbox::Dedup;
use crate::stream::protocol::{self, Incoming};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::HashMap;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use tauri::Manager as _;
use tauri::{AppHandle, Runtime};
use tauri_specta::Event as _;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const DEDUP_CAPACITY: usize = 512;
const CAPTURE_CAP: usize = 512; // 1接続(=1アカウント)で subNote 購読するノート上限
const BACKOFF_START: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
// クライアント側からも Ping を送り、一定時間何も受信できなければ切断とみなして
// 再接続する。TCP が応答なく死ぬケース（スリープ復帰・回線切替等）は FIN/RST が
// 来ないため read.next() が無限に待ち続けてしまい、通知が「謎のタイミングで」
// 遅れて届く原因になっていた（Issue #12）。
const PING_INTERVAL: Duration = Duration::from_secs(25);
const READ_TIMEOUT: Duration = Duration::from_secs(65);

/// 接続ループの調整値。本番は [`Default`] を使い、再接続テスト(`reconnect_tests`)だけが
/// `ws` スキームと短い時間を渡す。スキームを設定に持たせているのは、`cfg(test)` 分岐で
/// 本番コードに平文 `ws://` の経路を残さないため。
#[derive(Clone)]
struct StreamConfig {
    scheme: &'static str,
    backoff_start: Duration,
    backoff_max: Duration,
    ping_interval: Duration,
    read_timeout: Duration,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            scheme: "wss",
            backoff_start: BACKOFF_START,
            backoff_max: BACKOFF_MAX,
            ping_interval: PING_INTERVAL,
            read_timeout: READ_TIMEOUT,
        }
    }
}

/// ストリームの扱い方。Notes はフィルタ適用してノートを流し、Notifications は通知を流す。
#[derive(Clone)]
enum StreamMode {
    Notes {
        account_id: String,
        filter: Arc<CompiledFilter>,
        ctx: Arc<EvalContext>,
    },
    Notifications {
        account_id: String,
    },
}

impl StreamMode {
    fn account_id(&self) -> &str {
        match self {
            StreamMode::Notes { account_id, .. } => account_id,
            StreamMode::Notifications { account_id } => account_id,
        }
    }
}

/// アカウント接続タスクへ外から送る指示。
enum AccountCommand {
    /// チャンネルを購読に加える。同じ sub_key があれば張り替える。
    /// sub_key は1カラム内で複数チャンネルを同時購読する(TQL複数ソース)ための識別子。
    /// 単一ソースのカラムは sub_key == column_id を渡す。
    AddChannel {
        sub_key: String,
        column_id: String,
        channel: String,
        params: Value,
        mode: StreamMode,
        /// 通知カラムの初期REST取得で得た最新通知id。再接続ギャップ埋めの
        /// ウォーターマークをライブ受信前から有効にするための初期値（ノートでは常に None）。
        initial_last_seen_id: Option<String>,
        /// 追いかけ取得の起点(Issue #648)。このコマンドだけが大きくならないように箱に入れる。
        catch_up: Option<Box<CatchUpSeed>>,
    },
    /// そのカラムに属する購読を全て外す。
    RemoveChannel { column_id: String },
    /// 表示中ノートをキャプチャ購読する。
    Capture {
        column_id: String,
        note_ids: Vec<String>,
    },
    /// キャプチャ解除。
    Uncapture {
        column_id: String,
        note_ids: Vec<String>,
    },
}

struct AccountCtl {
    cmd: mpsc::UnboundedSender<AccountCommand>,
    cancel: watch::Sender<bool>,
    handle: tauri::async_runtime::JoinHandle<()>,
}

#[derive(Default)]
pub struct ConnectionManager {
    /// account_id -> そのアカウントの WebSocket タスク
    accounts: Mutex<HashMap<String, AccountCtl>>,
    /// column_id -> account_id（close/capture のルーティング用）
    columns: Mutex<HashMap<String, String>>,
    /// タスクへ渡す接続設定。本番は `StreamConfig::default()`、テストは短い時間と `ws` を渡す。
    config: StreamConfig,
    /// 認証失敗で止まったタスクが残した、通知カラムごとの最終通知id(column_id -> id, Issue #684)。
    /// 再認証後の `reconnect_column` が取り出して、停止中に届いた通知の補完の起点にする。
    stalled_notification_marks: StalledMarks,
}

/// 止まったタスクと `ConnectionManager` が共有する、通知カラムのウォーターマークの退避先。
type StalledMarks = Arc<Mutex<HashMap<String, String>>>;

impl ConnectionManager {
    #[cfg(test)]
    fn with_config(config: StreamConfig) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    /// テスト専用: 他モジュールのテストから、平文 `ws://` のモックサーバーへつなぐ。
    #[cfg(test)]
    pub(crate) fn new_for_test_plain_ws() -> Self {
        Self::with_config(StreamConfig {
            scheme: "ws",
            backoff_start: Duration::from_millis(50),
            backoff_max: Duration::from_millis(200),
            ..Default::default()
        })
    }

    /// ノートを流すチャンネルを開く（フィルタ適用）。同じ account の WebSocket が無ければ
    /// 張り、あれば相乗りする。`sub_key` は1カラム内の複数チャンネル購読(TQL複数ソース)を
    /// 区別する識別子。単一ソースのカラムは `sub_key == column_id` を渡せばよい。
    #[allow(clippy::too_many_arguments)]
    pub fn open_channel<R: Runtime>(
        &self,
        app: AppHandle<R>,
        sub_key: String,
        column_id: String,
        account_id: String,
        host: String,
        token: String,
        channel: &str,
        params: serde_json::Value,
        filter: CompiledFilter,
        ctx: EvalContext,
        catch_up: Option<CatchUpSeed>,
    ) {
        let mode = StreamMode::Notes {
            account_id: account_id.clone(),
            filter: Arc::new(filter),
            ctx: Arc::new(ctx),
        };
        self.add_channel(
            app,
            sub_key,
            column_id,
            account_id,
            host,
            token,
            channel.to_string(),
            params,
            mode,
            None,
            catch_up,
        );
    }

    /// 通知(main チャンネル)を流すカラムを開く。
    #[allow(clippy::too_many_arguments)]
    pub fn open_notifications<R: Runtime>(
        &self,
        app: AppHandle<R>,
        column_id: String,
        account_id: String,
        host: String,
        token: String,
        initial_last_seen_id: Option<String>,
        catch_up: Option<CatchUpSeed>,
    ) {
        let mode = StreamMode::Notifications {
            account_id: account_id.clone(),
        };
        self.add_channel(
            app,
            column_id.clone(),
            column_id,
            account_id,
            host,
            token,
            "main".to_string(),
            serde_json::json!({}),
            mode,
            initial_last_seen_id,
            catch_up,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn add_channel<R: Runtime>(
        &self,
        app: AppHandle<R>,
        sub_key: String,
        column_id: String,
        account_id: String,
        host: String,
        token: String,
        channel: String,
        params: serde_json::Value,
        mode: StreamMode,
        initial_last_seen_id: Option<String>,
        catch_up: Option<CatchUpSeed>,
    ) {
        self.columns
            .lock()
            .unwrap()
            .insert(column_id.clone(), account_id.clone());

        let mut accounts = self.accounts.lock().unwrap();
        // 認証失敗などで止まったタスクは捨てて、渡されたトークン(呼び出し側が取り直した最新のもの)で
        // 作り直す。止まったタスクへ送ると購読が黙って失われる(Issue #622)。
        if accounts
            .get(&account_id)
            .is_some_and(|ctl| ctl.cmd.is_closed())
        {
            accounts.remove(&account_id);
        }
        let cmd = AccountCommand::AddChannel {
            sub_key,
            column_id,
            channel,
            params,
            initial_last_seen_id,
            mode,
            catch_up: catch_up.map(Box::new),
        };
        let ctl = accounts.entry(account_id.clone()).or_insert_with(|| {
            spawn_account(
                app.clone(),
                account_id.clone(),
                host.clone(),
                token.clone(),
                self.config.clone(),
                self.stalled_notification_marks.clone(),
            )
        });
        // `is_closed()` の確認から送信までの間にタスクが止まった場合は、作り直して 1 回だけ送り直す。
        if let Err(cmd) = try_send(&ctl.cmd, cmd) {
            let ctl = spawn_account(
                app,
                account_id.clone(),
                host,
                token,
                self.config.clone(),
                self.stalled_notification_marks.clone(),
            );
            send_command(&account_id, &ctl.cmd, cmd);
            accounts.insert(account_id, ctl);
        }
    }

    /// 指定カラムで note をキャプチャ購読する（表示中ノートのリアクションを追う）。
    pub fn capture(&self, column_id: &str, note_ids: Vec<String>) {
        self.send_to_account(column_id, |column_id| AccountCommand::Capture {
            column_id,
            note_ids,
        });
    }

    pub fn uncapture(&self, column_id: &str, note_ids: Vec<String>) {
        self.send_to_account(column_id, |column_id| AccountCommand::Uncapture {
            column_id,
            note_ids,
        });
    }

    fn send_to_account(&self, column_id: &str, make: impl FnOnce(String) -> AccountCommand) {
        let account_id = match self.columns.lock().unwrap().get(column_id) {
            Some(a) => a.clone(),
            None => return,
        };
        if let Some(ctl) = self.accounts.lock().unwrap().get(&account_id) {
            send_command(&account_id, &ctl.cmd, make(column_id.to_string()));
        }
    }

    /// 認証失敗で止まった通知カラムの最終通知idを取り出す(取り出すと消える, Issue #684)。
    /// 一度も通知を知らないまま止まっていれば `None`。
    pub fn take_stalled_notification_mark(&self, column_id: &str) -> Option<String> {
        self.stalled_notification_marks
            .lock()
            .unwrap()
            .remove(column_id)
    }

    /// `take_stalled_notification_mark` の、消さない版。
    pub fn peek_stalled_notification_mark(&self, column_id: &str) -> Option<String> {
        self.stalled_notification_marks
            .lock()
            .unwrap()
            .get(column_id)
            .cloned()
    }

    /// テスト用: 認証失敗で止まったあとの状態(退避済みのウォーターマーク)を作る。
    #[cfg(test)]
    pub(crate) fn stall_notification_mark_for_test(&self, column_id: &str, id: &str) {
        self.stalled_notification_marks
            .lock()
            .unwrap()
            .insert(column_id.to_string(), id.to_string());
    }

    /// カラムを閉じる（購読解除）。そのアカウントの最後のカラムなら WebSocket ごと畳む。
    pub fn close(&self, column_id: &str) {
        self.stalled_notification_marks
            .lock()
            .unwrap()
            .remove(column_id);
        let account_id = match self.columns.lock().unwrap().remove(column_id) {
            Some(a) => a,
            None => return,
        };
        // このアカウントに残るカラムがあるか
        let remaining = self
            .columns
            .lock()
            .unwrap()
            .values()
            .any(|a| a == &account_id);

        let mut accounts = self.accounts.lock().unwrap();
        if remaining {
            if let Some(ctl) = accounts.get(&account_id) {
                send_command(
                    &account_id,
                    &ctl.cmd,
                    AccountCommand::RemoveChannel {
                        column_id: column_id.to_string(),
                    },
                );
            }
        } else if let Some(ctl) = accounts.remove(&account_id) {
            let _ = ctl.cancel.send(true);
            ctl.handle.abort();
        }
    }

    /// 現在張っている WebSocket 接続数（= アカウント数）。
    #[allow(dead_code)]
    pub fn open_count(&self) -> usize {
        self.accounts.lock().unwrap().len()
    }
}

/// アカウント接続タスクへコマンドを送る。チャネルは無制限にしてある: 受信側は
/// `connect_and_run` の `select!` 内でしか待たないため、`connect_async` 中や再接続の
/// バックオフ待ち(最大30秒)の間はコマンドが溜まる。有界だと溢れた購読の追加・解除が
/// 無言で失われる(Issue #621)。コマンドは UI 操作由来で量が小さい。
/// 受信側が既に無い(タスクが終了済み)ときだけ送れず、ログに残して false を返す。
fn send_command(
    account_id: &str,
    tx: &mpsc::UnboundedSender<AccountCommand>,
    cmd: AccountCommand,
) -> bool {
    if try_send(tx, cmd).is_err() {
        log::warn!("[{account_id}] stream command dropped: account task is gone");
        return false;
    }
    true
}

/// 送れなかったコマンドを呼び出し側へ返す。受信側が無い(タスクが終了済み)ときだけ失敗する。
#[allow(clippy::result_large_err)] // 送れなかったコマンドを呼び出し側へ返す
fn try_send(
    tx: &mpsc::UnboundedSender<AccountCommand>,
    cmd: AccountCommand,
) -> Result<(), AccountCommand> {
    tx.send(cmd).map_err(|e| e.0)
}

fn spawn_account<R: Runtime>(
    app: AppHandle<R>,
    account_id: String,
    host: String,
    token: String,
    config: StreamConfig,
    stalled_marks: StalledMarks,
) -> AccountCtl {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let handle = tauri::async_runtime::spawn(async move {
        run_account(
            app,
            account_id,
            host,
            token,
            config,
            stalled_marks,
            cancel_rx,
            cmd_rx,
        )
        .await;
    });
    AccountCtl {
        cmd: cmd_tx,
        cancel: cancel_tx,
        handle,
    }
}

/// 1 接続で 1 つしか購読できないチャンネルか(本家の `shouldShare`)。2 回目の `connect` は黙って
/// 無視され、`connected` も返らない。このアプリが使うのは `main` だけ。
fn is_shared_channel(channel: &str) -> bool {
    channel == "main"
}

/// 購読中の 1 チャンネル(=1カラム)。sub_id は接続ごとに振り直す。
/// `main` は全通知カラムが 1 つの sub_id を共有する(Issue #786)。
struct ChannelSub {
    sub_id: String,
    /// この接続で `connected` を受けたか。有効な購読に相乗りするカラムは、応答を待たない。
    live: bool,
    /// このチャンネル購読が属するカラム（TQL複数ソースでは複数の ChannelSub が同じ column_id を持つ）
    column_id: String,
    channel: String,
    params: Value,
    mode: StreamMode,
    dedup: Dedup,
    /// 通知カラムのみ使用: 直近に受信した通知id。再接続時のギャップ埋め(Issue #147)の
    /// ウォーターマークとして使う（通知はSQLiteキャッシュを持たないためメモリ上で保持する）。
    last_seen_notification_id: Option<String>,
    /// `connected` を受けたときの追いかけ取得の情報(Issue #648)。
    catch_up: Option<CatchUpSeed>,
}

/// subNote 購読集合（接続単位・上限付き FIFO）。noteUpdated ルーティングのため
/// note_id -> それを表示中のカラム集合を保持する。
struct CaptureSet {
    order: VecDeque<String>, // note_id を登録順に（FIFO 追い出し用）
    refs: HashMap<String, HashSet<String>>, // note_id -> 関心のある column_id 集合
    cap: usize,
}

/// 新規登録の結果: subNote が必要か / 上限超過で追い出した note_id。
struct AddOutcome {
    subscribe: bool,
    evicted: Option<String>,
}

impl CaptureSet {
    fn new(cap: usize) -> Self {
        Self {
            order: VecDeque::new(),
            refs: HashMap::new(),
            cap: cap.max(1),
        }
    }

    /// (note_id, column_id) を登録する。
    fn add(&mut self, note_id: &str, column_id: &str) -> AddOutcome {
        if let Some(set) = self.refs.get_mut(note_id) {
            set.insert(column_id.to_string());
            return AddOutcome {
                subscribe: false,
                evicted: None,
            };
        }
        let mut set = HashSet::new();
        set.insert(column_id.to_string());
        self.refs.insert(note_id.to_string(), set);
        self.order.push_back(note_id.to_string());
        let evicted = if self.order.len() > self.cap {
            self.order.pop_front().inspect(|old| {
                self.refs.remove(old);
            })
        } else {
            None
        };
        AddOutcome {
            subscribe: true,
            evicted,
        }
    }

    /// (note_id, column_id) の関心を外す。この note を誰も見なくなったら true（unsubNote 対象）。
    fn remove_note(&mut self, note_id: &str, column_id: &str) -> bool {
        if let Some(set) = self.refs.get_mut(note_id) {
            set.remove(column_id);
            if set.is_empty() {
                self.refs.remove(note_id);
                self.order.retain(|x| x != note_id);
                return true;
            }
        }
        false
    }

    /// あるカラムを丸ごと外す。誰も見なくなった note_id 群を返す（unsubNote 対象）。
    fn remove_column(&mut self, column_id: &str) -> Vec<String> {
        let mut emptied = Vec::new();
        self.refs.retain(|note_id, set| {
            set.remove(column_id);
            if set.is_empty() {
                emptied.push(note_id.clone());
                false
            } else {
                true
            }
        });
        if !emptied.is_empty() {
            self.order.retain(|x| !emptied.contains(x));
        }
        emptied
    }

    /// note_id を表示中のカラム一覧（noteUpdated ルーティング用）。
    fn columns_for(&self, note_id: &str) -> Vec<String> {
        self.refs
            .get(note_id)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn note_ids(&self) -> impl Iterator<Item = &String> {
        self.order.iter()
    }
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

enum RunOutcome {
    Cancelled,
    Disconnected,
    /// 認証失敗(ハンドシェイクが HTTP 401)。再試行しても直らないので、アカウントのタスクを
    /// 止める(Issue #622)。
    Fatal,
}

/// 止まった通知カラムのウォーターマークを記録する。`None` なら、前回の古い値を消す。
fn set_stalled_mark(marks: &mut HashMap<String, String>, column_id: &str, id: Option<String>) {
    match id {
        Some(id) => {
            marks.insert(column_id.to_string(), id);
        }
        None => {
            marks.remove(column_id);
        }
    }
}

/// 次回の再接続待ち時間。倍々に伸ばし、`max` で頭打ちにする。
fn next_backoff(current: Duration, max: Duration) -> Duration {
    (current * 2).min(max)
}

/// WebSocket の TLS コネクタ(`tls::ws_connector`)が要る接続か。`wss` だけ。
fn needs_tls_connector(scheme: Option<&str>) -> bool {
    scheme.is_some_and(|s| s.eq_ignore_ascii_case("wss"))
}

/// ハンドシェイクの失敗が、トークンの失効・取り消し(HTTP 401)によるものか。
/// 403 は含めない: リバースプロキシや WAF の一時的な拒否でも出るので、止めると自動では戻らない。
fn is_auth_failure(e: &tokio_tungstenite::tungstenite::Error) -> bool {
    use tokio_tungstenite::tungstenite::{http::StatusCode, Error};
    matches!(e, Error::Http(resp) if resp.status() == StatusCode::UNAUTHORIZED)
}

/// アカウント接続ループ（再接続込み）。購読チャンネルとキャプチャ集合は再接続をまたいで
/// 保持し、接続確立時に一括で再購読する。
#[allow(clippy::too_many_arguments)]
async fn run_account<R: Runtime>(
    app: AppHandle<R>,
    account_id: String,
    host: String,
    token: String,
    config: StreamConfig,
    stalled_marks: StalledMarks,
    mut cancel: watch::Receiver<bool>,
    mut cmd_rx: mpsc::UnboundedReceiver<AccountCommand>,
) {
    // sub_key -> ChannelSub
    let mut subs: HashMap<String, ChannelSub> = HashMap::new();
    // sub_id -> sub_key。共有しないチャンネル(ノートの購読)だけ。
    let mut sub_index: HashMap<String, String> = HashMap::new();
    let mut captures = CaptureSet::new(CAPTURE_CAP);
    // followers限定ノート等、noteUpdated(reacted)配信がされない場合のフォールバックとして
    // reactionタイプの通知に埋め込まれたノートも使ってリアクション反映する(Issue #101)。
    // noteUpdatedと通知が両方届いた場合の二重加算は (note_id, actor_id, reaction) で防ぐ。
    let mut reaction_event_dedup = Dedup::new(DEDUP_CAPACITY);
    let mut backoff = config.backoff_start;
    // 一度でも接続確立した後の再接続かどうか(Issue #147)。true のときだけ
    // 再接続ギャップ埋めを行う（初回接続時は open_stream_and_fetch 側のREST初期取得で足りる）。
    let mut ever_connected = false;

    loop {
        if *cancel.borrow() {
            return;
        }
        emit_state_all(&app, &subs, ConnectionState::Connecting);

        let mut connected = false;
        let outcome = connect_and_run(
            &app,
            &account_id,
            &host,
            &token,
            &config,
            &mut subs,
            &mut sub_index,
            &mut captures,
            &mut reaction_event_dedup,
            &mut cancel,
            &mut cmd_rx,
            &mut connected,
            ever_connected,
        )
        .await;

        // 一度でも接続確立していれば、次の切断はネットワークの一過性の問題である
        // 可能性が高いのでバックオフを初期値へ戻す（そうしないと長時間安定接続した
        // 後の再接続まで無関係に長い待ち時間を引きずってしまう）。
        if connected {
            backoff = config.backoff_start;
            ever_connected = true;
        }

        match outcome {
            RunOutcome::Cancelled => return,
            RunOutcome::Disconnected => emit_state_all(&app, &subs, ConnectionState::Reconnecting),
            RunOutcome::Fatal => {
                emit_state_all(&app, &subs, ConnectionState::Error);
                // タスクと一緒に `subs` が失われるので、通知カラムのウォーターマークを退避する。
                // 再認証後の `reconnect_column` が、停止中に届いた通知の補完に使う(Issue #684)。
                {
                    let mut marks = stalled_marks.lock().unwrap();
                    for sub in subs.values() {
                        if matches!(sub.mode, StreamMode::Notifications { .. }) {
                            set_stalled_mark(
                                &mut marks,
                                &sub.column_id,
                                sub.last_seen_notification_id.clone(),
                            );
                        }
                    }
                }
                // 接続中に積まれて、まだ `subs` に入っていない購読にも Error を伝える。
                // 受信側を閉じてから回収するので、以降の送信は失敗する(= 呼び出し側が
                // タスクの停止を検出して作り直せる)。
                cmd_rx.close();
                while let Ok(cmd) = cmd_rx.try_recv() {
                    if let AccountCommand::AddChannel {
                        column_id,
                        mode,
                        initial_last_seen_id,
                        ..
                    } = cmd
                    {
                        if matches!(mode, StreamMode::Notifications { .. }) {
                            set_stalled_mark(
                                &mut stalled_marks.lock().unwrap(),
                                &column_id,
                                initial_last_seen_id,
                            );
                        }
                        emit_state(&app, &column_id, ConnectionState::Error);
                    }
                }
                return;
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = cancel.changed() => { if *cancel.borrow() { return; } }
        }
        backoff = next_backoff(backoff, config.backoff_max);
    }
}

/// 再購読の前に、追いかけ取得の起点を決め直す(Issue #648)。どの `connect` も送る前にまとめて
/// 決める(送ったあとに届くライブのノートが、起点にならないように)。
async fn rearm_catch_up<R: Runtime>(app: &AppHandle<R>, subs: &mut HashMap<String, ChannelSub>) {
    let mut cached: HashMap<String, Option<String>> = HashMap::new();
    if let Some(state) = app.try_state::<AppState>() {
        let columns: std::collections::HashSet<String> = subs
            .values()
            .filter(|sub| matches!(sub.mode, StreamMode::Notes { .. }))
            .map(|sub| sub.column_id.clone())
            .collect();
        // 遠い DB キャッシュでは 1 回が遅いので、カラムの分をまとめて読む。
        let state = &state;
        cached = futures_util::future::join_all(columns.into_iter().map(|column_id| async move {
            let newest = state
                .cache
                .load_cached(&column_id, 1)
                .await
                .ok()
                .and_then(|notes| notes.into_iter().next())
                .map(|n| n.id);
            (column_id, newest)
        }))
        .await
        .into_iter()
        .collect();
    }
    for sub in subs.values_mut() {
        let current = match sub.mode {
            StreamMode::Notes { .. } => cached.get(&sub.column_id).cloned().flatten(),
            StreamMode::Notifications { .. } => sub.last_seen_notification_id.clone(),
        };
        if let Some(seed) = sub.catch_up.as_mut() {
            seed.rearm(current);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_and_run<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
    host: &str,
    token: &str,
    config: &StreamConfig,
    subs: &mut HashMap<String, ChannelSub>,
    sub_index: &mut HashMap<String, String>,
    captures: &mut CaptureSet,
    reaction_event_dedup: &mut Dedup,
    cancel: &mut watch::Receiver<bool>,
    cmd_rx: &mut mpsc::UnboundedReceiver<AccountCommand>,
    connected: &mut bool,
    is_reconnect: bool,
) -> RunOutcome {
    let url = format!("{}://{host}/streaming?i={token}", config.scheme);
    // ハンドシェイクに User-Agent を付ける（既定では送られないため）。
    let request = {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        use tokio_tungstenite::tungstenite::http::header::{HeaderValue, USER_AGENT};
        match url.as_str().into_client_request() {
            Ok(mut req) => {
                req.headers_mut().insert(
                    USER_AGENT,
                    HeaderValue::from_static(crate::state::USER_AGENT),
                );
                req
            }
            Err(e) => {
                log::warn!("[{account_id}] ws request build failed: {e}");
                return RunOutcome::Disconnected;
            }
        }
    };
    // wss のときだけ、OS の検証器でコネクタを作る(ws:// では使われない)。作れなかったら(Android の初期化がまだ・
    // 失敗、CA が読めないなど)、パニックにせず、他の接続失敗と同じ再接続の流れに乗せる。
    // wss で `None` を渡すと tokio-tungstenite 既定の検証(同梱ルートだけ)になるので、必ずコネクタを渡す。
    let connector = if needs_tls_connector(request.uri().scheme_str()) {
        match crate::tls::ws_connector() {
            Ok(connector) => Some(connector),
            Err(e) => {
                log::warn!("[{account_id}] ws tls setup failed: {e}");
                return RunOutcome::Disconnected;
            }
        }
    } else {
        None
    };
    // 起点の読み出しは、ハンドシェイクと並行させる(どの `connect` も、両方が終わってから送る)。
    let (handshake, ()) = tokio::join!(
        tokio_tungstenite::connect_async_tls_with_config(request, None, false, connector),
        rearm_catch_up(app, subs),
    );
    let ws = match handshake {
        Ok((ws, _resp)) => ws,
        Err(e) if is_auth_failure(&e) => {
            log::warn!("[{account_id}] ws handshake rejected as unauthorized: {e}");
            return RunOutcome::Fatal;
        }
        Err(e) => {
            log::warn!("[{account_id}] ws connect failed: {e}");
            return RunOutcome::Disconnected;
        }
    };
    let (mut write, mut read): (SplitSink<Ws, Message>, SplitStream<Ws>) = ws.split();

    // 全チャンネルを（新しい sub_id で）再購読する。
    sub_index.clear();
    let mut shared_sub_id: Option<String> = None;
    for (sub_key, sub) in subs.iter_mut() {
        sub.live = false;
        let shared = is_shared_channel(&sub.channel);
        if let (true, Some(id)) = (shared, &shared_sub_id) {
            sub.sub_id = id.clone();
            continue;
        }
        sub.sub_id = uuid::Uuid::new_v4().to_string();
        if shared {
            shared_sub_id = Some(sub.sub_id.clone());
        } else {
            sub_index.insert(sub.sub_id.clone(), sub_key.clone());
        }
        if write
            .send(Message::Text(
                protocol::connect(&sub.channel, &sub.sub_id, sub.params.clone()).into(),
            ))
            .await
            .is_err()
        {
            return RunOutcome::Disconnected;
        }
    }
    // キャプチャ中ノートを再購読
    for id in captures.note_ids() {
        let _ = write
            .send(Message::Text(protocol::sub_note(id).into()))
            .await;
    }
    emit_state_all(app, subs, ConnectionState::Connected);
    *connected = true;
    if is_reconnect {
        spawn_reconnect_gap_fill(app, subs);
    }

    let mut ping_tick = tokio::time::interval(config.ping_interval);
    ping_tick.tick().await; // 直後に即発火する最初のtickは消費するだけ
    let mut last_rx = tokio::time::Instant::now();

    loop {
        tokio::select! {
            _ = cancel.changed() => {
                if *cancel.borrow() {
                    for sub in subs.values() {
                        let _ = write.send(Message::Text(protocol::disconnect(&sub.sub_id).into())).await;
                    }
                    let _ = write.close().await;
                    return RunOutcome::Cancelled;
                }
            }
            _ = ping_tick.tick() => {
                if last_rx.elapsed() > config.read_timeout {
                    log::warn!("[{account_id}] ws idle timeout, reconnecting");
                    return RunOutcome::Disconnected;
                }
                if write.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return RunOutcome::Disconnected;
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(AccountCommand::AddChannel { sub_key, column_id, channel, params, mode, initial_last_seen_id, catch_up }) => {
                        // `main` が購読中なら、その sub_id に相乗りする(Issue #786)。
                        let shared = is_shared_channel(&channel);
                        let joined = subs
                            .values()
                            .find(|s| shared && s.channel == channel)
                            .map(|s| (s.sub_id.clone(), s.live));
                        // 既存を張り替える場合は先に外す（同じ sub_key のみ。他ソースには影響しない）
                        if let Some(old) = subs.remove(&sub_key) {
                            sub_index.remove(&old.sub_id);
                            let kept = joined.as_ref().is_some_and(|(id, _)| *id == old.sub_id)
                                || is_subscription_used(subs, &old.sub_id);
                            if !kept {
                                let _ = write.send(Message::Text(protocol::disconnect(&old.sub_id).into())).await;
                            }
                        }
                        // 送信前に subs へ登録しておく: send が失敗しても reconnect ループが
                        // subs を走査して再購読するので、このカラムを失わずに済む。
                        let send_connect = joined.is_none();
                        let (sub_id, live) =
                            joined.unwrap_or_else(|| (uuid::Uuid::new_v4().to_string(), false));
                        if !shared {
                            sub_index.insert(sub_id.clone(), sub_key.clone());
                        }
                        let sub = ChannelSub {
                            sub_id: sub_id.clone(),
                            live,
                            column_id: column_id.clone(),
                            channel: channel.clone(),
                            params: params.clone(),
                            mode,
                            dedup: Dedup::new(DEDUP_CAPACITY),
                            last_seen_notification_id: initial_last_seen_id,
                            catch_up: catch_up.map(|seed| *seed),
                        };
                        let sub = subs.entry(sub_key).or_insert(sub);
                        // 有効な購読に相乗りしたカラムには `connected` が来ないので、ここで追いかける。
                        if live {
                            spawn_catch_up(app, sub);
                        }
                        if send_connect
                            && write
                                .send(Message::Text(protocol::connect(&channel, &sub_id, params).into()))
                                .await
                                .is_err()
                        {
                            return RunOutcome::Disconnected;
                        }
                        emit_state(app, &column_id, ConnectionState::Connected);
                    }
                    Some(AccountCommand::RemoveChannel { column_id }) => {
                        // そのカラムに属する購読(TQL複数ソースなら複数)を全て外す
                        let dead: Vec<String> = subs
                            .iter()
                            .filter(|(_, s)| s.column_id == column_id)
                            .map(|(k, _)| k.clone())
                            .collect();
                        for key in dead {
                            if let Some(sub) = subs.remove(&key) {
                                sub_index.remove(&sub.sub_id);
                                if !is_subscription_used(subs, &sub.sub_id) {
                                    let _ = write.send(Message::Text(protocol::disconnect(&sub.sub_id).into())).await;
                                }
                            }
                        }
                        for nid in captures.remove_column(&column_id) {
                            let _ = write.send(Message::Text(protocol::unsub_note(&nid).into())).await;
                        }
                    }
                    Some(AccountCommand::Capture { column_id, note_ids }) => {
                        for id in note_ids {
                            apply_capture_add(&mut write, captures, &id, &column_id).await;
                        }
                    }
                    Some(AccountCommand::Uncapture { column_id, note_ids }) => {
                        for id in note_ids {
                            if captures.remove_note(&id, &column_id) {
                                let _ = write.send(Message::Text(protocol::unsub_note(&id).into())).await;
                            }
                        }
                    }
                    None => { /* 送信側が閉じた: 無視 */ }
                }
            }
            msg = read.next() => {
                last_rx = tokio::time::Instant::now();
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if let HandleResult::CaptureNote { column_id, note_id } = handle_text(
                            app,
                            account_id,
                            &text,
                            subs,
                            sub_index,
                            captures,
                            reaction_event_dedup,
                        )
                        .await
                        {
                            apply_capture_add(&mut write, captures, &note_id, &column_id).await;
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = write.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => return RunOutcome::Disconnected,
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        log::warn!("[{account_id}] ws read error: {e}");
                        return RunOutcome::Disconnected;
                    }
                }
            }
        }
    }
}

/// `sub_id` の購読を使っているカラムがまだあるか。無くなったら `disconnect` を送る。
fn is_subscription_used(subs: &HashMap<String, ChannelSub>, sub_id: &str) -> bool {
    subs.values().any(|s| s.sub_id == sub_id)
}

/// 購読が有効になったカラムの追いかけ取得を起動する(Issue #648)。起点が無い・使用済みなら何もしない。
fn spawn_catch_up<R: Runtime>(app: &AppHandle<R>, sub: &mut ChannelSub) {
    let Some(seed) = sub.catch_up.as_mut() else {
        return;
    };
    let Some(anchor) = seed.take() else {
        return;
    };
    let request = CatchUpRequest::single(seed.epoch.clone(), seed.source_index, anchor);
    let app = app.clone();
    let column_id = sub.column_id.clone();
    tauri::async_runtime::spawn(async move {
        crate::commands::column::catch_up(&app, &column_id, request).await;
    });
}

/// 再接続確立時、切断中に届いていたはずのノート/通知をRESTで補完する(Issue #147)。
/// 再接続ループ自体をブロックしないようバックグラウンドタスクとして起動する。
fn spawn_reconnect_gap_fill<R: Runtime>(app: &AppHandle<R>, subs: &HashMap<String, ChannelSub>) {
    let mut seen_columns = HashSet::new();
    for sub in subs.values() {
        match &sub.mode {
            StreamMode::Notes { .. } => {
                // TQL複数ソースでは複数の ChannelSub が同じ column_id を持つため重複起動しない
                if seen_columns.insert(sub.column_id.clone()) {
                    let app = app.clone();
                    let column_id = sub.column_id.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::commands::column::gap_fill_on_reconnect(&app, &column_id).await;
                    });
                }
            }
            StreamMode::Notifications { .. } => {
                // 再接続までに一度も通知を受信していなければウォーターマークが無く、
                // 補完すべき範囲が定まらないためスキップする。
                if let Some(last_seen_id) = sub.last_seen_notification_id.clone() {
                    let app = app.clone();
                    let column_id = sub.column_id.clone();
                    tauri::async_runtime::spawn(async move {
                        crate::commands::column::notification_gap_fill_on_reconnect(
                            &app,
                            &column_id,
                            &last_seen_id,
                        )
                        .await;
                    });
                }
            }
        }
    }
}

/// キャプチャ登録し、必要なら subNote / (追い出しの)unsubNote を送る。
async fn apply_capture_add(
    write: &mut SplitSink<Ws, Message>,
    captures: &mut CaptureSet,
    note_id: &str,
    column_id: &str,
) {
    let outcome = captures.add(note_id, column_id);
    if outcome.subscribe {
        let _ = write
            .send(Message::Text(protocol::sub_note(note_id).into()))
            .await;
    }
    if let Some(old) = outcome.evicted {
        let _ = write
            .send(Message::Text(protocol::unsub_note(&old).into()))
            .await;
    }
}

enum HandleResult {
    None,
    /// 新規ノートが column_id に届いた（自動キャプチャ対象）
    CaptureNote {
        column_id: String,
        note_id: String,
    },
}

/// ストリーミングで受信したノートをキャッシュへ書き、そのアカウントの取得経路として記録する。
/// 受信したノートはそのアカウント自身の WebSocket から届いた事実なので、`from cache` を含む
/// カラムでも常に記録する(Issue #557)。
async fn cache_streamed_note(state: &AppState, column_id: &str, account_id: &str, note: &Note) {
    let _ = state.cache.cache_note(column_id, note).await;
    crate::attribution::record(&state.cache, account_id, std::slice::from_ref(note)).await;
}

/// テキストフレームを解釈して該当カラムへ emit する。
/// - channel note: sub_id からカラムを特定し、フィルタ/ミュート適用後に ColumnNote を emit。
///   新規なら自動キャプチャのため CaptureNote を返す。
/// - channel notification: その sub_id を共有する全通知カラムへ ColumnNotification を emit。
///   reaction 通知は埋め込みノートを使って noteUpdated 相当の反映も行う(Issue #101)。
/// - noteUpdated: そのノートを表示中の全カラムへ ColumnNoteUpdated を emit。
async fn handle_text<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
    text: &str,
    subs: &mut HashMap<String, ChannelSub>,
    sub_index: &HashMap<String, String>,
    captures: &CaptureSet,
    reaction_event_dedup: &mut Dedup,
) -> HandleResult {
    match protocol::parse_incoming(text) {
        Incoming::ChannelNote { channel_id, note } => {
            let Some(sub_key) = sub_index.get(&channel_id) else {
                return HandleResult::None;
            };
            let Some(sub) = subs.get_mut(sub_key) else {
                return HandleResult::None;
            };
            let column_id = sub.column_id.clone();
            let StreamMode::Notes {
                account_id,
                filter,
                ctx,
            } = &sub.mode
            else {
                return HandleResult::None;
            };
            if !sub.dedup.accept(&note.id) {
                return HandleResult::None;
            }
            let id = note.id.clone();
            let mut normalized: Note = (*note).into();
            // フィルタを通過しないノートは出さない（キャッシュ・キャプチャもしない）
            if !filter.matches(&normalized, ctx) {
                log::debug!(target: "filter", "[{column_id}] note {id} dropped: TQL filter not matched");
                return HandleResult::None;
            }
            if let Some(state) = app.try_state::<AppState>() {
                if crate::filter::mute::is_muted(&normalized, &state.mute.lock().unwrap()) {
                    log::debug!(target: "filter", "[{column_id}] note {id} dropped: local mute");
                    return HandleResult::None;
                }
                if is_server_muted_note(&state, account_id, &normalized) {
                    log::debug!(target: "filter", "[{column_id}] note {id} dropped: server mute/block");
                    return HandleResult::None;
                }
                if state.is_word_muted(account_id, &normalized) {
                    log::debug!(target: "filter", "[{column_id}] note {id} dropped: word mute");
                    return HandleResult::None;
                }
                cache_streamed_note(&state, &column_id, account_id, &normalized).await;
                // キャッシュには元の返信先を残し、画面へ出す分だけ外す(Issue #486)。cache_note の後に呼ぶこと。
                state.strip_muted_reply(account_id, &mut normalized);
            }
            let _ = ColumnNote {
                column_id: column_id.clone(),
                note: normalized,
            }
            .emit(app);
            HandleResult::CaptureNote {
                column_id,
                note_id: id,
            }
        }
        Incoming::ChannelNotification {
            channel_id,
            notification,
        } => {
            // 重複排除とウォーターマークはカラムごと。ミュート判定やリアクション反映は 1 回だけ。
            let mut column_ids = Vec::new();
            let mut account = None;
            for sub in subs.values_mut().filter(|s| s.sub_id == channel_id) {
                if !matches!(sub.mode, StreamMode::Notifications { .. })
                    || !sub.dedup.accept(&notification.id)
                {
                    continue;
                }
                update_last_seen_notification_id(
                    &mut sub.last_seen_notification_id,
                    &notification.id,
                );
                account = Some(sub.mode.account_id().to_string());
                column_ids.push(sub.column_id.clone());
            }
            let Some(account_id) = account else {
                return HandleResult::None;
            };
            let mut n: Notification = (*notification).into();
            if let Some(state) = app.try_state::<AppState>() {
                if notification_muted(&state, &account_id, &n) {
                    return HandleResult::None;
                }
            }
            // フォロワー限定ノート等では noteUpdated(reacted) がサーバから配信されないことが
            // あるため、reaction 通知に埋め込まれたノートをフォールバック経路として使う
            // (Issue #101)。noteUpdated 経路と両方届いた場合の二重加算は、両経路で共通の
            // (note_id, actor_id, reaction) キーによる重複排除で防ぐ。
            if n.kind == "reaction" {
                if let (Some(note), Some(reaction), Some(actor)) = (&n.note, &n.reaction, &n.user) {
                    let note_id = note.id.clone();
                    // reaction 通知の reaction はサーバ側で decodeReaction() を経由しない
                    // 生の正規化値のため、ローカル絵文字だと ":name:" のようにホスト部が無い。
                    // noteUpdated(reacted) 経路は decodeReaction() 済みで ":name@.:" になっており、
                    // 表記が食い違うと reaction_event_key の重複排除が効かず二重加算される。
                    let reaction = decode_reaction(reaction);
                    let update = NoteUpdate::Reacted {
                        reaction: reaction.clone(),
                    };
                    let actor_id = Some(actor.id.clone());
                    let key = reaction_event_key(&note_id, actor_id.as_deref(), &update)
                        .expect("Reacted always yields a dedup key");
                    if reaction_event_dedup.accept(&key) {
                        for target_column in captures.columns_for(&note_id) {
                            let _ = ColumnNoteUpdated {
                                column_id: target_column,
                                note_id: note_id.clone(),
                                update: update.clone(),
                                actor_id: actor_id.clone(),
                            }
                            .emit(app);
                        }
                        if let Some(state) = app.try_state::<AppState>() {
                            let is_own = is_own_actor(&state, &account_id, actor_id.as_deref());
                            apply_note_update_to_cache(&state, &note_id, &update, is_own).await;
                        }
                    }
                }
            }
            // 通知はキャッシュしないので、画面へ出す分の返信先だけ外す(Issue #486)。
            if let Some(state) = app.try_state::<AppState>() {
                state.strip_muted_reply_in_notification(&account_id, &mut n);
            }
            for column_id in column_ids {
                let _ = ColumnNotification {
                    column_id,
                    notification: n.clone(),
                }
                .emit(app);
            }
            HandleResult::None
        }
        Incoming::NoteUpdated {
            note_id,
            kind,
            body,
        } => {
            if let Some((update, actor_id)) = map_note_update(&kind, &body) {
                // reaction 通知フォールバック経路(Issue #101)と共通のキーで重複排除する。
                // Reacted/Unreacted 以外(PollVoted/Deleted)は対象外なのでそのまま処理する。
                if let Some(key) = reaction_event_key(&note_id, actor_id.as_deref(), &update) {
                    if !reaction_event_dedup.accept(&key) {
                        return HandleResult::None;
                    }
                }
                // subNote は接続単位。そのノートを表示中の全カラムへ配る。
                for column_id in captures.columns_for(&note_id) {
                    let _ = ColumnNoteUpdated {
                        column_id,
                        note_id: note_id.clone(),
                        update: update.clone(),
                        actor_id: actor_id.clone(),
                    }
                    .emit(app);
                }
                // 自分の操作は react/unreact コマンド側で既にキャッシュへ反映済み(Issue #89)だが、
                // 他クライアントでの操作はここでしか届かない(Issue #28)。自分の更新は my_reaction との
                // 一致で冪等に扱い、コマンド側の反映と二重カウントしない。
                if let Some(state) = app.try_state::<AppState>() {
                    let is_own = is_own_actor(&state, account_id, actor_id.as_deref());
                    apply_note_update_to_cache(&state, &note_id, &update, is_own).await;
                }
            }
            HandleResult::None
        }
        Incoming::Connected { channel_id } => {
            // 知らない sub_id(張り替えで置き換わった購読など)は、どのカラムにも当たらない。
            for sub in subs.values_mut().filter(|s| s.sub_id == channel_id) {
                sub.live = true;
                spawn_catch_up(app, sub);
            }
            HandleResult::None
        }
        Incoming::Other => HandleResult::None,
    }
}

/// 通知ウォーターマークを、より新しい(=大きい)idの場合だけ更新する。Misskeyのidは
/// 辞書順ソート可能なULID系のため文字列比較でよい。順序が入れ替わって届いても後退しない。
fn update_last_seen_notification_id(current: &mut Option<String>, new_id: &str) {
    if current.as_deref().map(|c| new_id > c).unwrap_or(true) {
        *current = Some(new_id.to_string());
    }
}

/// Reacted/Unreacted の重複排除キー。noteUpdated 経路と reaction 通知フォールバック経路
/// (Issue #101)の両方で同じイベントが届きうるため、(note_id, actor_id, reaction) で
/// 共通に重複排除する。actor_id が無い、または対象外の更新種別(PollVoted/Deleted)なら None。
/// Misskey本家の ReactionService#decodeReaction 相当。カスタム絵文字の ":name:" /
/// ":name@host:" 表記をホスト部込みの正規形 ":name@.:" (ローカル) / ":name@host:" (リモート)
/// に揃える。Unicode絵文字や既にホスト部を含む表記はそのまま返す(冪等)。
fn decode_reaction(raw: &str) -> String {
    let Some(inner) = raw.strip_prefix(':').and_then(|s| s.strip_suffix(':')) else {
        return raw.to_string();
    };
    if inner.is_empty() || inner.contains('@') {
        return raw.to_string();
    }
    format!(":{inner}@.:")
}

fn reaction_event_key(
    note_id: &str,
    actor_id: Option<&str>,
    update: &NoteUpdate,
) -> Option<String> {
    let actor_id = actor_id?;
    match update {
        NoteUpdate::Reacted { reaction } => Some(format!("react:{note_id}:{actor_id}:{reaction}")),
        NoteUpdate::Unreacted { reaction } => {
            Some(format!("unreact:{note_id}:{actor_id}:{reaction}"))
        }
        NoteUpdate::PollVoted { .. } | NoteUpdate::Deleted => None,
    }
}

/// actor_id が account_id 自身の userId と一致するか（自分の操作かどうか）。
/// frontend の #applyNoteUpdate の isMine 判定と同じ役割。
fn is_own_actor(state: &AppState, account_id: &str, actor_id: Option<&str>) -> bool {
    let Some(actor_id) = actor_id else {
        return false;
    };
    state
        .accounts
        .lock()
        .unwrap()
        .list()
        .iter()
        .any(|a| a.id == account_id && a.user_id == actor_id)
}

/// 他ユーザーの reacted/unreacted をキャッシュへ反映する（無ければ何もしない）。
/// pollVoted/deleted はキャッシュ整合性への影響が小さいため対象外(Issue #89はリアクションのみ報告)。
async fn apply_note_update_to_cache(
    state: &AppState,
    note_id: &str,
    update: &NoteUpdate,
    is_own: bool,
) {
    let (NoteUpdate::Reacted { reaction } | NoteUpdate::Unreacted { reaction }) = update else {
        return;
    };
    let Ok(Some(mut note)) = state.cache.get_note(note_id).await else {
        return;
    };
    match (update, is_own) {
        (NoteUpdate::Reacted { .. }, true) => note.record_own_reaction_event(reaction),
        (NoteUpdate::Unreacted { .. }, true) => note.record_own_unreaction_event(reaction),
        (NoteUpdate::Reacted { .. }, false) => note.record_others_reaction(reaction),
        (NoteUpdate::Unreacted { .. }, false) => note.record_others_unreaction(reaction),
        _ => unreachable!(),
    }
    let _ = state.cache.update_note(&note).await;
}

/// ノート本体 or renote 先のユーザがサーバ側ミュート/ブロック対象か。
fn is_server_muted_note(state: &AppState, account_id: &str, note: &Note) -> bool {
    if state.is_server_muted(account_id, &note.user.id) {
        return true;
    }
    matches!(&note.renote, Some(r) if state.is_server_muted(account_id, &r.user.id))
}

/// 通知の発生元ユーザが NG（ローカル）またはサーバ側ミュート/ブロックか。
fn notification_muted(state: &AppState, account_id: &str, n: &Notification) -> bool {
    let Some(user) = &n.user else {
        return false;
    };
    if state.is_server_muted(account_id, &user.id) {
        return true;
    }
    crate::filter::mute::is_user_muted(user, &state.mute.lock().unwrap())
}

/// noteUpdated の kind/body を型付き NoteUpdate に落とす。
fn map_note_update(kind: &str, body: &Value) -> Option<(NoteUpdate, Option<String>)> {
    let actor = body
        .get("userId")
        .and_then(Value::as_str)
        .map(str::to_string);
    match kind {
        "reacted" => {
            let reaction = body.get("reaction").and_then(Value::as_str)?.to_string();
            Some((NoteUpdate::Reacted { reaction }, actor))
        }
        "unreacted" => {
            let reaction = body.get("reaction").and_then(Value::as_str)?.to_string();
            Some((NoteUpdate::Unreacted { reaction }, actor))
        }
        "pollVoted" => {
            let choice = body.get("choice").and_then(Value::as_u64)? as u32;
            Some((NoteUpdate::PollVoted { choice }, actor))
        }
        "deleted" => Some((NoteUpdate::Deleted, None)),
        _ => None,
    }
}

/// 指定アカウントの全カラムへ接続状態を通知する。
fn emit_state_all<R: Runtime>(
    app: &AppHandle<R>,
    subs: &HashMap<String, ChannelSub>,
    state: ConnectionState,
) {
    // TQL複数ソースでは複数の ChannelSub が同じ column_id を持つため重複排除する
    let mut seen = HashSet::new();
    for sub in subs.values() {
        if seen.insert(sub.column_id.as_str()) {
            emit_state(app, &sub.column_id, state);
        }
    }
}

fn emit_state<R: Runtime>(app: &AppHandle<R>, column_id: &str, state: ConnectionState) {
    let _ = ColumnConnectionState {
        column_id: column_id.to_string(),
        state,
    }
    .emit(app);
}

#[cfg(test)]
mod reconnect_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// TLS のコネクタは `wss` のときだけ要る。`ws://` では使われないので、作れない環境(CA が読めないなど)でも
    /// 平文の接続を止めない。
    #[test]
    fn tls_connector_is_needed_only_for_wss() {
        assert!(needs_tls_connector(Some("wss")));
        assert!(needs_tls_connector(Some("WSS")));
        assert!(!needs_tls_connector(Some("ws")));
        assert!(!needs_tls_connector(None));
    }

    #[test]
    fn capture_set_subscribes_once_and_routes_columns() {
        let mut c = CaptureSet::new(8);
        // 同一ノートを 2 カラムが見る: subNote は最初の 1 回だけ
        let a = c.add("n1", "colA");
        assert!(a.subscribe && a.evicted.is_none());
        let b = c.add("n1", "colB");
        assert!(!b.subscribe && b.evicted.is_none());
        // noteUpdated は両カラムへ配る
        let mut cols = c.columns_for("n1");
        cols.sort();
        assert_eq!(cols, vec!["colA".to_string(), "colB".to_string()]);
        // 片方だけ外しても購読は残る
        assert!(!c.remove_note("n1", "colA"));
        assert_eq!(c.columns_for("n1"), vec!["colB".to_string()]);
        // 最後のカラムが外れると unsub 対象
        assert!(c.remove_note("n1", "colB"));
        assert!(c.columns_for("n1").is_empty());
    }

    #[test]
    fn capture_set_evicts_fifo() {
        let mut c = CaptureSet::new(2);
        assert!(c.add("a", "col").subscribe);
        assert!(c.add("b", "col").subscribe);
        let out = c.add("c", "col"); // a を追い出す
        assert!(out.subscribe);
        assert_eq!(out.evicted.as_deref(), Some("a"));
        assert!(c.columns_for("a").is_empty());
    }

    #[test]
    fn capture_set_remove_column_returns_emptied() {
        let mut c = CaptureSet::new(8);
        c.add("n1", "colA");
        c.add("n1", "colB");
        c.add("n2", "colA");
        // colA を丸ごと外す: n2 は誰も見なくなるが n1 は colB が残る
        let emptied = c.remove_column("colA");
        assert_eq!(emptied, vec!["n2".to_string()]);
        assert_eq!(c.columns_for("n1"), vec!["colB".to_string()]);
    }

    #[test]
    fn map_reacted_and_actor() {
        let (u, actor) =
            map_note_update("reacted", &json!({"reaction":"👍","userId":"u2"})).unwrap();
        assert!(matches!(u, NoteUpdate::Reacted { reaction } if reaction == "👍"));
        assert_eq!(actor.as_deref(), Some("u2"));
    }

    #[test]
    fn map_pollvoted_and_deleted() {
        let (u, _) = map_note_update("pollVoted", &json!({"choice":1,"userId":"u"})).unwrap();
        assert!(matches!(u, NoteUpdate::PollVoted { choice } if choice == 1));
        let (u, actor) = map_note_update("deleted", &json!({"deletedAt":"x"})).unwrap();
        assert!(matches!(u, NoteUpdate::Deleted));
        assert!(actor.is_none());
    }

    #[test]
    fn map_unknown_is_none() {
        assert!(map_note_update("emojiAdded", &json!({})).is_none());
        assert!(map_note_update("reacted", &json!({})).is_none()); // reaction 欠落
    }

    #[test]
    fn decode_reaction_adds_local_host_suffix() {
        assert_eq!(decode_reaction(":blobcat:"), ":blobcat@.:");
    }

    #[test]
    fn decode_reaction_is_idempotent_and_leaves_other_forms_untouched() {
        assert_eq!(decode_reaction(":blobcat@.:"), ":blobcat@.:");
        assert_eq!(
            decode_reaction(":blobcat@misskey.io:"),
            ":blobcat@misskey.io:"
        );
        assert_eq!(decode_reaction("👍"), "👍");
    }

    #[test]
    fn decode_reaction_matches_noteupdated_path_for_same_local_custom_emoji() {
        // Issue #152: reaction 通知(decode前の ":name:")と noteUpdated(decode後の ":name@.:")
        // が同じキーになっていないと reaction_event_key の重複排除が効かず二重加算される。
        let (update, _) =
            map_note_update("reacted", &json!({"reaction":":blobcat@.:","userId":"u2"})).unwrap();
        let NoteUpdate::Reacted {
            reaction: from_note_updated,
        } = update
        else {
            panic!("expected Reacted");
        };
        let from_notification = decode_reaction(":blobcat:");
        assert_eq!(from_note_updated, from_notification);
    }

    #[test]
    fn reaction_event_key_matches_across_reacted_and_unreacted_but_differs_by_actor_or_reaction() {
        let reacted = NoteUpdate::Reacted {
            reaction: "👍".into(),
        };
        let a = reaction_event_key("n1", Some("u1"), &reacted).unwrap();
        let b = reaction_event_key("n1", Some("u1"), &reacted).unwrap();
        assert_eq!(a, b); // 同一(note, actor, update)は同じキー = noteUpdated/通知どちらが先でも重複扱いできる

        let diff_actor = reaction_event_key("n1", Some("u2"), &reacted).unwrap();
        assert_ne!(a, diff_actor);

        let diff_reaction = reaction_event_key(
            "n1",
            Some("u1"),
            &NoteUpdate::Reacted {
                reaction: "🎉".into(),
            },
        )
        .unwrap();
        assert_ne!(a, diff_reaction);

        let unreacted = NoteUpdate::Unreacted {
            reaction: "👍".into(),
        };
        let c = reaction_event_key("n1", Some("u1"), &unreacted).unwrap();
        assert_ne!(a, c); // react/unreact は別イベント扱い
    }

    #[test]
    fn reaction_event_key_none_without_actor_or_for_untracked_kinds() {
        let reacted = NoteUpdate::Reacted {
            reaction: "👍".into(),
        };
        assert!(reaction_event_key("n1", None, &reacted).is_none());
        assert!(
            reaction_event_key("n1", Some("u1"), &NoteUpdate::PollVoted { choice: 0 }).is_none()
        );
        assert!(reaction_event_key("n1", Some("u1"), &NoteUpdate::Deleted).is_none());
    }

    #[test]
    fn update_last_seen_notification_id_keeps_max_and_ignores_regressions() {
        let mut cur: Option<String> = None;
        update_last_seen_notification_id(&mut cur, "9tj000001");
        assert_eq!(cur.as_deref(), Some("9tj000001"));
        // 古いidが後から来ても後退しない（順序が入れ替わって届くケースの保険）
        update_last_seen_notification_id(&mut cur, "9tj000000");
        assert_eq!(cur.as_deref(), Some("9tj000001"));
        update_last_seen_notification_id(&mut cur, "9tj000005");
        assert_eq!(cur.as_deref(), Some("9tj000005"));
    }

    fn minimal_note(id: &str) -> Note {
        Note {
            id: id.into(),
            created_at: 0,
            text: None,
            cw: None,
            visibility: crate::domain::Visibility::Public,
            local_only: false,
            user: crate::domain::User {
                id: "author".into(),
                username: "alice".into(),
                host: None,
                name: None,
                avatar_url: None,
                is_bot: false,
                is_cat: false,
                followers_count: 0,
                following_count: 0,
                notes_count: 0,
                emojis: HashMap::new(),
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
            emojis: HashMap::new(),
            channel_id: None,
            via: None,
            lang: None,
            reactions: HashMap::new(),
            reaction_count: 0,
            renote_count: 0,
            reply_count: 0,
            my_reaction: None,
            is_renoted_by_me: false,
            is_favorited_by_me: false,
            is_pinned: false,
        }
    }

    fn state_with_account(account_id: &str, user_id: &str) -> AppState {
        use crate::domain::Account;
        use crate::store::SettingsStore;
        let settings = SettingsStore::new_in_memory();
        settings
            .upsert_account(&Account {
                id: account_id.into(),
                host: "misskey.io".into(),
                username: "me".into(),
                user_id: user_id.into(),
                display_name: "Me".into(),
                avatar_url: None,
                instance: None,
                is_cat: false,
                avatar_blurhash: None,
            })
            .unwrap();
        AppState::new_for_test(settings)
    }

    #[test]
    fn is_own_actor_matches_this_accounts_user_id() {
        let state = state_with_account("acc1", "u-self");
        assert!(is_own_actor(&state, "acc1", Some("u-self")));
        assert!(!is_own_actor(&state, "acc1", Some("u-other")));
        assert!(!is_own_actor(&state, "acc1", None));
        // 別アカウントIDでは一致しない
        assert!(!is_own_actor(&state, "acc2", Some("u-self")));
    }

    #[tokio::test]
    async fn apply_note_update_to_cache_increments_and_decrements_others_reaction() {
        let state = state_with_account("acc1", "u-self");
        state
            .cache
            .cache_note("col1", &minimal_note("n1"))
            .await
            .unwrap();

        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Reacted {
                reaction: "👍".into(),
            },
            false,
        )
        .await;
        let n = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(n.reactions.get("👍"), Some(&1));
        assert_eq!(n.reaction_count, 1);

        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Unreacted {
                reaction: "👍".into(),
            },
            false,
        )
        .await;
        let n = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(n.reactions.get("👍"), None);
        assert_eq!(n.reaction_count, 0);
    }

    #[tokio::test]
    async fn cache_streamed_note_caches_the_note_and_attributes_it_to_the_account() {
        let state = state_with_account("acc1", "u-self");

        cache_streamed_note(&state, "col1", "acc1", &minimal_note("n1")).await;

        assert!(state.cache.get_note("n1").await.unwrap().is_some());
        assert!(state.cache.account_has_note("acc1", "n1").await.unwrap());
        assert!(!state.cache.account_has_note("acc2", "n1").await.unwrap());
    }

    #[tokio::test]
    async fn apply_note_update_to_cache_is_noop_when_note_not_cached() {
        let state = state_with_account("acc1", "u-self");
        // n1 は未キャッシュ。panicせず何もしないこと。
        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Reacted {
                reaction: "👍".into(),
            },
            false,
        )
        .await;
        assert!(state.cache.get_note("n1").await.unwrap().is_none());
    }
    #[tokio::test]
    async fn apply_note_update_to_cache_reflects_own_reaction_from_other_client() {
        let state = state_with_account("acc1", "u-self");
        state
            .cache
            .cache_note("col1", &minimal_note("n1"))
            .await
            .unwrap();

        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Reacted {
                reaction: "👍".into(),
            },
            true,
        )
        .await;
        let n = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(n.my_reaction.as_deref(), Some("👍"));
        assert_eq!(n.reactions.get("👍"), Some(&1));
        assert_eq!(n.reaction_count, 1);

        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Unreacted {
                reaction: "👍".into(),
            },
            true,
        )
        .await;
        let n = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(n.my_reaction, None);
        assert_eq!(n.reactions.get("👍"), None);
        assert_eq!(n.reaction_count, 0);
    }

    #[tokio::test]
    async fn apply_note_update_to_cache_does_not_double_count_own_reaction_already_applied_by_command(
    ) {
        let state = state_with_account("acc1", "u-self");
        let mut note = minimal_note("n1");
        note.apply_my_reaction("👍"); // react コマンド側の反映済み状態
        state.cache.cache_note("col1", &note).await.unwrap();

        apply_note_update_to_cache(
            &state,
            "n1",
            &NoteUpdate::Reacted {
                reaction: "👍".into(),
            },
            true,
        )
        .await;
        let n = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(n.my_reaction.as_deref(), Some("👍"));
        assert_eq!(n.reactions.get("👍"), Some(&1));
        assert_eq!(n.reaction_count, 1);
    }

    fn remove_cmd(i: usize) -> AccountCommand {
        AccountCommand::RemoveChannel {
            column_id: format!("col{i}"),
        }
    }

    // Issue #621: 接続中・バックオフ中は受信側が止まっているので、コマンドが溜まる。
    // 以前は容量 128 の有界チャネルで、溢れた購読の追加・解除が無言で捨てられていた。
    #[tokio::test]
    async fn send_command_does_not_drop_commands_while_the_receiver_is_stalled() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for i in 0..1000 {
            assert!(send_command("acc1", &tx, remove_cmd(i)));
        }
        let mut received = 0;
        while rx.try_recv().is_ok() {
            received += 1;
        }
        assert_eq!(received, 1000);
    }

    #[tokio::test]
    async fn send_command_reports_failure_when_the_receiver_is_gone() {
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        assert!(!send_command("acc1", &tx, remove_cmd(0)));
    }
}
