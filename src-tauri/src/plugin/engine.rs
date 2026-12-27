//! プラグインの 1 回分の操作を実行する(Issue #559)。権限は確かめない: すべて `Host` 側で確かめる。
//! QuickJS は wasm のゲストの中で動く(`sandbox.rs`)。ここは、ゲストが登録したホストの API 呼び出しを
//! 実行して結果を戻す、待ちの部分と、上限を持つ。
//! 設計は `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`。

use super::sandbox::{Budget, Outcome, Sandbox};
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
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
    /// 実行スレッドが異常終了した。ゲストが trap した場合も、この 1 回の失敗にする。
    Panicked,
}

/// `code` を評価し、`action_id` の操作を `input`(JSON)で呼ぶ。戻り値は操作の結果の JSON。
/// ゲスト(wasm のインスタンス)は呼び出しのたびに作り直す。
///
/// ゲストは、`tsumugi.api` の呼び出しを登録して Promise を返すだけで、結果を待たない。ここで、登録された
/// 呼び出しを実行し、結果が届いた順にゲストへ戻して続きを動かす。操作が終わったあとも、`await` を忘れた
/// 呼び出しは、最後まで実行する(回数は呼んだ時点で数えている)。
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
    let mut budget = Budget::new(host.clone(), limits, cancel.clone());
    let mut sandbox = Sandbox::new(host.clone(), &limits, &mut budget)?;
    let mut outcome = sandbox.init(&code, &limits, &mut budget)?;
    if outcome == Outcome::Running {
        outcome = sandbox.start(&action_id, &input, &mut budget)?;
    }
    let mut pending = FuturesUnordered::new();
    let mut finished: Option<Outcome> = None;
    loop {
        for (id, future) in sandbox.take_calls() {
            pending.push(async move { (id, future.await) });
        }
        if finished.is_none() && outcome != Outcome::Running {
            finished = Some(outcome.clone());
        }
        if finished.is_some() && pending.is_empty() {
            break;
        }
        // 結果が届くのを待つ。届く物が無いとき(解決しない Promise)は、全体の上限まで待つ。
        let remaining = limits.total.saturating_sub(budget.started.elapsed());
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(RunError::Cancelled),
            _ = tokio::time::sleep(remaining) => return Err(RunError::TotalTimeout),
            next = pending.next(), if !pending.is_empty() => next,
        };
        let Some((id, reply)) = next else { continue };
        let resolved = sandbox.resolve(id, &reply, &mut budget)?;
        if finished.is_none() {
            outcome = resolved;
        }
    }
    if host.call_limit_hit() {
        return Err(RunError::ApiLimit);
    }
    match finished {
        Some(Outcome::Done(json)) => Ok(json),
        Some(Outcome::Script(message)) => Err(RunError::Script(message)),
        Some(Outcome::Memory) => Err(RunError::Memory),
        _ => Err(RunError::Panicked),
    }
}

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
        assert_eq!(
            run("throw 'nope'").await,
            Err(RunError::Script("nope".into()))
        );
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

    /// 操作が例外で終わっても、`await` を忘れた呼び出しは、数えた回数どおりに送られる。
    #[tokio::test]
    async fn calls_without_await_still_run_when_the_action_throws() {
        let (r, host) = run_code(
            action("tsumugi.api('x', { a: 1 }); throw new Error('boom')"),
            Limits::default(),
        )
        .await;
        assert!(matches!(r, Err(RunError::Script(m)) if m.contains("boom")));
        assert_eq!(host.calls.lock().unwrap().len(), 1);
    }

    /// メモリ超過は、QuickJS が自分で投げる例外だけ。スクリプトが同じ文言を投げても区別する。
    #[tokio::test]
    async fn a_script_that_mentions_out_of_memory_is_a_script_error() {
        for body in [
            "throw new Error('out of memory')",
            "throw 'out of memory'",
            "throw { message: 'out of memory' }",
        ] {
            assert!(
                matches!(run(body).await, Err(RunError::Script(_))),
                "{body}"
            );
        }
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
            assert_eq!(
                run_short(body).await,
                Err(RunError::ScriptTimeout),
                "{body}"
            );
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
        for body in ["await new Promise(() => {})", "await tsumugi.api('hang')"] {
            assert_eq!(run_short(body).await, Err(RunError::TotalTimeout), "{body}");
        }
    }

    /// `rquickjs` の feature の組み合わせ次第でメモリ上限は黙って効かなくなるので、ここで見張る。
    #[tokio::test]
    async fn memory_limit_is_enforced() {
        // 見るのはメモリの上限。カバレッジ計測の下では実行が遅く、既定の 5 秒では先に時間の上限に達するので広げる。
        let limits = Limits {
            script: Duration::from_secs(600),
            total: Duration::from_secs(600),
            ..Limits::default()
        };
        for body in [
            "return { message: 'x'.repeat(100 * 1024 * 1024) }",
            "const a = []; while (true) a.push('x'.repeat(1024) + a.length)",
            "let a = null; while (true) a = { a, v: [1,2,3] }",
        ] {
            let r = run_code(action(body), limits).await.0;
            assert_eq!(r, Err(RunError::Memory), "{body}");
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

    /// ゲストの中の名前が、スクリプトから見えない。
    #[tokio::test]
    async fn the_guest_internals_are_not_reachable_from_the_script() {
        let r = run("return { message: ['__begin','__get','__set','settle','run','alloc','memory','WebAssembly','Module'].filter(n => typeof globalThis[n] !== 'undefined').join(',') }").await;
        assert_eq!(r.unwrap(), r#"{"message":""}"#);
    }

    /// 1 回目に代入したものが、2 回目に見えない(実行ごとに、ゲストを作り直す)。
    #[tokio::test]
    async fn runs_do_not_share_state() {
        run("globalThis.leaked = 1; return {}").await.unwrap();
        assert_eq!(
            run("return { message: typeof globalThis.leaked }")
                .await
                .unwrap(),
            r#"{"message":"undefined"}"#
        );
    }

    /// 上流が「アプリ全体を落とす」と書いた入力。ゲストの中なら、1 回の失敗か成功で済み、次の実行が動く。
    #[tokio::test]
    async fn an_input_that_aborts_native_quickjs_does_not_hurt_the_host() {
        let r = run("Error.stackTraceLimit = {}; Error.stackTraceLimit = 10; return {}").await;
        eprintln!("stackTraceLimit input: {r:?}");
        assert_eq!(run("return {}").await.unwrap(), "{}");
    }

    /// 日本語と絵文字(UTF-8 の複数バイト、サロゲートペア)が、コード、保存領域、戻り値で壊れない。
    #[tokio::test]
    async fn non_ascii_text_survives_the_boundary() {
        // コードの中の文字は、実行時には本物の UTF-8(Rust のエスケープで書いて、直書きを避ける)。
        let literal = "\u{65e5}\u{672c}\u{8a9e}\u{1f600}";
        let code = action(&format!(
            "await tsumugi.storage.set('k', '{literal}'); \
             return {{ message: await tsumugi.storage.get('k'), units: '\\ud83d\\ude00'.length }}"
        ));
        let (r, _) = run_code(code, Limits::default()).await;
        assert_eq!(
            r.unwrap(),
            format!(r#"{{"message":"{literal}","units":2}}"#)
        );
    }

    struct BigHost;

    impl Host for BigHost {
        fn api(&self, _endpoint: String, _params: String) -> HostFuture {
            Box::pin(async { format!(r#"{{"ok":"{}"}}"#, "x".repeat(1024 * 1024)) })
        }
        fn storage_get(&self, _key: String) -> String {
            r#"{"ok":null}"#.into()
        }
        fn storage_set(&self, _key: String, _value: String) -> String {
            r#"{"ok":null}"#.into()
        }
    }

    /// `MAX_RESPONSE_BYTES`(1 MiB)いっぱいの応答が、ゲストの境界を越える。
    #[tokio::test]
    async fn a_one_mebibyte_reply_crosses_the_boundary() {
        let r = execute(
            action("const r = await tsumugi.api('x'); return { message: String(r.length) }"),
            "a".into(),
            "{}".into(),
            Arc::new(BigHost),
            Limits::default(),
            Cancel::default(),
        )
        .await;
        assert_eq!(r.unwrap(), r#"{"message":"1048576"}"#);
    }

    /// 速度の回帰の検知用。測った値の 10 倍以上の余裕を持たせる。
    #[tokio::test]
    async fn startup_and_json_work_stay_within_a_loose_budget() {
        let t = std::time::Instant::now();
        run("return {}").await.unwrap();
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        let t = std::time::Instant::now();
        run("const a = []; for (let i = 0; i < 200; i++) a.push({ id: 'n' + i, text: 'x'.repeat(50), n: i }); return { message: String(JSON.parse(JSON.stringify(a)).length) }")
            .await
            .unwrap();
        assert!(
            t.elapsed() < Duration::from_millis(1500),
            "{:?}",
            t.elapsed()
        );
    }
}
