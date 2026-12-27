//! スクリプトの API 呼び出しと保存領域(Issue #559)。権限と回数はここで確かめる。
//! トークンは `MisskeyClient` の中にあり、スクリプトには渡らない。

use super::endpoints::{self, Access, Endpoint};
use super::engine::{Cancel, Host, HostFuture};
use super::store::PluginFiles;
use crate::api::MisskeyClient;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_CALLS: u32 = 10;
const MAX_WRITES: u32 = 3;

pub struct PluginHost {
    client: MisskeyClient,
    /// 通信はアプリのランタイムで行う(プラグインのスレッドのランタイムは、実行中しか進まない)。
    io: tokio::runtime::Handle,
    files: Arc<PluginFiles>,
    plugin_id: String,
    /// ヘッダーにあって、利用者が承認した API。
    allowed: HashSet<String>,
    cancel: Cancel,
    /// (全体, 書き込み)
    calls: Mutex<(u32, u32)>,
    limit_hit: AtomicBool,
}

impl PluginHost {
    pub fn new(
        client: MisskeyClient,
        io: tokio::runtime::Handle,
        files: Arc<PluginFiles>,
        plugin_id: String,
        allowed: HashSet<String>,
        cancel: Cancel,
    ) -> Self {
        Self {
            client,
            io,
            files,
            plugin_id,
            allowed,
            cancel,
            calls: Mutex::new((0, 0)),
            limit_hit: AtomicBool::new(false),
        }
    }

    fn prepare(&self, name: &str, params: &str) -> Result<(Endpoint, Value), String> {
        if self.cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let endpoint = endpoints::lookup(name)
            .filter(|e| self.allowed.contains(e.name))
            .ok_or_else(|| format!("API is not declared: {name}"))?;
        let mut body: Value = serde_json::from_str(params).map_err(|e| e.to_string())?;
        let map = body
            .as_object_mut()
            .ok_or("params must be an object".to_string())?;
        map.remove("i");
        if endpoint.name == "notes/create" && !map.get("visibility").is_some_and(Value::is_string) {
            return Err("notes/create needs visibility".into());
        }
        refuse_server_side_fetch(endpoint.name, map)?;
        let write = endpoint.access == Access::Write;
        let mut calls = self.calls.lock().unwrap();
        if calls.0 >= MAX_CALLS || (write && calls.1 >= MAX_WRITES) {
            self.limit_hit.store(true, Ordering::SeqCst);
            return Err("API call limit exceeded".into());
        }
        calls.0 += 1;
        calls.1 += u32::from(write);
        Ok((endpoint, body))
    }
}

/// サーバーが、引数で決まる相手へ自分で問い合わせる指定を断る(Issue #559)。
/// 読んだ内容を引数に入れると、相手のホスト名や URL を通して外へ出せてしまう。
/// 形式の検査では足りない(ホスト名のラベルでも運べる)ので、指定そのものを禁じる。
/// 許可の表を更新するときは、他にも無いか本家の実装で確かめ直す(`scripts/gen-plugin-endpoints.py`)。
fn refuse_server_side_fetch(
    endpoint: &str,
    params: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    let refused = match endpoint {
        // `host` を付けると、DB に無いユーザーを webfinger で取りに行く
        "users/show" => params
            .get("host")
            .is_some_and(|v| !v.is_null())
            .then_some("host"),
        // `alsoKnownAs` は webfinger で、`fields` の `https://` の値はリンクの検証で取りに行く
        "i/update" => ["alsoKnownAs", "fields"]
            .into_iter()
            .find(|k| params.contains_key(*k)),
        _ => None,
    };
    match refused {
        Some(k) => Err(format!("{endpoint}: {k} is not allowed")),
        None => Ok(()),
    }
}

fn envelope(result: Result<Value, String>) -> String {
    match result {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": e }),
    }
    .to_string()
}

impl Host for PluginHost {
    fn api(&self, endpoint: String, params: String) -> HostFuture {
        let prepared = self.prepare(&endpoint, &params);
        let client = self.client.clone();
        let io = self.io.clone();
        Box::pin(async move {
            let result = match prepared {
                Ok((endpoint, body)) => io
                    .spawn(async move {
                        client
                            .post_limited(endpoint.name, &body, MAX_RESPONSE_BYTES)
                            .await
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.map_err(|e| e.to_string())),
                Err(e) => Err(e),
            };
            envelope(result)
        })
    }

    fn storage_get(&self, key: String) -> String {
        envelope(self.files.storage_get(&self.plugin_id, &key))
    }

    fn storage_set(&self, key: String, value: String) -> String {
        let result = serde_json::from_str(&value)
            .map_err(|e| e.to_string())
            .and_then(|v| {
                self.files
                    .storage_set(&self.plugin_id, &key, v, &self.cancel)
            });
        envelope(result.map(|()| Value::Null))
    }

    fn call_limit_hit(&self) -> bool {
        self.limit_hit.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn host(uri: String, allowed: &[&str], cancel: Cancel) -> PluginHost {
        let files = Arc::new(PluginFiles::new(
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4())),
        ));
        PluginHost::new(
            MisskeyClient::new_with_api_base(reqwest::Client::new(), uri, Some("secret".into())),
            tokio::runtime::Handle::current(),
            files,
            "p".into(),
            allowed.iter().map(|s| s.to_string()).collect(),
            cancel,
        )
    }

    async fn call(h: &PluginHost, endpoint: &str, params: Value) -> Value {
        serde_json::from_str(&h.api(endpoint.into(), params.to_string()).await).unwrap()
    }

    async fn server() -> MockServer {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "done": true })))
            .mount(&mock)
            .await;
        mock
    }

    #[tokio::test]
    async fn relays_with_the_account_token_and_ignores_a_script_token() {
        let mock = server().await;
        let h = host(mock.uri(), &["notes/show"], Cancel::default());
        let r = call(&h, "notes/show", json!({ "noteId": "n", "i": "other" })).await;
        assert_eq!(r, json!({ "ok": { "done": true } }));
        let sent: Value =
            serde_json::from_slice(&mock.received_requests().await.unwrap()[0].body).unwrap();
        assert_eq!(sent, json!({ "noteId": "n", "i": "secret" }));
    }

    #[tokio::test]
    async fn refuses_what_was_not_declared_or_is_not_an_exact_name() {
        let mock = server().await;
        let h = host(
            mock.uri(),
            &["notes/show", "i/webhooks/create"],
            Cancel::default(),
        );
        for name in [
            "notes/delete",
            "/notes/show",
            "notes/../notes/show",
            "i/webhooks/create",
        ] {
            assert!(
                call(&h, name, json!({})).await.get("err").is_some(),
                "{name}"
            );
        }
        assert!(call(&h, "notes/show", json!([1]))
            .await
            .get("err")
            .is_some());
        assert!(mock.received_requests().await.unwrap().is_empty());
    }

    /// サーバーが引数のホストやURLへ自分で取りに行く指定は、内容の持ち出しに使える(Issue #559)。
    #[tokio::test]
    async fn refuses_params_that_make_the_server_fetch_from_a_chosen_host() {
        let mock = server().await;
        let h = host(mock.uri(), &["users/show", "i/update"], Cancel::default());
        for (name, params) in [
            (
                "users/show",
                json!({ "username": "secret-data", "host": "attacker.example" }),
            ),
            ("users/show", json!({ "username": "a", "host": "" })),
            (
                "i/update",
                json!({ "alsoKnownAs": ["secret@attacker.example"] }),
            ),
            ("i/update", json!({ "alsoKnownAs": [] })),
            (
                "i/update",
                json!({ "fields": [{ "name": "a", "value": "https://attacker.example/x" }] }),
            ),
            ("i/update", json!({ "fields": [] })),
        ] {
            assert!(
                call(&h, name, params.clone()).await.get("err").is_some(),
                "{name} {params}"
            );
        }
        assert!(mock.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn allows_the_local_forms_of_those_apis() {
        let mock = server().await;
        let h = host(mock.uri(), &["users/show", "i/update"], Cancel::default());
        for (name, params) in [
            ("users/show", json!({ "username": "alice" })),
            ("users/show", json!({ "username": "alice", "host": null })),
            ("users/show", json!({ "userId": "u1" })),
            (
                "i/update",
                json!({ "name": "new name", "description": "d" }),
            ),
        ] {
            assert!(
                call(&h, name, params.clone()).await.get("ok").is_some(),
                "{name} {params}"
            );
        }
    }

    #[tokio::test]
    async fn a_refused_call_does_not_use_up_the_call_count() {
        let mock = server().await;
        let h = host(mock.uri(), &["users/show", "notes/show"], Cancel::default());
        for _ in 0..(MAX_CALLS + 5) {
            assert!(call(
                &h,
                "users/show",
                json!({ "username": "a", "host": "x.example" })
            )
            .await
            .get("err")
            .is_some());
        }
        assert!(call(&h, "notes/show", json!({ "noteId": "n" }))
            .await
            .get("ok")
            .is_some());
        assert!(!h.call_limit_hit());
    }

    #[tokio::test]
    async fn posting_requires_a_visibility() {
        let mock = server().await;
        let h = host(mock.uri(), &["notes/create"], Cancel::default());
        assert!(call(&h, "notes/create", json!({ "text": "x" }))
            .await
            .get("err")
            .is_some());
        assert!(mock.received_requests().await.unwrap().is_empty());
        let ok = call(
            &h,
            "notes/create",
            json!({ "text": "x", "visibility": "home" }),
        )
        .await;
        assert!(ok.get("ok").is_some());
    }

    #[tokio::test]
    async fn counts_calls_and_writes() {
        let mock = server().await;
        let h = host(
            mock.uri(),
            &["notes/show", "clips/add-note"],
            Cancel::default(),
        );
        for _ in 0..3 {
            assert!(call(&h, "clips/add-note", json!({}))
                .await
                .get("ok")
                .is_some());
        }
        assert!(!h.call_limit_hit());
        assert!(call(&h, "clips/add-note", json!({}))
            .await
            .get("err")
            .is_some());
        assert!(h.call_limit_hit());

        let h = host(mock.uri(), &["notes/show"], Cancel::default());
        for _ in 0..10 {
            assert!(call(&h, "notes/show", json!({})).await.get("ok").is_some());
        }
        assert!(call(&h, "notes/show", json!({})).await.get("err").is_some());
        assert!(h.call_limit_hit());
        assert_eq!(mock.received_requests().await.unwrap().len(), 13);
    }

    #[tokio::test]
    async fn api_failures_come_back_as_errors_without_the_token() {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/show"))
            .respond_with(
                ResponseTemplate::new(400).set_body_json(
                    json!({ "error": { "code": "NO_SUCH_NOTE", "message": "nope" } }),
                ),
            )
            .mount(&mock)
            .await;
        let h = host(mock.uri(), &["notes/show"], Cancel::default());
        let r = call(&h, "notes/show", json!({})).await.to_string();
        assert!(r.contains("NO_SUCH_NOTE"), "{r}");
        assert!(!r.contains("secret"), "{r}");
    }

    #[tokio::test]
    async fn a_cancelled_run_sends_nothing() {
        let mock = server().await;
        let cancel = Cancel::default();
        let h = host(mock.uri(), &["notes/show"], cancel.clone());
        cancel.cancel();
        assert!(call(&h, "notes/show", json!({})).await.get("err").is_some());
        assert!(h.storage_set("k".into(), "1".into()).contains("err"));
        assert!(mock.received_requests().await.unwrap().is_empty());
    }
}
