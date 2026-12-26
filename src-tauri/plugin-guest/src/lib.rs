//! プラグインのゲスト(Issue #559)。QuickJS を動かし、ホスト(`src-tauri/src/plugin/sandbox.rs`)から
//! `init` → `start` → (`resolve` と `step` の繰り返し)で駆動される。ゲストはホスト関数の中で待たない:
//! `tsumugi.api` はホストに呼び出しを登録して Promise を返し、ホストが結果を `resolve` で戻す。
//!
//! 境界で渡すのは UTF-8 の文字列だけ。`outcome` は 0 = 実行中、1 = 完了(`out` に結果の JSON)、
//! 2 = スクリプトのエラー(`out` に 1 行のメッセージ)、3 = メモリ超過。

use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Function, Object, Persistent, Promise,
};
use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

#[link(wasm_import_module = "tsumugi")]
extern "C" {
    fn api_begin(
        endpoint: *const u8,
        endpoint_len: usize,
        params: *const u8,
        params_len: usize,
    ) -> u32;
    fn storage_get(key: *const u8, key_len: usize) -> usize;
    fn storage_set(key: *const u8, key_len: usize, value: *const u8, value_len: usize) -> usize;
    fn read_reply(dst: *mut u8);
}

const RUNNING: i32 = 0;
const DONE: i32 = 1;
const SCRIPT_ERROR: i32 = 2;
const MEMORY: i32 = 3;

/// スクリプトより先に評価する。ホスト関数を閉じ込めて `tsumugi` を作り、操作を実行する関数(`run`)と、
/// ホストが返した結果で Promise を解決する関数(`settle`)を返す。
const PRELUDE: &str = r#"
(() => {
  const begin = globalThis.__begin, get = globalThis.__get, set = globalThis.__set;
  delete globalThis.__begin; delete globalThis.__get; delete globalThis.__set;
  const stringify = JSON.stringify, parse = JSON.parse;
  const actions = new Map();
  const pending = new Map();
  const unwrap = (s) => { const r = parse(s); if ("err" in r) throw new Error(r.err); return r.ok; };
  globalThis.tsumugi = Object.freeze({
    action(id, handler) {
      if (typeof handler !== "function") throw new TypeError("handler must be a function");
      actions.set(String(id), handler);
    },
    api: (endpoint, params) => new Promise((resolve, reject) => {
      const id = begin(String(endpoint), stringify(params ?? {}));
      pending.set(id, { resolve, reject });
    }),
    storage: Object.freeze({
      get: async (key) => unwrap(get(String(key))),
      set: async (key, value) => { unwrap(set(String(key), stringify(value ?? null))); },
    }),
  });
  return {
    run: async (id, input) => {
      const handler = actions.get(id);
      if (!handler) throw new Error("action not registered: " + id);
      const result = await handler(parse(input));
      return stringify(result ?? {});
    },
    settle: (id, s) => {
      const p = pending.get(id);
      if (!p) return;
      pending.delete(id);
      try { p.resolve(unwrap(s)); } catch (e) { p.reject(e); }
    },
  };
})()
"#;

struct State {
    rt: AsyncRuntime,
    ctx: AsyncContext,
    run: Persistent<Function<'static>>,
    settle: Persistent<Function<'static>>,
    promise: RefCell<Option<Persistent<Promise<'static>>>>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn state() -> Option<Rc<State>> {
    STATE.with(|s| s.borrow().clone())
}

fn set_out(s: &str) {
    OUT.with(|o| *o.borrow_mut() = s.as_bytes().to_vec());
}

/// スクリプトの失敗。メモリ超過は文言ではなく種類で見分ける(スクリプトが同じ文言を投げても区別する)。
enum Thrown {
    Memory,
    Script(String),
}

fn finish(t: Thrown) -> i32 {
    match t {
        Thrown::Memory => MEMORY,
        Thrown::Script(m) => {
            set_out(&m);
            SCRIPT_ERROR
        }
    }
}

/// 例外を失敗にする。QuickJS が上限で投げる `InternalError: out of memory` と、割り当ての失敗が
/// メモリ超過。上限まで少しずつ確保すると、エラーオブジェクトを作れず `null` を投げることがある
/// (`throw null` と区別できないので、これもメモリ超過として扱う)。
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
    Thrown::Script(
        e.to_string()
            .lines()
            .next()
            .unwrap_or_default()
            .to_string(),
    )
}

fn thrown_error(e: rquickjs::Error) -> Thrown {
    match e {
        rquickjs::Error::Allocation => Thrown::Memory,
        e => Thrown::Script(e.to_string()),
    }
}

/// 空の waker で future を最後まで回す。ゲストは単一スレッドで、回す future(`idle` など)は
/// 他の何かを待たないので、`Pending` を返し続けることは無い。
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

/// ホストが渡した文字列を読む。ホストは UTF-8 だけを渡す。
fn input(ptr: *const u8, len: usize) -> String {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// 直前のホスト関数が用意した応答を取り出す。
fn reply(len: usize) -> String {
    let mut buf = vec![0u8; len];
    unsafe { read_reply(buf.as_mut_ptr()) };
    String::from_utf8_lossy(&buf).into_owned()
}

#[no_mangle]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn out_len() -> usize {
    OUT.with(|o| o.borrow().len())
}

#[no_mangle]
pub extern "C" fn init(code: *const u8, code_len: usize, memory: usize, stack: usize) -> i32 {
    let code = input(code, code_len);
    block_on(async move {
        let rt = match AsyncRuntime::new() {
            Ok(rt) => rt,
            Err(e) => return finish(thrown_error(e)),
        };
        rt.set_memory_limit(memory).await;
        rt.set_max_stack_size(stack).await;
        let ctx = match AsyncContext::full(&rt).await {
            Ok(ctx) => ctx,
            Err(e) => return finish(thrown_error(e)),
        };
        let loaded = ctx
            .with(|ctx| -> Result<_, Thrown> {
                let begin = Function::new(ctx.clone(), |endpoint: String, params: String| -> u32 {
                    unsafe {
                        api_begin(
                            endpoint.as_ptr(),
                            endpoint.len(),
                            params.as_ptr(),
                            params.len(),
                        )
                    }
                })
                .catch(&ctx)
                .map_err(err)?;
                let get = Function::new(ctx.clone(), |key: String| -> String {
                    reply(unsafe { storage_get(key.as_ptr(), key.len()) })
                })
                .catch(&ctx)
                .map_err(err)?;
                let set = Function::new(ctx.clone(), |key: String, value: String| -> String {
                    reply(unsafe {
                        storage_set(key.as_ptr(), key.len(), value.as_ptr(), value.len())
                    })
                })
                .catch(&ctx)
                .map_err(err)?;
                let globals = ctx.globals();
                globals.set("__begin", begin).catch(&ctx).map_err(err)?;
                globals.set("__get", get).catch(&ctx).map_err(err)?;
                globals.set("__set", set).catch(&ctx).map_err(err)?;
                let hooks: Object = ctx.eval(PRELUDE).catch(&ctx).map_err(err)?;
                let run: Function = hooks.get("run").catch(&ctx).map_err(err)?;
                let settle: Function = hooks.get("settle").catch(&ctx).map_err(err)?;
                ctx.eval::<(), _>(code.as_str()).catch(&ctx).map_err(err)?;
                Ok((Persistent::save(&ctx, run), Persistent::save(&ctx, settle)))
            })
            .await;
        match loaded {
            Ok((run, settle)) => {
                let new = State {
                    rt,
                    ctx,
                    run,
                    settle,
                    promise: RefCell::new(None),
                };
                STATE.with(|s| *s.borrow_mut() = Some(Rc::new(new)));
                RUNNING
            }
            Err(t) => finish(t),
        }
    })
}

/// ジョブ(Promise の続き)を出し切り、操作の Promise の状態を `outcome` にする。
async fn settle_state(state: &State) -> i32 {
    // ジョブの中の例外は、操作の結果には関係しない(ここでは捨てる)。
    let _ = state.rt.idle().await;
    let Some(promise) = state.promise.borrow().clone() else {
        return RUNNING;
    };
    state
        .ctx
        .with(|ctx| match promise.restore(&ctx) {
            Err(_) => finish(Thrown::Script("promise lost".into())),
            Ok(p) => match p.result::<String>().map(|r| r.catch(&ctx)) {
                None => RUNNING,
                Some(Ok(s)) => {
                    set_out(&s);
                    DONE
                }
                Some(Err(e)) => finish(err(e)),
            },
        })
        .await
}

#[no_mangle]
pub extern "C" fn start(
    action: *const u8,
    action_len: usize,
    input_ptr: *const u8,
    input_len: usize,
) -> i32 {
    let action = input(action, action_len);
    let json = input(input_ptr, input_len);
    block_on(async move {
        let Some(state) = state() else {
            return finish(Thrown::Script("guest is not initialized".into()));
        };
        let started = state
            .ctx
            .with(|ctx| -> Result<_, Thrown> {
                let run = state.run.clone().restore(&ctx).catch(&ctx).map_err(err)?;
                let promise: Promise = run
                    .call((action.as_str(), json.as_str()))
                    .catch(&ctx)
                    .map_err(err)?;
                Ok(Persistent::save(&ctx, promise))
            })
            .await;
        match started {
            Ok(p) => {
                *state.promise.borrow_mut() = Some(p);
                settle_state(&state).await
            }
            Err(t) => finish(t),
        }
    })
}

#[no_mangle]
pub extern "C" fn step() -> i32 {
    block_on(async {
        match state() {
            Some(state) => settle_state(&state).await,
            None => finish(Thrown::Script("guest is not initialized".into())),
        }
    })
}

#[no_mangle]
pub extern "C" fn resolve(id: u32, reply_ptr: *const u8, reply_len: usize) -> i32 {
    let text = input(reply_ptr, reply_len);
    block_on(async move {
        let Some(state) = state() else {
            return finish(Thrown::Script("guest is not initialized".into()));
        };
        let settled = state
            .ctx
            .with(|ctx| -> Result<(), Thrown> {
                let settle = state
                    .settle
                    .clone()
                    .restore(&ctx)
                    .catch(&ctx)
                    .map_err(err)?;
                settle
                    .call::<_, ()>((id, text.as_str()))
                    .catch(&ctx)
                    .map_err(err)?;
                Ok(())
            })
            .await;
        match settled {
            Ok(()) => settle_state(&state).await,
            Err(t) => finish(t),
        }
    })
}
