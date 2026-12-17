//! テスト用の `Host`。

use super::engine::{Host, HostFuture};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct FakeHost {
    /// 完了した `api` の呼び出し(endpoint と params)。
    pub calls: Arc<Mutex<Vec<(String, String)>>>,
    pub storage: Mutex<HashMap<String, String>>,
    pub limit_hit: AtomicBool,
}

impl Host for FakeHost {
    fn api(&self, endpoint: String, params: String) -> HostFuture {
        let calls = self.calls.clone();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            if endpoint == "hang" {
                std::future::pending::<()>().await;
            }
            if endpoint == "panic" {
                panic!("host panic");
            }
            calls.lock().unwrap().push((endpoint.clone(), params));
            match endpoint.as_str() {
                "deny" => r#"{"err":"not allowed"}"#.into(),
                _ => r#"{"ok":{"n":1}}"#.into(),
            }
        })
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

    fn call_limit_hit(&self) -> bool {
        self.limit_hit.load(Ordering::SeqCst)
    }
}
