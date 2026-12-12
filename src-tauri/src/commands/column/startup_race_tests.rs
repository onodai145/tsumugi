//! 起動時の「REST 取得」と「ストリーム購読が有効になる」の間に投稿されたノートの取りこぼし(Issue #648)。
//!
//! 偽の Misskey を立てる。REST(wiremock)と WebSocket は、同じ 1 本のタイムラインを見る。
//! WebSocket は、`connect` を受けても、すぐには購読を有効にしない(本家もチャンネルの初期化が
//! 非同期)。REST が応答するか、`ACTIVATION_DELAY` が過ぎてから、隙間の投稿をして、そのあとで
//! 購読を有効にする。隙間の投稿は購読中の相手がいないので、ライブでは届かない。
//! `connect` に `pong: true` があれば、有効にしたあとで `connected` を返す。

use super::*;
use crate::domain::Account;
use crate::events::{
    ColumnConnectionState, ColumnGapFill, ColumnNote, ColumnNotification, ColumnNotificationGapFill,
};
use crate::stream::ConnectionManager;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::test::{mock_app, MockRuntime};
use tauri_specta::{collect_events, Builder, Event};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// REST が来ないまま、購読を有効にするまでの時間。
const ACTIVATION_DELAY: Duration = Duration::from_secs(1);
/// テストが待つ上限。
const WAIT: Duration = Duration::from_secs(8);
/// 「届かないこと」「呼ばれないこと」を見るときに待つ時間。
const SETTLE: Duration = Duration::from_secs(2);

#[derive(Default, Clone, Copy)]
struct Options {
    /// 通知カラム向け: タイムラインの中身を通知として返す。
    notifications: bool,
    /// 最初の WebSocket 接続を拒否する(経路 3)。
    reject_first: bool,
    /// `connected` を返さないサーバー。
    no_ack: bool,
    /// このチャンネルにだけ `connected` を返さない。
    mute_channel: Option<&'static str>,
    /// 最初の接続は、追いかけ取得の応答が作られた後に切る。切断中に `n5` を投稿する。
    drop_first: bool,
    /// 2 回目以降の接続は、購読を有効にした後、応答の前に `n7` をライブで投稿する。
    live_before_ack_on_reconnect: bool,
    /// この番号(1 始まり)の REST の応答を遅らせる。
    delay_request: Option<usize>,
    /// 最初の接続は、REST がこの回数より多く応答してから購読を有効にする。
    first_baseline: usize,
}

#[derive(Default)]
struct Timeline {
    /// 投稿順(古い順)の id。
    notes: Vec<String>,
    /// 有効になった購読: (sub_id, その接続への送信口)。
    subscribers: Vec<(String, mpsc::UnboundedSender<String>)>,
}

struct Fake {
    options: Options,
    timeline: Mutex<Timeline>,
    /// REST が応答を作った回数。
    served: watch::Sender<usize>,
    /// REST の呼び出しのパス(どのソースを取ったかを確かめる)。
    paths: Mutex<Vec<String>>,
    /// 有効になった購読の数。
    subscribed: watch::Sender<usize>,
    connections: AtomicUsize,
}

fn created_at(id: &str) -> String {
    // id の順と投稿日時の順を一致させる。
    format!("2026-07-05T12:00:{:0>2}.000Z", id.trim_start_matches('n'))
}

fn note_json(id: &str) -> Value {
    json!({
        "id": id,
        "createdAt": created_at(id),
        "text": "hello",
        "user": { "id": "u2", "username": "alice", "host": null },
        "visibility": "public"
    })
}

impl Fake {
    fn new(existing: &[&str], options: Options) -> Arc<Self> {
        Arc::new(Self {
            options,
            timeline: Mutex::new(Timeline {
                notes: existing.iter().map(|s| s.to_string()).collect(),
                subscribers: vec![],
            }),
            served: watch::channel(0).0,
            paths: Mutex::new(Vec::new()),
            subscribed: watch::channel(0).0,
            connections: AtomicUsize::new(0),
        })
    }

    fn item(&self, id: &str) -> Value {
        if self.options.notifications {
            json!({
                "id": id,
                "createdAt": created_at(id),
                "type": "follow",
                "user": { "id": "u2", "username": "alice", "host": null }
            })
        } else {
            note_json(id)
        }
    }

    /// 投稿する。その時点で有効な購読にだけ、ライブで届く。
    fn post(&self, id: &str) {
        let kind = if self.options.notifications {
            "notification"
        } else {
            "note"
        };
        let body = self.item(id);
        let mut t = self.timeline.lock().unwrap();
        t.notes.push(id.to_string());
        for (sub_id, tx) in &t.subscribers {
            let frame = json!({
                "type": "channel",
                "body": { "id": sub_id, "type": kind, "body": body }
            });
            let _ = tx.send(frame.to_string());
        }
    }

    fn post_once(&self, id: &str) {
        let exists = self.timeline.lock().unwrap().notes.iter().any(|n| n == id);
        if !exists {
            self.post(id);
        }
    }

    async fn wait_served_more_than(&self, count: usize) {
        let mut served = self.served.subscribe();
        let _ = tokio::time::timeout(ACTIVATION_DELAY, served.wait_for(|n| *n > count)).await;
    }

    async fn serve_connection(self: Arc<Self>, tcp: TcpStream) {
        let number = self.connections.fetch_add(1, Ordering::SeqCst) + 1;
        let baseline = if number == 1 {
            self.options.first_baseline
        } else {
            *self.served.borrow()
        };
        if self.options.reject_first && number == 1 {
            self.wait_served_more_than(0).await;
            self.post_once("n3");
            return;
        }
        let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else {
            return;
        };
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let mut has_main = false;
        loop {
            tokio::select! {
                out = rx.recv() => {
                    let Some(text) = out else { break };
                    if ws.send(Message::Text(text.into())).await.is_err() { break; }
                }
                msg = ws.next() => {
                    let text = match msg {
                        Some(Ok(Message::Text(t))) => t,
                        Some(Ok(_)) => continue,
                        _ => break,
                    };
                    let v: Value = serde_json::from_str(&text).unwrap();
                    if v["type"] != "connect" {
                        continue;
                    }
                    let sub_id = v["body"]["id"].as_str().unwrap().to_string();
                    let channel = v["body"]["channel"].as_str().unwrap().to_string();
                    // 本家の `main` は 1 接続に 1 つだけ。2 回目の `connect` は黙って無視する。
                    if channel == "main" && std::mem::replace(&mut has_main, true) {
                        continue;
                    }
                    self.wait_served_more_than(baseline).await;
                    self.post_once(if number == 1 { "n3" } else { "n6" });
                    self.timeline
                        .lock()
                        .unwrap()
                        .subscribers
                        .push((sub_id.clone(), tx.clone()));
                    if number > 1 && self.options.live_before_ack_on_reconnect {
                        self.post_once("n7");
                    }
                    self.subscribed.send_modify(|n| *n += 1);
                    let served_at_ack = *self.served.borrow();
                    let muted = self.options.mute_channel == Some(channel.as_str());
                    if v["body"]["pong"] == true && !self.options.no_ack && !muted {
                        let ack = json!({ "type": "connected", "body": { "id": sub_id } });
                        let _ = tx.send(ack.to_string());
                    }
                    if self.options.drop_first && number == 1 {
                        while let Ok(text) = rx.try_recv() {
                            let _ = ws.send(Message::Text(text.into())).await;
                        }
                        // 追いかけ取得の応答が作られてから切る。
                        self.wait_served_more_than(served_at_ack).await;
                        self.timeline.lock().unwrap().subscribers.clear();
                        self.post_once("n5");
                        return;
                    }
                }
            }
        }
    }
}

struct TimelineResponder(Arc<Fake>);

impl Respond for TimelineResponder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let until = body["untilId"].as_str();
        let limit = body["limit"].as_u64().unwrap_or(10) as usize;
        let page: Vec<Value> = self
            .0
            .timeline
            .lock()
            .unwrap()
            .notes
            .iter()
            .rev()
            .filter(|id| until.is_none_or(|u| id.as_str() < u))
            .take(limit)
            .map(|id| self.0.item(id))
            .collect();
        self.0
            .paths
            .lock()
            .unwrap()
            .push(request.url.path().to_string());
        // ページを作ったあとで知らせる(この応答に隙間の投稿が入らないようにするため)。
        let mut number = 0;
        self.0.served.send_modify(|n| {
            *n += 1;
            number = *n;
        });
        let response = ResponseTemplate::new(200).set_body_json(page);
        if self.0.options.delay_request == Some(number) {
            response.set_delay(Duration::from_millis(2500))
        } else {
            response
        }
    }
}

struct Harness {
    app: tauri::App<MockRuntime>,
    fake: Arc<Fake>,
    /// 画面へイベントで届いた id。
    events: mpsc::UnboundedReceiver<String>,
    // 落とすと REST のモックが止まる。
    _rest: MockServer,
}

impl Harness {
    /// ローカルタイムラインのカラム `c1` を持つアプリを作る。
    async fn start(existing: &[&str], options: Options) -> Self {
        let kind = if options.notifications {
            ColumnKind::Notifications
        } else {
            ColumnKind::Local
        };
        Self::start_column(existing, options, kind, FilterQuery::Keywords(vec![])).await
    }

    async fn start_column(
        existing: &[&str],
        options: Options,
        kind: ColumnKind,
        filter: FilterQuery,
    ) -> Self {
        let fake = Fake::new(existing, options);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let accepting = fake.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(accepting.clone().serve_connection(tcp));
            }
        });

        let rest = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(TimelineResponder(fake.clone()))
            .mount(&rest)
            .await;

        let mut state = AppState::new_for_test(crate::store::SettingsStore::new_in_memory());
        state.connections = ConnectionManager::new_for_test_plain_ws();
        // `register_test_account` は host が固定なので、偽サーバーの host で登録する。
        state.accounts.lock().unwrap().upsert(Account {
            id: "acc1".into(),
            host: ws_host,
            username: "me".into(),
            user_id: "u1".into(),
            display_name: "Me".into(),
            avatar_url: None,
            instance: None,
            is_cat: false,
            avatar_blurhash: None,
        });
        state.secrets.set("acc1", "token").unwrap();
        state.set_test_api_base(rest.uri());
        state
            .settings
            .upsert_group(&ColumnGroup {
                id: "g1".into(),
                order: 0,
                width: 400,
                auto: false,
            })
            .unwrap();
        state
            .settings
            .upsert_column(&Column {
                id: "c1".into(),
                account_id: "acc1".into(),
                kind,
                order: 0,
                filter,
                notify_sound: false,
                notify_desktop: false,
                notify_sound_choice: String::new(),
                speech: Default::default(),
                group_id: "g1".into(),
                title: None,
            })
            .unwrap();

        let app = mock_app();
        Builder::<MockRuntime>::new()
            .events(collect_events![
                ColumnNote,
                ColumnGapFill,
                ColumnNotification,
                ColumnNotificationGapFill,
                ColumnConnectionState,
            ])
            .mount_events(&app);
        app.manage(state);

        let (tx, events) = mpsc::unbounded_channel();
        let live = tx.clone();
        ColumnNote::listen_any(app.handle(), move |e| {
            let _ = live.send(e.payload.note.id);
        });
        let gap = tx.clone();
        ColumnGapFill::listen_any(app.handle(), move |e| {
            for n in e.payload.notes {
                let _ = gap.send(n.id);
            }
        });
        let notification = tx.clone();
        ColumnNotification::listen_any(app.handle(), move |e| {
            let _ = notification.send(e.payload.notification.id);
        });
        ColumnNotificationGapFill::listen_any(app.handle(), move |e| {
            for n in e.payload.notifications {
                let _ = tx.send(n.id);
            }
        });

        Self {
            app,
            fake,
            events,
            _rest: rest,
        }
    }

    /// キャッシュに `ids` を入れ、`sources` 個のソースの境界を `n1` にする(復元の経路にする)。
    async fn seed_cache(&self, ids: &[&str], sources: u32) {
        let state = self.app.state::<AppState>();
        let notes: Vec<Note> = ids
            .iter()
            .map(|id| {
                serde_json::from_value::<crate::api::normalize::RawNote>(note_json(id))
                    .unwrap()
                    .into()
            })
            .collect();
        state.cache.cache_notes("c1", &notes).await.unwrap();
        let boundaries: Vec<(u32, String)> = (0..sources).map(|i| (i, "n1".to_string())).collect();
        state
            .cache
            .replace_fetch_boundaries("c1", &boundaries)
            .await
            .unwrap();
    }

    fn set_gap_limit(&self, limit: i32) {
        let state = self.app.state::<AppState>();
        let mut ui = state.settings.load_ui().unwrap();
        ui.gap_fill_limit = limit;
        state.settings.save_ui(&ui).unwrap();
    }

    /// `c1` を起動時と同じ経路で開き、戻り値の id を返す。
    async fn open(&self) -> BTreeSet<String> {
        let state = self.app.state::<AppState>();
        let opened = resume_column_core(self.app.handle(), &state, "c1")
            .await
            .unwrap();
        opened
            .notes
            .into_iter()
            .map(|n| n.id)
            .chain(opened.notifications.into_iter().map(|n| n.id))
            .collect()
    }

    /// `wanted` がそろうまで、長くて `wait` の間、イベントで届いた id を足す。
    async fn collect(&mut self, delivered: &mut BTreeSet<String>, wanted: &[&str], wait: Duration) {
        let deadline = tokio::time::Instant::now() + wait;
        while wanted.is_empty() || !wanted.iter().all(|id| delivered.contains(*id)) {
            match tokio::time::timeout_at(deadline, self.events.recv()).await {
                Ok(Some(id)) => {
                    delivered.insert(id);
                }
                _ => break,
            }
        }
    }

    async fn wait_subscribed(&self) {
        let mut subscribed = self.fake.subscribed.subscribe();
        tokio::time::timeout(WAIT, subscribed.wait_for(|n| *n > 0))
            .await
            .expect("購読が有効にならない")
            .unwrap();
    }

    async fn cached(&self) -> BTreeSet<String> {
        self.app
            .state::<AppState>()
            .cache
            .load_cached("c1", 20)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect()
    }

    fn requests(&self) -> usize {
        *self.fake.served.borrow()
    }

    fn requests_by_path(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for path in self.fake.paths.lock().unwrap().iter() {
            *counts.entry(path.clone()).or_default() += 1;
        }
        counts
    }
}

fn counts(expected: &[(&str, usize)]) -> BTreeMap<String, usize> {
    expected
        .iter()
        .map(|(path, n)| (path.to_string(), *n))
        .collect()
}

fn assert_has(set: &BTreeSet<String>, ids: &[&str]) {
    for id in ids {
        assert!(set.contains(*id), "{id} が無い: {set:?}");
    }
}

/// 開いて、購読の後に `n4` を投稿し、`n2`〜`n4` が画面とキャッシュに届くことを確かめる。
async fn assert_nothing_missed_on_resume(mut harness: Harness) {
    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.fake.post("n4");
    harness
        .collect(&mut delivered, &["n2", "n3", "n4"], WAIT)
        .await;
    assert_has(&delivered, &["n2", "n3", "n4"]);
    // 画面に出ても、キャッシュに無ければ、次の起動でも遡っても出てこない。
    assert_has(&harness.cached().await, &["n3"]);
}

/// 経路1: キャッシュがある起動。購読の依頼とギャップ埋めが並行して走る。
#[tokio::test(flavor = "multi_thread")]
async fn resume_with_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    // n1 は前回までに受信済み。n2 はアプリを閉じていた間の投稿。
    let harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.seed_cache(&["n1"], 1).await;
    assert_nothing_missed_on_resume(harness).await;
}

/// 経路2: キャッシュが空の起動。REST で取得し終えてから、購読を開く。
#[tokio::test(flavor = "multi_thread")]
async fn resume_without_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    let harness = Harness::start(&["n1", "n2"], Options::default()).await;
    assert_nothing_missed_on_resume(harness).await;
}

/// 経路3: 最初の接続に失敗する。
#[tokio::test(flavor = "multi_thread")]
async fn notes_posted_before_the_first_successful_connection_are_recovered() {
    let options = Options {
        reject_first: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n2", "n3"]);
}

/// 起点は `connect` を送る前に決める。応答の前に届くライブ(`n7`)で動かさない。
#[tokio::test(flavor = "multi_thread")]
async fn a_live_note_before_the_ack_does_not_move_the_anchor_on_reconnect() {
    let options = Options {
        drop_first: true,
        live_before_ack_on_reconnect: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness
        .collect(&mut delivered, &["n3", "n5", "n6", "n7"], WAIT)
        .await;

    assert_has(&delivered, &["n3", "n5", "n6", "n7"]);
}

/// 追いかけ取得の実行中に切断して繋ぎ直しても、切断中の投稿が落ちない。
#[tokio::test(flavor = "multi_thread")]
async fn a_reconnect_while_catching_up_is_queued_not_dropped() {
    let options = Options {
        drop_first: true,
        // 1 件目は起動時のギャップ埋め、2 件目が最初の追いかけ取得。
        delay_request: Some(2),
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness
        .collect(&mut delivered, &["n3", "n5", "n6"], WAIT)
        .await;

    assert_has(&delivered, &["n3", "n5", "n6"]);
}

/// `connected` を返さないサーバーでは、呼び出しが増えず、今と同じ動きになる。
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_never_acks_gets_no_extra_requests() {
    let options = Options {
        no_ack: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;
    harness.seed_cache(&["n1"], 1).await;

    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.collect(&mut delivered, &[], SETTLE).await;

    assert_has(&delivered, &["n2"]);
    assert_eq!(
        harness.requests_by_path(),
        counts(&[("/notes/local-timeline", 1)]),
        "起動時のギャップ埋めだけ"
    );
}

/// 通知カラム: 初回取得と購読の間の通知。
#[tokio::test(flavor = "multi_thread")]
async fn a_notification_posted_before_the_subscription_is_live_is_recovered() {
    let options = Options {
        notifications: true,
        ..Default::default()
    };
    let mut harness = Harness::start(&["n1", "n2"], options).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n1", "n2", "n3"]);
}

/// 2 つ目の通知カラムは、購読を共有する。`connected` を待たずに追いかけ取得をし、
/// ライブの通知も届く(Issue #786)。
#[tokio::test]
async fn a_second_notification_column_is_caught_up_and_receives_live_notifications() {
    let harness = Harness::start(
        &["n1"],
        Options {
            notifications: true,
            ..Default::default()
        },
    )
    .await;
    let (tx, mut live) = mpsc::unbounded_channel();
    ColumnNotification::listen_any(harness.app.handle(), move |e| {
        let _ = tx.send((e.payload.column_id, e.payload.notification.id));
    });
    harness.open().await;
    harness.wait_subscribed().await;
    // 1 つ目は、初回取得と、`connected` を受けた追いかけ取得の 2 回。
    wait_requests(&harness, 2).await;

    add_notification_column(&harness, "c2");
    let state = harness.app.state::<AppState>();
    resume_column_core(harness.app.handle(), &state, "c2")
        .await
        .unwrap();
    wait_requests(&harness, 4).await;

    harness.fake.post("n4");
    let mut columns = BTreeSet::new();
    tokio::time::timeout(WAIT, async {
        while columns.len() < 2 {
            let (column_id, id) = live.recv().await.unwrap();
            if id == "n4" {
                columns.insert(column_id);
            }
        }
    })
    .await
    .expect("両方の通知カラムに n4 が届かない");
}

/// 応答を待っている間に 2 つ目の通知カラムを開いても、1 つの `connected` で両方を追いかける。
#[tokio::test]
async fn notification_columns_opened_before_the_ack_are_both_caught_up() {
    let harness = Harness::start(
        &["n1"],
        Options {
            notifications: true,
            // 両カラムの初回取得が済むまで、購読を有効にしない。
            first_baseline: 2,
            ..Default::default()
        },
    )
    .await;
    add_notification_column(&harness, "c2");
    harness.open().await;
    let state = harness.app.state::<AppState>();
    resume_column_core(harness.app.handle(), &state, "c2")
        .await
        .unwrap();

    // 初回取得が 2 回、追いかけ取得が 2 回。
    wait_requests(&harness, 4).await;
}

fn add_notification_column(harness: &Harness, id: &str) {
    harness
        .app
        .state::<AppState>()
        .settings
        .upsert_column(&Column {
            id: id.into(),
            account_id: "acc1".into(),
            kind: ColumnKind::Notifications,
            order: 1,
            filter: FilterQuery::Keywords(vec![]),
            notify_sound: false,
            notify_desktop: false,
            notify_sound_choice: String::new(),
            speech: Default::default(),
            group_id: "g1".into(),
            title: None,
        })
        .unwrap();
}

async fn wait_requests(harness: &Harness, count: usize) {
    let mut served = harness.fake.served.subscribe();
    tokio::time::timeout(WAIT, served.wait_for(|n| *n >= count))
        .await
        .unwrap_or_else(|_| panic!("REST が {count} 回呼ばれない: {}", harness.requests()))
        .unwrap();
}

/// ギャップ埋めが無効なら、キャッシュからの復元は追いかけない。
#[tokio::test(flavor = "multi_thread")]
async fn with_gap_fill_disabled_a_restored_column_is_not_caught_up() {
    let mut harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.seed_cache(&["n1"], 1).await;
    harness.set_gap_limit(0);

    let mut delivered = harness.open().await;
    harness.wait_subscribed().await;
    harness.collect(&mut delivered, &[], SETTLE).await;

    assert_eq!(harness.requests(), 0);
}

/// ギャップ埋めが無効でも、今取得したカラムの隙間は 1 ページ取る。
#[tokio::test(flavor = "multi_thread")]
async fn with_gap_fill_disabled_a_freshly_fetched_column_is_still_caught_up() {
    let mut harness = Harness::start(&["n1", "n2"], Options::default()).await;
    harness.set_gap_limit(0);

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n3"], WAIT).await;

    assert_has(&delivered, &["n3"]);
    // 初回取得は 2 回(20 件に満たないので、2 ページ目も読みに行って空)+ 追いかけの 1 ページ。
    assert_eq!(
        harness.requests_by_path(),
        counts(&[("/notes/local-timeline", 3)])
    );
}

/// 複数ソースで片方が応答しなくても、もう片方は追いかける。応答しないソースは取らない。
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_never_acks_does_not_block_the_others() {
    let options = Options {
        mute_channel: Some("homeTimeline"),
        // 起動時のギャップ埋め(2 ソース)が `n3` を含まないようにする。
        first_baseline: 1,
        ..Default::default()
    };
    let mut harness = Harness::start_column(
        &["n1", "n2"],
        options,
        ColumnKind::Tql,
        FilterQuery::Tql("from home, local".into()),
    )
    .await;
    harness.seed_cache(&["n1"], 2).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;

    assert_has(&delivered, &["n2", "n3"]);
    assert_eq!(
        harness.requests_by_path(),
        counts(&[("/notes/timeline", 1), ("/notes/local-timeline", 2)]),
        "起動時に 2 ソース、追いかけは応答した local だけ"
    );
}

/// 1 つ目のソースの追いかけ中に、2 つ目のソースの応答が来ても、捨てない。
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_acks_while_another_is_catching_up_is_queued() {
    let options = Options {
        first_baseline: 1,
        // 1・2 件目が起動時のギャップ埋め、3 件目が最初の追いかけ取得。
        delay_request: Some(3),
        ..Default::default()
    };
    let mut harness = Harness::start_column(
        &["n1", "n2"],
        options,
        ColumnKind::Tql,
        FilterQuery::Tql("from home, local".into()),
    )
    .await;
    harness.seed_cache(&["n1"], 2).await;

    let mut delivered = harness.open().await;
    harness.collect(&mut delivered, &["n2", "n3"], WAIT).await;
    let mut served = harness.fake.served.subscribe();
    let _ = tokio::time::timeout(WAIT, served.wait_for(|n| *n >= 4)).await;

    assert_has(&delivered, &["n2", "n3"]);
    assert_eq!(
        harness.requests_by_path(),
        counts(&[("/notes/timeline", 2), ("/notes/local-timeline", 2)]),
        "2 ソースとも追いかける"
    );
}
