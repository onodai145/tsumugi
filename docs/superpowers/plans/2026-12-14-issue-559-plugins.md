# プラグイン機能(実験的)実装計画 (Issue #559)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 利用者が書いた `.js` 1 ファイルで、ノート・ユーザー・投稿欄に操作を足せるようにする(初期値オフの実験的機能)。

**Architecture:** 専用スレッド上の QuickJS でスクリプトを 1 件ずつ実行し、Misskey の API は Rust 側が権限を確かめて中継する。権限・上限・全体スイッチはすべて Rust 側で強制し、追加の承認は Rust 側の OS ダイアログで取る。画面はヘッダーから作った一覧を表示し、結果の `message` と `compose` だけを適用する。

**Tech Stack:** Rust、`rquickjs =0.15.0`(QuickJS-NG)、tokio、reqwest、Tauri v2 / tauri-specta、Svelte 5、CodeMirror 6、Vitest

**Spec:** `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`(実行する人は、spec とこの計画の両方を読む)

## Global Constraints

- 作業場所は worktree `.worktrees/spike-plugin-engine`(ディレクトリ名は検証時のまま)、ブランチは `feat/issue-559-plugins`。コマンドはこの中で実行し、元のリポジトリには `cd` しない。
- 全体スイッチの初期値はオフ。スイッチと権限は Rust 側で確かめる。画面の表示だけに頼らない。
- 依存: `rquickjs = "=0.15.0"`、feature は `futures`、Android だけ `bindgen` を足す。`parallel` / `rust-alloc` / `allocator` は有効にしない。
- 上限: ソース 256 KiB、メモリ 32 MiB、スタック 256 KiB、スクリプトの実行 5 秒(ホスト呼び出しの待ちは含めない)、呼び出し全体 60 秒、`tsumugi.api` は 10 回(うち書き込み 3 回)、API の応答 1 MiB、`storage` はプラグインごとに 64 KiB、`message` 500 文字、`clipboard` / `compose` 64 KiB、`openUrl` 2048 文字、`api` は 64 個、`actions` は 16 個、実行待ちは 4 件。
- `apiVersion` は `1` だけ。`id` は `^[a-z0-9][a-z0-9-]{0,63}$`。
- プラグインから来た文字列は、テキストとして描画する(`{@html}` は使わない)。
- トークンはスクリプトにも画面にも渡さない。コマンドは画面からファイルのパスを受け取らない。
- 画面の文言は `frontend/messages/ja.json`、Rust が自分で表示する文言は `src-tauri/src/native_text.rs`(`i18n_guard.rs` の許可リストにも足す)。Rust はそれ以外の日本語の直書きをしない(コメント・`#[cfg(test)]`・ログは対象外)。
- 見た目は `docs/design/style-guide.md` に従い、独自の値を作らない。
- 重いビルドは `CARGO_BUILD_JOBS=4` を付け、`systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G` の下で動かす。始める前に `free -h` で free とスワップも見る。ビルド出力を `/tmp` に置かない。
- コミット前に `cd src-tauri && cargo +stable fmt --all`。コミットメッセージは件名 1 行(`type(scope): 件名 (#559)`)と `Co-Authored-By` の行だけ。コミットが失敗・タイムアウトしたら、再試行せず報告して止まる。`--no-verify` は使わない。
- push はしない(利用者の指示があるまで)。
- 中間のタスクでは、まだ使われないコードの警告を `plugin/mod.rs` の `#![allow(dead_code)]` で抑える。Task 9 で外す。

## Review Focus

spec から導かれるのに、素直に書くとテストから漏れやすく、使う人が踏みやすいもの(可能性の高い順)。それぞれ担当タスクにテストを入れてある。

1. 投稿欄の操作の実行中(最長 60 秒)に、利用者が本文を書き足す・投稿する・アカウントを切り替える → 結果で上書きせず、適用しなかったことを知らせる(Task 14)
2. スクリプトが `await` を忘れて `tsumugi.api` を呼ぶ → 呼び出しは黙って消えず、実行される(Task 1)
3. 実行中のプラグインを削除・無効化する → 以後の API 呼び出しは出ず、消した `storage` のファイルが復活しない(Task 6)
4. tsumugi の更新で呼べなくなった API を持つ追加済みプラグインがある → 一覧は壊れず理由を出し、編集と削除ができる(Task 9)
5. ヘッダーの `name` に改行や双方向制御文字を入れて承認ダイアログの表示を偽る → 追加を拒否する(Task 4)

## spec に無く、この計画で決めたこと

レビューで見てほしい点。

| 項目 | 決めたこと | 理由 |
|---|---|---|
| 操作に渡す `note` / `user` | 画面からは ID だけを受け取り、Rust が `notes/show` / `users/show` で引き直す | API の応答と形が必ず一致し、画面が内容を差し替えられない。通信が 1 回増える |
| `clipboard` / `openUrl` の適用 | どちらも Rust 側。URL の確認も Rust 側の OS ダイアログ | 確認を画面に任せない |
| URL の表示 | 解析し直した形(ホストは punycode、非 ASCII はパーセント表記)で出し、それを開く | 似た文字のホスト名を見分けられる |
| ヘッダーの文字列 | `name` / `author` / `label` は 64 文字、`version` は 32 文字、`description` は 500 文字まで。制御文字と双方向制御文字は拒否 | 承認ダイアログの偽装を防ぐ |
| 目立たせる API | spec の一覧に `users/report-abuse`(通報)を足す | 利用者の名前で通報できる |
| `compose` の戻り値 | `{ text?, cw? }`。省略は変更なし、`cw: ""` は CW を外す | |
| 実行時間の数え方 | QuickJS を進めている時間の合計 | 待ちが自然に除かれる |
| `null` の例外 | メモリ超過として扱う | 少しずつ確保して上限に達すると `null` が投げられる(実測)。`throw null` と区別できない |
| モジュール | spec の `runtime.rs` を、実行(`engine.rs`)とスレッド(`runtime.rs`)に分ける | 単独でテストできる |

## ファイル構成

| ファイル | 役割 |
|---|---|
| `src-tauri/src/plugin/engine.rs` | QuickJS で 1 回分を実行する。`Host` トレイト、上限、中断 |
| `src-tauri/src/plugin/endpoints.rs` / `endpoints.json` | 呼べる API の表(生成物) |
| `src-tauri/src/plugin/manifest.rs` | ヘッダーの解析と検証 |
| `src-tauri/src/plugin/settings.rs` | `SettingsData.plugins` の型 |
| `src-tauri/src/plugin/store.rs` | コードと `storage` のファイル |
| `src-tauri/src/plugin/host.rs` | API の中継、権限、回数 |
| `src-tauri/src/plugin/dto.rs` | スクリプトに渡すノート・ユーザーの形 |
| `src-tauri/src/plugin/runtime.rs` | 専用スレッド、待ち行列、中断の登録 |
| `src-tauri/src/plugin/output.rs` | 戻り値の検証 |
| `src-tauri/src/plugin/approval.rs` | 承認が要るかの判定とダイアログの文 |
| `src-tauri/src/plugin/install.rs` | 追加・編集・削除の手順 |
| `src-tauri/src/plugin/testutil.rs` | テスト用の `Host` |
| `src-tauri/src/commands/plugin.rs` | Tauri コマンド |
| `scripts/gen-plugin-endpoints.py` | 表の生成 |
| `frontend/src/lib/plugins.svelte.ts` | 画面側の状態と実行 |
| `frontend/src/ui/PluginNotice.svelte` | 結果とエラーの通知 |
| `frontend/src/ui/settings/PluginSection.svelte` / `PluginEditor.svelte` / `JsEditor.svelte` | 設定欄とエディター |

---

### Task 1: 実行エンジン(QuickJS で 1 回分を実行する)

**Files:**
- Modify: `src-tauri/Cargo.toml`(`[dependencies]` と `[target.'cfg(target_os = "android")'.dependencies]`)
- Modify: `src-tauri/src/lib.rs`(`mod` の並びに `mod plugin;`)
- Create: `src-tauri/src/plugin/mod.rs`, `src-tauri/src/plugin/engine.rs`, `src-tauri/src/plugin/testutil.rs`
- Test: `src-tauri/src/plugin/engine.rs` の `mod tests`

**Interfaces:**
- Produces:
  - `engine::Host: Send + Sync + 'static` — `fn api(&self, endpoint: String, params: String) -> HostFuture`、`fn storage_get(&self, key: String) -> String`、`fn storage_set(&self, key: String, value: String) -> String`、`fn call_limit_hit(&self) -> bool`(既定 `false`)。引数と戻り値は JSON の文字列。戻り値は `{"ok":値}` か `{"err":"理由"}`
  - `engine::HostFuture = Pin<Box<dyn Future<Output = String> + Send>>`
  - `engine::Limits { memory: usize, stack: usize, script: Duration, total: Duration }`(`Default` は本番の値)
  - `engine::Cancel`(`Clone + Default`、`cancel()` / `is_cancelled()` / `async cancelled()`)
  - `engine::RunError { Script(String), ScriptTimeout, TotalTimeout, Memory, ApiLimit, Cancelled, Busy, Panicked }`
  - `engine::execute(code: String, action_id: String, input: String, host: Arc<dyn Host>, limits: Limits, cancel: Cancel) -> Result<String, RunError>`(戻り値は操作の結果の JSON。future は `!Send`)
  - `testutil::FakeHost`(テスト専用)

このコードは、使い捨てのクレートで `rquickjs` 0.15.0 に対して動作を確かめてある(Linux)。`async_with!` マクロは非推奨なので使わない。

- [ ] **Step 1: 準備(worktree でのビルドに要るもの)**

`frontend/dist` が無いと `tauri::generate_context!` がコンパイルできない。

```bash
cd frontend && pnpm install && pnpm build && cd ..
free -h
```

初回の `cargo test` は 15〜30 分かかる(llama.cpp を含む)。以降の `cargo` は、次の形で実行する。

```bash
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib plugin::
```

- [ ] **Step 2: 依存を足す**

`src-tauri/Cargo.toml` の `[dependencies]`:

```toml
# プラグイン(Issue #559)の実行エンジン。`parallel` / `rust-alloc` / `allocator` は有効にしない
# (`rust-alloc` / `allocator` を有効にすると、メモリ上限が黙って効かなくなる)。
rquickjs = { version = "=0.15.0", features = ["futures"] }
```

`[target.'cfg(target_os = "android")'.dependencies]`:

```toml
# Android には rquickjs の生成済みバインディングが無いので、ビルド時に作る(libclang と NDK の sysroot が要る)。
rquickjs = { version = "=0.15.0", features = ["futures", "bindgen"] }
```

- [ ] **Step 3: モジュールとテスト用の `Host` を作る**

`src-tauri/src/plugin/mod.rs`:

```rust
//! プラグイン(Issue #559、実験的)。設計は `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`。
// まだ使っていないコードがある間の抑止。コマンドをつないだら外す。
#![allow(dead_code)]

pub mod engine;

#[cfg(test)]
pub mod testutil;
```

`src-tauri/src/lib.rs` の `mod os_ca;` の次に `mod plugin;` を足す。

`src-tauri/src/plugin/testutil.rs`:

```rust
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
```

- [ ] **Step 4: 失敗するテストを書く**

`src-tauri/src/plugin/engine.rs` を、テストだけを持つ形で作る。

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::testutil::FakeHost;

    fn action(body: &str) -> String {
        format!("tsumugi.action('a', async (input) => {{ {body} }});")
    }

    async fn run_code(code: String, limits: Limits) -> (Result<String, RunError>, Arc<FakeHost>) {
        let host = Arc::new(FakeHost::default());
        let r = execute(
            code,
            "a".into(),
            r#"{"x":2}"#.into(),
            host.clone(),
            limits,
            Cancel::default(),
        )
        .await;
        (r, host)
    }

    async fn run(body: &str) -> Result<String, RunError> {
        run_code(action(body), Limits::default()).await.0
    }

    /// 時間の上限を短くした設定。上限に達することを確かめるテストだけで使う。
    fn short() -> Limits {
        Limits {
            script: Duration::from_millis(100),
            total: Duration::from_millis(1000),
            ..Limits::default()
        }
    }

    async fn run_short(body: &str) -> Result<String, RunError> {
        run_code(action(body), short()).await.0
    }

    #[tokio::test]
    async fn returns_the_result_as_json() {
        assert_eq!(
            run("return { message: 'hi ' + input.x }").await.unwrap(),
            r#"{"message":"hi 2"}"#
        );
        assert_eq!(run("").await.unwrap(), "{}");
    }

    #[tokio::test]
    async fn script_sees_no_host_globals_but_tsumugi() {
        let r = run("return { message: ['__api','__get','__set','require','fetch','process','XMLHttpRequest','setTimeout','std','os'].filter(n => typeof globalThis[n] !== 'undefined').join(',') }").await;
        assert_eq!(r.unwrap(), r#"{"message":""}"#);
    }

    #[tokio::test]
    async fn script_errors_are_one_line() {
        assert_eq!(
            run("throw new Error('boom')").await,
            Err(RunError::Script("Error: boom".into()))
        );
        assert_eq!(run("throw 'nope'").await, Err(RunError::Script("nope".into())));
        let (r, _) = run_code("tsumugi.action('a', (".into(), Limits::default()).await;
        assert!(matches!(r, Err(RunError::Script(m)) if !m.contains('\n')));
        let (r, _) = run_code("throw new Error('top')".into(), Limits::default()).await;
        assert_eq!(r, Err(RunError::Script("Error: top".into())));
        let (r, _) = run_code(
            "tsumugi.action('other', async () => ({}));".into(),
            Limits::default(),
        )
        .await;
        assert_eq!(
            r,
            Err(RunError::Script("Error: action not registered: a".into()))
        );
    }

    #[tokio::test]
    async fn api_and_storage_reach_the_host() {
        assert_eq!(
            run("const r = await tsumugi.api('x', { a: 1 }); return { message: String(r.n) }")
                .await
                .unwrap(),
            r#"{"message":"1"}"#
        );
        assert_eq!(
            run("try { await tsumugi.api('deny') } catch (e) { return { message: e.message } }")
                .await
                .unwrap(),
            r#"{"message":"not allowed"}"#
        );
        assert_eq!(
            run("await tsumugi.storage.set('k', 3); return { message: String(await tsumugi.storage.get('k')) }")
                .await
                .unwrap(),
            r#"{"message":"3"}"#
        );
    }

    /// `await` を忘れた呼び出しも、黙って消えない。
    #[tokio::test]
    async fn calls_without_await_still_run() {
        let (r, host) = run_code(
            action("tsumugi.api('x', { a: 1 }); return {}"),
            Limits::default(),
        )
        .await;
        r.unwrap();
        assert_eq!(host.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn endless_scripts_are_interrupted() {
        for body in [
            "while (true) {}",
            "while (true) { try { while (true) {} } catch (e) {} }",
            "await tsumugi.api('x'); while (true) {}",
            "tsumugi.api('x').then(() => { while (true) {} }); return {}",
            "await new Promise(() => { const f = () => Promise.resolve().then(f); f(); })",
            "const f = () => Promise.resolve().then(f); f(); return {}",
            "return /^(a+)+b$/.test('a'.repeat(40))",
        ] {
            assert_eq!(run_short(body).await, Err(RunError::ScriptTimeout), "{body}");
        }
        let (r, _) = run_code("while (true) {}".into(), short()).await;
        assert_eq!(r, Err(RunError::ScriptTimeout));
    }

    /// ホスト呼び出しの待ちは、スクリプトの実行時間に数えない。
    #[tokio::test]
    async fn waiting_for_the_host_is_not_script_time() {
        let limits = Limits {
            script: Duration::from_millis(100),
            ..Limits::default()
        };
        let (r, host) = run_code(
            action("for (let i = 0; i < 8; i++) await tsumugi.api('x'); return {}"),
            limits,
        )
        .await;
        r.unwrap();
        assert_eq!(host.calls.lock().unwrap().len(), 8);
    }

    #[tokio::test]
    async fn waiting_forever_hits_the_total_limit() {
        for body in [
            "await new Promise(() => {})",
            "await tsumugi.api('hang')",
        ] {
            assert_eq!(run_short(body).await, Err(RunError::TotalTimeout), "{body}");
        }
    }

    /// `rquickjs` の feature の組み合わせ次第でメモリ上限は黙って効かなくなるので、ここで見張る。
    #[tokio::test]
    async fn memory_limit_is_enforced() {
        for body in [
            "return { message: 'x'.repeat(100 * 1024 * 1024) }",
            "const a = []; while (true) a.push('x'.repeat(1024) + a.length)",
            "let a = null; while (true) a = { a, v: [1,2,3] }",
        ] {
            assert_eq!(run(body).await, Err(RunError::Memory), "{body}");
        }
    }

    #[tokio::test]
    async fn deep_recursion_is_a_script_error() {
        let r = run("function f(n) { return 1 + f(n + 1) } return f(0)").await;
        assert!(matches!(r, Err(RunError::Script(m)) if m.contains("stack")));
    }

    #[tokio::test]
    async fn call_limit_of_the_host_stops_the_run() {
        let host = Arc::new(FakeHost::default());
        host.limit_hit
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let r = execute(
            action("return {}"),
            "a".into(),
            "{}".into(),
            host,
            Limits::default(),
            Cancel::default(),
        )
        .await;
        assert_eq!(r, Err(RunError::ApiLimit));
    }

    #[tokio::test]
    async fn cancel_stops_both_waiting_and_running_scripts() {
        for body in ["await tsumugi.api('hang')", "while (true) {}"] {
            let cancel = Cancel::default();
            let other = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                other.cancel();
            });
            let r = execute(
                action(body),
                "a".into(),
                "{}".into(),
                Arc::new(FakeHost::default()),
                Limits::default(),
                cancel,
            )
            .await;
            assert_eq!(r, Err(RunError::Cancelled), "{body}");
        }
    }

    #[tokio::test]
    async fn a_cancelled_run_does_not_start() {
        let cancel = Cancel::default();
        cancel.cancel();
        let host = Arc::new(FakeHost::default());
        let r = execute(
            action("await tsumugi.api('x')"),
            "a".into(),
            "{}".into(),
            host.clone(),
            Limits::default(),
            cancel,
        )
        .await;
        assert_eq!(r, Err(RunError::Cancelled));
        assert!(host.calls.lock().unwrap().is_empty());
    }
}
```

- [ ] **Step 5: テストが失敗する(コンパイルできない)ことを確かめる**

Run: `cargo test --lib plugin::engine`(Step 1 の形で)
Expected: FAIL(`execute` / `Limits` / `Cancel` が未定義)

- [ ] **Step 6: 実装する**

`engine.rs` のテストの上に置く。

```rust
//! QuickJS で 1 回分の操作を実行する(Issue #559)。権限は確かめない: すべて `Host` 側で確かめる。

use rquickjs::function::Async;
use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Function, Promise,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

pub type HostFuture = Pin<Box<dyn Future<Output = String> + Send>>;

/// スクリプトから呼べるホストの機能。引数と戻り値は JSON の文字列。
/// 戻り値は `{"ok": 値}` か `{"err": "理由"}`。
pub trait Host: Send + Sync + 'static {
    fn api(&self, endpoint: String, params: String) -> HostFuture;
    fn storage_get(&self, key: String) -> String;
    fn storage_set(&self, key: String, value: String) -> String;
    /// API の呼び出し回数の上限を超えたか。超えたら、実行全体を失敗にする。
    fn call_limit_hit(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory: usize,
    pub stack: usize,
    /// スクリプトの実行時間。ホスト呼び出しの待ちは含めない。
    pub script: Duration,
    /// 1 回の呼び出し全体。
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: 32 * 1024 * 1024,
            stack: 256 * 1024,
            script: Duration::from_secs(5),
            total: Duration::from_secs(60),
        }
    }
}

/// 実行中の呼び出しを外から中断する。
#[derive(Clone, Default)]
pub struct Cancel(Arc<(AtomicBool, Notify)>);

impl Cancel {
    pub fn cancel(&self) {
        self.0 .0.store(true, Ordering::SeqCst);
        self.0 .1.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0 .0.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        // 先に `notified()` を作る: 確認の直後の `cancel` を取りこぼさない。
        let notified = self.0 .1.notified();
        if !self.is_cancelled() {
            notified.await;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// 構文エラー、例外、未登録の操作。中身は例外のメッセージ(1 行)。
    Script(String),
    ScriptTimeout,
    TotalTimeout,
    Memory,
    ApiLimit,
    Cancelled,
    /// 実行待ちがいっぱい。
    Busy,
    /// 実行スレッドが異常終了した。
    Panicked,
}

#[derive(Default)]
struct MeterState {
    spent: Duration,
    since: Option<Instant>,
    stopped: Option<RunError>,
}

/// JS を実行している時間だけを数える。実行は future の `poll` の中でしか進まないので、
/// `poll` にかかった時間を足せば、ホスト呼び出しの待ちが自然に除かれる。
struct Meter {
    state: Mutex<MeterState>,
    limits: Limits,
    started: Instant,
    cancel: Cancel,
    host: Arc<dyn Host>,
}

impl Meter {
    /// QuickJS の割り込みハンドラ。一度 true を返したら、以後もずっと true(`try` で握りつぶせない)。
    fn should_stop(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.stopped.is_some() {
            return true;
        }
        let running = s.since.map(|t| t.elapsed()).unwrap_or_default();
        s.stopped = if self.cancel.is_cancelled() {
            Some(RunError::Cancelled)
        } else if self.host.call_limit_hit() {
            Some(RunError::ApiLimit)
        } else if self.started.elapsed() > self.limits.total {
            Some(RunError::TotalTimeout)
        } else if s.spent + running > self.limits.script {
            Some(RunError::ScriptTimeout)
        } else {
            None
        };
        s.stopped.is_some()
    }

    fn stopped(&self) -> Option<RunError> {
        self.state.lock().unwrap().stopped.clone()
    }
}

struct Metered<F> {
    inner: Pin<Box<F>>,
    meter: Arc<Meter>,
}

impl<F: Future> Future for Metered<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        self.meter.state.lock().unwrap().since = Some(Instant::now());
        let out = self.inner.as_mut().poll(cx);
        let mut s = self.meter.state.lock().unwrap();
        if let Some(t) = s.since.take() {
            s.spent += t.elapsed();
        }
        out
    }
}

/// 例外を 1 行の文にする。上限まで少しずつ確保すると、QuickJS はエラーオブジェクトを作れず
/// `null` を投げることがある(`throw null` と区別できないので、メモリ超過として扱う)。
fn err(e: CaughtError<'_>) -> String {
    if let CaughtError::Value(v) = &e {
        if v.is_null() {
            return OUT_OF_MEMORY.into();
        }
        if let Some(Ok(thrown)) = v.as_string().map(|s| s.to_string()) {
            return thrown;
        }
    }
    e.to_string().lines().next().unwrap_or_default().to_string()
}

const OUT_OF_MEMORY: &str = "out of memory";

/// スクリプトより先に評価する。ホスト関数を閉じ込めて `tsumugi` を作り、操作を実行する関数を返す。
const PRELUDE: &str = r#"
(() => {
  const api = globalThis.__api, get = globalThis.__get, set = globalThis.__set;
  delete globalThis.__api; delete globalThis.__get; delete globalThis.__set;
  const stringify = JSON.stringify, parse = JSON.parse;
  const actions = new Map();
  const unwrap = (s) => { const r = parse(s); if ("err" in r) throw new Error(r.err); return r.ok; };
  globalThis.tsumugi = Object.freeze({
    action(id, handler) {
      if (typeof handler !== "function") throw new TypeError("handler must be a function");
      actions.set(String(id), handler);
    },
    api: async (endpoint, params) => unwrap(await api(String(endpoint), stringify(params ?? {}))),
    storage: Object.freeze({
      get: async (key) => unwrap(get(String(key))),
      set: async (key, value) => { unwrap(set(String(key), stringify(value ?? null))); },
    }),
  });
  return async (id, input) => {
    const handler = actions.get(id);
    if (!handler) throw new Error("action not registered: " + id);
    const result = await handler(parse(input));
    return stringify(result ?? {});
  };
})()
"#;

/// `code` を評価し、`action_id` の操作を `input`(JSON)で呼ぶ。戻り値は操作の結果の JSON。
/// ランタイムは呼び出しのたびに作り直す。
pub async fn execute(
    code: String,
    action_id: String,
    input: String,
    host: Arc<dyn Host>,
    limits: Limits,
    cancel: Cancel,
) -> Result<String, RunError> {
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let meter = Arc::new(Meter {
        state: Mutex::new(MeterState::default()),
        limits,
        started: Instant::now(),
        cancel: cancel.clone(),
        host: host.clone(),
    });
    let fail = |e: String| match meter.stopped() {
        Some(stop) => stop,
        None if e.contains(OUT_OF_MEMORY) => RunError::Memory,
        None => RunError::Script(e),
    };
    let rt = AsyncRuntime::new().map_err(|e| fail(e.to_string()))?;
    rt.set_memory_limit(limits.memory).await;
    rt.set_max_stack_size(limits.stack).await;
    let handler_meter = meter.clone();
    rt.set_interrupt_handler(Some(Box::new(move || handler_meter.should_stop())))
        .await;
    let context = AsyncContext::full(&rt)
        .await
        .map_err(|e| fail(e.to_string()))?;

    let run = async {
        let result = context
            .async_with(async |ctx| -> Result<String, String> {
                let api_host = host.clone();
                let api = Function::new(
                    ctx.clone(),
                    Async(move |endpoint: String, params: String| api_host.api(endpoint, params)),
                )
                .catch(&ctx)
                .map_err(err)?;
                let get_host = host.clone();
                let get = Function::new(ctx.clone(), move |key: String| get_host.storage_get(key))
                    .catch(&ctx)
                    .map_err(err)?;
                let set_host = host.clone();
                let set = Function::new(ctx.clone(), move |key: String, value: String| {
                    set_host.storage_set(key, value)
                })
                .catch(&ctx)
                .map_err(err)?;
                let globals = ctx.globals();
                globals.set("__api", api).catch(&ctx).map_err(err)?;
                globals.set("__get", get).catch(&ctx).map_err(err)?;
                globals.set("__set", set).catch(&ctx).map_err(err)?;
                let runner: Function = ctx.eval(PRELUDE).catch(&ctx).map_err(err)?;
                ctx.eval::<(), _>(code.as_str()).catch(&ctx).map_err(err)?;
                let promise: Promise = runner
                    .call((action_id.as_str(), input.as_str()))
                    .catch(&ctx)
                    .map_err(err)?;
                promise.into_future::<String>().await.catch(&ctx).map_err(err)
            })
            .await;
        let result = match result {
            Ok(r) => r,
            Err(job) => Err(format!("{job:?}")),
        };
        if result.is_ok() {
            // `await` を忘れたホスト呼び出しも、最後まで実行する。
            let _ = rt.idle().await;
        }
        result
    };
    let metered = Metered {
        inner: Box::pin(run),
        meter: meter.clone(),
    };
    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(RunError::Cancelled),
        r = metered => r,
        _ = tokio::time::sleep(limits.total) => return Err(RunError::TotalTimeout),
    };
    if host.call_limit_hit() {
        return Err(RunError::ApiLimit);
    }
    // `idle` の間に上限に達した場合も、失敗にする。
    match (outcome, meter.stopped()) {
        (_, Some(stop)) => Err(stop),
        (Ok(v), None) => Ok(v),
        (Err(e), None) => Err(fail(e)),
    }
}
```

- [ ] **Step 7: テストが通ることを確かめる**

Run: `cargo test --lib plugin::engine`
Expected: すべて PASS

- [ ] **Step 8: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/lib.rs src-tauri/src/plugin
git commit -m "feat(plugin): QuickJS で操作を 1 回実行するエンジンを足す (#559)"
```

---

### Task 2: Android のビルドとライセンス通知

**Files:**
- Create: `licenses/overrides/DelSkayn-rquickjs-LICENSE.txt`, `licenses/texts/quickjs-ng-LICENSE.txt`
- Modify: `licenses/supplement.json`, `licenses/overrides/README.md`

**Interfaces:**
- Consumes: Task 1 の依存
- Produces: `cargo tauri android build` に `BINDGEN_EXTRA_CLANG_ARGS_<target>` が要るかどうかの結果(Task 15 の CI で使う)

`rquickjs-core` と `rquickjs-sys` は直下にライセンスの本文が無く、生成の処理はそのままだと失敗する。

- [ ] **Step 1: ライセンス生成が失敗することを確かめる**

```bash
cd frontend && node scripts/generate-rust-licenses.mjs
```

Expected: FAIL(`ライセンスの本文がないクレート: rquickjs-core@0.15.0 …`)

- [ ] **Step 2: 本文を置く**

```bash
R=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/rquickjs-0.15.0 | head -1)
S=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/rquickjs-sys-0.15.0 | head -1)
cp "$R/LICENSE" licenses/overrides/DelSkayn-rquickjs-LICENSE.txt
cp "$S/quickjs/LICENSE" licenses/texts/quickjs-ng-LICENSE.txt
cat "$R/.cargo_vcs_info.json"
```

`licenses/supplement.json` の `rustTextOverrides` に足す(キーは `Cargo.toml` の `repository` と完全一致。`.git` が付く)。

```json
"https://github.com/DelSkayn/rquickjs.git": [
  "licenses/overrides/DelSkayn-rquickjs-LICENSE.txt"
]
```

同じファイルの `components` の末尾に足す。

```json
{
  "name": "QuickJS-NG (rquickjs)",
  "license": "MIT",
  "url": "https://github.com/quickjs-ng/quickjs",
  "files": ["licenses/texts/quickjs-ng-LICENSE.txt"]
}
```

`licenses/overrides/README.md` の表に足す(コミットは、上の `.cargo_vcs_info.json` の `git.sha1` の先頭 12 文字を書く)。

```markdown
| `DelSkayn-rquickjs-LICENSE.txt` | https://github.com/DelSkayn/rquickjs (`<sha1 の先頭 12 文字>`) の直下 |
```

- [ ] **Step 3: 生成が通ることを確かめる**

```bash
cd frontend && node scripts/generate-rust-licenses.mjs && npx vitest run build/thirdPartyLicenses.test.ts
```

Expected: PASS。`rquickjs-sys` の `vendor/` は wasm 向けだけで、配布対象では使わないので足さない。

- [ ] **Step 4: Android の aarch64 でコンパイルを確かめる**

`free -h` で空きを見てから実行する。

```bash
cd src-tauri
export ANDROID_NDK_ROOT=$HOME/Android/Sdk/ndk/27.2.12479018
export ANDROID_NDK_HOME=$ANDROID_NDK_ROOT NDK_HOME=$ANDROID_NDK_ROOT ANDROID_PLATFORM=android-26
bin=$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin
export PATH=$bin:$PATH
export CC_aarch64_linux_android=$bin/aarch64-linux-android26-clang
export CXX_aarch64_linux_android=$bin/aarch64-linux-android26-clang++
export AR_aarch64_linux_android=$bin/llvm-ar
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/sysroot"
CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G cargo check --lib --target aarch64-linux-android
```

Expected: `Finished`

- [ ] **Step 5: `cargo tauri android build` で bindgen の指定が要るかを確かめる**

`BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android` を外して実行する。

```bash
unset BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android
JAVA_HOME=/usr/lib/jvm/java-21-openjdk CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=12G -p MemoryHigh=10G cargo tauri android build --debug --target aarch64
```

成功すれば CI のビルド手順に指定は要らない。bindgen のヘッダーが見つからずに失敗したら「要る」。どちらだったかを、このタスクの下に 1 行で書き足す(Task 15 が読む)。

- [ ] **Step 6: コミット**

```bash
git add licenses docs/superpowers/plans/2026-12-14-issue-559-plugins.md
git commit -m "build(plugin): rquickjs と QuickJS-NG のライセンス通知を足す (#559)"
```

---

### Task 3: 呼べるエンドポイントの表

**Files:**
- Create: `scripts/gen-plugin-endpoints.py`, `src-tauri/src/plugin/endpoints.json`(生成), `src-tauri/src/plugin/endpoints.rs`
- Modify: `src-tauri/src/plugin/mod.rs`(`pub mod endpoints;`)
- Test: `src-tauri/src/plugin/endpoints.rs` の `mod tests`

**Interfaces:**
- Consumes: `crate::session::miauth::PERMISSIONS`(`pub const PERMISSIONS: &[&str]`)、`src-tauri/openapi/misskey-api-doc.json`
- Produces:
  - `endpoints::Access { Read, Write }`(`Copy`)
  - `endpoints::Endpoint { name: &'static str, access: Access }`
  - `endpoints::lookup(name: &str) -> Option<Endpoint>`(完全一致)
  - `endpoints::is_destructive(name: &str) -> bool`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/plugin/endpoints.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::miauth::PERMISSIONS;
    use serde_json::Value;

    fn definition() -> Value {
        serde_json::from_str(include_str!("../../openapi/misskey-api-doc.json")).unwrap()
    }

    fn description(def: &Value, name: &str) -> String {
        def["paths"][format!("/{name}")]["post"]["description"]
            .as_str()
            .unwrap_or_else(|| panic!("定義に無い: {name}"))
            .to_string()
    }

    fn permission(desc: &str) -> Option<&str> {
        let rest = desc.split_once("**Permission**: *")?.1;
        rest.split_once('*').map(|(p, _)| p)
    }

    #[test]
    fn every_entry_is_allowed_by_the_definition() {
        let def = definition();
        for (name, access) in table() {
            let desc = description(&def, name);
            match permission(&desc) {
                Some(p) => {
                    assert!(PERMISSIONS.contains(&p), "持っていない権限: {name} {p}");
                    assert_eq!(*access == Access::Write, p.starts_with("write:"), "{name}");
                }
                None => {
                    assert!(desc.contains("**Credential required**: *No*"), "{name}");
                    assert_eq!(*access, Access::Read, "{name}");
                }
            }
        }
    }

    /// 持っている権限の API は、禁止リストに無ければすべて表にある(表の作り直し忘れを見つける)。
    #[test]
    fn every_permitted_endpoint_is_listed_unless_blocked() {
        let def = definition();
        for path in def["paths"].as_object().unwrap().keys() {
            let name = path.trim_start_matches('/');
            let desc = description(&def, name);
            if permission(&desc).is_some_and(|p| PERMISSIONS.contains(&p)) && !is_blocked(name) {
                assert!(lookup(name).is_some(), "表に無い: {name}");
            }
        }
    }

    /// 禁止リスト。spec の表と同じもの。
    fn is_blocked(name: &str) -> bool {
        ["i/webhooks/", "i/registry/", "auth/", "app/", "miauth/"]
            .iter()
            .any(|p| name.starts_with(p))
            || [
                "notes/drafts/create",
                "notes/drafts/update",
                "ap/show",
                "federation/update-remote-user",
                "fetch-rss",
                "drive/files/upload-from-url",
                "drive/files/create",
                "i/revoke-token",
                "signup",
                "signup-pending",
                "request-reset-password",
                "reset-password",
                "reset-db",
                "test",
            ]
            .contains(&name)
    }

    #[test]
    fn blocked_endpoints_are_not_listed() {
        for (name, _) in table() {
            assert!(!is_blocked(name), "{name}");
        }
        for name in [
            "i/webhooks/create",
            "i/registry/set",
            "notes/drafts/create",
            "ap/show",
            "drive/files/upload-from-url",
            "miauth/gen-token",
            "i/change-password",
            "i/delete-account",
            "i/regenerate-token",
            "i/2fa/register",
            "admin/meta",
        ] {
            assert!(lookup(name).is_none(), "{name}");
        }
    }

    #[test]
    fn lookup_is_exact() {
        assert_eq!(lookup("notes/create").unwrap().access, Access::Write);
        assert_eq!(lookup("notes/show").unwrap().access, Access::Read);
        for name in [
            "/notes/show",
            "notes/show/",
            "notes//show",
            "Notes/show",
            "notes/show?x",
            "notes/show#x",
            "notes%2Fshow",
            "clips/../notes/show",
            " notes/show",
            "",
        ] {
            assert!(lookup(name).is_none(), "{name:?}");
        }
    }

    #[test]
    fn destructive_endpoints_are_marked() {
        for name in [
            "notes/delete",
            "notes/unrenote",
            "clips/remove-note",
            "users/lists/pull",
            "following/create",
            "blocking/create",
            "mute/create",
            "renote-mute/create",
            "notes/thread-muting/create",
            "i/update",
            "users/report-abuse",
        ] {
            assert!(is_destructive(name), "{name}");
        }
        for name in ["notes/create", "clips/add-note", "following/list", "notes/show"] {
            assert!(!is_destructive(name), "{name}");
        }
    }
}
```

`mod.rs` に `pub mod endpoints;` を足し、`cargo test --lib plugin::endpoints` がコンパイルに失敗することを確かめる。

- [ ] **Step 2: 生成スクリプトを書く**

`scripts/gen-plugin-endpoints.py`:

```python
#!/usr/bin/env python3
"""プラグインが呼べる Misskey のエンドポイントの表を作る(Issue #559)。

使い方: python3 scripts/gen-plugin-endpoints.py
API 定義(src-tauri/openapi/)か、tsumugi が要求する権限(session/miauth.rs)を変えたら実行する。
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFINITION = ROOT / "src-tauri/openapi/misskey-api-doc.json"
MIAUTH = ROOT / "src-tauri/src/session/miauth.rs"
OUT = ROOT / "src-tauri/src/plugin/endpoints.json"

# 認証が要らないもののうち、呼べるもの(完全な一覧)。
NO_CREDENTIAL = """
notes notes/show notes/show-partial-bulk notes/children notes/conversation notes/replies
notes/renotes notes/reactions notes/clips notes/search notes/search-by-tag notes/featured
notes/local-timeline notes/global-timeline
users users/show users/search users/search-by-username-and-host users/notes users/followers
users/following users/reactions users/clips users/pages users/flashs users/gallery/posts
users/featured-notes users/achievements users/get-frequently-replied-users pinned-users
channels/show channels/search channels/featured channels/timeline
hashtags/list hashtags/search hashtags/show hashtags/trend hashtags/users
meta server-info stats emoji emojis announcements announcements/show get-avatar-decorations
get-online-users-count roles/show roles/users pages/show pages/featured flash/show flash/search
flash/featured gallery/posts gallery/posts/show gallery/featured gallery/popular
federation/instances federation/show-instance federation/stats federation/followers
federation/following federation/users
""".split()

# 権限があっても呼べないもの。理由は spec の表を参照。
BLOCKED_PREFIXES = ("i/webhooks/", "i/registry/", "auth/", "app/", "miauth/")
BLOCKED = {
    "notes/drafts/create", "notes/drafts/update",
    "ap/show", "federation/update-remote-user", "fetch-rss", "drive/files/upload-from-url",
    "drive/files/create",
    "i/revoke-token", "signup", "signup-pending", "request-reset-password", "reset-password",
    "reset-db", "test",
}


def permissions():
    source = MIAUTH.read_text(encoding="utf-8")
    block = source[source.index("pub const PERMISSIONS"):]
    block = block[: block.index("];")]
    return set(re.findall(r'"((?:read|write):[a-z-]+)"', block))


def build():
    paths = json.loads(DEFINITION.read_text(encoding="utf-8"))["paths"]
    held = permissions()
    table = {}
    for path, item in paths.items():
        name = path.removeprefix("/")
        if name in BLOCKED or name.startswith(BLOCKED_PREFIXES):
            continue
        description = item.get("post", {}).get("description", "")
        permission = re.search(r"\*\*Permission\*\*: \*([^*]+)\*", description)
        credential = re.search(r"\*\*Credential required\*\*: \*(\w+)\*", description)
        if permission:
            if permission.group(1) in held:
                table[name] = "write" if permission.group(1).startswith("write:") else "read"
        elif credential and credential.group(1) == "No" and name in NO_CREDENTIAL:
            table[name] = "read"
    missing = [name for name in NO_CREDENTIAL if name not in table]
    if missing:
        sys.exit(f"許可リストの名前が、定義に無いか認証が要る: {missing}")
    return table


if __name__ == "__main__":
    OUT.write_text(json.dumps(build(), indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {OUT.relative_to(ROOT)}")
```

```bash
python3 scripts/gen-plugin-endpoints.py
```

- [ ] **Step 3: 実装する**

`endpoints.rs` のテストの上:

```rust
//! プラグインが呼べる Misskey のエンドポイント(Issue #559)。表は
//! `scripts/gen-plugin-endpoints.py` が API の定義から作る。

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub name: &'static str,
    pub access: Access,
}

static TABLE: LazyLock<BTreeMap<String, Access>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("endpoints.json")).expect("endpoints.json is valid")
});

#[cfg(test)]
fn table() -> impl Iterator<Item = (&'static str, &'static Access)> {
    TABLE.iter().map(|(k, v)| (k.as_str(), v))
}

/// 名前の完全一致で引く。正規化はしない。URL は、返した `name`(表の項目)から組み立てる。
pub fn lookup(name: &str) -> Option<Endpoint> {
    if name.starts_with('/') || name.contains("..") || name.contains(['?', '#', '%']) {
        return None;
    }
    TABLE.get_key_value(name).map(|(k, access)| Endpoint {
        name: k.as_str(),
        access: *access,
    })
}

/// 承認の画面で目立たせる書き込み(削除、フォロー、ブロック、ミュート、プロフィールの変更、通報)。
pub fn is_destructive(name: &str) -> bool {
    const PREFIXES: [&str; 5] = [
        "following/",
        "blocking/",
        "mute/",
        "renote-mute/",
        "notes/thread-muting/",
    ];
    const NAMES: [&str; 3] = ["i/update", "users/report-abuse", "notes/unrenote"];
    lookup(name).is_some_and(|e| e.access == Access::Write)
        && (NAMES.contains(&name)
            || PREFIXES.iter().any(|p| name.starts_with(p))
            || matches!(
                name.rsplit('/').next(),
                Some("delete" | "remove" | "remove-note" | "pull")
            ))
}
```

- [ ] **Step 4: テストが通ることを確かめる**

Run: `cargo test --lib plugin::endpoints`
Expected: PASS。続けて `endpoints.json` を目で見て、想定外の書き込みが無いことを確かめる(`grep write src-tauri/src/plugin/endpoints.json`)。

- [ ] **Step 5: コミット**

```bash
git add scripts/gen-plugin-endpoints.py src-tauri/src/plugin
git commit -m "feat(plugin): プラグインが呼べる API の表を定義から生成する (#559)"
```

---

### Task 4: ヘッダーの解析と検証

**Files:**
- Create: `src-tauri/src/plugin/manifest.rs`
- Modify: `src-tauri/src/plugin/mod.rs`(`pub mod manifest;`)
- Test: `manifest.rs` の `mod tests`

**Interfaces:**
- Consumes: `endpoints::lookup`
- Produces:
  - `manifest::MAX_SOURCE_BYTES: usize`(256 KiB)
  - `manifest::ActionTarget { Note, User, Compose }`(serde `"note"` / `"user"` / `"compose"`、`specta::Type`)
  - `manifest::PluginAction { id: String, on: ActionTarget, label: String }`(`specta::Type`)
  - `manifest::PluginPermission { ClipboardWrite, UrlOpen }`(serde `"clipboard:write"` / `"url:open"`、`specta::Type`)
  - `manifest::Manifest { id, name, version, description, author: String, permissions: Vec<PluginPermission>, api: Vec<String>, actions: Vec<PluginAction> }`
  - `manifest::HeaderProblem`(`specta::Type`、serde `tag = "code"`)
  - `manifest::parse(source: &str) -> Result<Manifest, HeaderProblem>`

- [ ] **Step 1: 失敗するテストを書く**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(header: serde_json::Value) -> String {
        format!("/* @tsumugi\n{header}\n*/\ntsumugi.action('add', async () => {{}});\n")
    }

    fn header() -> serde_json::Value {
        json!({
            "apiVersion": 1, "id": "clip-later", "name": "あとで読む", "version": "1.0.0",
            "api": ["clips/add-note"],
            "actions": [{ "id": "add", "on": "note", "label": "あとで読むに追加" }]
        })
    }

    fn with(key: &str, value: serde_json::Value) -> Result<Manifest, HeaderProblem> {
        let mut h = header();
        h[key] = value;
        parse(&source(h))
    }

    #[test]
    fn parses_a_valid_header() {
        let m = parse(&source(header())).unwrap();
        assert_eq!(m.id, "clip-later");
        assert_eq!(m.api, vec!["clips/add-note"]);
        assert_eq!(m.actions[0].on, ActionTarget::Note);
        assert!(m.permissions.is_empty());
        assert_eq!(m.description, "");
    }

    #[test]
    fn allows_a_bom_and_leading_blank_lines() {
        let s = format!("\u{feff}\n\n{}", source(header()));
        assert!(parse(&s).is_ok());
    }

    #[test]
    fn rejects_broken_headers() {
        assert_eq!(parse("tsumugi.action('a', f)"), Err(HeaderProblem::Missing));
        assert_eq!(parse("/* @tsumugi {"), Err(HeaderProblem::Missing));
        assert!(matches!(
            parse("/* @tsumugi { nope } */"),
            Err(HeaderProblem::Json { .. })
        ));
        let big = format!("{}{}", source(header()), " ".repeat(MAX_SOURCE_BYTES));
        assert_eq!(parse(&big), Err(HeaderProblem::TooLarge));
    }

    #[test]
    fn rejects_unknown_api_versions() {
        for v in [json!(2), json!(0), json!("1"), json!(null)] {
            assert_eq!(with("apiVersion", v), Err(HeaderProblem::ApiVersion));
        }
    }

    /// `id` はファイル名に使う。
    #[test]
    fn rejects_ids_that_are_not_safe_file_names() {
        for id in ["", "A", "-a", "a_b", "a.b", "../a", "a/b", &"a".repeat(65)] {
            assert_eq!(with("id", json!(id)), Err(HeaderProblem::Id), "{id:?}");
        }
        assert!(with("id", json!("a".repeat(64))).is_ok());
    }

    /// 改行や双方向制御文字で、承認ダイアログの表示を偽れないようにする。
    #[test]
    fn rejects_text_that_could_fake_the_approval_dialog() {
        for bad in [
            "a\nb",
            "a\tb",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{2028}b",
            "a\u{200b}b",
            "",
            "   ",
        ] {
            assert_eq!(
                with("name", json!(bad)),
                Err(HeaderProblem::Text {
                    field: "name".into()
                }),
                "{bad:?}"
            );
        }
        assert!(matches!(
            with("version", json!("1\n2")),
            Err(HeaderProblem::Text { .. })
        ));
        assert!(matches!(
            with("author", json!("x".repeat(65))),
            Err(HeaderProblem::Text { .. })
        ));
        assert!(matches!(
            with("actions", json!([{ "id": "add", "on": "note", "label": "a\nb" }])),
            Err(HeaderProblem::Text { .. })
        ));
    }

    #[test]
    fn rejects_unknown_permissions_and_uncallable_api() {
        assert_eq!(
            with("permissions", json!(["fs:read"])),
            Err(HeaderProblem::Permission {
                name: "fs:read".into()
            })
        );
        assert_eq!(
            with("permissions", json!(["clipboard:write", "url:open"]))
                .unwrap()
                .permissions,
            vec![PluginPermission::ClipboardWrite, PluginPermission::UrlOpen]
        );
        assert_eq!(
            with("api", json!(["i/webhooks/create"])),
            Err(HeaderProblem::Api {
                name: "i/webhooks/create".into()
            })
        );
        let long: Vec<_> = (0..65).map(|_| "notes/show").collect();
        assert_eq!(
            with("api", json!(long)),
            Err(HeaderProblem::TooManyApi { max: 64 })
        );
        assert_eq!(
            with("api", json!(["notes/show", "notes/show"])).unwrap().api,
            vec!["notes/show"]
        );
    }

    #[test]
    fn rejects_bad_actions() {
        let one = |id: &str, on: &str| json!({ "id": id, "on": on, "label": "x" });
        assert_eq!(with("actions", json!([one("A", "note")])), Err(HeaderProblem::Action));
        assert_eq!(with("actions", json!([one("a", "column")])), Err(HeaderProblem::Action));
        assert_eq!(
            with("actions", json!([one("a", "note"), one("a", "user")])),
            Err(HeaderProblem::Action)
        );
        let many: Vec<_> = (0..17).map(|i| one(&format!("a{i}"), "note")).collect();
        assert_eq!(
            with("actions", json!(many)),
            Err(HeaderProblem::TooManyActions { max: 16 })
        );
    }
}
```

`mod.rs` に `pub mod manifest;` を足し、`cargo test --lib plugin::manifest` が失敗することを確かめる。

- [ ] **Step 2: 実装する**

```rust
//! プラグインのファイルの先頭にあるヘッダー(Issue #559)。コードは実行せずに読む。

use super::endpoints;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

pub const API_VERSION: u64 = 1;
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
const MAX_API: usize = 64;
const MAX_ACTIONS: usize = 16;
const MAX_NAME: usize = 64;
const MAX_VERSION: usize = 32;
const MAX_DESCRIPTION: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ActionTarget {
    Note,
    User,
    Compose,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PluginAction {
    pub id: String,
    pub on: ActionTarget,
    pub label: String,
}

/// 端末側の権限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum PluginPermission {
    #[serde(rename = "clipboard:write")]
    ClipboardWrite,
    #[serde(rename = "url:open")]
    UrlOpen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub permissions: Vec<PluginPermission>,
    pub api: Vec<String>,
    pub actions: Vec<PluginAction>,
}

/// ヘッダーを受け付けない理由。画面が文にする。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "code", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum HeaderProblem {
    TooLarge,
    /// `/* @tsumugi ... */` が先頭に無い
    Missing,
    Json { detail: String },
    ApiVersion,
    Id,
    /// 文字列の項目が空、長すぎる、制御文字を含む
    Text { field: String },
    Permission { name: String },
    TooManyApi { max: u32 },
    Api { name: String },
    TooManyActions { max: u32 },
    Action,
}

#[derive(Deserialize)]
struct RawHeader {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    api: Vec<String>,
    #[serde(default)]
    actions: Vec<RawAction>,
}

#[derive(Deserialize)]
struct RawAction {
    id: String,
    on: String,
    label: String,
}

pub fn parse(source: &str) -> Result<Manifest, HeaderProblem> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(HeaderProblem::TooLarge);
    }
    let rest = source
        .trim_start_matches('\u{feff}')
        .trim_start()
        .strip_prefix("/* @tsumugi")
        .ok_or(HeaderProblem::Missing)?;
    let json = &rest[..rest.find("*/").ok_or(HeaderProblem::Missing)?];
    let broken = |e: serde_json::Error| HeaderProblem::Json {
        detail: e.to_string(),
    };
    let value: Value = serde_json::from_str(json).map_err(broken)?;
    if value.get("apiVersion").and_then(Value::as_u64) != Some(API_VERSION) {
        return Err(HeaderProblem::ApiVersion);
    }
    let raw: RawHeader = serde_json::from_value(value).map_err(broken)?;

    if !valid_id(&raw.id) {
        return Err(HeaderProblem::Id);
    }
    check_text("name", &raw.name, MAX_NAME, true)?;
    check_text("version", &raw.version, MAX_VERSION, true)?;
    check_text("description", &raw.description, MAX_DESCRIPTION, false)?;
    check_text("author", &raw.author, MAX_NAME, false)?;

    let mut permissions = Vec::new();
    for name in raw.permissions {
        let p: PluginPermission = serde_json::from_value(Value::String(name.clone()))
            .map_err(|_| HeaderProblem::Permission { name: shorten(&name) })?;
        if !permissions.contains(&p) {
            permissions.push(p);
        }
    }

    if raw.api.len() > MAX_API {
        return Err(HeaderProblem::TooManyApi { max: MAX_API as u32 });
    }
    let mut api: Vec<String> = Vec::new();
    for name in raw.api {
        if endpoints::lookup(&name).is_none() {
            return Err(HeaderProblem::Api { name: shorten(&name) });
        }
        if !api.contains(&name) {
            api.push(name);
        }
    }

    if raw.actions.len() > MAX_ACTIONS {
        return Err(HeaderProblem::TooManyActions {
            max: MAX_ACTIONS as u32,
        });
    }
    let mut actions: Vec<PluginAction> = Vec::new();
    for a in raw.actions {
        let on: ActionTarget = serde_json::from_value(Value::String(a.on))
            .map_err(|_| HeaderProblem::Action)?;
        if !valid_id(&a.id) || actions.iter().any(|x| x.id == a.id) {
            return Err(HeaderProblem::Action);
        }
        check_text("label", &a.label, MAX_NAME, true)?;
        actions.push(PluginAction {
            id: a.id,
            on,
            label: a.label,
        });
    }

    Ok(Manifest {
        id: raw.id,
        name: raw.name,
        version: raw.version,
        description: raw.description,
        author: raw.author,
        permissions,
        api,
        actions,
    })
}

/// `^[a-z0-9][a-z0-9-]{0,63}$`。ファイル名に使う。
pub fn valid_id(id: &str) -> bool {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    id.len() <= 64
        && id.bytes().next().is_some_and(plain)
        && id.bytes().all(|c| plain(c) || c == b'-')
}

fn check_text(field: &str, value: &str, max: usize, required: bool) -> Result<(), HeaderProblem> {
    let invisible = |c: char| {
        c.is_control()
            || matches!(c,
                '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    let ok = value.chars().count() <= max
        && !value.chars().any(invisible)
        && !(required && value.trim().is_empty());
    if ok {
        Ok(())
    } else {
        Err(HeaderProblem::Text {
            field: field.into(),
        })
    }
}

/// エラー文に載せる、スクリプト由来の文字列を短くする。
fn shorten(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(64).collect()
}
```

- [ ] **Step 3: テストが通ることを確かめて、コミット**

Run: `cargo test --lib plugin::manifest`
Expected: PASS

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/plugin
git commit -m "feat(plugin): プラグインのヘッダーを検証する (#559)"
```

---

<!-- PLAN-CONTINUES -->
