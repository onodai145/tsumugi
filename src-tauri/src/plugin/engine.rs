//! QuickJS で 1 回分の操作を実行する(Issue #559)。権限は確かめない: すべて `Host` 側で確かめる。

use rquickjs::function::Async;
use rquickjs::{AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Function, Promise};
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

/// スクリプトの失敗。メモリ超過は文言ではなく種類で見分ける(スクリプトが同じ文言を投げても区別する)。
enum Thrown {
    Memory,
    Script(String),
}

/// 例外を失敗にする。QuickJS が上限で投げる `InternalError: out of memory` と、割り当ての失敗が
/// メモリ超過。上限まで少しずつ確保すると、エラーオブジェクトを作れず `null` を投げることがある
/// (実測。`throw null` と区別できないので、これもメモリ超過として扱う)。
fn err(e: CaughtError<'_>) -> Thrown {
    match &e {
        CaughtError::Value(v) if v.is_null() => return Thrown::Memory,
        CaughtError::Value(v) => {
            if let Some(Ok(thrown)) = v.as_string().map(|s| s.to_string()) {
                return Thrown::Script(thrown);
            }
        }
        CaughtError::Error(rquickjs::Error::Allocation) => return Thrown::Memory,
        CaughtError::Exception(x) => {
            let name = x.as_object().get::<_, String>("name").unwrap_or_default();
            if name == "InternalError" && x.message().as_deref() == Some("out of memory") {
                return Thrown::Memory;
            }
        }
        CaughtError::Error(_) => {}
    }
    Thrown::Script(e.to_string().lines().next().unwrap_or_default().to_string())
}

fn thrown_error(e: rquickjs::Error) -> Thrown {
    match e {
        rquickjs::Error::Allocation => Thrown::Memory,
        e => Thrown::Script(e.to_string()),
    }
}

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
    let fail = |e: Thrown| match (meter.stopped(), e) {
        (Some(stop), _) => stop,
        (None, Thrown::Memory) => RunError::Memory,
        (None, Thrown::Script(e)) => RunError::Script(e),
    };
    let rt = AsyncRuntime::new().map_err(|e| fail(thrown_error(e)))?;
    rt.set_memory_limit(limits.memory).await;
    rt.set_max_stack_size(limits.stack).await;
    let handler_meter = meter.clone();
    rt.set_interrupt_handler(Some(Box::new(move || handler_meter.should_stop())))
        .await;
    let context = AsyncContext::full(&rt)
        .await
        .map_err(|e| fail(thrown_error(e)))?;

    let run = async {
        let result = context
            .async_with(async |ctx| -> Result<String, Thrown> {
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
                promise
                    .into_future::<String>()
                    .await
                    .catch(&ctx)
                    .map_err(err)
            })
            .await;
        let result = match result {
            Ok(r) => r,
            Err(job) => Err(Thrown::Script(format!("{job:?}"))),
        };
        // `await` を忘れたホスト呼び出しも、最後まで実行する(操作が例外で終わっても。回数は呼んだ時点で数えている)。
        let _ = rt.idle().await;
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
