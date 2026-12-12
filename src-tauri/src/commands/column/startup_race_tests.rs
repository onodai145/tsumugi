//! 起動時の「REST 取得」と「ストリーム購読が有効になる」の間に投稿されたノートの取りこぼし(Issue #648)。
//!
//! 偽の Misskey を立てる。REST(wiremock)と WebSocket は、同じ 1 本のタイムラインを見る。
//! WebSocket は、`connect` を受けても、すぐには購読を有効にしない(本家もチャンネルの初期化が
//! 非同期)。タイムラインの REST が応答するか、`ACTIVATION_DELAY` が過ぎてから、ノート `n3` を
//! 投稿し、そのあとで購読を有効にする。`n3` は購読中の相手がいないので、ライブでは届かない。
//!
//! テストは、特定の直し方に依存しない。`n3` が、戻り値・`ColumnNote`・`ColumnGapFill` の
//! どれかで画面に届けばよい(購読を先に有効にしてから REST で取る形なら、REST の結果に入る)。

use super::*;
use crate::domain::Account;
use crate::events::{ColumnConnectionState, ColumnGapFill, ColumnNote};
use crate::stream::ConnectionManager;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::test::{mock_app, MockRuntime};
use tauri_specta::{collect_events, Builder, Event};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// REST が来ないまま、購読を有効にするまでの時間。
const ACTIVATION_DELAY: Duration = Duration::from_secs(1);
/// テストが待つ上限。
const WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Timeline {
    /// 投稿順(古い順)のノート id。
    notes: Vec<String>,
    /// 有効になった購読: (sub_id, その接続への送信口)。
    subscribers: Vec<(String, mpsc::UnboundedSender<String>)>,
}

struct Fake {
    timeline: Mutex<Timeline>,
    /// タイムラインの REST が応答した回数。
    served: watch::Sender<usize>,
    /// 有効になった購読の数。
    subscribed: watch::Sender<usize>,
}

fn note_json(id: &str) -> Value {
    json!({
        "id": id,
        // id の順と投稿日時の順を一致させる。
        "createdAt": format!("2026-07-05T12:00:{:0>2}.000Z", id.trim_start_matches('n')),
        "text": "hello",
        "user": { "id": "u2", "username": "alice", "host": null },
        "visibility": "public"
    })
}

impl Fake {
    fn new(existing: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            timeline: Mutex::new(Timeline {
                notes: existing.iter().map(|s| s.to_string()).collect(),
                subscribers: vec![],
            }),
            served: watch::channel(0).0,
            subscribed: watch::channel(0).0,
        })
    }

    /// 投稿する。その時点で有効な購読にだけ、ライブで届く。
    fn post(&self, id: &str) {
        let mut t = self.timeline.lock().unwrap();
        t.notes.push(id.to_string());
        for (sub_id, tx) in &t.subscribers {
            let frame = json!({
                "type": "channel",
                "body": { "id": sub_id, "type": "note", "body": note_json(id) }
            });
            let _ = tx.send(frame.to_string());
        }
    }

    async fn serve_connection(self: Arc<Self>, tcp: TcpStream) {
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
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
                    let mut served = self.served.subscribe();
                    let _ = tokio::time::timeout(ACTIVATION_DELAY, served.wait_for(|n| *n > 0)).await;
                    if !self.timeline.lock().unwrap().notes.iter().any(|n| n == "n3") {
                        self.post("n3");
                    }
                    self.timeline
                        .lock()
                        .unwrap()
                        .subscribers
                        .push((sub_id.clone(), tx.clone()));
                    self.subscribed.send_modify(|n| *n += 1);
                    if v["body"]["pong"] == true {
                        let ack = json!({ "type": "connected", "body": { "id": sub_id } });
                        let _ = tx.send(ack.to_string());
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
            .map(|id| note_json(id))
            .collect();
        // ページを作ったあとで知らせる(この応答に n3 が入らないようにするため)。
        self.0.served.send_modify(|n| *n += 1);
        ResponseTemplate::new(200).set_body_json(page)
    }
}

struct Harness {
    app: tauri::App<MockRuntime>,
    fake: Arc<Fake>,
    /// 画面へイベントで届いたノート id。
    events: mpsc::UnboundedReceiver<String>,
    // 落とすと REST のモックが止まる。
    _rest: MockServer,
}

impl Harness {
    /// サーバーのタイムラインに `existing` がある状態で、カラム `c1`(ローカル)を持つアプリを作る。
    async fn start(existing: &[&str]) -> Self {
        let fake = Fake::new(existing);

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
            .and(path("/notes/local-timeline"))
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
                kind: ColumnKind::Local,
                order: 0,
                filter: FilterQuery::Keywords(vec![]),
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
                ColumnConnectionState,
            ])
            .mount_events(&app);
        app.manage(state);

        let (tx, events) = mpsc::unbounded_channel();
        let live = tx.clone();
        ColumnNote::listen_any(app.handle(), move |e| {
            let _ = live.send(e.payload.note.id);
        });
        ColumnGapFill::listen_any(app.handle(), move |e| {
            for n in e.payload.notes {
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

    /// `c1` を起動時と同じ経路で開き、購読が有効になったあとに `n4` を投稿して、
    /// 画面に届いたノート id(戻り値 + イベント)と、キャッシュに残ったノート id を返す。
    async fn resume_and_collect(mut self) -> Outcome {
        let state = self.app.state::<AppState>();
        let opened = resume_column_core(self.app.handle(), &state, "c1")
            .await
            .unwrap();
        let mut delivered: BTreeSet<String> = opened.notes.into_iter().map(|n| n.id).collect();

        let mut subscribed = self.fake.subscribed.subscribe();
        tokio::time::timeout(WAIT, subscribed.wait_for(|n| *n > 0))
            .await
            .expect("購読が有効にならない")
            .unwrap();
        self.fake.post("n4");

        // 届き方(戻り値・ライブ・ギャップ埋め)と順番は問わない。そろわなければ、少し待って打ち切る。
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while !["n2", "n3", "n4"].iter().all(|id| delivered.contains(*id)) {
            match tokio::time::timeout_at(deadline, self.events.recv()).await {
                Ok(Some(id)) => {
                    delivered.insert(id);
                }
                _ => break,
            }
        }
        let cached: BTreeSet<String> = state
            .cache
            .load_cached("c1", 10)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        state.connections.close("c1");
        Outcome { delivered, cached }
    }
}

struct Outcome {
    delivered: BTreeSet<String>,
    cached: BTreeSet<String>,
}

fn assert_nothing_missed(outcome: &Outcome) {
    let Outcome { delivered, cached } = outcome;
    // テストの前提: REST の結果と、購読が有効になったあとのライブは届いている。
    assert!(
        delivered.contains("n2"),
        "REST の結果が届かない: {delivered:?}"
    );
    assert!(delivered.contains("n4"), "ライブが届かない: {delivered:?}");
    assert!(
        delivered.contains("n3"),
        "REST の応答後、購読が有効になる前の投稿 n3 が落ちた: {delivered:?}"
    );
    // 画面に出ても、キャッシュに無ければ、次の起動でも遡っても出てこない。
    assert!(cached.contains("n3"), "n3 がキャッシュに無い: {cached:?}");
}

/// 経路1: キャッシュがある起動。購読の依頼とギャップ埋めが並行して走る。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Issue #648: Task 5 で有効にする"]
async fn resume_with_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    // n1 は前回までに受信済み。n2 はアプリを閉じていた間の投稿。
    let harness = Harness::start(&["n1", "n2"]).await;
    {
        let state = harness.app.state::<AppState>();
        let cached: Note =
            serde_json::from_value::<crate::api::normalize::RawNote>(note_json("n1"))
                .unwrap()
                .into();
        state.cache.cache_notes("c1", &[cached]).await.unwrap();
        state
            .cache
            .replace_fetch_boundaries("c1", &[(0, "n1".to_string())])
            .await
            .unwrap();
    }

    let outcome = harness.resume_and_collect().await;

    assert_nothing_missed(&outcome);
}

/// 経路2: キャッシュが空の起動。REST で取得し終えてから、購読を開く。
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Issue #648: Task 5 で有効にする"]
async fn resume_without_cache_does_not_miss_a_note_posted_before_the_subscription_is_live() {
    let harness = Harness::start(&["n1", "n2"]).await;

    let outcome = harness.resume_and_collect().await;

    assert_nothing_missed(&outcome);
}
