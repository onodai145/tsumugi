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
| スレッドの監視 | spec の `run_supervised` は読み上げ専用の関数なので使わない。実行ごとの `catch_unwind` と、終わっていたスレッドの立て直しにする | 目的(1 件の失敗で止まらない)は同じ |
| 自分のプロフィール | 「…」メニューが無いので、`user` の操作は他の人にだけ出る | 今の画面の作りを変えない |
| メニューの位置 | ノートとユーザーのメニューは、下にはみ出る場合に上へずらす | プラグインの項目で長くなる |
| 編集の破棄の確認 | モバイルの戻る操作で残ると決めたら、履歴を積み直す | 積まないと、次の戻るで書きかけが消える |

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

**結果(2026-12-14):要る。** 指定なしの `cargo tauri android build` は `rquickjs-sys` の bindgen が `__float128 is not supported on this target`(ホストの `/usr/include` を読む)で失敗し、指定ありでは APK まで通った(aarch64、16KB 整列と libc++ の検査も OK)。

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

### Task 5: 設定の状態とファイルの保存

**Files:**
- Create: `src-tauri/src/plugin/settings.rs`, `src-tauri/src/plugin/store.rs`
- Modify: `src-tauri/src/plugin/mod.rs`
- Modify: `src-tauri/src/store/settings.rs`(`SettingsData` の定義と struct literal、更新メソッド、`update_ops`)
- Modify: `src-tauri/src/store/settings_transfer.rs`(`plan_import` の `SettingsData`)

**Interfaces:**
- Consumes: `manifest::{PluginPermission, valid_id}`、`engine::Cancel`
- Produces:
  - `plugin::settings::PluginsSettings { enabled: bool, installed: BTreeMap<String, InstalledPlugin> }`(`Default`)
  - `plugin::settings::InstalledPlugin { enabled: bool, permissions: Vec<PluginPermission>, api: Vec<String> }`(`permissions` / `api` は承認した範囲)
  - `SettingsStore::load_plugins(&self) -> PluginsSettings`
  - `SettingsStore::set_plugins_enabled(&self, enabled: bool) -> Result<()>`
  - `SettingsStore::put_plugin(&self, id: &str, plugin: InstalledPlugin) -> Result<()>`
  - `SettingsStore::set_plugin_enabled(&self, id: &str, enabled: bool) -> Result<()>`(無い `id` は何もしない)
  - `SettingsStore::remove_plugin(&self, id: &str) -> Result<()>`
  - `plugin::store::PluginFiles::new(dir: PathBuf)`、`read_source(id) -> io::Result<String>`、`write_source(id, source) -> io::Result<()>`、`remove(id) -> io::Result<()>`、`storage_get(id, key) -> Result<serde_json::Value, String>`、`storage_set(id, key, value, &Cancel) -> Result<(), String>`

- [ ] **Step 1: `store.rs` の失敗するテストを書く**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files() -> PluginFiles {
        PluginFiles::new(
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4())),
        )
    }

    #[test]
    fn source_round_trip_and_remove() {
        let f = files();
        f.write_source("a", "one").unwrap();
        f.write_source("a", "two").unwrap();
        assert_eq!(f.read_source("a").unwrap(), "two");
        f.storage_set("a", "k", json!(1), &Cancel::default())
            .unwrap();
        f.remove("a").unwrap();
        assert!(f.read_source("a").is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!(null));
        f.remove("a").unwrap();
    }

    #[test]
    fn storage_keeps_values_per_plugin() {
        let f = files();
        let c = Cancel::default();
        f.storage_set("a", "k", json!({ "n": 1 }), &c).unwrap();
        f.storage_set("b", "k", json!(2), &c).unwrap();
        assert_eq!(f.storage_get("a", "k").unwrap(), json!({ "n": 1 }));
        assert_eq!(f.storage_get("a", "none").unwrap(), json!(null));
    }

    #[test]
    fn storage_is_limited_and_keeps_the_old_value_on_failure() {
        let f = files();
        let c = Cancel::default();
        f.storage_set("a", "k", json!("small"), &c).unwrap();
        assert!(f
            .storage_set("a", "k", json!("x".repeat(MAX_STORAGE_BYTES)), &c)
            .is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!("small"));
    }

    /// 削除したプラグインの、実行中だった呼び出しがファイルを作り直さない。
    #[test]
    fn a_cancelled_run_cannot_write_storage() {
        let f = files();
        let c = Cancel::default();
        c.cancel();
        assert!(f.storage_set("a", "k", json!(1), &c).is_err());
        assert_eq!(f.storage_get("a", "k").unwrap(), json!(null));
    }

    #[test]
    fn rejects_ids_that_leave_the_directory() {
        let f = files();
        for id in ["../a", "a/b", "", ".."] {
            assert!(f.write_source(id, "x").is_err(), "{id:?}");
            assert!(f.read_source(id).is_err(), "{id:?}");
            assert!(f.remove(id).is_err(), "{id:?}");
        }
    }
}
```

- [ ] **Step 2: `settings.rs` と `store.rs` を実装する**

`settings.rs`:

```rust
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
```

`store.rs`:

```rust
//! プラグインのコードと保存領域のファイル(Issue #559)。`<dir>/<id>.js` と `<dir>/<id>.storage.json`。

use super::engine::Cancel;
use super::manifest::valid_id;
use serde_json::{Map, Value};
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX_STORAGE_BYTES: usize = 64 * 1024;

pub struct PluginFiles {
    dir: PathBuf,
    /// 保存領域の読み書きと削除を直列にする。
    lock: Mutex<()>,
}

impl PluginFiles {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::new(()),
        }
    }

    fn path(&self, id: &str, suffix: &str) -> io::Result<PathBuf> {
        if !valid_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad plugin id"));
        }
        Ok(self.dir.join(format!("{id}.{suffix}")))
    }

    /// 途中で切れたファイルが残らないように、別名に書いてから置き換える。
    fn replace(&self, path: PathBuf, bytes: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)
    }

    pub fn read_source(&self, id: &str) -> io::Result<String> {
        std::fs::read_to_string(self.path(id, "js")?)
    }

    pub fn write_source(&self, id: &str, source: &str) -> io::Result<()> {
        let path = self.path(id, "js")?;
        self.replace(path, source.as_bytes())
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        let paths = [self.path(id, "js")?, self.path(id, "storage.json")?];
        let _guard = self.lock.lock().unwrap();
        for path in paths {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    fn load_storage(&self, id: &str) -> Result<Map<String, Value>, String> {
        let path = self.path(id, "storage.json").map_err(|e| e.to_string())?;
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn storage_get(&self, id: &str, key: &str) -> Result<Value, String> {
        let _guard = self.lock.lock().unwrap();
        Ok(self.load_storage(id)?.remove(key).unwrap_or(Value::Null))
    }

    pub fn storage_set(
        &self,
        id: &str,
        key: &str,
        value: Value,
        cancel: &Cancel,
    ) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap();
        // ロックを取ってから確かめる: 中断(無効化・削除)の後に書いて、消したファイルを作り直さない。
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let mut map = self.load_storage(id)?;
        map.insert(key.to_string(), value);
        let bytes = serde_json::to_vec(&map).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_STORAGE_BYTES {
            return Err("storage limit exceeded".into());
        }
        let path = self.path(id, "storage.json").map_err(|e| e.to_string())?;
        self.replace(path, &bytes).map_err(|e| e.to_string())
    }
}
```

`mod.rs` に `pub mod settings;` と `pub mod store;` を足す。

Run: `cargo test --lib plugin::store` → PASS

- [ ] **Step 3: `SettingsData` に足すテストを書く**

`src-tauri/src/store/settings.rs` の `mod tests` に足す。

```rust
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
```

同じモジュールの `update_ops()` の `vec!` に足す。

```rust
            ("set_plugins_enabled", |s| s.set_plugins_enabled(true)),
            ("put_plugin", |s| s.put_plugin("p", Default::default())),
            ("set_plugin_enabled", |s| s.set_plugin_enabled("p0", true)),
            ("remove_plugin", |s| s.remove_plugin("p0")),
```

`update_ops` を使うテストは、初期データに対象があることを前提にしうる。`cargo test --lib store::settings` が落ちた場合は、そのテストの初期データに `p0` を足す(`put_plugin("p0", Default::default())`)。

`src-tauri/src/store/settings_transfer.rs` の `mod tests` に足す。テストで使っている `plan_import` の呼び出し方は、同じファイルの `mcp` を引き継ぐテストと同じにする。

```rust
    /// 他人の設定ファイルを読み込んでも、プラグインの追加も有効化も起きない。
    #[test]
    fn import_keeps_the_current_plugins() {
        let mut current = settings_data();
        current.plugins.enabled = true;
        current
            .plugins
            .installed
            .insert("mine".into(), Default::default());
        let plan = plan_import(&current, empty_data()).unwrap();
        assert_eq!(plan.data.plugins, current.plugins);
        let file = build_export(&current, "1.0.0", "2026-12-14T00:00:00Z");
        assert!(!serde_json::to_string(&file).unwrap().contains("plugins"));
    }
```

`plan_import` の引数の形が違う場合は、実際のシグネチャに合わせる(確かめる内容は変えない)。

- [ ] **Step 4: 実装する**

`SettingsData` に、`speech_core_terms_version` の次の項目として足す。

```rust
    /// プラグイン(Issue #559)。**エクスポートには含めない**。インポートでは現在の値を維持する。
    #[serde(default)]
    pub(crate) plugins: crate::plugin::settings::PluginsSettings,
```

コンパイラが指摘する `SettingsData { .. }` の literal に `plugins: Default::default(),` を足す。`plan_import` の literal には `plugins: current.plugins.clone(),` を足す。

`SettingsStore` の `load_mcp` の近くに足す。

```rust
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
```

- [ ] **Step 5: テストを通してコミット**

Run: `cargo test --lib store:: && cargo test --lib plugin::`
Expected: PASS

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src
git commit -m "feat(plugin): プラグインの状態とファイルを保存する (#559)"
```

---

### Task 6: API の中継(`PluginHost`)と入力の形

**Files:**
- Modify: `src-tauri/src/api/client.rs`(`post_limited` を足す)
- Create: `src-tauri/src/plugin/host.rs`, `src-tauri/src/plugin/dto.rs`
- Modify: `src-tauri/src/plugin/mod.rs`

**Interfaces:**
- Consumes: `engine::{Host, HostFuture, Cancel}`、`endpoints::{lookup, Access, Endpoint}`、`store::PluginFiles`、`api::MisskeyClient`
- Produces:
  - `MisskeyClient::post_limited(&self, endpoint: &str, body: &serde_json::Value, max: usize) -> Result<serde_json::Value>`
  - `host::MAX_RESPONSE_BYTES: usize`(1 MiB)
  - `host::PluginHost::new(client: MisskeyClient, io: tokio::runtime::Handle, files: Arc<PluginFiles>, plugin_id: String, allowed: HashSet<String>, cancel: Cancel) -> Self`(`Host` を実装)
  - `dto::note_input(raw: Value, host: &str) -> serde_json::Result<Value>`、`dto::user_input(raw: Value, host: &str) -> serde_json::Result<Value>`(それぞれ `PluginNote` / `PluginUser` の JSON)

I/O は `io`(アプリのランタイム)で行う。プラグインのスレッドのランタイムで接続を作ると、接続を駆動するタスクが次の呼び出しまで止まる。

- [ ] **Step 1: `post_limited` の失敗するテストを書く**

`api/client.rs` の `mod tests` に足す。

```rust
    #[tokio::test]
    async fn post_limited_returns_raw_json_and_refuses_large_bodies() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/small"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "x": 1 })))
            .mount(&mock)
            .await;
        Mock::given(method("POST"))
            .and(path("/large"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!("y".repeat(200))))
            .mount(&mock)
            .await;
        Mock::given(method("POST"))
            .and(path("/empty"))
            .respond_with(ResponseTemplate::new(204))
            .mount(&mock)
            .await;

        let c = MisskeyClient::new_with_api_base(reqwest::Client::new(), mock.uri(), None);
        let body = json!({});
        assert_eq!(
            c.post_limited("small", &body, 100).await.unwrap(),
            json!({ "x": 1 })
        );
        assert_eq!(
            c.post_limited("empty", &body, 100).await.unwrap(),
            Value::Null
        );
        assert!(matches!(
            c.post_limited("large", &body, 100).await,
            Err(Error::Api(m)) if m.contains("too large")
        ));
    }
```

- [ ] **Step 2: `post_limited` を実装する**

`post` の次に足す。

```rust
    /// `post` と同じだが、応答を `max` バイトまでしか読まず、JSON のまま返す(プラグインの中継、Issue #559)。
    pub async fn post_limited(&self, endpoint: &str, body: &Value, max: usize) -> Result<Value> {
        let value = self.build_body(body)?;
        let url = format!("{}/{}", self.api_base, endpoint.trim_start_matches('/'));
        let started = std::time::Instant::now();
        let mut resp = self.http.post(&url).json(&value).send().await?;
        let status = resp.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if bytes.len() + chunk.len() > max {
                return Err(Error::Api(format!("{endpoint}: response too large")));
            }
            bytes.extend_from_slice(&chunk);
        }
        log::debug!(
            target: "api",
            "[{}] {endpoint} -> {status} ({} bytes, {}ms)",
            self.host,
            bytes.len(),
            started.elapsed().as_millis()
        );
        if status.is_success() {
            if bytes.is_empty() {
                return Ok(Value::Null);
            }
            return Ok(serde_json::from_slice(&bytes)?);
        }
        Err(Self::map_error(
            endpoint,
            status,
            String::from_utf8(bytes).ok(),
        ))
    }
```

Run: `cargo test --lib api::client` → PASS

- [ ] **Step 3: `host.rs` の失敗するテストを書く**

```rust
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
        let h = host(mock.uri(), &["notes/show", "i/webhooks/create"], Cancel::default());
        for name in [
            "notes/delete",
            "/notes/show",
            "notes/../notes/show",
            "i/webhooks/create",
        ] {
            assert!(call(&h, name, json!({})).await.get("err").is_some(), "{name}");
        }
        assert!(call(&h, "notes/show", json!([1])).await.get("err").is_some());
        assert!(mock.received_requests().await.unwrap().is_empty());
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
        let ok = call(&h, "notes/create", json!({ "text": "x", "visibility": "home" })).await;
        assert!(ok.get("ok").is_some());
    }

    #[tokio::test]
    async fn counts_calls_and_writes() {
        let mock = server().await;
        let h = host(mock.uri(), &["notes/show", "clips/add-note"], Cancel::default());
        for _ in 0..3 {
            assert!(call(&h, "clips/add-note", json!({})).await.get("ok").is_some());
        }
        assert!(!h.call_limit_hit());
        assert!(call(&h, "clips/add-note", json!({})).await.get("err").is_some());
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
            .respond_with(ResponseTemplate::new(400).set_body_json(
                json!({ "error": { "code": "NO_SUCH_NOTE", "message": "nope" } }),
            ))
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
```

- [ ] **Step 4: `host.rs` を実装する**

```rust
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
```

`mod.rs` に `pub mod dto;` `pub mod host;` を足す。

- [ ] **Step 5: `dto.rs`(テストが先)**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw_note() -> Value {
        json!({
            "id": "n1", "createdAt": "2026-12-14T00:00:00.000Z", "text": "hi", "cw": null,
            "visibility": "followers", "localOnly": true, "replyId": null, "renoteId": "n0",
            "renote": {
                "id": "n0", "createdAt": "2026-12-13T00:00:00.000Z", "text": "base",
                "visibility": "public",
                "user": { "id": "u2", "username": "b", "host": "remote.example", "name": "B" },
                "renote": { "id": "deeper" }
            },
            "tags": ["t"],
            "files": [{ "url": "https://f/1.png", "name": "1.png", "type": "image/png",
                        "isSensitive": true, "md5": "x" }],
            "user": { "id": "u1", "username": "a", "host": null, "name": null, "email": "x@y" },
            "myReaction": "👍", "reactions": { "👍": 1 }
        })
    }

    #[test]
    fn note_keeps_only_the_listed_fields() {
        let v = note_input(raw_note(), "home.example").unwrap();
        assert_eq!(v["url"], "https://home.example/notes/n1");
        assert_eq!(v["createdAt"], "2026-12-14T00:00:00.000Z");
        assert_eq!(v["visibility"], "followers");
        assert_eq!(v["localOnly"], true);
        assert_eq!(v["files"][0]["type"], "image/png");
        assert_eq!(v["files"][0]["isSensitive"], true);
        assert_eq!(v["user"]["url"], "https://home.example/@a");
        assert_eq!(v["renote"]["url"], "https://home.example/notes/n0");
        assert_eq!(
            v["renote"]["user"]["url"],
            "https://home.example/@b@remote.example"
        );
        assert!(v["renote"].get("renote").is_none_or(Value::is_null));
        for gone in ["myReaction", "reactions"] {
            assert!(v.get(gone).is_none(), "{gone}");
        }
        assert!(v["user"].get("email").is_none());
        assert!(v["files"][0].get("md5").is_none());
    }

    #[test]
    fn user_keeps_only_the_listed_fields() {
        let v = user_input(
            json!({ "id": "u1", "username": "a", "host": null, "name": "A", "email": "x@y" }),
            "home.example",
        )
        .unwrap();
        assert_eq!(
            v,
            json!({ "id": "u1", "username": "a", "host": null, "name": "A",
                    "url": "https://home.example/@a" })
        );
    }
}
```

実装(テストの上):

```rust
//! スクリプトに渡すノートとユーザー(Issue #559)。Misskey の API の応答の一部で、
//! ここに挙げた項目だけを詰め替える。tsumugi が足すのは `url` だけ。

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUser {
    id: String,
    username: String,
    host: Option<String>,
    name: Option<String>,
    #[serde(skip_deserializing)]
    url: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginFile {
    url: Option<String>,
    name: String,
    #[serde(rename = "type")]
    mime: String,
    #[serde(default)]
    is_sensitive: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginNote {
    id: String,
    created_at: String,
    text: Option<String>,
    cw: Option<String>,
    visibility: String,
    #[serde(default)]
    local_only: bool,
    reply_id: Option<String>,
    renote_id: Option<String>,
    renote: Option<Box<PluginNote>>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    files: Vec<PluginFile>,
    user: PluginUser,
    #[serde(skip_deserializing)]
    url: String,
}

fn fill_user(user: &mut PluginUser, host: &str) {
    let remote = user
        .host
        .as_ref()
        .map(|h| format!("@{h}"))
        .unwrap_or_default();
    user.url = format!("https://{host}/@{}{remote}", user.username);
}

fn fill_note(note: &mut PluginNote, host: &str) {
    note.url = format!("https://{host}/notes/{}", note.id);
    fill_user(&mut note.user, host);
}

pub fn note_input(raw: Value, host: &str) -> serde_json::Result<Value> {
    let mut raw = raw;
    // 引用・リノート先は 1 階層だけ。
    if let Some(renote) = raw.get_mut("renote").and_then(Value::as_object_mut) {
        renote.remove("renote");
    }
    let mut note: PluginNote = serde_json::from_value(raw)?;
    fill_note(&mut note, host);
    if let Some(renote) = note.renote.as_mut() {
        fill_note(renote, host);
    }
    serde_json::to_value(note)
}

pub fn user_input(raw: Value, host: &str) -> serde_json::Result<Value> {
    let mut user: PluginUser = serde_json::from_value(raw)?;
    fill_user(&mut user, host);
    serde_json::to_value(user)
}
```

- [ ] **Step 6: テストを通してコミット**

Run: `cargo test --lib plugin::host plugin::dto api::client`(フィルタを分けて 3 回実行してよい)
Expected: PASS

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src
git commit -m "feat(plugin): 権限を確かめて Misskey の API を中継する (#559)"
```

---

### Task 7: 専用スレッドと待ち行列

**Files:**
- Create: `src-tauri/src/plugin/runtime.rs`
- Modify: `src-tauri/src/plugin/mod.rs`(`pub mod runtime;`)

**Interfaces:**
- Consumes: `engine::{execute, Cancel, Host, Limits, RunError}`、`testutil::FakeHost`
- Produces:
  - `runtime::PluginRuntime`(`Default`)
  - `PluginRuntime::register(&self, plugin_id: &str) -> Ticket`(`Ticket { pub cancel: Cancel }`。drop で登録を外す)
  - `PluginRuntime::cancel_plugin(&self, plugin_id: &str)`、`cancel_all(&self)`
  - `PluginRuntime::run(&self, ticket: &Ticket, code: String, action_id: String, input: String, host: Arc<dyn Host>, limits: Limits) -> Result<String, RunError>`(future は `Send`)

呼ぶ側は、**先に `register` してから**設定(有効かどうか)を読む。無効化は、設定を書いてから中断する。こうすると、どちらが先でも、無効にしたプラグインは走らない。

- [ ] **Step 1: 失敗するテストを書く**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::testutil::FakeHost;

    fn code(body: &str) -> String {
        format!("tsumugi.action('a', async () => {{ {body} }});")
    }

    fn start(
        rt: &Arc<PluginRuntime>,
        plugin: &str,
        body: &str,
        host: Arc<FakeHost>,
    ) -> tokio::task::JoinHandle<Result<String, RunError>> {
        let ticket = rt.register(plugin);
        let rt = rt.clone();
        let code = code(body);
        tokio::spawn(async move {
            rt.run(&ticket, code, "a".into(), "{}".into(), host, Limits::default())
                .await
        })
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn runs_on_its_own_thread_and_keeps_no_state() {
        let rt = Arc::new(PluginRuntime::default());
        let host = Arc::new(FakeHost::default());
        for _ in 0..2 {
            let r = start(
                &rt,
                "p",
                "globalThis.n = (globalThis.n ?? 0) + 1; return { message: String(n) }",
                host.clone(),
            )
            .await
            .unwrap();
            assert_eq!(r.unwrap(), r#"{"message":"1"}"#);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_when_the_queue_is_full() {
        let rt = Arc::new(PluginRuntime::default());
        let host = Arc::new(FakeHost::default());
        let running = start(&rt, "p", "await tsumugi.api('hang')", host.clone());
        settle().await;
        let waiting: Vec<_> = (0..4)
            .map(|_| start(&rt, "p", "return {}", host.clone()))
            .collect();
        settle().await;
        let over = start(&rt, "p", "return {}", host.clone()).await.unwrap();
        assert_eq!(over, Err(RunError::Busy));
        rt.cancel_all();
        assert_eq!(running.await.unwrap(), Err(RunError::Cancelled));
        for job in waiting {
            assert_eq!(job.await.unwrap(), Err(RunError::Cancelled));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelling_one_plugin_leaves_the_others() {
        let rt = Arc::new(PluginRuntime::default());
        let host = Arc::new(FakeHost::default());
        let a = start(&rt, "a", "await tsumugi.api('hang')", host.clone());
        settle().await;
        let b = start(&rt, "b", "return {}", host.clone());
        rt.cancel_plugin("a");
        assert_eq!(a.await.unwrap(), Err(RunError::Cancelled));
        assert_eq!(b.await.unwrap(), Ok("{}".into()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn survives_a_panic_in_a_run() {
        let rt = Arc::new(PluginRuntime::default());
        let host = Arc::new(FakeHost::default());
        let r = start(&rt, "p", "await tsumugi.api('panic')", host.clone())
            .await
            .unwrap();
        assert_eq!(r, Err(RunError::Panicked));
        let r = start(&rt, "p", "return {}", host.clone()).await.unwrap();
        assert_eq!(r, Ok("{}".into()));
    }
}
```

`mod.rs` に `pub mod runtime;` を足し、`cargo test --lib plugin::runtime` が失敗することを確かめる。

- [ ] **Step 2: 実装する**

```rust
//! プラグインを実行する専用スレッド(Issue #559)。`rquickjs` の future は `Send` でないので、
//! current_thread の tokio ランタイムを持つスレッドで、1 件ずつ順に実行する。

use super::engine::{self, Cancel, Host, Limits, RunError};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

/// 実行中の 1 件のほかに、待てる件数。
const QUEUE: usize = 4;

struct Job {
    code: String,
    action_id: String,
    input: String,
    host: Arc<dyn Host>,
    limits: Limits,
    cancel: Cancel,
    reply: oneshot::Sender<Result<String, RunError>>,
}

type Tickets = Arc<Mutex<Vec<(u64, String, Cancel)>>>;

/// 1 回の呼び出しの登録。持っている間は、プラグインの無効化で中断できる。
pub struct Ticket {
    id: u64,
    tickets: Tickets,
    pub cancel: Cancel,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.tickets
            .lock()
            .unwrap()
            .retain(|(id, _, _)| *id != self.id);
    }
}

/// スレッドは、最初の呼び出しまで立てない。
#[derive(Default)]
pub struct PluginRuntime {
    tx: Mutex<Option<mpsc::Sender<Job>>>,
    tickets: Tickets,
    next: AtomicU64,
}

impl PluginRuntime {
    pub fn register(&self, plugin_id: &str) -> Ticket {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let cancel = Cancel::default();
        self.tickets
            .lock()
            .unwrap()
            .push((id, plugin_id.to_string(), cancel.clone()));
        Ticket {
            id,
            tickets: self.tickets.clone(),
            cancel,
        }
    }

    pub fn cancel_plugin(&self, plugin_id: &str) {
        for (_, p, cancel) in self.tickets.lock().unwrap().iter() {
            if p == plugin_id {
                cancel.cancel();
            }
        }
    }

    pub fn cancel_all(&self) {
        for (_, _, cancel) in self.tickets.lock().unwrap().iter() {
            cancel.cancel();
        }
    }

    pub async fn run(
        &self,
        ticket: &Ticket,
        code: String,
        action_id: String,
        input: String,
        host: Arc<dyn Host>,
        limits: Limits,
    ) -> Result<String, RunError> {
        let (reply, result) = oneshot::channel();
        self.send(Job {
            code,
            action_id,
            input,
            host,
            limits,
            cancel: ticket.cancel.clone(),
            reply,
        })?;
        result.await.unwrap_or(Err(RunError::Panicked))
    }

    fn send(&self, job: Job) -> Result<(), RunError> {
        let mut tx = self.tx.lock().unwrap();
        let job = match tx.as_ref().map(|tx| tx.try_send(job)) {
            Some(Ok(())) => return Ok(()),
            Some(Err(mpsc::error::TrySendError::Full(_))) => return Err(RunError::Busy),
            // スレッドが終わっていたら、立て直す。
            Some(Err(mpsc::error::TrySendError::Closed(job))) => job,
            None => job,
        };
        let new = spawn_worker().map_err(|e| {
            log::error!("plugin: failed to start the worker: {e}");
            RunError::Panicked
        })?;
        new.try_send(job).map_err(|_| RunError::Busy)?;
        *tx = Some(new);
        Ok(())
    }
}

fn spawn_worker() -> std::io::Result<mpsc::Sender<Job>> {
    let (tx, mut rx) = mpsc::channel::<Job>(QUEUE);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("tsumugi-plugin".into())
        .spawn(move || {
            while let Some(job) = rx.blocking_recv() {
                // 1 件の panic でスレッドを落とさない。
                let result = catch_unwind(AssertUnwindSafe(|| {
                    runtime.block_on(engine::execute(
                        job.code,
                        job.action_id,
                        job.input,
                        job.host,
                        job.limits,
                        job.cancel,
                    ))
                }))
                .unwrap_or_else(|_| {
                    log::error!("plugin: a run panicked");
                    Err(RunError::Panicked)
                });
                let _ = job.reply.send(result);
            }
        })?;
    Ok(tx)
}
```

テストで使う `use std::time::Duration;` はテストモジュールに足す。

- [ ] **Step 3: テストを通してコミット**

Run: `cargo test --lib plugin::runtime`
Expected: PASS

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src/plugin
git commit -m "feat(plugin): 専用スレッドで 1 件ずつ実行する (#559)"
```

---

### Task 8: 戻り値の検証、承認、追加と削除

**Files:**
- Create: `src-tauri/src/plugin/output.rs`, `approval.rs`, `install.rs`
- Modify: `src-tauri/src/plugin/mod.rs`
- Modify: `src-tauri/src/native_text.rs`, `src-tauri/src/i18n_guard.rs`(`native_text.rs` の許可リスト)

**Interfaces:**
- Consumes: `manifest::*`、`endpoints::{lookup, is_destructive, Access}`、`settings::*`、`store::PluginFiles`、`SettingsStore`
- Produces:
  - `output::Output { message: Option<String>, clipboard: Option<String>, open_url: Option<String>, compose: Option<ComposeText> }`
  - `output::ComposeText { text: Option<String>, cw: Option<String> }`(`specta::Type`)
  - `output::OutputProblem`(`specta::Type`、serde `tag = "code"`)
  - `output::parse(json: &str, permissions: &[PluginPermission], target: ActionTarget) -> Result<Output, OutputProblem>`
  - `approval::ApprovalKind { Add, Replace, More }`、`approval::ApprovalRequest`
  - `approval::required(current: &PluginsSettings, original: Option<&str>, m: &Manifest) -> Option<ApprovalKind>`
  - `approval::dialog_text(req: &ApprovalRequest, locale: UiLocale) -> DialogText { title, body, ok, cancel }`
  - `install::InstallError { Header(HeaderProblem), File, Settings(crate::error::Error) }`
  - `install::install(files, settings, source: &str, original: Option<&str>, approve: impl FnOnce(&ApprovalRequest) -> bool) -> Result<Option<String>, InstallError>`(`Ok(None)` = 承認されず、何も保存していない)
  - `install::uninstall(files, settings, id: &str) -> Result<(), InstallError>`

- [ ] **Step 1: `output.rs`(テストが先)**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ALL: &[PluginPermission] =
        &[PluginPermission::ClipboardWrite, PluginPermission::UrlOpen];

    fn run(v: serde_json::Value) -> Result<Output, OutputProblem> {
        parse(&v.to_string(), ALL, ActionTarget::Compose)
    }

    #[test]
    fn reads_each_field() {
        let o = run(json!({
            "message": "m", "clipboard": "c", "openUrl": "https://example.com/a",
            "compose": { "text": "t", "cw": "" }, "other": 1
        }))
        .unwrap();
        assert_eq!(o.message.as_deref(), Some("m"));
        assert_eq!(o.clipboard.as_deref(), Some("c"));
        assert_eq!(o.open_url.as_deref(), Some("https://example.com/a"));
        assert_eq!(
            o.compose,
            Some(ComposeText {
                text: Some("t".into()),
                cw: Some("".into())
            })
        );
        assert_eq!(run(json!({})).unwrap(), Output::default());
    }

    #[test]
    fn rejects_the_whole_result_without_the_permission() {
        for (field, v) in [
            ("clipboard", json!({ "message": "m", "clipboard": "c" })),
            ("openUrl", json!({ "openUrl": "https://example.com" })),
        ] {
            assert_eq!(
                parse(&v.to_string(), &[], ActionTarget::Note),
                Err(OutputProblem::Permission {
                    field: field.into()
                })
            );
        }
        assert_eq!(
            parse(r#"{"compose":{"text":"t"}}"#, ALL, ActionTarget::Note),
            Err(OutputProblem::NotCompose)
        );
    }

    #[test]
    fn enforces_the_sizes() {
        let too_long = |field: &str| {
            Err(OutputProblem::TooLong {
                field: field.into(),
            })
        };
        assert!(run(json!({ "message": "あ".repeat(500) })).is_ok());
        assert_eq!(run(json!({ "message": "あ".repeat(501) })), too_long("message"));
        assert_eq!(
            run(json!({ "clipboard": "x".repeat(65537) })),
            too_long("clipboard")
        );
        assert_eq!(
            run(json!({ "compose": { "text": "x".repeat(65537) } })),
            too_long("compose")
        );
        assert_eq!(
            run(json!({ "openUrl": format!("https://e.com/{}", "a".repeat(2048)) })),
            too_long("openUrl")
        );
    }

    #[test]
    fn opens_only_http_urls_in_their_parsed_form() {
        for url in ["file:///etc/passwd", "javascript:alert(1)", "example.com", "data:,x"] {
            assert_eq!(run(json!({ "openUrl": url })), Err(OutputProblem::Url), "{url}");
        }
        // 似た文字のホスト名は punycode になる。
        let o = run(json!({ "openUrl": "https://\u{0430}pple.com/" })).unwrap();
        assert_eq!(o.open_url.as_deref(), Some("https://xn--pple-43d.com/"));
        let o = run(json!({ "openUrl": "https://e.com/a\u{202e}b" })).unwrap();
        assert!(o.open_url.unwrap().is_ascii());
    }

    #[test]
    fn rejects_shapes_that_are_not_objects() {
        for bad in [r#""s""#, "1", "[]", r#"{"message":1}"#, r#"{"compose":"x"}"#] {
            assert_eq!(
                parse(bad, ALL, ActionTarget::Note),
                Err(OutputProblem::Invalid),
                "{bad}"
            );
        }
    }
}
```

実装:

```rust
//! 操作の戻り値の検証(Issue #559)。権限の無い項目が 1 つでもあれば、何も適用しない。

use super::manifest::{ActionTarget, PluginPermission};
use serde::{Deserialize, Serialize};
use specta::Type;

const MAX_MESSAGE_CHARS: usize = 500;
const MAX_URL_CHARS: usize = 2048;
const MAX_BYTES: usize = 64 * 1024;

/// 投稿欄の置き換え。無い項目は変えない。`cw` の空文字は CW を外す。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ComposeText {
    pub text: Option<String>,
    pub cw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "code", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OutputProblem {
    Invalid,
    Permission { field: String },
    TooLong { field: String },
    Url,
    NotCompose,
}

#[derive(Debug, Default, PartialEq)]
pub struct Output {
    pub message: Option<String>,
    pub clipboard: Option<String>,
    pub open_url: Option<String>,
    pub compose: Option<ComposeText>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    message: Option<String>,
    clipboard: Option<String>,
    open_url: Option<String>,
    compose: Option<ComposeText>,
}

pub fn parse(
    json: &str,
    permissions: &[PluginPermission],
    target: ActionTarget,
) -> Result<Output, OutputProblem> {
    // 配列は、serde が構造体として読めてしまうので、先にオブジェクトだけにする。
    let map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).map_err(|_| OutputProblem::Invalid)?;
    let raw: Raw = serde_json::from_value(serde_json::Value::Object(map))
        .map_err(|_| OutputProblem::Invalid)?;
    let need = |used: bool, p: PluginPermission, field: &str| {
        if used && !permissions.contains(&p) {
            Err(OutputProblem::Permission {
                field: field.into(),
            })
        } else {
            Ok(())
        }
    };
    need(
        raw.clipboard.is_some(),
        PluginPermission::ClipboardWrite,
        "clipboard",
    )?;
    need(raw.open_url.is_some(), PluginPermission::UrlOpen, "openUrl")?;
    if raw.compose.is_some() && target != ActionTarget::Compose {
        return Err(OutputProblem::NotCompose);
    }
    let fits = |ok: bool, field: &str| {
        if ok {
            Ok(())
        } else {
            Err(OutputProblem::TooLong {
                field: field.into(),
            })
        }
    };
    if let Some(m) = &raw.message {
        fits(m.chars().count() <= MAX_MESSAGE_CHARS, "message")?;
    }
    if let Some(c) = &raw.clipboard {
        fits(c.len() <= MAX_BYTES, "clipboard")?;
    }
    if let Some(c) = &raw.compose {
        let len = |s: &Option<String>| s.as_ref().map_or(0, String::len);
        fits(len(&c.text) + len(&c.cw) <= MAX_BYTES, "compose")?;
    }
    let open_url = match raw.open_url {
        Some(url) => {
            fits(url.chars().count() <= MAX_URL_CHARS, "openUrl")?;
            let parsed = reqwest::Url::parse(&url).map_err(|_| OutputProblem::Url)?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(OutputProblem::Url);
            }
            // 解析し直した形を見せて、それを開く(見た目と行き先を一致させる)。
            Some(parsed.to_string())
        }
        None => None,
    };
    Ok(Output {
        message: raw.message,
        clipboard: raw.clipboard,
        open_url,
        compose: raw.compose,
    })
}
```

`mod.rs` に `pub mod approval;` `pub mod install;` `pub mod output;` を足す(`approval.rs` / `install.rs` は次の Step で作るので、ここでは `output` だけ先に足す)。

Run: `cargo test --lib plugin::output` → PASS

- [ ] **Step 2: ダイアログの文言を足す**

`native_text.rs` の `NativeText` に足す。

```rust
    // プラグインの承認と URL の確認(Issue #559)。画面が乗っ取られても偽れないように、Rust が出す。
    pub plugin_add_title: &'static str,
    pub plugin_replace_title: &'static str,
    pub plugin_more_title: &'static str,
    pub plugin_replace_note: &'static str,
    pub plugin_version: &'static str,
    pub plugin_warning: &'static str,
    pub plugin_destructive: &'static str,
    pub plugin_write: &'static str,
    pub plugin_read: &'static str,
    pub plugin_permissions: &'static str,
    pub plugin_perm_clipboard: &'static str,
    pub plugin_perm_url: &'static str,
    pub plugin_none: &'static str,
    pub plugin_add_ok: &'static str,
    pub plugin_cancel: &'static str,
    pub plugin_url_title: &'static str,
    pub plugin_url_question: &'static str,
    pub plugin_url_ok: &'static str,
```

`JA` に足す。

```rust
    plugin_add_title: "プラグインの追加",
    plugin_replace_title: "プラグインの置き換え",
    plugin_more_title: "プラグインの権限の追加",
    plugin_replace_note: "同じ ID のプラグインを置き換えます。保存領域は引き継ぎます。",
    plugin_version: "バージョン",
    plugin_warning: "投稿できるプラグインは、フォロワー限定などの内容を公開で投稿できます。URL を開けるプラグインは、URL に内容を入れて外へ送れます。信頼できるものだけを追加してください。",
    plugin_destructive: "注意が必要な書き込み",
    plugin_write: "書き込み",
    plugin_read: "参照",
    plugin_permissions: "端末の操作",
    plugin_perm_clipboard: "クリップボードに書き込む",
    plugin_perm_url: "URL を開く",
    plugin_none: "なし",
    plugin_add_ok: "追加する",
    plugin_cancel: "やめる",
    plugin_url_title: "URL を開く",
    plugin_url_question: "プラグインが、次の URL を開こうとしています。",
    plugin_url_ok: "開く",
```

`i18n_guard.rs` の `PERMANENT` の `native_text.rs` の `Allowed::Literals` に、上の日本語のリテラルをすべて足す(`"やめる"` は既にある)。

- [ ] **Step 3: `approval.rs`(テストが先)**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::settings::InstalledPlugin;

    fn manifest(id: &str, api: &[&str], permissions: &[PluginPermission]) -> Manifest {
        Manifest {
            id: id.into(),
            name: "Name".into(),
            version: "1.0".into(),
            description: String::new(),
            author: String::new(),
            permissions: permissions.to_vec(),
            api: api.iter().map(|s| s.to_string()).collect(),
            actions: vec![],
        }
    }

    fn installed() -> PluginsSettings {
        let mut p = PluginsSettings::default();
        p.installed.insert(
            "a".into(),
            InstalledPlugin {
                enabled: true,
                permissions: vec![PluginPermission::UrlOpen],
                api: vec!["notes/show".into(), "clips/add-note".into()],
            },
        );
        p
    }

    /// spec の「承認ダイアログ」の表。
    #[test]
    fn asks_as_the_spec_table_says() {
        use ApprovalKind::*;
        let now = installed();
        let same = manifest("a", &["notes/show"], &[]);
        assert_eq!(required(&now, None, &manifest("b", &[], &[])), Some(Add));
        assert_eq!(required(&now, None, &same), Some(Replace));
        assert_eq!(required(&now, Some("a"), &same), None);
        assert_eq!(
            required(&now, Some("a"), &manifest("a", &["notes/delete"], &[])),
            Some(More)
        );
        assert_eq!(
            required(
                &now,
                Some("a"),
                &manifest("a", &[], &[PluginPermission::ClipboardWrite])
            ),
            Some(More)
        );
        assert_eq!(required(&now, Some("a"), &manifest("b", &[], &[])), Some(Add));
        assert_eq!(required(&now, Some("b"), &same), Some(Replace));
        assert_eq!(required(&now, Some("c"), &manifest("c", &[], &[])), Some(Add));
    }

    #[test]
    fn dialog_lists_everything_and_separates_destructive_writes() {
        let m = manifest(
            "a",
            &["notes/show", "notes/create", "notes/delete"],
            &[PluginPermission::ClipboardWrite],
        );
        let req = request(ApprovalKind::Add, &m);
        assert_eq!(req.read, vec!["notes/show"]);
        assert_eq!(req.write, vec!["notes/create"]);
        assert_eq!(req.destructive, vec!["notes/delete"]);
        let text = dialog_text(&req, UiLocale::Ja);
        for part in ["Name", "1.0", "notes/show", "notes/create", "notes/delete"] {
            assert!(text.body.contains(part), "{part}: {}", text.body);
        }
        // 長い一覧で画面からはみ出ても見えるように、注意書きと危険なものを先に出す。
        let at = |s: &str| text.body.find(s).unwrap();
        assert!(at("notes/delete") < at("notes/create"));
        assert!(at("信頼できるもの") < at("notes/delete"));
    }
}
```

実装:

```rust
//! 追加・編集で利用者の承認が要るかの判定と、ダイアログの文(Issue #559)。

use super::endpoints::{self, Access};
use super::manifest::{Manifest, PluginPermission};
use super::settings::PluginsSettings;
use crate::domain::UiLocale;
use crate::native_text::native_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalKind {
    Add,
    Replace,
    /// 編集で、承認済みより増える。
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub kind: ApprovalKind,
    pub name: String,
    pub version: String,
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub destructive: Vec<String>,
    pub permissions: Vec<PluginPermission>,
}

pub struct DialogText {
    pub title: &'static str,
    pub body: String,
    pub ok: &'static str,
    pub cancel: &'static str,
}

/// `original` は編集前の `id`(追加は `None`)。
pub fn required(
    current: &PluginsSettings,
    original: Option<&str>,
    m: &Manifest,
) -> Option<ApprovalKind> {
    let existing = current.installed.get(&m.id);
    if original == Some(m.id.as_str()) {
        return match existing {
            Some(e)
                if m.api.iter().all(|a| e.api.contains(a))
                    && m.permissions.iter().all(|p| e.permissions.contains(p)) =>
            {
                None
            }
            Some(_) => Some(ApprovalKind::More),
            None => Some(ApprovalKind::Add),
        };
    }
    Some(if existing.is_some() {
        ApprovalKind::Replace
    } else {
        ApprovalKind::Add
    })
}

pub fn request(kind: ApprovalKind, m: &Manifest) -> ApprovalRequest {
    let mut req = ApprovalRequest {
        kind,
        name: m.name.clone(),
        version: m.version.clone(),
        read: vec![],
        write: vec![],
        destructive: vec![],
        permissions: m.permissions.clone(),
    };
    for name in &m.api {
        let list = match endpoints::lookup(name) {
            Some(e) if e.access == Access::Read => &mut req.read,
            _ if endpoints::is_destructive(name) => &mut req.destructive,
            _ => &mut req.write,
        };
        list.push(name.clone());
    }
    req
}

pub fn dialog_text(req: &ApprovalRequest, locale: UiLocale) -> DialogText {
    let t = native_text(locale);
    let or_none = |items: &[String]| {
        if items.is_empty() {
            t.plugin_none.to_string()
        } else {
            items.join(", ")
        }
    };
    let permissions: Vec<String> = req
        .permissions
        .iter()
        .map(|p| {
            match p {
                PluginPermission::ClipboardWrite => t.plugin_perm_clipboard,
                PluginPermission::UrlOpen => t.plugin_perm_url,
            }
            .to_string()
        })
        .collect();
    let mut body = format!("{}\n{}: {}\n", req.name, t.plugin_version, req.version);
    if req.kind == ApprovalKind::Replace {
        body.push_str(&format!("{}\n", t.plugin_replace_note));
    }
    body.push_str(&format!("\n{}\n", t.plugin_warning));
    if !req.destructive.is_empty() {
        body.push_str(&format!(
            "\n{}:\n{}\n",
            t.plugin_destructive,
            req.destructive.join("\n")
        ));
    }
    body.push_str(&format!(
        "\n{}: {}\n{}: {}\n{}: {}",
        t.plugin_write,
        or_none(&req.write),
        t.plugin_read,
        or_none(&req.read),
        t.plugin_permissions,
        or_none(&permissions),
    ));
    DialogText {
        title: match req.kind {
            ApprovalKind::Add => t.plugin_add_title,
            ApprovalKind::Replace => t.plugin_replace_title,
            ApprovalKind::More => t.plugin_more_title,
        },
        body,
        ok: t.plugin_add_ok,
        cancel: t.plugin_cancel,
    }
}
```

- [ ] **Step 4: `install.rs`(テストが先)**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::approval::ApprovalKind;
    use std::cell::RefCell;

    fn env() -> (PluginFiles, SettingsStore) {
        let dir =
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4()));
        (PluginFiles::new(dir), SettingsStore::new_in_memory())
    }

    fn source(id: &str, api: &str) -> String {
        format!(
            "/* @tsumugi {{\"apiVersion\":1,\"id\":\"{id}\",\"name\":\"N\",\"version\":\"1\",\"api\":[{api}]}} */\n"
        )
    }

    #[test]
    fn denying_saves_nothing() {
        let (files, settings) = env();
        let r = install(&files, &settings, &source("a", ""), None, |_| false).unwrap();
        assert_eq!(r, None);
        assert!(files.read_source("a").is_err());
        assert!(settings.load_plugins().installed.is_empty());
    }

    #[test]
    fn a_bad_header_never_asks() {
        let (files, settings) = env();
        let r = install(&files, &settings, "nope", None, |_| panic!("asked"));
        assert!(matches!(r, Err(InstallError::Header(_))));
    }

    #[test]
    fn adds_enabled_with_the_approved_scope_and_shrinks_on_edit() {
        let (files, settings) = env();
        let asked = RefCell::new(Vec::new());
        let approve = |r: &ApprovalRequest| {
            asked.borrow_mut().push(r.kind);
            true
        };
        let two = source("a", "\"notes/show\",\"notes/create\"");
        assert_eq!(
            install(&files, &settings, &two, None, approve).unwrap(),
            Some("a".into())
        );
        assert!(settings.load_plugins().installed["a"].enabled);
        settings.set_plugin_enabled("a", false).unwrap();

        let one = source("a", "\"notes/show\"");
        install(&files, &settings, &one, Some("a"), approve).unwrap();
        let p = settings.load_plugins().installed["a"].clone();
        assert_eq!(p.api, vec!["notes/show".to_string()]);
        assert!(!p.enabled, "編集は、無効のままにする");

        install(&files, &settings, &two, Some("a"), approve).unwrap();
        assert_eq!(*asked.borrow(), vec![ApprovalKind::Add, ApprovalKind::More]);
        assert_eq!(files.read_source("a").unwrap(), two);
    }

    #[test]
    fn replacing_by_add_keeps_storage_and_enables() {
        let (files, settings) = env();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        files
            .storage_set("a", "k", serde_json::json!(1), &Default::default())
            .unwrap();
        settings.set_plugin_enabled("a", false).unwrap();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        assert!(settings.load_plugins().installed["a"].enabled);
        assert_eq!(files.storage_get("a", "k").unwrap(), serde_json::json!(1));
    }

    #[test]
    fn uninstall_removes_code_storage_and_state() {
        let (files, settings) = env();
        install(&files, &settings, &source("a", ""), None, |_| true).unwrap();
        uninstall(&files, &settings, "a").unwrap();
        assert!(files.read_source("a").is_err());
        assert!(settings.load_plugins().installed.is_empty());
    }
}
```

実装:

```rust
//! プラグインの追加・編集・削除(Issue #559)。ヘッダーの検証と承認を通ったものだけを保存する。
//! コードは実行しない。

use super::approval::{self, ApprovalRequest};
use super::manifest::{self, HeaderProblem};
use super::settings::InstalledPlugin;
use super::store::PluginFiles;
use crate::store::SettingsStore;

#[derive(Debug)]
pub enum InstallError {
    Header(HeaderProblem),
    File,
    Settings(crate::error::Error),
}

pub fn install(
    files: &PluginFiles,
    settings: &SettingsStore,
    source: &str,
    original: Option<&str>,
    approve: impl FnOnce(&ApprovalRequest) -> bool,
) -> Result<Option<String>, InstallError> {
    let m = manifest::parse(source).map_err(InstallError::Header)?;
    let current = settings.load_plugins();
    if let Some(kind) = approval::required(&current, original, &m) {
        if !approve(&approval::request(kind, &m)) {
            return Ok(None);
        }
    }
    // 編集は有効・無効を変えない。追加(置き換えを含む)は有効にする。
    let enabled = if original == Some(m.id.as_str()) {
        current.installed.get(&m.id).is_none_or(|p| p.enabled)
    } else {
        true
    };
    // コードを先に書く。設定の保存に失敗しても、実行できる範囲は「ヘッダーと承認の両方にあるもの」。
    files.write_source(&m.id, source).map_err(|e| {
        log::warn!("plugin: failed to write {}: {e}", m.id);
        InstallError::File
    })?;
    settings
        .put_plugin(
            &m.id,
            InstalledPlugin {
                enabled,
                permissions: m.permissions.clone(),
                api: m.api.clone(),
            },
        )
        .map_err(InstallError::Settings)?;
    Ok(Some(m.id))
}

pub fn uninstall(
    files: &PluginFiles,
    settings: &SettingsStore,
    id: &str,
) -> Result<(), InstallError> {
    // 確定点は設定の保存。ファイルの削除に失敗しても、実行はできない。
    settings
        .remove_plugin(id)
        .map_err(InstallError::Settings)?;
    if let Err(e) = files.remove(id) {
        log::warn!("plugin: failed to remove the files of {id}: {e}");
    }
    Ok(())
}
```

- [ ] **Step 5: テストを通してコミット**

Run: `cargo test --lib plugin:: && cargo test --lib i18n_guard`
Expected: PASS

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src
git commit -m "feat(plugin): 承認を取ってから追加し、戻り値を検証する (#559)"
```

---

### Task 9: コマンドと配線

**Files:**
- Create: `src-tauri/src/commands/plugin.rs`
- Modify: `src-tauri/src/commands/mod.rs`(`pub mod plugin;`)
- Modify: `src-tauri/src/state.rs`(`plugin_runtime`、`plugin_files`、`with_plugins_dir`)
- Modify: `src-tauri/src/lib.rs`(`collect_commands!`、`setup` の `AppState` 組み立て)
- Modify: `src-tauri/src/domain/ui_message.rs`
- Modify: `src-tauri/src/plugin/mod.rs`(`#![allow(dead_code)]` を外す)
- Modify: `frontend/src/lib/uiMessage.ts`, `frontend/messages/ja.json`
- Regenerate: `frontend/src/bindings/tauri.gen.ts`

**Interfaces:**
- Consumes: Task 1〜8 のすべて、`commands::mute::read_file_bytes(&AppHandle, &str) -> Result<Vec<u8>>`、`file_dialogs::{pick_one, Filter}`、`AppState::client_for`、`AppState::host_token`
- Produces(画面が使う生成バインディング):
  - `getPlugins(): PluginList`
  - `setPluginsEnabled(enabled): PluginList`
  - `addPluginFromFile(): PluginList | null`
  - `savePlugin(originalId: string | null, source: string): PluginList | null`
  - `getPluginSource(id): string`
  - `removePlugin(id): PluginList`
  - `setPluginEnabled(id, enabled): PluginList`
  - `runPluginAction(accountId, pluginId, actionId, target: PluginTarget): PluginRunResult`
  - `PluginList = { enabled: boolean; plugins: PluginInfo[] }`
  - `PluginInfo = { id, name, version, author, description, enabled, permissions, apiRead, apiWrite, actions: PluginAction[], problem: UiMessage | null }`
  - `PluginTarget = { type: "note", noteId } | { type: "user", userId } | { type: "compose", text, cw }`
  - `PluginRunResult = { message: string | null, compose: ComposeText | null }`

- [ ] **Step 1: `UiMessage` を足す**

`domain/ui_message.rs` の `UiMessage` の末尾に足す。型は `plugin` の各モジュールから `use` する。

```rust
    // プラグイン(Issue #559)
    PluginHeader {
        problem: HeaderProblem,
    },
    /// ファイルを読めない、書けない、UTF-8 でない
    PluginFile,
    /// 全体スイッチかプラグインが無効、または操作が無い
    PluginDisabled,
    PluginBusy,
    PluginCancelled,
    PluginPanicked {
        name: String,
    },
    /// 構文エラーや例外。`detail` はスクリプト由来なので、画面では文章としてだけ出す。
    PluginScript {
        name: String,
        detail: String,
    },
    PluginLimit {
        name: String,
        limit: PluginLimit,
    },
    PluginResult {
        name: String,
        problem: OutputProblem,
    },
```

同じファイルに足す。

```rust
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PluginLimit {
    ScriptTime,
    TotalTime,
    Memory,
    ApiCalls,
}
```

`domain/mod.rs` の再公開に `PluginLimit` を足す(`UiMessage` の再公開と同じ書き方)。

- [ ] **Step 2: `AppState` に持たせる**

`state.rs` のフィールドに足す。

```rust
    /// プラグイン(Issue #559)の実行スレッドと、コード・保存領域の置き場。
    pub plugin_runtime: Arc<crate::plugin::runtime::PluginRuntime>,
    pub plugin_files: Arc<crate::plugin::store::PluginFiles>,
```

構築する場所(struct literal)で、`cache_dir` から仮の置き場を作る。

```rust
            plugin_runtime: Default::default(),
            plugin_files: Arc::new(crate::plugin::store::PluginFiles::new(
                cache_dir.join("plugins"),
            )),
```

`with_speech_core` の次に足す。

```rust
    /// プラグインの置き場(app_data_dir/plugins)。
    pub fn with_plugins_dir(mut self, dir: std::path::PathBuf) -> Self {
        self.plugin_files = Arc::new(crate::plugin::store::PluginFiles::new(dir));
        self
    }
```

`lib.rs` の `setup` の `AppState::new(..)` のチェーンに足す。

```rust
                    .with_plugins_dir(
                        app.path().app_data_dir().expect("no app data dir").join("plugins"),
                    )
```

- [ ] **Step 3: コマンドの失敗するテストを書く**

`commands/plugin.rs` の `mod tests`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SettingsStore;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn state() -> AppState {
        let dir =
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4()));
        let s = AppState::new_for_test(SettingsStore::new_in_memory()).with_plugins_dir(dir);
        s.register_test_account("a1");
        s
    }

    fn source(api: &str, on: &str, body: &str) -> String {
        format!(
            "/* @tsumugi {{\"apiVersion\":1,\"id\":\"p\",\"name\":\"P\",\"version\":\"1\",\"api\":[{api}],\"actions\":[{{\"id\":\"go\",\"on\":\"{on}\",\"label\":\"Go\"}}]}} */\ntsumugi.action('go', async (input) => {{ {body} }});"
        )
    }

    fn add(s: &AppState, src: &str) {
        s.settings.set_plugins_enabled(true).unwrap();
        install::install(&s.plugin_files, &s.settings, src, None, |_| true)
            .unwrap()
            .unwrap();
    }

    async fn run(s: &AppState, target: PluginTarget) -> Result<Output> {
        run_action(
            s,
            tokio::runtime::Handle::current(),
            "a1",
            "p",
            "go",
            target,
        )
        .await
        .map(|(_, output)| output)
    }

    fn code(r: Result<Output>) -> UiMessage {
        match r {
            Err(Error::Localized(m)) => m,
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetches_the_note_and_passes_the_listed_fields() {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/show"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "n1", "createdAt": "2026-12-14T00:00:00.000Z", "text": "hello",
                "visibility": "public", "user": { "id": "u", "username": "a" }
            })))
            .mount(&mock)
            .await;
        let s = state();
        s.set_test_api_base(mock.uri());
        add(&s, &source("", "note", "return { message: input.note.text }"));
        let out = run(&s, PluginTarget::Note { note_id: "n1".into() })
            .await
            .unwrap();
        assert_eq!(out.message.as_deref(), Some("hello"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_when_the_switch_or_the_plugin_is_off() {
        let s = state();
        add(&s, &source("", "compose", "return {}"));
        let compose = || PluginTarget::Compose {
            text: String::new(),
            cw: String::new(),
        };
        assert!(run(&s, compose()).await.is_ok());
        s.settings.set_plugin_enabled("p", false).unwrap();
        assert_eq!(code(run(&s, compose()).await), UiMessage::PluginDisabled);
        s.settings.set_plugin_enabled("p", true).unwrap();
        s.settings.set_plugins_enabled(false).unwrap();
        assert_eq!(code(run(&s, compose()).await), UiMessage::PluginDisabled);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_a_target_that_does_not_match_the_action() {
        let s = state();
        add(&s, &source("", "compose", "return {}"));
        assert_eq!(
            code(run(&s, PluginTarget::User { user_id: "u".into() }).await),
            UiMessage::PluginDisabled
        );
    }

    /// ディスク上のコードが書き換わっても、承認した範囲を超えない。
    #[tokio::test(flavor = "multi_thread")]
    async fn api_outside_the_approved_scope_is_refused() {
        let mock = MockServer::start().await;
        let s = state();
        s.set_test_api_base(mock.uri());
        add(&s, &source("", "compose", "return {}"));
        s.plugin_files
            .write_source(
                "p",
                &source(
                    "\"notes/create\"",
                    "compose",
                    "await tsumugi.api('notes/create', { visibility: 'public', text: 'x' })",
                ),
            )
            .unwrap();
        let r = run(
            &s,
            PluginTarget::Compose {
                text: String::new(),
                cw: String::new(),
            },
        )
        .await;
        assert!(matches!(code(r), UiMessage::PluginScript { .. }));
        assert!(mock.received_requests().await.unwrap().is_empty());
    }

    /// 更新で呼べる API が減っても、一覧は出て、理由が分かり、削除できる。
    #[test]
    fn a_plugin_that_no_longer_validates_is_listed_with_the_reason() {
        let s = state();
        add(&s, &source("", "note", "return {}"));
        s.plugin_files
            .write_source("p", &source("\"gone/endpoint\"", "note", "return {}"))
            .unwrap();
        let l = list(&s);
        assert_eq!(l.plugins.len(), 1);
        assert_eq!(l.plugins[0].id, "p");
        assert!(l.plugins[0].actions.is_empty());
        assert!(matches!(
            l.plugins[0].problem,
            Some(UiMessage::PluginHeader { .. })
        ));
        install::uninstall(&s.plugin_files, &s.settings, "p").unwrap();
        assert!(list(&s).plugins.is_empty());
    }
}
```

- [ ] **Step 4: コマンドを実装する**

`commands/plugin.rs`(テストの上):

```rust
//! プラグインのコマンド(Issue #559)。全体スイッチと権限は、ここと `plugin/` で確かめる。
//! クリップボードと URL は Rust 側で扱い、画面には `message` と `compose` だけを返す。

use crate::commands::app::current_ui_locale;
use crate::domain::{PluginLimit, UiMessage};
use crate::error::{Error, Result};
use crate::plugin::approval::{self, ApprovalRequest};
use crate::plugin::engine::{Limits, RunError};
use crate::plugin::host::{PluginHost, MAX_RESPONSE_BYTES};
use crate::plugin::install::{self, InstallError};
use crate::plugin::manifest::{
    self, ActionTarget, PluginAction, PluginPermission, MAX_SOURCE_BYTES,
};
use crate::plugin::output::{self, ComposeText, Output};
use crate::plugin::{dto, endpoints};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, Window};

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub enabled: bool,
    pub permissions: Vec<PluginPermission>,
    pub api_read: Vec<String>,
    pub api_write: Vec<String>,
    pub actions: Vec<PluginAction>,
    /// 読めない、ヘッダーが今は通らない、などの理由。あるときは実行できない。
    pub problem: Option<UiMessage>,
}

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginList {
    pub enabled: bool,
    pub plugins: Vec<PluginInfo>,
}

#[derive(Debug, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PluginTarget {
    Note { note_id: String },
    User { user_id: String },
    Compose { text: String, cw: String },
}

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginRunResult {
    pub message: Option<String>,
    pub compose: Option<ComposeText>,
}

pub(crate) fn list(state: &AppState) -> PluginList {
    let settings = state.settings.load_plugins();
    let plugins = settings
        .installed
        .iter()
        .map(|(id, installed)| {
            let mut info = PluginInfo {
                id: id.clone(),
                name: id.clone(),
                version: String::new(),
                author: String::new(),
                description: String::new(),
                enabled: installed.enabled,
                permissions: vec![],
                api_read: vec![],
                api_write: vec![],
                actions: vec![],
                problem: None,
            };
            let parsed = state
                .plugin_files
                .read_source(id)
                .map_err(|_| UiMessage::PluginFile)
                .and_then(|s| {
                    manifest::parse(&s).map_err(|problem| UiMessage::PluginHeader { problem })
                });
            match parsed {
                Ok(m) if m.id == *id => {
                    let (read, write): (Vec<_>, Vec<_>) = m.api.into_iter().partition(|a| {
                        endpoints::lookup(a)
                            .is_some_and(|e| e.access == endpoints::Access::Read)
                    });
                    info.name = m.name;
                    info.version = m.version;
                    info.author = m.author;
                    info.description = m.description;
                    info.permissions = m.permissions;
                    info.api_read = read;
                    info.api_write = write;
                    info.actions = m.actions;
                }
                Ok(_) => info.problem = Some(UiMessage::PluginFile),
                Err(problem) => info.problem = Some(problem),
            }
            info
        })
        .collect();
    PluginList {
        enabled: settings.enabled,
        plugins,
    }
}

fn run_error(name: &str, e: RunError) -> Error {
    let name = name.to_string();
    let limit = |limit| UiMessage::PluginLimit {
        name: name.clone(),
        limit,
    };
    match e {
        RunError::Script(detail) => UiMessage::PluginScript {
            name,
            detail: detail.chars().take(500).collect(),
        },
        RunError::ScriptTimeout => limit(PluginLimit::ScriptTime),
        RunError::TotalTimeout => limit(PluginLimit::TotalTime),
        RunError::Memory => limit(PluginLimit::Memory),
        RunError::ApiLimit => limit(PluginLimit::ApiCalls),
        RunError::Cancelled => UiMessage::PluginCancelled,
        RunError::Busy => UiMessage::PluginBusy,
        RunError::Panicked => UiMessage::PluginPanicked { name },
    }
    .into()
}

/// 操作を 1 回実行し、検証した戻り値を返す。戻り値は `(プラグイン名, Output)`。
pub(crate) async fn run_action(
    state: &AppState,
    io: tokio::runtime::Handle,
    account_id: &str,
    plugin_id: &str,
    action_id: &str,
    target: PluginTarget,
) -> Result<(String, Output)> {
    // 先に登録してから設定を読む。無効化は「設定を書いてから中断」なので、取りこぼさない。
    let ticket = state.plugin_runtime.register(plugin_id);
    let settings = state.settings.load_plugins();
    let disabled = || Error::from(UiMessage::PluginDisabled);
    let installed = settings
        .installed
        .get(plugin_id)
        .filter(|p| settings.enabled && p.enabled)
        .ok_or_else(disabled)?;
    let source = state
        .plugin_files
        .read_source(plugin_id)
        .map_err(|_| Error::from(UiMessage::PluginFile))?;
    let m = manifest::parse(&source)
        .map_err(|problem| Error::from(UiMessage::PluginHeader { problem }))?;
    let on = match target {
        PluginTarget::Note { .. } => ActionTarget::Note,
        PluginTarget::User { .. } => ActionTarget::User,
        PluginTarget::Compose { .. } => ActionTarget::Compose,
    };
    if m.id != plugin_id || !m.actions.iter().any(|a| a.id == action_id && a.on == on) {
        return Err(disabled());
    }

    let client = state.client_for(account_id)?;
    let (host_name, _) = state.host_token(account_id)?;
    let fetch = |endpoint: &'static str, body: Value| {
        let client = client.clone();
        async move {
            client
                .post_limited(endpoint, &body, MAX_RESPONSE_BYTES)
                .await
        }
    };
    let input = match target {
        PluginTarget::Note { note_id } => {
            let raw = fetch("notes/show", json!({ "noteId": note_id })).await?;
            json!({ "note": dto::note_input(raw, &host_name)? })
        }
        PluginTarget::User { user_id } => {
            let raw = fetch("users/show", json!({ "userId": user_id })).await?;
            json!({ "user": dto::user_input(raw, &host_name)? })
        }
        PluginTarget::Compose { text, cw } => json!({ "compose": { "text": text, "cw": cw } }),
    };

    // ヘッダーにあり、かつ利用者が承認したものだけ。
    let allowed = m
        .api
        .iter()
        .filter(|a| installed.api.contains(a))
        .cloned()
        .collect();
    let permissions: Vec<PluginPermission> = m
        .permissions
        .iter()
        .filter(|p| installed.permissions.contains(p))
        .copied()
        .collect();
    let host = Arc::new(PluginHost::new(
        client,
        io,
        state.plugin_files.clone(),
        plugin_id.to_string(),
        allowed,
        ticket.cancel.clone(),
    ));
    let result = state
        .plugin_runtime
        .run(
            &ticket,
            source,
            action_id.to_string(),
            input.to_string(),
            host,
            Limits::default(),
        )
        .await
        .map_err(|e| run_error(&m.name, e))?;
    // 実行中に無効にされていたら、結果も適用しない。
    if ticket.cancel.is_cancelled() {
        return Err(UiMessage::PluginCancelled.into());
    }
    let output = output::parse(&result, &permissions, on).map_err(|problem| {
        Error::from(UiMessage::PluginResult {
            name: m.name.clone(),
            problem,
        })
    })?;
    Ok((m.name, output))
}

/// Rust 側の OS ダイアログで確認する。画面の中の確認では、画面が乗っ取られると偽れる。
fn confirm(app: &AppHandle, title: &str, body: String, ok: &str, cancel: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    app.dialog()
        .message(body)
        .title(title)
        .buttons(MessageDialogButtons::OkCancelCustom(
            ok.into(),
            cancel.into(),
        ))
        .blocking_show()
}

fn install_error(e: InstallError) -> Error {
    match e {
        InstallError::Header(problem) => UiMessage::PluginHeader { problem }.into(),
        InstallError::File => UiMessage::PluginFile.into(),
        InstallError::Settings(e) => e,
    }
}

/// 承認を取って保存する。承認されなければ `None`。ダイアログが待つので、ブロッキングスレッドで動かす。
async fn install_with_dialog(
    app: AppHandle,
    source: String,
    original: Option<String>,
) -> Result<Option<PluginList>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let locale = current_ui_locale(&state);
        let approve = |req: &ApprovalRequest| {
            let t = approval::dialog_text(req, locale);
            confirm(&app, t.title, t.body, t.ok, t.cancel)
        };
        let id = install::install(
            &state.plugin_files,
            &state.settings,
            &source,
            original.as_deref(),
            approve,
        )
        .map_err(install_error)?;
        Ok(id.map(|id| {
            // 古いコードの実行を止める。
            state.plugin_runtime.cancel_plugin(&id);
            list(&state)
        }))
    })
    .await
    .map_err(|e| Error::Invalid(format!("plugin install task failed: {e}")))?
}

#[tauri::command]
#[specta::specta]
pub async fn get_plugins(state: State<'_, AppState>) -> Result<PluginList> {
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn set_plugins_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<PluginList> {
    state.settings.set_plugins_enabled(enabled)?;
    if !enabled {
        state.plugin_runtime.cancel_all();
    }
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn add_plugin_from_file(app: AppHandle, window: Window) -> Result<Option<PluginList>> {
    use crate::file_dialogs::{pick_one, Filter};
    let filters = [Filter {
        name: "JavaScript",
        extensions: &["js"],
    }];
    let Some(picked) = pick_one(&window, &filters) else {
        return Ok(None);
    };
    let bytes = crate::commands::mute::read_file_bytes(&app, &picked.to_string()).await?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(UiMessage::PluginHeader {
            problem: manifest::HeaderProblem::TooLarge,
        }
        .into());
    }
    let source = String::from_utf8(bytes).map_err(|_| Error::from(UiMessage::PluginFile))?;
    install_with_dialog(app, source, None).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_plugin(
    app: AppHandle,
    original_id: Option<String>,
    source: String,
) -> Result<Option<PluginList>> {
    install_with_dialog(app, source, original_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_plugin_source(state: State<'_, AppState>, id: String) -> Result<String> {
    if !state.settings.load_plugins().installed.contains_key(&id) {
        return Err(UiMessage::PluginDisabled.into());
    }
    state
        .plugin_files
        .read_source(&id)
        .map_err(|_| UiMessage::PluginFile.into())
}

#[tauri::command]
#[specta::specta]
pub async fn remove_plugin(state: State<'_, AppState>, id: String) -> Result<PluginList> {
    state.settings.remove_plugin(&id)?;
    state.plugin_runtime.cancel_plugin(&id);
    install::uninstall(&state.plugin_files, &state.settings, &id).map_err(install_error)?;
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn set_plugin_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<PluginList> {
    state.settings.set_plugin_enabled(&id, enabled)?;
    if !enabled {
        state.plugin_runtime.cancel_plugin(&id);
    }
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn run_plugin_action(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    plugin_id: String,
    action_id: String,
    target: PluginTarget,
) -> Result<PluginRunResult> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    use tauri_plugin_opener::OpenerExt;
    let (name, out) = run_action(
        &state,
        tokio::runtime::Handle::current(),
        &account_id,
        &plugin_id,
        &action_id,
        target,
    )
    .await?;
    let failed = |e: String| {
        Error::from(UiMessage::PluginScript {
            name: name.clone(),
            detail: e,
        })
    };
    if let Some(text) = out.clipboard {
        app.clipboard()
            .write_text(text)
            .map_err(|e| failed(e.to_string()))?;
    }
    if let Some(url) = out.open_url {
        let locale = current_ui_locale(&state);
        let ask = app.clone();
        let shown = url.clone();
        let plugin = name.clone();
        let ok = tauri::async_runtime::spawn_blocking(move || {
            let t = crate::native_text::native_text(locale);
            confirm(
                &ask,
                t.plugin_url_title,
                format!("{}\n{}\n\n{}", plugin, t.plugin_url_question, shown),
                t.plugin_url_ok,
                t.plugin_cancel,
            )
        })
        .await
        .map_err(|e| failed(e.to_string()))?;
        if ok {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| failed(e.to_string()))?;
        }
    }
    Ok(PluginRunResult {
        message: out.message,
        compose: out.compose,
    })
}
```

`current_ui_locale` は `commands/app.rs` の関数(可視性が足りなければ `pub(crate)` にする)。`dto::note_input` の `serde_json::Error` は `?` で `Error::Api` になる。

`commands/mod.rs` に `pub mod plugin;`、`lib.rs` の `collect_commands!` の末尾に 8 つを足す。

```rust
            commands::plugin::get_plugins,
            commands::plugin::set_plugins_enabled,
            commands::plugin::add_plugin_from_file,
            commands::plugin::save_plugin,
            commands::plugin::get_plugin_source,
            commands::plugin::remove_plugin,
            commands::plugin::set_plugin_enabled,
            commands::plugin::run_plugin_action,
```

`plugin/mod.rs` の `#![allow(dead_code)]` とそのコメントを消し、警告が出た未使用の項目を消すか `#[cfg(test)]` にする。

- [ ] **Step 5: 画面の文言を足す**

`frontend/messages/ja.json` に足す。

```json
  "error_plugin_file": "プラグインのファイルを読み書きできません",
  "error_plugin_disabled": "この操作は今は使えません",
  "error_plugin_busy": "実行待ちが多すぎます。少し待ってから試してください",
  "error_plugin_cancelled": "プラグインの実行を中断しました",
  "error_plugin_panicked": "{{name}}: 実行中に内部エラーが起きました",
  "error_plugin_script": "{{name}}: {{detail}}",
  "error_plugin_limit_script_time": "{{name}}: 実行時間の上限を超えました",
  "error_plugin_limit_total_time": "{{name}}: 全体の時間の上限を超えました",
  "error_plugin_limit_memory": "{{name}}: メモリの上限を超えました",
  "error_plugin_limit_api_calls": "{{name}}: API の呼び出し回数の上限を超えました",
  "error_plugin_result_invalid": "{{name}}: 戻り値の形が正しくありません",
  "error_plugin_result_permission": "{{name}}: 権限の無い戻り値があります({{field}})",
  "error_plugin_result_too_long": "{{name}}: 戻り値が長すぎます({{field}})",
  "error_plugin_result_url": "{{name}}: 開ける URL は http か https だけです",
  "error_plugin_result_not_compose": "{{name}}: compose を返せるのは投稿欄の操作だけです",
  "error_plugin_header_too_large": "プラグインのファイルが大きすぎます(256 KiB まで)",
  "error_plugin_header_missing": "先頭に /* @tsumugi … */ のヘッダーがありません",
  "error_plugin_header_json": "ヘッダーの JSON を読めません: {{detail}}",
  "error_plugin_header_api_version": "対応していない apiVersion です",
  "error_plugin_header_id": "id は、小文字の英数字とハイフンで 64 文字までにしてください",
  "error_plugin_header_text": "ヘッダーの {{field}} が空か、長すぎるか、使えない文字を含みます",
  "error_plugin_header_permission": "知らない権限です: {{name}}",
  "error_plugin_header_too_many_api": "api は {{max}} 個までです",
  "error_plugin_header_api": "呼べない API です: {{name}}",
  "error_plugin_header_too_many_actions": "actions は {{max}} 個までです",
  "error_plugin_header_action": "actions の id か on が正しくありません",
```

`frontend/src/lib/uiMessage.ts` に、`mmlReasonText` と同じ形の関数を足す。

```ts
/// プラグインのヘッダーを受け付けない理由の文。
export function pluginHeaderText(problem: HeaderProblem): string {
  switch (problem.code) {
    case "tooLarge":
      return t("error_plugin_header_too_large");
    case "missing":
      return t("error_plugin_header_missing");
    case "json":
      return t("error_plugin_header_json", { detail: problem.detail });
    case "apiVersion":
      return t("error_plugin_header_api_version");
    case "id":
      return t("error_plugin_header_id");
    case "text":
      return t("error_plugin_header_text", { field: problem.field });
    case "permission":
      return t("error_plugin_header_permission", { name: problem.name });
    case "tooManyApi":
      return t("error_plugin_header_too_many_api", { max: problem.max });
    case "api":
      return t("error_plugin_header_api", { name: problem.name });
    case "tooManyActions":
      return t("error_plugin_header_too_many_actions", { max: problem.max });
    case "action":
      return t("error_plugin_header_action");
  }
}

function pluginLimitText(name: string, limit: PluginLimit): string {
  switch (limit) {
    case "scriptTime":
      return t("error_plugin_limit_script_time", { name });
    case "totalTime":
      return t("error_plugin_limit_total_time", { name });
    case "memory":
      return t("error_plugin_limit_memory", { name });
    case "apiCalls":
      return t("error_plugin_limit_api_calls", { name });
  }
}

function pluginResultText(name: string, problem: OutputProblem): string {
  switch (problem.code) {
    case "invalid":
      return t("error_plugin_result_invalid", { name });
    case "permission":
      return t("error_plugin_result_permission", { name, field: problem.field });
    case "tooLong":
      return t("error_plugin_result_too_long", { name, field: problem.field });
    case "url":
      return t("error_plugin_result_url", { name });
    case "notCompose":
      return t("error_plugin_result_not_compose", { name });
  }
}
```

`uiMessageText` の `switch (msg.code)` に足す。

```ts
    case "pluginHeader":
      return pluginHeaderText(msg.problem);
    case "pluginFile":
      return t("error_plugin_file");
    case "pluginDisabled":
      return t("error_plugin_disabled");
    case "pluginBusy":
      return t("error_plugin_busy");
    case "pluginCancelled":
      return t("error_plugin_cancelled");
    case "pluginPanicked":
      return t("error_plugin_panicked", { name: msg.name });
    case "pluginScript":
      return t("error_plugin_script", { name: msg.name, detail: msg.detail });
    case "pluginLimit":
      return pluginLimitText(msg.name, msg.limit);
    case "pluginResult":
      return pluginResultText(msg.name, msg.problem);
```

型の `import` に `HeaderProblem`、`OutputProblem`、`PluginLimit` を足す。

- [ ] **Step 6: テストを通し、バインディングを作り直す**

```bash
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G cargo test
cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings
cd ../frontend && pnpm check && pnpm test
```

Expected: すべて PASS。`git diff --stat` に `frontend/src/bindings/tauri.gen.ts` があり、`runPluginAction` が含まれる。`generates_frontend_bindings`(引数名にパスが無いことの検査を含む)も PASS。

- [ ] **Step 7: コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cd ..
git add src-tauri/src frontend/src/bindings frontend/src/lib/uiMessage.ts frontend/messages/ja.json
git commit -m "feat(plugin): プラグインの追加と実行のコマンドを足す (#559)"
```

---

### Task 10: 画面の状態と通知

**Files:**
- Create: `frontend/src/lib/plugins.svelte.ts`, `frontend/src/lib/plugins.test.ts`
- Create: `frontend/src/ui/PluginNotice.svelte`, `frontend/src/ui/PluginNotice.test.ts`
- Modify: `frontend/src/App.svelte`(`onMount` と末尾)

**Interfaces:**
- Consumes: Task 9 の `commands.getPlugins` / `commands.runPluginAction`、型 `PluginInfo` / `PluginList` / `PluginTarget` / `PluginRunResult`(すべて `lib/ipc` から)
- Produces:
  - `plugins`(`$state`: `{ enabled, list, notice, running }`)
  - `applyPluginList(l: PluginList): void`、`loadPlugins(): Promise<void>`
  - `actionsFor(on: "note" | "user" | "compose"): PluginMenuItem[]`、`PluginMenuItem = { key, pluginId, actionId, label, pluginName }`
  - `isRunning(key: string): boolean`、`notify(text: string, error: boolean): void`、`dismissNotice(): void`
  - `runPlugin(accountId: string, item: PluginMenuItem, target: PluginTarget): Promise<PluginRunResult | null>`(失敗と二重実行は `null`)

- [ ] **Step 1: 失敗するテストを書く**

`lib/plugins.test.ts`:

```ts
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PluginInfo } from "../bindings/tauri.gen";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { plugins, actionsFor, runPlugin } = await import("./plugins.svelte");

const info = (over: Partial<PluginInfo> = {}): PluginInfo => ({
  id: "p",
  name: "P",
  version: "1",
  author: "",
  description: "",
  enabled: true,
  permissions: [],
  apiRead: [],
  apiWrite: [],
  actions: [{ id: "a", on: "note", label: "A" }],
  problem: null,
  ...over,
});
const item = { key: "p/a", pluginId: "p", actionId: "a", label: "A", pluginName: "P" };
const target = { type: "note", noteId: "n" } as const;

beforeEach(() => {
  invokeMock.mockReset();
  plugins.enabled = true;
  plugins.list = [];
  plugins.notice = null;
  plugins.running = [];
});

describe("actionsFor", () => {
  it("有効で問題の無いプラグインの、対象が合う操作だけを返す", () => {
    plugins.list = [
      info(),
      info({ id: "off", enabled: false }),
      info({ id: "bad", problem: { code: "pluginFile" } }),
      info({ id: "u", actions: [{ id: "a", on: "user", label: "U" }] }),
    ];
    expect(actionsFor("note").map((a) => a.key)).toEqual(["p/a"]);
    plugins.enabled = false;
    expect(actionsFor("note")).toEqual([]);
  });
});

describe("runPlugin", () => {
  it("実行中の同じ操作は始めない。終わったら message を通知する", async () => {
    let finish!: (v: unknown) => void;
    invokeMock.mockReturnValue(new Promise((r) => (finish = r)));
    const first = runPlugin("acc", item, target);
    expect(await runPlugin("acc", item, target)).toBeNull();
    finish({ message: "done", compose: null });
    await first;
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(plugins.notice).toMatchObject({ text: "done", error: false });
    expect(plugins.running).toEqual([]);
  });

  it("失敗はエラーとして通知する", async () => {
    invokeMock.mockRejectedValue({ kind: "localized", message: { code: "pluginBusy" } });
    expect(await runPlugin("acc", item, target)).toBeNull();
    expect(plugins.notice?.error).toBe(true);
    expect(plugins.notice?.text).toContain("実行待ち");
    expect(plugins.running).toEqual([]);
  });
});
```

`ui/PluginNotice.test.ts`(冒頭の `vi.mock` の並びは上と同じものを書く):

```ts
const { plugins, notify } = await import("../lib/plugins.svelte");
const { default: PluginNotice } = await import("./PluginNotice.svelte");

afterEach(() => {
  cleanup();
  plugins.notice = null;
});

describe("PluginNotice", () => {
  it("プラグインの文字列は、HTML にせず文字のまま出して、閉じられる", async () => {
    const { findByTestId, queryByTestId, getByTitle } = render(PluginNotice);
    notify("<b>x</b>", true);
    const box = await findByTestId("plugin-notice");
    expect(box.textContent).toContain("<b>x</b>");
    expect(box.querySelector("b")).toBeNull();
    await fireEvent.click(getByTitle("閉じる"));
    expect(queryByTestId("plugin-notice")).toBeNull();
  });
});
```

`cleanup`、`fireEvent`、`render` は `@testing-library/svelte` から、`afterEach`、`describe`、`expect`、`it`、`vi` は `vitest` から import する。

Run: `cd frontend && npx vitest run src/lib/plugins.test.ts src/ui/PluginNotice.test.ts`
Expected: FAIL(`plugins.svelte` が無い)

- [ ] **Step 2: 実装する**

`lib/plugins.svelte.ts`:

```ts
// プラグイン(Issue #559)の画面側の状態。一覧はメニューの組み立てに使う。
// 有効かどうかと権限の確認は Rust 側が行うので、ここは表示のためだけに持つ。
import {
  commands,
  unwrap,
  type PluginInfo,
  type PluginList,
  type PluginRunResult,
  type PluginTarget,
} from "./ipc";

export interface PluginMenuItem {
  /// `プラグインID/操作ID`
  key: string;
  pluginId: string;
  actionId: string;
  label: string;
  pluginName: string;
}

export const plugins = $state<{
  enabled: boolean;
  list: PluginInfo[];
  notice: { id: number; text: string; error: boolean } | null;
  running: string[];
}>({ enabled: false, list: [], notice: null, running: [] });

let noticeId = 0;

export function applyPluginList(l: PluginList): void {
  plugins.enabled = l.enabled;
  plugins.list = l.plugins;
}

export async function loadPlugins(): Promise<void> {
  try {
    applyPluginList(await unwrap(commands.getPlugins()));
  } catch (e) {
    console.error("failed to load plugins", e);
  }
}

export function actionsFor(on: PluginTarget["type"]): PluginMenuItem[] {
  if (!plugins.enabled) return [];
  return plugins.list
    .filter((p) => p.enabled && !p.problem)
    .flatMap((p) =>
      p.actions
        .filter((a) => a.on === on)
        .map((a) => ({
          key: `${p.id}/${a.id}`,
          pluginId: p.id,
          actionId: a.id,
          label: a.label,
          pluginName: p.name,
        })),
    );
}

export function isRunning(key: string): boolean {
  return plugins.running.includes(key);
}

export function notify(text: string, error: boolean): void {
  plugins.notice = { id: ++noticeId, text, error };
}

export function dismissNotice(): void {
  plugins.notice = null;
}

export async function runPlugin(
  accountId: string,
  item: PluginMenuItem,
  target: PluginTarget,
): Promise<PluginRunResult | null> {
  if (isRunning(item.key)) return null;
  plugins.running.push(item.key);
  try {
    const result = await unwrap(
      commands.runPluginAction(accountId, item.pluginId, item.actionId, target),
    );
    if (result.message) notify(result.message, false);
    return result;
  } catch (e) {
    notify(String(e), true);
    return null;
  } finally {
    plugins.running = plugins.running.filter((k) => k !== item.key);
  }
}
```

`ui/PluginNotice.svelte`:

```svelte
<script lang="ts">
  // プラグインの結果の通知(Issue #559)。文字列はプラグイン由来なので、テキストとしてだけ出す。
  import { t } from "../lib/i18n";
  import { X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { portal } from "../lib/portal";
  import { dismissNotice, plugins } from "../lib/plugins.svelte";

  // 成功の通知は自動で消す。エラーは閉じるまで残す。
  $effect(() => {
    const n = plugins.notice;
    if (!n || n.error) return;
    const timer = setTimeout(dismissNotice, 5000);
    return () => clearTimeout(timer);
  });
</script>

{#if plugins.notice}
  <div
    class="fixed bottom-[max(1rem,var(--safe-bottom))] left-1/2 z-[1030] flex w-max max-w-[min(480px,92vw)] -translate-x-1/2 items-start gap-2 rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
    use:portal
    role={plugins.notice.error ? "alert" : "status"}
    data-testid="plugin-notice"
  >
    <span
      class="max-h-[40vh] min-w-0 overflow-y-auto whitespace-pre-wrap break-words"
      class:text-destructive={plugins.notice.error}>{plugins.notice.text}</span
    >
    <Button variant="ghost" size="icon-xs" class="flex-none" title={t("common_close")} onclick={dismissNotice}
      ><X size={12} /></Button
    >
  </div>
{/if}
```

`App.svelte`: import を足す。

```ts
  import PluginNotice from "./ui/PluginNotice.svelte";
  import { loadPlugins } from "./lib/plugins.svelte";
```

`onMount` の `void app.boot();` の次に `void loadPlugins();` を足す。`{#if app.errorModal}` のブロックの次に `<PluginNotice />` を足す。

- [ ] **Step 3: テストを通してコミット**

Run: `cd frontend && npx vitest run src/lib/plugins.test.ts src/ui/PluginNotice.test.ts && pnpm check && pnpm test`
Expected: PASS

```bash
git add frontend/src
git commit -m "feat(plugin): 画面の状態と結果の通知を足す (#559)"
```

---

### Task 11: 設定の欄(一覧、有効化、ファイルから追加、削除)

**Files:**
- Create: `frontend/src/ui/settings/PluginSection.svelte`, `frontend/src/ui/settings/PluginSection.test.ts`
- Modify: `frontend/src/ui/settings/sections.ts`, `frontend/src/ui/Settings.svelte`, `frontend/src/ui/settings/searchIndex.ts`, `frontend/src/ui/Settings.search.test.ts`, `frontend/messages/ja.json`

**Interfaces:**
- Consumes: Task 9 の `setPluginsEnabled` / `setPluginEnabled` / `addPluginFromFile` / `removePlugin`、Task 10 の `plugins` / `applyPluginList` / `loadPlugins`
- Produces: 設定のセクション `plugins`、アンカー `field-plugins-enabled` / `field-plugins-add` / `field-plugins-list`(常に描画する)

- [ ] **Step 1: 失敗するテストを書く**

`PluginSection.test.ts`(`vi.mock` の並びは `plugins.test.ts` と同じ):

```ts
const { default: PluginSection } = await import("./PluginSection.svelte");
const { plugins } = await import("../../lib/plugins.svelte");

const info = {
  id: "p",
  name: "あとで読む",
  version: "1.2",
  author: "me",
  description: "説明",
  enabled: true,
  permissions: ["url:open"],
  apiRead: ["notes/show"],
  apiWrite: ["clips/add-note"],
  actions: [],
  problem: null,
};
const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd);
const serve = (enabled: boolean, list: unknown[], over: Record<string, () => Promise<unknown>> = {}) =>
  invokeMock.mockImplementation((cmd: string) =>
    over[cmd] ? over[cmd]() : Promise.resolve({ enabled, plugins: list }),
  );

beforeEach(() => {
  invokeMock.mockReset();
  plugins.enabled = false;
  plugins.list = [];
});
afterEach(() => cleanup());

describe("PluginSection", () => {
  it("既定はオフで注意書きがある。一覧に権限と API を出す", async () => {
    serve(false, [info]);
    const { getByTestId, findByTestId } = render(PluginSection);
    const row = await findByTestId("plugin-p");
    expect((getByTestId("plugins-enabled") as HTMLInputElement).checked).toBe(false);
    expect(getByTestId("plugins-warning").textContent).toContain("信頼できる");
    for (const part of ["あとで読む", "1.2", "me", "説明", "notes/show", "clips/add-note", "URL を開く"]) {
      expect(row.textContent).toContain(part);
    }
  });

  it("有効化に失敗したら、チェックを戻して理由を出す", async () => {
    serve(false, [], {
      set_plugins_enabled: () => Promise.reject({ kind: "localized", message: { code: "pluginFile" } }),
    });
    const { getByTestId, findByRole } = render(PluginSection);
    const box = getByTestId("plugins-enabled") as HTMLInputElement;
    await fireEvent.click(box);
    expect((await findByRole("alert")).textContent).toContain("読み書き");
    expect(box.checked).toBe(false);
  });

  it("削除は確認してから", async () => {
    serve(true, [info]);
    const { findByTestId, getByText } = render(PluginSection);
    await fireEvent.click(await findByTestId("plugin-remove-p"));
    expect(calls("remove_plugin")).toHaveLength(0);
    await fireEvent.click(getByText("削除する"));
    await waitFor(() => expect(calls("remove_plugin")[0][1]).toEqual({ id: "p" }));
  });
});
```

Run: `npx vitest run src/ui/settings/PluginSection.test.ts`
Expected: FAIL(コンポーネントが無い)

- [ ] **Step 2: 文言を足す**

`ja.json`(キーは `_one` などの複数形の接尾辞で終えない):

```json
  "settings_section_plugins": "プラグイン(実験的)",
  "settings_plugins_help": "小さなスクリプトで、ノート、ユーザー、投稿欄の操作を増やせます。",
  "settings_plugins_warning": "投稿できるプラグインは、フォロワー限定などの内容を公開で投稿できます。URL を開けるプラグインは、URL に内容を入れて外へ送れます。自分で書いたものか、信頼できるものだけを追加してください。",
  "settings_plugins_enable": "プラグインを有効にする",
  "settings_plugins_enable_item": "{{name}} を有効にする",
  "settings_plugins_add_file": "ファイルから追加",
  "settings_plugins_empty": "追加したプラグインはありません",
  "settings_plugins_version": "バージョン {{version}}",
  "settings_plugins_author": "作者 {{author}}",
  "settings_plugins_permissions": "権限: {{list}}",
  "settings_plugins_api_read": "参照: {{list}}",
  "settings_plugins_api_write": "書き込み: {{list}}",
  "settings_plugins_perm_clipboard": "クリップボードに書き込む",
  "settings_plugins_perm_url": "URL を開く",
  "settings_plugins_remove_title": "プラグインの削除",
  "settings_plugins_remove_confirm": "「{{name}}」を削除します。コードと保存領域が消えます。",
  "settings_plugins_remove_action": "削除する",
```

- [ ] **Step 3: 実装する**

`PluginSection.svelte`:

```svelte
<script lang="ts">
  import { t } from "../../lib/i18n";
  import { onMount } from "svelte";
  import { commands, unwrap, type PluginInfo, type PluginList, type PluginPermission } from "../../lib/ipc";
  import { applyPluginList, loadPlugins, plugins } from "../../lib/plugins.svelte";
  import { uiMessageText } from "../../lib/uiMessage";
  import { Button } from "$lib/components/ui/button";
  import ConfirmDialog from "../ConfirmDialog.svelte";

  let busy = $state(false);
  let err = $state<string | null>(null);
  let removing = $state<PluginInfo | null>(null);

  onMount(() => void loadPlugins());

  /// `f` の戻り値が一覧なら反映する。`null` は、利用者がやめた場合。
  async function run(f: () => Promise<PluginList | null>): Promise<boolean> {
    err = null;
    busy = true;
    try {
      const l = await f();
      if (l) applyPluginList(l);
      return true;
    } catch (e) {
      err = String(e);
      return false;
    } finally {
      busy = false;
    }
  }

  async function toggleAll(e: Event) {
    // await の後は e.currentTarget が null になるので、先に要素を持っておく。
    const el = e.currentTarget as HTMLInputElement;
    if (!(await run(() => unwrap(commands.setPluginsEnabled(el.checked))))) el.checked = plugins.enabled;
  }

  async function toggleOne(p: PluginInfo, e: Event) {
    const el = e.currentTarget as HTMLInputElement;
    if (!(await run(() => unwrap(commands.setPluginEnabled(p.id, el.checked))))) el.checked = p.enabled;
  }

  function addFile() {
    return run(() => unwrap(commands.addPluginFromFile()));
  }

  async function confirmRemove() {
    const p = removing;
    removing = null;
    if (p) await run(() => unwrap(commands.removePlugin(p.id)));
  }

  function permissionText(p: PluginPermission): string {
    return p === "clipboard:write" ? t("settings_plugins_perm_clipboard") : t("settings_plugins_perm_url");
  }

  function meta(p: PluginInfo): string {
    return [
      p.version && t("settings_plugins_version", { version: p.version }),
      p.author && t("settings_plugins_author", { author: p.author }),
    ]
      .filter(Boolean)
      .join(" / ");
  }
</script>

<section>
  <h3 class="mb-2 mt-0 text-base font-semibold">{t("settings_section_plugins")}</h3>
  <p class="mb-3.5 mt-0 text-sm text-muted-foreground">{t("settings_plugins_help")}</p>
  <p class="mb-3.5 mt-0 rounded-lg border border-border bg-muted px-2.5 py-2 text-sm" data-testid="plugins-warning">
    {t("settings_plugins_warning")}
  </p>

  <label id="field-plugins-enabled" class="mb-2 flex items-center gap-2 text-sm">
    <input type="checkbox" data-testid="plugins-enabled" checked={plugins.enabled} disabled={busy} onchange={toggleAll} />
    {t("settings_plugins_enable")}
  </label>

  {#if err}
    <p class="mb-2 mt-0 whitespace-pre-wrap break-words text-sm text-destructive" role="alert">{err}</p>
  {/if}

  <div id="field-plugins-add" class="mb-3.5 flex flex-wrap gap-2">
    <Button size="sm" variant="outline" disabled={busy} onclick={addFile} data-testid="plugins-add-file">
      {t("settings_plugins_add_file")}
    </Button>
  </div>

  <div id="field-plugins-list">
    {#if plugins.list.length === 0}
      <p class="m-0 text-sm text-muted-foreground">{t("settings_plugins_empty")}</p>
    {:else}
      <ul class="m-0 flex list-none flex-col gap-2 p-0">
        {#each plugins.list as p (p.id)}
          <li class="rounded-lg border border-border px-2.5 py-2 text-sm" data-testid={`plugin-${p.id}`}>
            <div class="flex items-center gap-2">
              <input
                type="checkbox"
                aria-label={t("settings_plugins_enable_item", { name: p.name })}
                data-testid={`plugin-enabled-${p.id}`}
                checked={p.enabled}
                disabled={busy}
                onchange={(e) => toggleOne(p, e)}
              />
              <span class="min-w-0 flex-1 break-words font-semibold">{p.name}</span>
              <Button
                size="sm"
                variant="ghost"
                class="flex-none text-destructive"
                disabled={busy}
                onclick={() => (removing = p)}
                data-testid={`plugin-remove-${p.id}`}>{t("common_delete")}</Button
              >
            </div>
            {#if meta(p)}<p class="m-0 text-xs text-muted-foreground">{meta(p)}</p>{/if}
            {#if p.description}<p class="m-0 break-words">{p.description}</p>{/if}
            {#if p.problem}<p class="m-0 break-words text-destructive">{uiMessageText(p.problem)}</p>{/if}
            {#if p.permissions.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_permissions", { list: p.permissions.map(permissionText).join(", ") })}
              </p>
            {/if}
            {#if p.apiWrite.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_api_write", { list: p.apiWrite.join(", ") })}
              </p>
            {/if}
            {#if p.apiRead.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_api_read", { list: p.apiRead.join(", ") })}
              </p>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

{#if removing}
  <ConfirmDialog
    title={t("settings_plugins_remove_title")}
    message={t("settings_plugins_remove_confirm", { name: removing.name })}
    confirmLabel={t("settings_plugins_remove_action")}
    danger
    z={1020}
    onConfirm={confirmRemove}
    onCancel={() => (removing = null)}
  />
{/if}
```

`sections.ts` の `mcp` の次に足す。

```ts
  plugins: () => t("settings_section_plugins"),
```

`Settings.svelte`: `import PluginSection from "./settings/PluginSection.svelte";` を足し、`nav` の `...(isMobilePlatform ? [] : (["mcp"] as const)),` の次に `"plugins",`、`sections` スニペットに次を足す。

```svelte
  {:else if active === "plugins"}
    <PluginSection />
```

`searchIndex.ts` の `mcp` の行の次に足す。

```ts
  { section: "plugins", fieldLabel: () => t("settings_plugins_enable"), anchorId: "field-plugins-enabled" },
  { section: "plugins", fieldLabel: () => t("settings_plugins_add_file"), anchorId: "field-plugins-add" },
  { section: "plugins", fieldLabel: () => t("settings_section_plugins"), anchorId: "field-plugins-list" },
```

`Settings.search.test.ts` の `SECTION_COMPONENTS` に足す。

```ts
  plugins: [[() => import("./settings/PluginSection.svelte")]],
```

- [ ] **Step 4: テストを通してコミット**

Run: `npx vitest run src/ui/settings/PluginSection.test.ts src/ui/Settings && pnpm check && pnpm lint && pnpm test`
Expected: PASS

```bash
git add frontend/src frontend/messages
git commit -m "feat(plugin): 設定にプラグインの欄を足す (#559)"
```

---

### Task 12: コードのエディター

**Files:**
- Create: `frontend/src/ui/settings/JsEditor.svelte`, `frontend/src/ui/settings/PluginEditor.svelte`, `frontend/src/ui/settings/PluginEditor.test.ts`
- Create: `frontend/src/lib/pluginTemplate.txt`
- Modify: `frontend/src/ui/settings/PluginSection.svelte`, `frontend/src/ui/settings/searchIndex.ts`, `frontend/messages/ja.json`, `frontend/package.json`, `frontend/pnpm-lock.yaml`, `frontend/vite.config.ts`
- Modify: `src-tauri/src/plugin/manifest.rs`(雛形の検証テスト)

**Interfaces:**
- Consumes: Task 9 の `savePlugin(originalId, source)`(`null` = 承認されなかった)、`getPluginSource(id)`
- Produces: `PluginEditor` の props `{ originalId: string | null; initial: string; onclose: () => void }`

- [ ] **Step 1: 依存と雛形**

```bash
cd frontend && pnpm add @codemirror/lang-javascript @codemirror/language @lezer/highlight
```

`vite.config.ts` の `optimizeDeps.include` に `"@codemirror/language"`、`"@codemirror/lang-javascript"`、`"@lezer/highlight"` を足す。

`lib/pluginTemplate.txt`(ASCII だけ。`?raw` で読み、Rust のテストも同じファイルを検証する):

```js
/* @tsumugi
{ "apiVersion": 1,
  "id": "my-plugin", "name": "My plugin", "version": "1.0.0",
  "api": [],
  "actions": [{ "id": "hello", "on": "note", "label": "Say hello" }] }
*/
tsumugi.action("hello", async ({ note }) => {
  return { message: note.text ?? "" };
});
```

`manifest.rs` の `mod tests` に足す。

```rust
    /// エディターの雛形は、そのまま追加できる。
    #[test]
    fn the_editor_template_is_valid() {
        let m = parse(include_str!("../../../frontend/src/lib/pluginTemplate.txt")).unwrap();
        assert_eq!(m.id, "my-plugin");
    }
```

Run: `cd src-tauri && cargo test --lib plugin::manifest` → PASS

- [ ] **Step 2: 失敗するテストを書く**

`PluginEditor.test.ts`(`vi.mock` の並びは `plugins.test.ts` と同じ):

```ts
import { EditorView } from "@codemirror/view";

const { default: PluginEditor } = await import("./PluginEditor.svelte");
const { app } = await import("../../lib/store.svelte");

const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd);

function type(text: string) {
  const view = EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-editor")!)!;
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
}

function open(onclose = vi.fn()) {
  const r = render(PluginEditor, { originalId: null, initial: "start", onclose });
  return { ...r, onclose };
}

beforeEach(() => invokeMock.mockReset());
afterEach(() => cleanup());

describe("PluginEditor", () => {
  it("行番号があり、保存すると入力したコードを送って閉じる", async () => {
    invokeMock.mockResolvedValue({ enabled: true, plugins: [] });
    const { getByTestId, onclose } = open();
    expect(document.querySelector(".cm-lineNumbers")).not.toBeNull();
    type("new code");
    await fireEvent.click(getByTestId("plugin-save"));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(calls("save_plugin")[0][1]).toEqual({ originalId: null, source: "new code" });
  });

  it("承認されなければ開いたまま、ヘッダーの誤りは下に出す", async () => {
    invokeMock.mockResolvedValueOnce(null);
    const { getByTestId, findByRole, onclose } = open();
    await fireEvent.click(getByTestId("plugin-save"));
    await waitFor(() => expect(calls("save_plugin")).toHaveLength(1));
    expect(onclose).not.toHaveBeenCalled();

    invokeMock.mockRejectedValue({
      kind: "localized",
      message: { code: "pluginHeader", problem: { code: "missing" } },
    });
    await fireEvent.click(getByTestId("plugin-save"));
    expect((await findByRole("alert")).textContent).toContain("@tsumugi");
    expect(onclose).not.toHaveBeenCalled();
  });

  it("変更が無ければすぐ閉じ、あれば破棄を確認する", async () => {
    const first = open();
    await fireEvent.click(first.getByText("キャンセル"));
    expect(first.onclose).toHaveBeenCalled();
    cleanup();

    const second = open();
    type("changed");
    await fireEvent.click(second.getByText("キャンセル"));
    expect(second.onclose).not.toHaveBeenCalled();
    await fireEvent.click(second.getByText("破棄する"));
    expect(second.onclose).toHaveBeenCalled();
  });

  /// モバイルの戻る操作は、履歴を 1 つ消費する。確認で残った後の次の戻るでも、
  /// 下の設定画面が閉じて書きかけが消えないようにする。
  it("モバイルで、戻る操作を 2 回しても確認が出る", async () => {
    const before = app.ui.uiMode;
    app.ui.uiMode = "mobile";
    try {
      const { findByText, queryByText, getAllByRole, onclose } = open();
      type("changed");
      history.back();
      await findByText("破棄する");
      const confirm = getAllByRole("dialog").at(-1)!;
      await fireEvent.click(within(confirm).getByText("キャンセル"));
      await waitFor(() => expect(queryByText("破棄する")).toBeNull());
      await new Promise((r) => setTimeout(r, 50));
      history.back();
      await findByText("破棄する");
      expect(onclose).not.toHaveBeenCalled();
    } finally {
      app.ui.uiMode = before;
    }
  });
});
```

`within` も `@testing-library/svelte` から import する。

Run: `npx vitest run src/ui/settings/PluginEditor.test.ts` → FAIL

- [ ] **Step 3: 実装する**

`JsEditor.svelte`:

```svelte
<script lang="ts">
  // プラグインのコード欄(Issue #559)。CodeMirror 6 に、行番号と JavaScript の色分けを足したもの。
  // `value` はマウント時の文書になり、その後は編集した内容を書き戻すだけ。
  import { onMount } from "svelte";
  import { EditorState } from "@codemirror/state";
  import { EditorView, keymap, lineNumbers } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
  import { javascript } from "@codemirror/lang-javascript";
  import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
  import { tags } from "@lezer/highlight";

  let { value = $bindable(""), ariaLabel }: { value: string; ariaLabel: string } = $props();

  let host = $state<HTMLDivElement>();

  const highlight = HighlightStyle.define([
    { tag: [tags.keyword, tags.bool, tags.null], color: "var(--accent)" },
    { tag: [tags.string, tags.number], color: "color-mix(in srgb, var(--accent) 50%, var(--text))" },
    { tag: tags.comment, color: "var(--text-dim)", fontStyle: "italic" },
  ]);
  const theme = EditorView.theme({
    "&": { fontSize: "0.75rem", color: "var(--text)" },
    ".cm-scroller": {
      fontFamily: "var(--font-mono, ui-monospace, SFMono-Regular, Menlo, Consolas, monospace)",
      lineHeight: "1.5",
      height: "50vh",
    },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-gutters": { backgroundColor: "transparent", color: "var(--text-dim)", border: "none" },
  });

  onMount(() => {
    if (!host) return;
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(),
          history(),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          javascript(),
          syntaxHighlighting(highlight),
          theme,
          EditorView.contentAttributes.of({
            "aria-label": ariaLabel,
            autocapitalize: "off",
            autocorrect: "off",
            spellcheck: "false",
          }),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) value = u.state.doc.toString();
          }),
        ],
      }),
    });
    return () => view.destroy();
  });
</script>

<div class="overflow-hidden rounded border border-border bg-muted" bind:this={host}></div>
```

`PluginEditor.svelte`:

```svelte
<script lang="ts">
  import { t } from "../../lib/i18n";
  import { commands, unwrap } from "../../lib/ipc";
  import { app } from "../../lib/store.svelte";
  import { applyPluginList } from "../../lib/plugins.svelte";
  import { pushModalHistory } from "../../lib/modalHistory";
  import { Button } from "$lib/components/ui/button";
  import Modal from "../Modal.svelte";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import JsEditor from "./JsEditor.svelte";

  let {
    originalId,
    initial,
    onclose,
  }: { originalId: string | null; initial: string; onclose: () => void } = $props();

  // 開いた時点の内容だけを使う(エディターは開くたびに作り直される)。
  // svelte-ignore state_referenced_locally
  let source = $state(initial);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let confirmDiscard = $state(false);
  let historyGuard = $state(0);

  function requestClose() {
    if (busy) return;
    if (source !== initial) confirmDiscard = true;
    else onclose();
  }

  // 戻る操作で消費された履歴は Modal が積み直さないので、残ると決めたら自分で積む。
  // 積まないと、次の戻るが下の設定画面を閉じて、書きかけが消える。
  $effect(() => {
    if (historyGuard === 0 || !app.useMobileUi()) return;
    return pushModalHistory(requestClose);
  });

  function keepEditing() {
    confirmDiscard = false;
    historyGuard += 1;
  }

  async function save() {
    busy = true;
    err = null;
    try {
      const list = await unwrap(commands.savePlugin(originalId, source));
      // null は、承認されなかった場合。書いた内容は残す。
      if (list) {
        applyPluginList(list);
        onclose();
      }
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  title={originalId ? t("settings_plugins_editor_edit") : t("settings_plugins_editor_new")}
  onclose={requestClose}
  width="720px"
>
  <JsEditor bind:value={source} ariaLabel={t("settings_plugins_editor_label")} />
  {#if err}
    <p class="mb-0 mt-2 whitespace-pre-wrap break-words text-sm text-destructive" role="alert">{err}</p>
  {/if}
  <div class="mt-3 flex justify-end gap-2">
    <Button variant="outline" onclick={requestClose}>{t("common_cancel")}</Button>
    <Button onclick={save} disabled={busy} data-testid="plugin-save">{t("common_save")}</Button>
  </div>
</Modal>

{#if confirmDiscard}
  <ConfirmDialog
    message={t("settings_plugins_discard_confirm")}
    confirmLabel={t("settings_plugins_discard")}
    danger
    z={1020}
    onConfirm={onclose}
    onCancel={keepEditing}
  />
{/if}
```

`ja.json`:

```json
  "settings_plugins_add_code": "コードを書いて追加",
  "settings_plugins_editor_new": "プラグインを追加",
  "settings_plugins_editor_edit": "プラグインを編集",
  "settings_plugins_editor_label": "プラグインのコード",
  "settings_plugins_discard_confirm": "保存していない変更を破棄しますか?",
  "settings_plugins_discard": "破棄する",
```

`PluginSection.svelte` に足す。

```ts
  import PluginEditor from "./PluginEditor.svelte";
  import template from "../../lib/pluginTemplate.txt?raw";

  let editing = $state<{ originalId: string | null; initial: string } | null>(null);

  async function edit(p: PluginInfo) {
    err = null;
    try {
      editing = { originalId: p.id, initial: await unwrap(commands.getPluginSource(p.id)) };
    } catch (e) {
      err = String(e);
    }
  }
```

「ファイルから追加」の次のボタン:

```svelte
    <Button
      size="sm"
      variant="outline"
      disabled={busy}
      onclick={() => (editing = { originalId: null, initial: template })}
      data-testid="plugins-add-code">{t("settings_plugins_add_code")}</Button
    >
```

一覧の削除ボタンの前:

```svelte
              <Button
                size="sm"
                variant="ghost"
                class="flex-none"
                disabled={busy}
                onclick={() => edit(p)}
                data-testid={`plugin-edit-${p.id}`}>{t("common_edit")}</Button
              >
```

末尾:

```svelte
{#if editing}
  <PluginEditor originalId={editing.originalId} initial={editing.initial} onclose={() => (editing = null)} />
{/if}
```

`searchIndex.ts` の `plugins` に足す。

```ts
  { section: "plugins", fieldLabel: () => t("settings_plugins_add_code"), anchorId: "field-plugins-add" },
```

- [ ] **Step 4: テストを通してコミット**

Run: `pnpm check && pnpm lint && pnpm test && pnpm build`
Expected: PASS。`messageRules` と `noHardcodedJapanese` も PASS。npm の依存のライセンス検査は `pnpm build`(Vite の `thirdPartyLicenses`)でしか走らないので、依存を足したこのタスクで必ず実行する。

```bash
git add frontend src-tauri/src/plugin/manifest.rs
git commit -m "feat(plugin): プラグインのコードをエディターで書けるようにする (#559)"
```

---

### Task 13: ノートとユーザーのメニュー

**Files:**
- Modify: `frontend/src/ui/NoteMenu.svelte`, `frontend/src/ui/NoteMenu.test.ts`
- Modify: `frontend/src/ui/UserMenu.svelte`, `frontend/src/ui/UserMenu.test.ts`, `frontend/src/ui/ProfileModal.svelte`
- Modify: `frontend/src/ui/NoteCard.svelte`, `frontend/src/lib/popoverPosition.ts`, `frontend/src/lib/popoverPosition.test.ts`

**Interfaces:**
- Consumes: Task 10 の `actionsFor` / `isRunning` / `runPlugin` / `PluginMenuItem`
- Produces:
  - `popoverPosition.clampMenuTop(top: number, menuHeight: number, bottom: number): number`
  - `UserMenu` の props `pluginItems?: PluginMenuItem[]`、`onplugin?: (item: PluginMenuItem) => void`

- [ ] **Step 1: 失敗するテストを書く**

`NoteMenu.test.ts` に足す。

```ts
const { plugins } = await import("../lib/plugins.svelte");

describe("プラグインの操作(Issue #559)", () => {
  beforeEach(() => {
    plugins.enabled = true;
    plugins.running = [];
    plugins.notice = null;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "note", label: "Do it" }],
      },
    ];
  });
  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
  });

  it("ノートの ID を渡して実行し、メニューを閉じる", async () => {
    // マウント時の翻訳可否の問い合わせには、実行結果を返さない。
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === "run_plugin_action" ? { message: null, compose: null } : null),
    );
    const onclose = vi.fn();
    const { getByText } = render(NoteMenu, { accountId: "acc1", note, onclose });
    await fireEvent.click(getByText("Do it"));
    expect(onclose).toHaveBeenCalled();
    expect(calls("run_plugin_action")[0][1]).toEqual({
      accountId: "acc1",
      pluginId: "p",
      actionId: "a",
      target: { type: "note", noteId: "n1" },
    });
  });

  it("操作が無ければ出さない", () => {
    plugins.list = [];
    const { queryByText } = render(NoteMenu, { accountId: "acc1", note, onclose: () => {} });
    expect(queryByText("Do it")).toBeNull();
  });
});
```

`UserMenu.test.ts` に足す(そのファイルの `render` の書き方に合わせる)。

```ts
  it("プラグインの操作を出し、押すと呼び出し側に渡す", async () => {
    const onplugin = vi.fn();
    const item = { key: "p/a", pluginId: "p", actionId: "a", label: "Do it", pluginName: "P" };
    const { getByText } = render(UserMenu, { pluginItems: [item], onplugin });
    await fireEvent.click(getByText("Do it"));
    expect(onplugin).toHaveBeenCalledWith(item);
  });
```

`popoverPosition.test.ts` に足す。

```ts
describe("clampMenuTop", () => {
  it("下に収まれば位置を変えず、はみ出す分だけ上げ、上端より上には出さない", () => {
    expect(clampMenuTop(100, 200, 800)).toBe(100);
    expect(clampMenuTop(700, 200, 800)).toBe(592);
    expect(clampMenuTop(700, 900, 800)).toBe(8);
  });
});
```

Run: `npx vitest run src/ui/NoteMenu.test.ts src/ui/UserMenu.test.ts src/lib/popoverPosition.test.ts` → FAIL

- [ ] **Step 2: 実装する**

`popoverPosition.ts`:

```ts
/// メニューの上端。`top` に置くと `bottom` を超える場合は、収まる位置まで上げる(上端は 8px)。
export function clampMenuTop(top: number, menuHeight: number, bottom: number): number {
  return Math.max(8, Math.min(top, bottom - menuHeight - 8));
}
```

`NoteMenu.svelte` の script:

```ts
  import { actionsFor, isRunning, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";

  const pluginItems = $derived(actionsFor("note"));

  function pickPlugin(item: PluginMenuItem) {
    onclose();
    void runPlugin(accountId, item, { type: "note", noteId: note.id });
  }
```

`lucide` の import に `Puzzle` を足す。メニューの最後(`canUndoRenote` のブロックの次、閉じる `</div>` の前):

```svelte
  {#if accountId && pluginItems.length > 0}
    <div class="my-1 h-px bg-border" role="separator"></div>
    <div class="max-h-[40vh] overflow-y-auto">
      {#each pluginItems as item (item.key)}
        <button
          type="button"
          class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted disabled:cursor-default disabled:opacity-50"
          title={item.pluginName}
          disabled={isRunning(item.key)}
          onclick={() => pickPlugin(item)}
        >
          <Puzzle size={16} class="flex-none" />
          <span class="min-w-0 truncate">{item.label}</span>
        </button>
      {/each}
    </div>
  {/if}
```

`UserMenu.svelte`: props に `pluginItems = []`、`onplugin = () => {}` と型を足す。

```ts
    pluginItems?: PluginMenuItem[];
    onplugin?: (item: PluginMenuItem) => void;
```

`import { isRunning, type PluginMenuItem } from "../lib/plugins.svelte";`、`Puzzle` の import を足し、`view === "root"` の最後(通報の次)に足す。

```svelte
    {#if pluginItems.length > 0}
      <div class="my-1 h-px bg-border" role="separator"></div>
      <div class="max-h-[40vh] overflow-y-auto">
        {#each pluginItems as item (item.key)}
          <button
            type="button"
            class="{ITEM} disabled:cursor-default disabled:opacity-50"
            title={item.pluginName}
            disabled={isRunning(item.key)}
            onclick={() => onplugin(item)}
          >
            <Puzzle size={16} class="flex-none" />
            <span class="min-w-0 truncate">{item.label}</span>
          </button>
        {/each}
      </div>
    {/if}
```

`ProfileModal.svelte`:

```ts
  import { actionsFor, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";

  const pluginItems = $derived(actionsFor("user"));

  function runUserPlugin(item: PluginMenuItem) {
    userMenuOpen = false;
    if (profile) void runPlugin(accountId, item, { type: "user", userId: profile.user.id });
  }
```

`<UserMenu` に `{pluginItems}` と `onplugin={runUserPlugin}` を足す。自分のプロフィールには「…」が無いので、ユーザーの操作は出ない(変えない)。

- [ ] **Step 3: 項目が増えても画面の外に出ないようにする**

`NoteCard.svelte`: `import { clampMenuTop, visibleBottom } from "../lib/popoverPosition";`(既に同じ import があれば名前を足す)。`let noteMenuH = $state(0);` を `noteMenuPos` の次に足し、ラッパーの `<div class="fixed" ...>` を次に変える。

```svelte
                <div
                  class="fixed"
                  style={`left:${noteMenuPos.left}px;top:${clampMenuTop(noteMenuPos.top, noteMenuH, visibleBottom())}px`}
                  bind:clientHeight={noteMenuH}
                  onclick={(e) => e.stopPropagation()}
                  role="presentation"
                >
```

`ProfileModal.svelte` のユーザーメニューも同じ形にする(`let userMenuH = $state(0);`、`top:${clampMenuTop(userMenuPos.top, userMenuH, visibleBottom())}px`、`bind:clientHeight={userMenuH}`)。

- [ ] **Step 4: テストを通してコミット**

Run: `pnpm check && pnpm lint && pnpm test`
Expected: PASS

```bash
git add frontend/src
git commit -m "feat(plugin): ノートとユーザーのメニューにプラグインの操作を出す (#559)"
```

---

### Task 14: 投稿欄

**Files:**
- Modify: `frontend/src/ui/ComposeBar.svelte`, `frontend/src/ui/ComposeBar.test.ts`, `frontend/messages/ja.json`

**Interfaces:**
- Consumes: Task 10 の `actionsFor` / `isRunning` / `runPlugin` / `notify`、`PluginRunResult.compose: { text: string | null, cw: string | null } | null`
- Produces: ボタン `data-testid="compose-plugins"`(`compose` の操作があるときだけ)

- [ ] **Step 1: 失敗するテストを書く**

`ComposeBar.test.ts` に足す(`import { t } from "../lib/i18n";` と `screen`、`waitFor` が無ければ足す)。

```ts
const { plugins } = await import("../lib/plugins.svelte");

describe("プラグインの操作(Issue #559)", () => {
  beforeEach(() => {
    plugins.enabled = true;
    plugins.running = [];
    plugins.notice = null;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "compose", label: "Rewrite" }],
      },
    ];
  });
  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
  });

  function mockRun(result: Promise<unknown>) {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "run_plugin_action") return result;
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
  }

  async function start() {
    const r = render(ComposeBar);
    const area = r.getByTestId("compose-textarea") as HTMLTextAreaElement;
    await fireEvent.input(area, { target: { value: "before" } });
    await fireEvent.click(r.getByTestId("compose-plugins"));
    await fireEvent.click(await waitFor(() => r.getByText("Rewrite")));
    return { ...r, area };
  }

  it("操作が無ければボタンを出さない", () => {
    plugins.list = [];
    const { queryByTestId } = render(ComposeBar);
    expect(queryByTestId("compose-plugins")).toBeNull();
  });

  it("本文と CW を置き換える", async () => {
    mockRun(Promise.resolve({ message: null, compose: { text: "after", cw: "note" } }));
    const { area, getByPlaceholderText } = await start();
    await waitFor(() => expect(area.value).toBe("after"));
    expect((getByPlaceholderText(t("compose_cw_placeholder")) as HTMLInputElement).value).toBe("note");
  });

  it("実行中に書き換えた内容は上書きしない", async () => {
    let finish!: (v: unknown) => void;
    mockRun(new Promise((r) => (finish = r)));
    const { area } = await start();
    await fireEvent.input(area, { target: { value: "typed meanwhile" } });
    finish({ message: null, compose: { text: "after", cw: null } });
    await waitFor(() => expect(plugins.notice?.error).toBe(true));
    expect(area.value).toBe("typed meanwhile");
  });
});
```

Run: `npx vitest run src/ui/ComposeBar.test.ts` → FAIL

- [ ] **Step 2: 実装する**

`ja.json`:

```json
  "compose_plugins": "プラグイン",
  "compose_plugin_changed": "実行中に投稿欄の内容が変わったので、プラグインの結果は反映しませんでした",
```

`ComposeBar.svelte` の script(`Puzzle` を `lucide` の import に足す):

```ts
  import { actionsFor, isRunning, notify, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";

  const composePluginItems = $derived(actionsFor("compose"));
  let showPluginMenu = $state(false);
  let pluginMenuTrigger = $state<HTMLElement | null>(null);
  let pluginMenuPos = $state<({ left: number } & VerticalPlacement) | null>(null);
  let destroyed = false;
  onDestroy(() => {
    destroyed = true;
  });

  function togglePluginMenu() {
    if (showPluginMenu) {
      showPluginMenu = false;
      return;
    }
    const r = pluginMenuTrigger?.getBoundingClientRect();
    if (r) {
      const left = Math.max(8, Math.min(r.left, window.innerWidth - 220 - 8));
      pluginMenuPos = { left, ...placeVertically(r, 240) };
    }
    showPluginMenu = true;
  }

  function composeSnapshot(): string {
    return JSON.stringify([accountId, text, useCw, cw, replyTo?.id ?? null, quoteOf?.id ?? null]);
  }

  async function runComposePlugin(item: PluginMenuItem) {
    showPluginMenu = false;
    if (!accountId) return;
    const before = composeSnapshot();
    const result = await runPlugin(accountId, item, { type: "compose", text, cw: useCw ? cw : "" });
    const next = result?.compose;
    if (!next) return;
    // 実行中に利用者が書き換えた(投稿した、閉じた)内容は、結果で上書きしない。
    if (destroyed || composeSnapshot() !== before) {
      notify(t("compose_plugin_changed"), true);
      return;
    }
    if (next.text != null) text = next.text;
    if (next.cw != null) {
      cw = next.cw;
      useCw = next.cw !== "";
    }
  }
```

下書きのボタンの前に足す。

```svelte
      {#if composePluginItems.length > 0}
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          title={t("compose_plugins")}
          data-testid="compose-plugins"
          bind:ref={pluginMenuTrigger}
          onclick={togglePluginMenu}
          disabled={busy || !accountId}><Puzzle size={16} class="size-4" /></Button
        >
      {/if}
```

下書きメニューのブロックの次に足す。

```svelte
{#if showPluginMenu && pluginMenuPos}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[1010]" use:portal onclick={() => (showPluginMenu = false)} role="presentation">
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed max-h-[40vh] w-[220px] overflow-y-auto rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
      style={placementStyle(pluginMenuPos.left, pluginMenuPos)}
      onclick={(e) => e.stopPropagation()}
      role="menu"
      tabindex="-1"
    >
      {#each composePluginItems as item (item.key)}
        <button
          class="block w-full truncate rounded-md px-2.5 py-[7px] text-left font-[inherit] text-sm text-foreground hover:bg-muted disabled:cursor-default disabled:opacity-50"
          type="button"
          title={item.pluginName}
          disabled={isRunning(item.key)}
          onclick={() => runComposePlugin(item)}>{item.label}</button
        >
      {/each}
    </div>
  </div>
{/if}
```

- [ ] **Step 3: テストを通してコミット**

Run: `pnpm check && pnpm lint && pnpm test`
Expected: PASS

```bash
git add frontend
git commit -m "feat(plugin): 投稿欄の本文をプラグインで書き換えられるようにする (#559)"
```

---

### Task 15: CI、ドキュメント、手動の確認

**Files:**
- Modify: `.github/workflows/test.yml`(と、Task 2 で要ると分かった場合は `release.yml`、`nightly.yml`)
- Modify: `CLAUDE.md`, `docs/guide/user-guide.md`

**Interfaces:**
- Consumes: Task 2 で記録した「`cargo tauri android build` に `BINDGEN_EXTRA_CLANG_ARGS_*` が要るか」

- [ ] **Step 1: CI の Android clippy**

`test.yml` の「cargo clippy (Android aarch64)」の `env` に足す(`cargo` を直接呼ぶので、bindgen に sysroot を教える必要がある)。

```yaml
          BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android: --sysroot=${{ steps.setup-ndk.outputs.ndk-path }}/toolchains/llvm/prebuilt/linux-x86_64/sysroot
```

- [ ] **Step 2: Android のビルド(Task 2 で要ると分かった場合だけ)**

`test.yml`、`release.yml`(2 ステップ)、`nightly.yml`(2 ステップ)の `cargo tauri android build` の `env` すべてに足す。要らないと分かった場合は、この Step を飛ばし、そう記録する。

```yaml
          BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android: --sysroot=${{ steps.setup-ndk.outputs.ndk-path }}/toolchains/llvm/prebuilt/linux-x86_64/sysroot
          BINDGEN_EXTRA_CLANG_ARGS_armv7_linux_androideabi: --sysroot=${{ steps.setup-ndk.outputs.ndk-path }}/toolchains/llvm/prebuilt/linux-x86_64/sysroot
          BINDGEN_EXTRA_CLANG_ARGS_i686_linux_android: --sysroot=${{ steps.setup-ndk.outputs.ndk-path }}/toolchains/llvm/prebuilt/linux-x86_64/sysroot
          BINDGEN_EXTRA_CLANG_ARGS_x86_64_linux_android: --sysroot=${{ steps.setup-ndk.outputs.ndk-path }}/toolchains/llvm/prebuilt/linux-x86_64/sysroot
```

- [ ] **Step 3: `CLAUDE.md`**

「src-tauri/src layout」の `mcp/` の項目の次に足す。

```markdown
- `plugin/` — プラグイン(実験的、Issue #559、設計は `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`)。利用者の JavaScript を QuickJS(`rquickjs`)で実行する。`engine.rs`(1 回の実行と上限。呼び出しのたびにランタイムを作り直す)・`runtime.rs`(専用スレッド。`rquickjs` の future は `Send` でない)・`manifest.rs`(ヘッダー)・`host.rs`(Misskey API の中継。権限と回数の確認、トークンは渡さない)・`endpoints.rs`(呼べる API の表。`scripts/gen-plugin-endpoints.py` で再生成。許可と禁止の一覧はスクリプトにある)・`output.rs`(戻り値)・`approval.rs` / `install.rs`(追加時の承認は Rust 側の OS ダイアログ)・`store.rs` / `settings.rs`。状態 `SettingsData.plugins` は**エクスポートに含めず、インポートで現在の値を維持**する。**`rquickjs` の `rust-alloc` / `allocator` feature を有効にしない**(メモリ上限が黙って効かなくなる。テストが検出する)。コマンドは `commands/plugin.rs`。
```

「Android」の節に足す。

```markdown
`rquickjs` の Android ビルドは bindgen を使う。`cargo` を直接呼ぶ場合(`cargo check --lib --target …`、clippy)は、`BINDGEN_EXTRA_CLANG_ARGS_<target>=--sysroot=<NDK>/toolchains/llvm/prebuilt/linux-x86_64/sysroot` を指定する。
```

`cargo tauri android build` にも指定が要ると分かった場合は、その旨も書く。

- [ ] **Step 4: `docs/guide/user-guide.md`**

「## キーボードショートカット」の前に足す。

````markdown
## プラグイン(実験的)

小さな JavaScript を追加して、ノート、ユーザー、投稿欄の操作を増やせます。設定の「プラグイン(実験的)」で有効にします(初期値はオフです)。実験的な機能で、今後の版で書き方が変わることがあります。

「ファイルから追加」か「コードを書いて追加」で追加します。追加するときに、そのプラグインが呼ぶ API と権限が OS のダイアログに出ます。

**投稿できるプラグインは、フォロワー限定などの内容を公開で投稿できます。URL を開けるプラグインは、URL に内容を入れて外へ送れます。自分で書いたものか、信頼できるものだけを追加してください。**

```js
/* @tsumugi
{ "apiVersion": 1,
  "id": "copy-link", "name": "リンクをコピー", "version": "1.0.0",
  "permissions": ["clipboard:write"],
  "actions": [{ "id": "copy", "on": "note", "label": "リンクをコピー" }] }
*/
tsumugi.action("copy", async ({ note }) => {
  return { clipboard: note.url, message: "コピーしました" };
});
```

| 書けるもの | 内容 |
|---|---|
| `actions[].on` | `note`(ノートのメニュー)、`user`(他の人のプロフィールの「…」)、`compose`(投稿欄) |
| 受け取る値 | `{ note }`、`{ user }`、`{ compose: { text, cw } }` |
| 戻り値 | `message`、`clipboard`(権限 `clipboard:write`)、`openUrl`(権限 `url:open`)、`compose: { text, cw }`(投稿欄の操作だけ) |
| `tsumugi.api(名前, パラメータ)` | ヘッダーの `api` に書いた Misskey の API を呼ぶ。`notes/create` は `visibility` が必須 |
| `tsumugi.storage.get(key)` / `set(key, value)` | プラグインごとの保存領域(64 KiB まで) |

実行時間は 5 秒、全体は 60 秒、API の呼び出しは 10 回(うち書き込みは 3 回)までです。
````

このサンプルが追加できることは、手動の確認で確かめる。

- [ ] **Step 5: 全体の確認**

```bash
cd src-tauri && cargo +stable fmt --all --check
CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=10G -p MemoryHigh=8G cargo test
cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings
cd ../frontend && pnpm check && pnpm lint && pnpm test && pnpm build
```

Expected: すべて成功。件数の行だけでなく、終了コードで判定する。

- [ ] **Step 6: 手動の確認(デスクトップ)**

利用者の起動中のアプリと実データは使わない。`XDG_*` を分けて `dbus-run-session` の下で起動し、仮想ディスプレイ(`WAYLAND_DISPLAY` は unset)で、`e2e/` の Compose の Misskey につなぐ。起動したプロセスは、終わったら PID を指定して止める。

- [ ] 追加(ファイル): 承認ダイアログが出る。「やめる」で何も増えない
- [ ] 追加(エディター): 雛形のまま保存でき、ノートのメニューに「Say hello」が出て、本文が通知に出る
- [ ] ユーザーガイドのサンプルが追加でき、クリップボードに URL が入る
- [ ] `api` を 64 個並べたヘッダーで、承認ダイアログのボタンが画面内にあり、押せる(はみ出る場合は、ダイアログの一覧を「先頭 20 件 + 残り N 件」にするかを利用者に相談する。spec は全件表示)
- [ ] `url:open` のプラグインで、URL の確認が出て、「やめる」で開かない
- [ ] `while (true) {}` のプラグインが 5 秒で中断し、アプリは操作できる
- [ ] 全体スイッチを切ると、メニューの項目が消える
- [ ] エディターで Escape を押しても、下の設定画面は閉じない

- [ ] **Step 7: 手動の確認(Android エミュレーター)**

起動前に `free -h` でメモリとスワップを確認し、`systemd-run` で上限を付ける。

- [ ] 「ファイルから追加」で、`.js` のファイルを選べる(選べない場合は、フィルタの扱いを調べて記録する)
- [ ] 承認ダイアログが出て、追加、実行ができる
- [ ] エディターで入力でき、キーボードで隠れない
- [ ] 書きかけで戻る → 破棄の確認 → キャンセル → もう一度戻る、で内容が残っている

- [ ] **Step 8: コミット**

```bash
git add .github CLAUDE.md docs/guide/user-guide.md
git commit -m "docs: プラグインの使い方とビルド手順を書き、CI を合わせる (#559)"
```

確認できなかった項目があれば、完了と報告せず、何が未確認かを利用者に伝える。
