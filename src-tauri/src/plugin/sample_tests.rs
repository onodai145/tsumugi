//! `docs/examples/plugins/` のサンプルが、今の仕様で動くことを確かめる(Issue #559)。
//! 入力は実際の変換(`dto`)を通し、戻り値は実際の検査(`output`)に通す。

use super::dto;
use super::engine::{execute, Cancel, Host, HostFuture, Limits};
use super::manifest::{self, ActionTarget, Manifest};
use super::output::{self, ComposeText, Output};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const SAMPLES: [&str; 6] = [
    "compose-tools",
    "copy-markdown",
    "quick-reaction",
    "read-later",
    "user-stats",
    "web-search",
];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/examples/plugins")
}

fn load(name: &str) -> (String, Manifest) {
    let path = dir().join(format!("{name}.js"));
    let source = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let manifest = manifest::parse(&source).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    (source, manifest)
}

/// ヘッダーの `api` に無い呼び出しは断り、応答は API ごとに決めた値を返す。
#[derive(Default)]
struct SampleHost {
    allowed: Vec<String>,
    replies: HashMap<&'static str, Result<Value, &'static str>>,
    calls: Mutex<Vec<(String, Value)>>,
    storage: Mutex<HashMap<String, String>>,
}

impl Host for SampleHost {
    fn api(&self, endpoint: String, params: String) -> HostFuture {
        let reply = if self.allowed.contains(&endpoint) {
            self.replies
                .get(endpoint.as_str())
                .cloned()
                .unwrap_or(Ok(Value::Null))
        } else {
            Err("not allowed")
        };
        self.calls
            .lock()
            .unwrap()
            .push((endpoint, serde_json::from_str(&params).unwrap()));
        let envelope = match reply {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e }),
        }
        .to_string();
        Box::pin(async move { envelope })
    }

    fn storage_get(&self, key: String) -> String {
        match self.storage.lock().unwrap().get(&key) {
            Some(v) => format!(r#"{{"ok":{v}}}"#),
            None => r#"{"ok":null}"#.into(),
        }
    }

    fn storage_set(&self, key: String, value: String) -> String {
        self.storage.lock().unwrap().insert(key, value);
        r#"{"ok":null}"#.into()
    }
}

struct Sample {
    source: String,
    manifest: Manifest,
    host: Arc<SampleHost>,
}

impl Sample {
    fn new(name: &str) -> Self {
        Self::with_replies(name, [])
    }

    fn with_replies<const N: usize>(
        name: &str,
        replies: [(&'static str, Result<Value, &'static str>); N],
    ) -> Self {
        let (source, manifest) = load(name);
        let host = Arc::new(SampleHost {
            allowed: manifest.api.clone(),
            replies: replies.into_iter().collect(),
            ..SampleHost::default()
        });
        Self {
            source,
            manifest,
            host,
        }
    }

    async fn run(&self, action: &str, input: Value) -> Output {
        let target: ActionTarget = self
            .manifest
            .actions
            .iter()
            .find(|a| a.id == action)
            .unwrap_or_else(|| panic!("操作 {action} がヘッダーに無い"))
            .on;
        let json = execute(
            self.source.clone(),
            action.into(),
            input.to_string(),
            self.host.clone(),
            Limits::default(),
            Cancel::default(),
        )
        .await
        .unwrap_or_else(|e| panic!("{action}: {e:?}"));
        output::parse(&json, &self.manifest.permissions, target)
            .unwrap_or_else(|e| panic!("{action}: {e:?} {json}"))
    }

    /// `read-later` が保存した一覧。
    fn stored_items(&self) -> Vec<Value> {
        serde_json::from_str(&self.host.storage.lock().unwrap()["items"]).unwrap()
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.host.calls.lock().unwrap().clone()
    }
}

fn note(overrides: Value) -> Value {
    let mut raw = json!({
        "id": "n1", "createdAt": "2026-12-14T00:00:00.000Z",
        "text": "一行目\n二行目", "cw": null, "visibility": "public",
        "user": { "id": "u2", "username": "bob", "host": "remote.example", "name": "Bob" }
    });
    for (k, v) in overrides.as_object().unwrap() {
        raw[k] = v.clone();
    }
    json!({ "note": dto::note_input(raw, "misskey.example").unwrap() })
}

fn compose(text: &str, cw: &str) -> Value {
    json!({ "compose": { "text": text, "cw": cw } })
}

fn replaced(text: &str, cw: Option<&str>) -> Option<ComposeText> {
    Some(ComposeText {
        text: Some(text.into()),
        cw: cw.map(Into::into),
    })
}

#[test]
fn every_sample_is_listed_and_has_a_valid_header() {
    let found: BTreeSet<String> = std::fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter_map(|f| f.strip_suffix(".js").map(str::to_owned))
        .collect();
    assert_eq!(found, SAMPLES.map(String::from).into_iter().collect());
    for name in SAMPLES {
        let (_, manifest) = load(name);
        // ファイル名と ID をそろえる。ID が同じだと、追加時に前のプラグインを上書きする。
        assert_eq!(manifest.id, name);
        assert!(!manifest.description.is_empty(), "{name}: 説明が無い");
    }
}

#[tokio::test]
async fn copy_markdown() {
    let s = Sample::new("copy-markdown");
    let out = s.run("copy", note(json!({}))).await;
    assert_eq!(
        out.clipboard.as_deref(),
        Some("[@bob@remote.example のノート](https://misskey.example/notes/n1)\n\n> 一行目\n> 二行目")
    );

    let out = s
        .run("copy", note(json!({ "cw": "ネタバレ", "text": "本文" })))
        .await;
    assert_eq!(
        out.clipboard.as_deref(),
        Some("[@bob@remote.example のノート](https://misskey.example/notes/n1)\n\nCW: ネタバレ\n\n> 本文")
    );

    // 本文が無いノート(画像だけなど)
    let out = s.run("copy", note(json!({ "text": null }))).await;
    assert_eq!(
        out.clipboard.as_deref(),
        Some("[@bob@remote.example のノート](https://misskey.example/notes/n1)")
    );
}

#[tokio::test]
async fn compose_tools() {
    let s = Sample::new("compose-tools");
    let out = s.run("quote", compose("a\nb", "")).await;
    assert_eq!(out.compose, replaced("> a\n> b", None));

    let out = s.run("cw", compose("見出し\n本文1\n本文2", "")).await;
    assert_eq!(out.compose, replaced("本文1\n本文2", Some("見出し")));

    let out = s.run("halfwidth", compose("ＡＢｃ１２　あ！", "")).await;
    assert_eq!(out.compose, replaced("ABc12　あ！", None));

    // 何もできないときは、本文を書き換えずに理由を出す。
    for (action, input) in [
        ("quote", compose("", "")),
        ("halfwidth", compose("abc あ！", "")),
        ("cw", compose("一行だけ", "")),
        ("cw", compose("\n本文", "")),
        ("cw", compose("　 \n本文", "")),
        ("cw", compose("見出し\n本文", "すでにある")),
    ] {
        let out = s.run(action, input.clone()).await;
        assert_eq!(out.compose, None, "{action} {input}");
        assert!(out.message.is_some(), "{action} {input}");
    }
}

#[tokio::test]
async fn user_stats() {
    let s = Sample::with_replies(
        "user-stats",
        [(
            "users/show",
            Ok(json!({ "notesCount": 12, "followingCount": 3, "followersCount": 4 })),
        )],
    );
    let user = dto::user_input(
        json!({ "id": "u2", "username": "bob", "host": null, "name": null }),
        "misskey.example",
    )
    .unwrap();
    let out = s.run("show", json!({ "user": user })).await;
    assert_eq!(
        out.message.as_deref(),
        Some("@bob: ノート 12 / フォロー中 3 / フォロワー 4")
    );
    assert_eq!(
        s.calls(),
        [("users/show".into(), json!({ "userId": "u2" }))]
    );

    // 本家は、見えない人数を 0 で返す。公開でない設定で 0 なら「非公開」と出す。
    // 公開でなくても数が返るとき(フォローしている相手など)は、その数を出す。
    let s = Sample::with_replies(
        "user-stats",
        [(
            "users/show",
            Ok(json!({
                "notesCount": 12,
                "followingCount": 0, "followingVisibility": "private",
                "followersCount": 4, "followersVisibility": "followers",
            })),
        )],
    );
    let out = s.run("show", json!({ "user": user })).await;
    assert_eq!(
        out.message.as_deref(),
        Some("@bob: ノート 12 / フォロー中 非公開 / フォロワー 4")
    );

    // 公開の 0 は 0。返らない項目は「不明」(`null` や `undefined` と表示しない)。
    let s = Sample::with_replies(
        "user-stats",
        [(
            "users/show",
            Ok(json!({ "followersCount": 0, "followersVisibility": "public" })),
        )],
    );
    let out = s.run("show", json!({ "user": user })).await;
    assert_eq!(
        out.message.as_deref(),
        Some("@bob: ノート 不明 / フォロー中 不明 / フォロワー 0")
    );
}

const LONG_ERROR: &str = concat!(
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
    "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀",
);

#[tokio::test]
async fn quick_reaction() {
    let s = Sample::new("quick-reaction");
    let out = s.run("react", note(json!({}))).await;
    assert_eq!(out.message.as_deref(), Some("👍 を付けました"));
    assert_eq!(
        s.calls(),
        [(
            "notes/reactions/create".into(),
            json!({ "noteId": "n1", "reaction": "👍" })
        )]
    );

    let s = Sample::with_replies(
        "quick-reaction",
        [("notes/reactions/create", Err("ALREADY_REACTED"))],
    );
    let out = s.run("react", note(json!({}))).await;
    assert_eq!(
        out.message.as_deref(),
        Some("リアクションできませんでした: ALREADY_REACTED")
    );

    // 長いエラー文は切り詰める(通知の上限を超えると、操作ごと失敗する)。
    let s = Sample::with_replies(
        "quick-reaction",
        [("notes/reactions/create", Err(LONG_ERROR))],
    );
    let message = s.run("react", note(json!({}))).await.message.unwrap();
    assert!(message.chars().count() < 250, "{message}");
}

#[tokio::test]
async fn read_later() {
    let s = Sample::new("read-later");
    let out = s.run("list", note(json!({}))).await;
    assert_eq!(out.clipboard, None);
    assert!(out.message.is_some());

    s.run("save", note(json!({}))).await;
    s.run(
        "save",
        note(json!({ "id": "n2", "cw": "ネタバレ", "text": "隠す本文" })),
    )
    .await;
    // 同じノートは 1 件のまま、先頭へ移る。
    let out = s.run("save", note(json!({}))).await;
    assert_eq!(out.message.as_deref(), Some("保存しました(2 件)"));

    let out = s.run("list", note(json!({}))).await;
    assert_eq!(
        out.clipboard.as_deref(),
        Some(
            "- [@bob@remote.example](https://misskey.example/notes/n1) 一行目 二行目\n\
             - [@bob@remote.example](https://misskey.example/notes/n2) ネタバレ"
        )
    );

    // 長い CW と長い本文の 2 件を保存し、その 2 件を繰り返して上限の 50 件がある状態を作る。
    // (保存を 50 回実行すると、テストが重くなる。)
    let long = "😀".repeat(3000);
    for (id, cw) in [("long-cw", json!(long)), ("long-text", Value::Null)] {
        s.run("save", note(json!({ "id": id, "cw": cw, "text": long })))
            .await;
    }
    let mut items = s.stored_items();
    let longest = [items[0].clone(), items[1].clone()];
    items = (0..50)
        .map(|i| {
            let mut item = longest[i % 2].clone();
            item["url"] = json!(format!("https://misskey.example/notes/x{i}"));
            item
        })
        .collect();
    s.host
        .storage
        .lock()
        .unwrap()
        .insert("items".into(), Value::from(items).to_string());

    // 50 件を超えた分は、古いもの(末尾)から消える。
    let out = s.run("save", note(json!({ "id": "newest" }))).await;
    assert_eq!(out.message.as_deref(), Some("保存しました(50 件)"));
    let items = s.stored_items();
    assert_eq!(items[0]["url"], "https://misskey.example/notes/newest");
    assert_eq!(items[49]["url"], "https://misskey.example/notes/x48");
    // 長い本文や CW で 50 件あっても、保存領域の上限に収まる。
    let stored = Value::from(items).to_string().len();
    assert!(stored <= 64 * 1024, "{stored} bytes");

    let out = s.run("list", note(json!({}))).await;
    assert_eq!(out.clipboard.unwrap().lines().count(), 50);
}

#[tokio::test]
async fn web_search() {
    let s = Sample::new("web-search");
    let out = s
        .run("search", note(json!({ "text": "rust wasm\n二行目" })))
        .await;
    assert_eq!(
        out.open_url.as_deref(),
        Some("https://duckduckgo.com/?q=rust%20wasm%20%E4%BA%8C%E8%A1%8C%E7%9B%AE")
    );

    // 長い本文は 100 文字まで。サロゲートペアの途中で切らない。
    let out = s
        .run("search", note(json!({ "text": "😀".repeat(150) })))
        .await;
    assert_eq!(
        out.open_url,
        Some(format!(
            "https://duckduckgo.com/?q={}",
            "%F0%9F%98%80".repeat(100)
        ))
    );

    // 公開ではないノート、連合しないノート、本文の無いノートは送らない。
    for overrides in [
        json!({ "visibility": "home" }),
        json!({ "visibility": "followers" }),
        json!({ "visibility": "specified" }),
        json!({ "localOnly": true }),
        json!({ "text": null }),
        json!({ "text": " \n　 " }),
    ] {
        let out = s.run("search", note(overrides.clone())).await;
        assert_eq!(out.open_url, None, "{overrides}");
        assert!(out.message.is_some(), "{overrides}");
    }
}
