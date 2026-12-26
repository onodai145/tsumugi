# プラグインの実行の wasm 分離 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** プラグインの JavaScript を、`rquickjs` のネイティブ実行から、wasm にした QuickJS(ゲスト)を `wasmi` で動かす形に一本化する。

**Architecture:** ゲストは別 crate `src-tauri/plugin-guest`(`wasm32-wasip1`)で、QuickJS と、いまの `PRELUDE` 相当の処理を持つ。ホストは `plugin/sandbox.rs`(wasmi の薄い層: 燃料の小さな単位での実行、境界の検査、WASI の最小の実装)と、`engine.rs` の `execute`(ホストの API 呼び出しの待ちと上限)。`Host` トレイト、`host.rs`、`RunError`、`Limits` は変えない。ゲストの wasm は CI で作り、バイナリはコミットしない。

**Tech Stack:** Rust、wasmi 2.0.6、rquickjs 0.15.0(ゲスト側のみ)、wasi-sdk 24.0、GitHub Actions。

**Spec:** `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`(必ず先に読む)

## Global Constraints

- `Host` トレイト(`api` / `storage_get` / `storage_set` / `call_limit_hit`)、`host.rs`、`runtime.rs`、`RunError` の種類、`Limits` の項目と既定値(メモリ 32 MiB、スタック 256 KiB、スクリプト 5 秒、全体 60 秒)、`execute` の関数名と引数は**変えない**(UI と他のモジュールに波及させない)
- 合格の条件: いまの `engine.rs` のテスト 15 件を、**テスト本体を変更せずに**通す(追加はよい)
- ゲストに渡す WASI は、`environ_get`、`environ_sizes_get`、`clock_time_get`、`fd_close`、`fd_fdstat_get`、`fd_seek`、`fd_write`、`proc_exit`、`random_get` の 9 個だけ。ファイル、ソケット、環境変数は渡さない。`wasi-common` は使わない
- ゲストの `rquickjs` に `rust-alloc` / `allocator` feature を有効にしない(メモリ上限が黙って効かなくなる)
- ゲストのバイナリ(`guest.wasm`)をコミットしない。置き場所は `src-tauri/plugin-guest/dist/guest.wasm`(git の管理外)
- wasi-sdk は 24.0 に固定し、SHA-256 を検証する(`rquickjs-sys` の無検証の取得に任せない)
- コミットメッセージは件名の 1 行だけ(`type(scope): 件名 (#559)`)。本文なし。末尾に `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` を付ける。`--no-verify` / `--no-gpg-sign` は使わない。`git commit` が失敗または時間切れになったら、止めて報告する(再試行しない)
- ビルド出力(`CARGO_TARGET_DIR`)を `/tmp` に置かない。cargo は `CARGO_BUILD_JOBS=4` を付ける
- push した後に、CI を Monitor や待ちのループで見ない(利用者が見る)
- 画面に出す日本語の直書きを足さない(エラー文は英語。`src-tauri/src/i18n_guard.rs` が検出する)
- 作業は機能ブランチ `feat/issue-559-wasm-isolation` で行う。`main` と、設計書を載せたブランチに直接コミットしない

## Review Focus

設計書は「何をするか」を書いたもので、次の入力は設計書も既存のテストも扱っていない。それぞれ、担当のタスクにテストを足してある。

1. **ゲストが渡す、範囲外・巨大・オーバーフローするポインタと長さ**(悪意のあるゲストを想定)。ホストは落ちず、その呼び出しを失敗にする(Task 4)
2. **ゲストの trap(`unreachable` など)**。`RunError::Panicked` になり、次の実行が正常に動く(Task 4)
3. **1 MiB の API の応答**(`MAX_RESPONSE_BYTES` いっぱい)がゲストの境界を越えること(Task 4)
4. **日本語と絵文字(UTF-8 の複数バイト、サロゲートペア)**が、入力、保存領域、戻り値で壊れないこと(Task 4)
5. **実行間で状態が残らないこと**(1 回目に代入したグローバルが、2 回目に見えない)(Task 4)

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/plugin-guest/Cargo.toml`、`Cargo.lock`、`src/lib.rs` (新規) | ゲスト。QuickJS を動かし、ホスト関数を呼び、`init` / `start` / `step` / `resolve` を公開する |
| `scripts/build-plugin-guest.sh` (新規) | wasi-sdk の取得と検証、ゲストのビルド、`dist/guest.wasm` の配置 |
| `src-tauri/src/plugin/sandbox.rs` (新規) | wasmi の層。モジュールのキャッシュ、リンカー(WASI と `tsumugi` の関数)、境界の検査、燃料の単位での実行、`Budget`、`Outcome` |
| `src-tauri/src/plugin/engine.rs` (変更) | `execute` を、サンドボックスとホストの API 呼び出しの待ちで書き換える。`Host`、`Limits`、`Cancel`、`RunError` は残す |
| `src-tauri/src/plugin/mod.rs` (変更) | `pub mod sandbox;` を足す |
| `src-tauri/Cargo.toml` (変更) | `rquickjs` を外す(2 か所)、`wasmi` と `wat`(dev)を足す、Android に `getrandom` を足す |
| `src-tauri/build.rs` (変更) | ゲストの wasm が無ければ、作り方を言って止める |
| `.gitignore` (変更) | `plugin-guest/target`、`plugin-guest/dist` |
| `.github/workflows/plugin-guest.yml`、`.github/actions/fetch-plugin-guest/action.yml` (新規) | ゲストのビルドと、成果物の取り出し |
| `.github/workflows/{test,release,nightly,local-translate-build}.yml` (変更) | ゲストのジョブを呼び、使うジョブが成果物を取り出す。`BINDGEN_EXTRA_CLANG_ARGS_*` を消す |
| `CLAUDE.md`、`licenses/supplement.json`、`licenses/overrides/*` (変更・新規) | 手順、ライセンス表示 |

## Setup(タスクの前に 1 回)

- [ ] **Step 1: 作業用の worktree を作る**

設計書と計画を載せたブランチ(`docs/issue-559-wasm-isolation-design`)から分岐する。その PR が `main` に入っていれば、`main` から分岐する。

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git worktree add .worktrees/wasm-isolation -b feat/issue-559-wasm-isolation docs/issue-559-wasm-isolation-design
```

以降のコマンドは、すべて `/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation` で実行する(コミットは `git -C <その絶対パス>` で 1 コマンドずつ)。

- [ ] **Step 2: ビルドの準備(git の管理外のものを用意する)**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
mkdir -p frontend/dist && printf '<!doctype html><title>tsumugi</title>' > frontend/dist/index.html
export CARGO_TARGET_DIR=/home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri/target
export CARGO_BUILD_JOBS=4
```

`frontend/dist` は `tauri::generate_context!` が要る。`CARGO_TARGET_DIR` は、本体の checkout と同じ場所を共有して、依存の再コンパイルを避ける(`/tmp` ではない)。以降の cargo は、この環境変数を付けて実行する。

---

### Task 1: ゲストの crate と、ビルドのスクリプト

**Files:**
- Create: `src-tauri/plugin-guest/Cargo.toml`
- Create: `src-tauri/plugin-guest/src/lib.rs`
- Create: `scripts/build-plugin-guest.sh`
- Modify: `.gitignore`

**Interfaces:**
- Consumes: なし
- Produces: `src-tauri/plugin-guest/dist/guest.wasm`(git の管理外)。次の wasm の公開物:
  - import(モジュール `tsumugi`): `api_begin(ep_ptr, ep_len, params_ptr, params_len) -> id`、`storage_get(key_ptr, key_len) -> reply_len`、`storage_set(key_ptr, key_len, value_ptr, value_len) -> reply_len`、`read_reply(dst_ptr)`。すべて i32(wasm32 のポインタと長さ)
  - export: `alloc(n) -> ptr`、`init(code_ptr, code_len, memory_limit, stack_limit) -> outcome`、`start(action_ptr, action_len, input_ptr, input_len) -> outcome`、`step() -> outcome`、`resolve(id, reply_ptr, reply_len) -> outcome`、`out_ptr() -> ptr`、`out_len() -> len`
  - `outcome`: `0` = 実行中(まだ終わっていない)、`1` = 完了(結果の JSON が `out`)、`2` = スクリプトのエラー(1 行のメッセージが `out`)、`3` = メモリ超過

- [ ] **Step 1: `.gitignore` に足す**

`.gitignore` の `# Rust` の節(`/target` の次の行)に追記する:

```gitignore
/src-tauri/plugin-guest/target
/src-tauri/plugin-guest/dist
```

- [ ] **Step 2: ゲストの `Cargo.toml` を書く**

`src-tauri/plugin-guest/Cargo.toml`:

```toml
[package]
name = "tsumugi-plugin-guest"
version = "0.0.0"
edition = "2021"
publish = false

# プラグインのゲスト(Issue #559)。QuickJS を wasm32-wasip1 にしたもので、ホストは src-tauri/src/plugin/sandbox.rs。
# 手順は scripts/build-plugin-guest.sh。ワークスペースの外(下の [workspace])に置いて、本体のビルドと分ける。
[lib]
crate-type = ["cdylib"]

[dependencies]
# `rust-alloc` / `allocator` feature を有効にしない: QuickJS のメモリ上限が黙って効かなくなる
# (engine.rs の memory_limit_is_enforced が検出する)。
rquickjs = { version = "=0.15.0", features = ["futures"] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
# panic は abort(wasm の trap)にする。ホストは trap を RunError::Panicked にする。
panic = "abort"
strip = true

[workspace]
```

- [ ] **Step 3: ゲスト本体を書く**

`src-tauri/plugin-guest/src/lib.rs`:

```rust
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
    fn api_begin(endpoint: *const u8, endpoint_len: usize, params: *const u8, params_len: usize) -> u32;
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
    Thrown::Script(e.to_string().lines().next().unwrap_or_default().to_string())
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
                    unsafe { api_begin(endpoint.as_ptr(), endpoint.len(), params.as_ptr(), params.len()) }
                })
                .catch(&ctx)
                .map_err(err)?;
                let get = Function::new(ctx.clone(), |key: String| -> String {
                    reply(unsafe { storage_get(key.as_ptr(), key.len()) })
                })
                .catch(&ctx)
                .map_err(err)?;
                let set = Function::new(ctx.clone(), |key: String, value: String| -> String {
                    reply(unsafe { storage_set(key.as_ptr(), key.len(), value.as_ptr(), value.len()) })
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
                let new = State { rt, ctx, run, settle, promise: RefCell::new(None) };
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
pub extern "C" fn start(action: *const u8, action_len: usize, input_ptr: *const u8, input_len: usize) -> i32 {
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
                let settle = state.settle.clone().restore(&ctx).catch(&ctx).map_err(err)?;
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
```

注: `rquickjs` 0.15.0 の API(`AsyncContext::with`、`Persistent::save` / `restore`、`Promise::result`)は、`~/.cargo/registry/src/*/rquickjs-core-0.15.0/src` で名前を確かめてある。コンパイラが細かい型の違いを指摘したら直し、直した内容を台帳に `Ruling:` で残す。

- [ ] **Step 4: ビルドのスクリプトを書く**

`scripts/build-plugin-guest.sh`(実行権限を付ける: `chmod +x`):

```bash
#!/usr/bin/env bash
# プラグインのゲスト(wasm、Issue #559)をビルドして src-tauri/plugin-guest/dist/guest.wasm に置く。
# 設計: docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md
#
# ゲストの C(QuickJS)は wasi-sdk 24.0 の clang でビルドする。`rquickjs-sys` は、環境変数 WASI_SDK が
# 無いと wasi-sdk を GitHub から curl で取得して検証せずに使うので、ここで版と SHA-256 を固定して
# 取得・検証し、WASI_SDK に渡す。ハッシュは公式の配布元から自分で取得して計算した値(公式のチェックサムは見当たらない)。
# Windows は、自分で入れた wasi-sdk 24.0 を WASI_SDK に渡す(ハッシュは未固定)。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
guest="$root/src-tauri/plugin-guest"
sdk_version="24.0"
sdk_tag="wasi-sdk-24"

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

if [ ! -d "$(rustc --print target-libdir --target wasm32-wasip1 2>/dev/null)" ]; then
  echo "rustup target add wasm32-wasip1 を実行してください" >&2
  exit 1
fi

if [ -z "${WASI_SDK:-}" ]; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) sdk_name=x86_64-linux sdk_sha=c6c38aab56e5de88adf6c1ebc9c3ae8da72f88ec2b656fb024eda8d4167a0bc5 ;;
    Linux-aarch64) sdk_name=arm64-linux sdk_sha=ae6c1417ea161e54bc54c0a168976af57a0c6e53078857886057a71a0d928646 ;;
    Darwin-x86_64) sdk_name=x86_64-macos sdk_sha=4bfc274ae8b68c771dd93e32ad4bd695336ca46b585beb3b1260e5602dbc11a2 ;;
    Darwin-arm64) sdk_name=arm64-macos sdk_sha=aeae999396d5f5caa5ce419f52e83c35869d5fd21d40af80acba2c80f51b0b3a ;;
    *)
      echo "この環境では、wasi-sdk $sdk_version を自分で入れて、環境変数 WASI_SDK に指定してください" >&2
      exit 1
      ;;
  esac
  cache="$guest/target/wasi-sdk-$sdk_version"
  if [ ! -x "$cache/bin/clang" ]; then
    mkdir -p "$guest/target"
    archive="$guest/target/wasi-sdk-$sdk_version-$sdk_name.tar.gz"
    curl --fail --silent --show-error --location -o "$archive" \
      "https://github.com/WebAssembly/wasi-sdk/releases/download/$sdk_tag/wasi-sdk-$sdk_version-$sdk_name.tar.gz"
    echo "$sdk_sha  $archive" | sha256 -c - || { rm -f "$archive"; echo "wasi-sdk のハッシュが一致しません" >&2; exit 1; }
    rm -rf "$cache"
    mkdir -p "$cache"
    tar -xzf "$archive" --strip-components 1 -C "$cache"
  fi
  export WASI_SDK="$cache"
fi

export CARGO_TARGET_DIR="$guest/target/cargo"
cargo build --release --locked --manifest-path "$guest/Cargo.toml" --target wasm32-wasip1
mkdir -p "$guest/dist"
cp "$CARGO_TARGET_DIR/wasm32-wasip1/release/tsumugi_plugin_guest.wasm" "$guest/dist/guest.wasm"
sha256 "$guest/dist/guest.wasm"
```

- [ ] **Step 5: ロックファイルを作り、ビルドする**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
chmod +x scripts/build-plugin-guest.sh
cargo generate-lockfile --manifest-path src-tauri/plugin-guest/Cargo.toml
time scripts/build-plugin-guest.sh
ls -l src-tauri/plugin-guest/dist/guest.wasm
```

Expected: wasi-sdk の取得(約 119 MB)とハッシュの検証に成功し、ビルドが終わり、`guest.wasm` の SHA-256 が表示される。大きさは 1 MB 前後(試作は約 846 KB)。ハッシュの不一致なら、中断して報告する(ハッシュの値を直さない)。ゲストの import が設計どおり(WASI の 9 個と `tsumugi` の 4 個だけ)かは、Task 2 のテスト `the_guest_imports_only_the_expected_functions` が確かめる。

- [ ] **Step 6: コミット**

```bash
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add .gitignore scripts/build-plugin-guest.sh src-tauri/plugin-guest/Cargo.toml src-tauri/plugin-guest/Cargo.lock src-tauri/plugin-guest/src/lib.rs
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "feat(plugin): wasm のゲストとそのビルドの手順を足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

(件名の 1 行だけ、のルールは本文のことで、トレーラーは別に付く。`-m` の 2 つ目はトレーラー用。)

---

### Task 2: ホストのサンドボックス(wasmi)と、配線

**Files:**
- Create: `src-tauri/src/plugin/sandbox.rs`
- Modify: `src-tauri/src/plugin/mod.rs`
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/build.rs`

**Interfaces:**
- Consumes: Task 1 の `guest.wasm` の公開物(import / export / `outcome` の意味)。`super::engine::{Cancel, Host, HostFuture, Limits, RunError}`
- Produces(`sandbox.rs` の `pub` 項目。Task 3 が使う):
  - `pub enum Outcome { Running, Done(String), Script(String), Memory }`(`Debug, Clone, PartialEq, Eq`)
  - `pub struct Budget { pub started: Instant, ... }`、`Budget::new(host: Arc<dyn Host>, limits: Limits, cancel: Cancel) -> Budget`、`Budget::check(&self) -> Option<RunError>`
  - `pub struct Sandbox`、`Sandbox::new(host: Arc<dyn Host>, limits: &Limits, budget: &mut Budget) -> Result<Sandbox, RunError>`
  - `Sandbox::init(&mut self, code: &str, limits: &Limits, budget: &mut Budget) -> Result<Outcome, RunError>`
  - `Sandbox::start(&mut self, action: &str, input: &str, budget: &mut Budget) -> Result<Outcome, RunError>`
  - `Sandbox::resolve(&mut self, id: u32, reply: &str, budget: &mut Budget) -> Result<Outcome, RunError>`
  - `Sandbox::take_calls(&mut self) -> Vec<(u32, HostFuture)>`

これは**設計書の最初のタスク(試作)**を兼ねる: 燃料切れからの再開(`call_resumable` と `resume`)と、保留中の呼び出しの橋渡しが成り立つことを、この Task のテストで確かめる。成り立たなければ、ここで止めて設計に戻る(報告する)。

wasmi 2.0.6 の API は、`~/.cargo/registry/src/*/wasmi-2.0.6/src` で名前を確かめた(`Config::consume_fuel`、`Store::set_fuel`、`Store::limiter`、`TypedFunc::call_resumable`、`TypedResumableCall::{Finished, HostTrap, OutOfFuel}`、`.resume`、`StoreLimitsBuilder::memory_size`、`Error::as_trap_code`、ホスト関数が `Result<T, Error>` を返せること)。細かい型の違いはコンパイラの指摘に従って直し、直した内容を台帳に `Ruling:` で残す。

- [ ] **Step 1: 依存と配線を足す**

`src-tauri/Cargo.toml`:

`[dependencies]` に、`rquickjs` の行(37 行目付近)の**次の行**へ足す(`rquickjs` はこの時点では消さない。Task 3 で消す):

```toml
# プラグインの実行(Issue #559)。QuickJS を wasm にしたゲストを動かす。純 Rust のインタープリタで、JIT が無い(Android でも動く)。
wasmi = "=2.0.6"
```

`[dev-dependencies]` に足す:

```toml
wat = "1"
```

Android の節 `[target.'cfg(target_os = "android")'.dependencies]` に足す(デスクトップ側の `getrandom` は `not(any(android, ios))` の節にあり、Android には無い):

```toml
# プラグインのゲストへ渡す乱数(plugin/sandbox.rs)。デスクトップは別の節で入っている。
getrandom = "0.3"
```

`src-tauri/build.rs` に、`fn main()` の前へ関数を足し、`main` の先頭(`println!("cargo:rerun-if-changed=llama_target.rs");` の前)で呼ぶ:

```rust
/// プラグインのゲスト(wasm、Issue #559)が無いと、`include_bytes!` が分かりにくい失敗になる。作り方を言って止める。
fn check_plugin_guest() {
    let path = "plugin-guest/dist/guest.wasm";
    if !std::path::Path::new(path).exists() {
        panic!(
            "{path} がありません。`scripts/build-plugin-guest.sh` で作るか、CI の成果物 `plugin-guest` を置いてください \
             (docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md)"
        );
    }
    println!("cargo:rerun-if-changed={path}");
}
```

`fn main() {` の最初の行に `check_plugin_guest();` を足す。

`src-tauri/src/plugin/mod.rs` の `pub mod runtime;` の次に足す:

```rust
pub mod sandbox;
```

- [ ] **Step 2: 失敗するテストを書く(試作の関門: 燃料の単位での中断)**

`src-tauri/src/plugin/sandbox.rs` を新規作成し、まずテストだけを書く(実装は Step 4)。この時点では、コンパイルが通らないのが正しい(型が無い)。

```rust
//! wasm のゲスト(QuickJS)を wasmi で動かす(Issue #559)。権限は確かめない: すべて `Host` 側で確かめる。
//! 設計は `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`。

// (実装は Step 4)

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::testutil::FakeHost;
    use std::time::Duration;

    /// 手書きの wasm。ゲストと同じ import を持ち、境界の検査と、燃料の単位での中断を試す。
    const WAT: &str = r#"
    (module
      (import "tsumugi" "api_begin" (func $api_begin (param i32 i32 i32 i32) (result i32)))
      (import "tsumugi" "storage_get" (func $storage_get (param i32 i32) (result i32)))
      (import "tsumugi" "read_reply" (func $read_reply (param i32)))
      (memory (export "memory") 1)
      (func (export "api") (param i32 i32 i32 i32) (result i32)
        (call $api_begin (local.get 0) (local.get 1) (local.get 2) (local.get 3)))
      (func (export "get") (param i32 i32) (result i32)
        (call $storage_get (local.get 0) (local.get 1)))
      (func (export "reply") (param i32) (call $read_reply (local.get 0)))
      (func (export "boom") unreachable)
      (func (export "spin") (loop $l (br $l))))
    "#;

    fn fake() -> Arc<dyn Host> {
        Arc::new(FakeHost::default())
    }

    fn wat_sandbox(limits: Limits) -> (Sandbox, Budget) {
        let shared = shared();
        let module = Module::new(&shared.engine, &wat::parse_str(WAT).unwrap()).unwrap();
        let host = fake();
        let mut budget = Budget::new(host.clone(), limits, Cancel::default());
        let sandbox = Sandbox::from_module(
            &shared.engine,
            &module,
            &shared.linker,
            host,
            &limits,
            &mut budget,
        )
        .unwrap();
        (sandbox, budget)
    }

    fn rig(limits: Limits) -> (Sandbox, Budget) {
        let host = fake();
        let mut budget = Budget::new(host.clone(), limits, Cancel::default());
        let sandbox = Sandbox::new(host, &limits, &mut budget).unwrap();
        (sandbox, budget)
    }

    fn short() -> Limits {
        Limits {
            script: Duration::from_millis(100),
            total: Duration::from_millis(1000),
            ..Limits::default()
        }
    }

    fn action(body: &str) -> String {
        format!("tsumugi.action('a', async (input) => {{ {body} }});")
    }

    /// ゲストが要求する import は、設計の 9 個の WASI と、`tsumugi` の 4 個だけ(権限を広げる関数が増えたら気づく)。
    #[test]
    fn the_guest_imports_only_the_expected_functions() {
        let mut imports: Vec<String> = shared()
            .module
            .imports()
            .map(|i| format!("{}.{}", i.module(), i.name()))
            .collect();
        imports.sort();
        let mut expected: Vec<String> = [
            "wasi_snapshot_preview1.clock_time_get",
            "wasi_snapshot_preview1.environ_get",
            "wasi_snapshot_preview1.environ_sizes_get",
            "wasi_snapshot_preview1.fd_close",
            "wasi_snapshot_preview1.fd_fdstat_get",
            "wasi_snapshot_preview1.fd_seek",
            "wasi_snapshot_preview1.fd_write",
            "wasi_snapshot_preview1.proc_exit",
            "wasi_snapshot_preview1.random_get",
            "tsumugi.api_begin",
            "tsumugi.read_reply",
            "tsumugi.storage_get",
            "tsumugi.storage_set",
        ]
        .map(String::from)
        .into();
        expected.sort();
        assert_eq!(imports, expected);
    }

    /// 関門: 終わらない wasm が、燃料の単位ごとに止まり、時間の上限で中断され、1 単位が短い。
    #[test]
    fn an_endless_wasm_loop_is_cut_between_fuel_slices() {
        let (mut sandbox, mut budget) = wat_sandbox(short());
        let r = sandbox.call::<(), ()>("spin", (), &mut budget);
        assert_eq!(r, Err(RunError::ScriptTimeout));
        assert!(sandbox.slices > 1, "slices: {}", sandbox.slices);
        // 上限(100 ms)を超えて動いた分は、燃料の 1 単位以内。
        assert!(budget.spent < Duration::from_millis(250), "{:?}", budget.spent);
    }

    #[test]
    fn an_action_runs_to_completion() {
        let (mut sandbox, mut budget) = rig(Limits::default());
        let code = action("return { message: 'hi ' + input.x }");
        assert_eq!(
            sandbox.init(&code, &Limits::default(), &mut budget),
            Ok(Outcome::Running)
        );
        assert_eq!(
            sandbox.start("a", r#"{"x":2}"#, &mut budget),
            Ok(Outcome::Done(r#"{"message":"hi 2"}"#.into()))
        );
    }

    /// 関門: 保留中の API 呼び出しが登録され、ホストが結果を戻すと続きが動く。
    #[tokio::test]
    async fn a_pending_api_call_is_registered_and_resolved_by_the_host() {
        let (mut sandbox, mut budget) = rig(Limits::default());
        let code = action("const r = await tsumugi.api('x', { a: 1 }); return { message: String(r.n) }");
        sandbox.init(&code, &Limits::default(), &mut budget).unwrap();
        assert_eq!(sandbox.start("a", "{}", &mut budget), Ok(Outcome::Running));
        let mut calls = sandbox.take_calls();
        assert_eq!(calls.len(), 1);
        let (id, future) = calls.remove(0);
        let reply = future.await;
        assert_eq!(
            sandbox.resolve(id, &reply, &mut budget),
            Ok(Outcome::Done(r#"{"message":"1"}"#.into()))
        );
    }

    #[test]
    fn an_endless_script_in_the_guest_is_cut_by_the_time_limit() {
        let (mut sandbox, mut budget) = rig(short());
        sandbox
            .init(&action("while (true) {}"), &short(), &mut budget)
            .unwrap();
        assert_eq!(
            sandbox.start("a", "{}", &mut budget),
            Err(RunError::ScriptTimeout)
        );
        assert!(sandbox.slices > 1);
    }
}
```

- [ ] **Step 3: テストが失敗(コンパイルできない)ことを確かめる**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib plugin::sandbox 2>&1 | tail -20
```

Expected: コンパイルエラー(`Sandbox`、`Budget`、`shared` などが無い)。`plugin-guest/dist/guest.wasm` が無いという `build.rs` の停止ではないこと(無ければ Task 1 をやり直す)。

- [ ] **Step 4: 実装する**

`src-tauri/src/plugin/sandbox.rs` の先頭(`// (実装は Step 4)` の行を置き換える)に書く:

```rust
use super::engine::{Cancel, Host, HostFuture, Limits, RunError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use wasmi::{
    Caller, Config, Engine, Error, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TypedFunc, TypedResumableCall, WasmParams, WasmResults,
};

/// ゲストの wasm。`scripts/build-plugin-guest.sh` か CI の成果物が作る(無ければ `build.rs` が止める)。
const GUEST: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/plugin-guest/dist/guest.wasm"
));

/// 1 回に動かす燃料の量。燃料が尽きるたびに、ホストは取り消しと時間の上限を確かめる。
/// 1 単位の長さは、`an_endless_wasm_loop_is_cut_between_fuel_slices` が見張る。
const FUEL_SLICE: u64 = 2_000_000;
/// ゲストの線形メモリは、QuickJS の上限(`Limits::memory`)より大きく取る(スタック、入出力の文字列、libc の分)。
const WASM_MEMORY_HEADROOM: usize = 64 * 1024 * 1024;
/// API の名前と保存領域のキーの長さの上限。
const MAX_NAME_BYTES: usize = 4096;
/// API の引数と保存領域の値の長さの上限。
const MAX_ARG_BYTES: usize = 8 * 1024 * 1024;
/// `random_get` の 1 回の長さの上限。
const MAX_RANDOM_BYTES: usize = 1024 * 1024;
/// ゲストが返す出力(結果の JSON、エラー文)の長さの上限。
const MAX_OUT_BYTES: usize = 64 * 1024 * 1024;

/// ホスト関数が使う、1 回の実行ごとの状態。
struct Data {
    limits: StoreLimits,
    host: Arc<dyn Host>,
    /// ゲストが登録した、まだホストが受け取っていない API 呼び出し。
    calls: Vec<(u32, HostFuture)>,
    next_id: u32,
    /// 直前のホスト関数が用意した応答。ゲストが `read_reply` で取る。
    reply: Vec<u8>,
    started: Instant,
}

struct Shared {
    engine: Engine,
    module: Module,
    linker: Linker<Data>,
}

/// コンパイル済みのモジュールとリンカーは、プロセスで 1 つ(検証に約 7 ms)。
fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, GUEST).expect("the plugin guest is a valid wasm module");
        let linker = build_linker(&engine);
        Shared {
            engine,
            module,
            linker,
        }
    })
}

fn memory_of(caller: &Caller<'_, Data>) -> Result<Memory, Error> {
    caller
        .get_export("memory")
        .and_then(|e| e.into_memory())
        .ok_or_else(|| Error::new("guest has no memory"))
}

/// ゲストのメモリから読む。ポインタと長さは信用しない: 上限、オーバーフロー、範囲を検査する。
fn read_bytes(caller: &Caller<'_, Data>, ptr: i32, len: i32, max: usize) -> Result<Vec<u8>, Error> {
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    if len > max {
        return Err(Error::new("guest passed a too large length"));
    }
    let end = ptr
        .checked_add(len)
        .ok_or_else(|| Error::new("guest pointer overflows"))?;
    memory_of(caller)?
        .data(caller)
        .get(ptr..end)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| Error::new("guest pointer is out of range"))
}

fn read_string(caller: &Caller<'_, Data>, ptr: i32, len: i32, max: usize) -> Result<String, Error> {
    String::from_utf8(read_bytes(caller, ptr, len, max)?)
        .map_err(|_| Error::new("guest passed invalid UTF-8"))
}

fn write_bytes(caller: &mut Caller<'_, Data>, ptr: i32, bytes: &[u8]) -> Result<(), Error> {
    let ptr = ptr as u32 as usize;
    let memory = memory_of(caller)?;
    memory
        .write(&mut *caller, ptr, bytes)
        .map_err(|_| Error::new("guest pointer is out of range"))
}

fn set_reply(caller: &mut Caller<'_, Data>, text: String) -> Result<i32, Error> {
    let len = i32::try_from(text.len()).map_err(|_| Error::new("reply is too large"))?;
    caller.data_mut().reply = text.into_bytes();
    Ok(len)
}

const WASI: &str = "wasi_snapshot_preview1";
/// WASI のエラー番号 EBADF。
const EBADF: i32 = 8;

fn build_linker(engine: &Engine) -> Linker<Data> {
    let mut l = <Linker<Data>>::new(engine);
    let ok = "host function names are unique";

    // --- WASI: 必要な 9 個だけ。ファイル、ソケット、環境変数は渡さない。
    l.func_wrap(
        WASI,
        "environ_sizes_get",
        |mut c: Caller<'_, Data>, count: i32, size: i32| -> Result<i32, Error> {
            write_bytes(&mut c, count, &0u32.to_le_bytes())?;
            write_bytes(&mut c, size, &0u32.to_le_bytes())?;
            Ok(0)
        },
    )
    .expect(ok);
    l.func_wrap(WASI, "environ_get", |_a: i32, _b: i32| -> i32 { 0 })
        .expect(ok);
    l.func_wrap(
        WASI,
        "clock_time_get",
        |mut c: Caller<'_, Data>, id: i32, _precision: i64, out: i32| -> Result<i32, Error> {
            let nanos = if id == 0 {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0)
            } else {
                c.data().started.elapsed().as_nanos() as u64
            };
            write_bytes(&mut c, out, &nanos.to_le_bytes())?;
            Ok(0)
        },
    )
    .expect(ok);
    l.func_wrap(
        WASI,
        "random_get",
        |mut c: Caller<'_, Data>, buf: i32, len: i32| -> Result<i32, Error> {
            let len = len as u32 as usize;
            if len > MAX_RANDOM_BYTES {
                return Err(Error::new("random_get: length is too large"));
            }
            let mut bytes = vec![0u8; len];
            getrandom::fill(&mut bytes).map_err(|e| Error::new(e.to_string()))?;
            write_bytes(&mut c, buf, &bytes)?;
            Ok(0)
        },
    )
    .expect(ok);
    l.func_wrap(WASI, "fd_write", |_a: i32, _b: i32, _c: i32, _d: i32| -> i32 { EBADF })
        .expect(ok);
    l.func_wrap(WASI, "fd_close", |_a: i32| -> i32 { EBADF })
        .expect(ok);
    l.func_wrap(WASI, "fd_seek", |_a: i32, _b: i64, _c: i32, _d: i32| -> i32 { EBADF })
        .expect(ok);
    l.func_wrap(WASI, "fd_fdstat_get", |_a: i32, _b: i32| -> i32 { EBADF })
        .expect(ok);
    l.func_wrap(WASI, "proc_exit", |_code: i32| -> Result<(), Error> {
        Err(Error::new("guest called proc_exit"))
    })
    .expect(ok);

    // --- ゲストが使うホストの機能。`Host` トレイトへの橋渡しで、権限と回数の確認は `Host` 側にある。
    l.func_wrap(
        "tsumugi",
        "api_begin",
        |mut c: Caller<'_, Data>, ep: i32, ep_len: i32, p: i32, p_len: i32| -> Result<i32, Error> {
            let endpoint = read_string(&c, ep, ep_len, MAX_NAME_BYTES)?;
            let params = read_string(&c, p, p_len, MAX_ARG_BYTES)?;
            let data = c.data_mut();
            let id = data.next_id;
            data.next_id += 1;
            // 回数は、呼び出した時点で数える(`Host::api` の中で数える)。
            let future = data.host.api(endpoint, params);
            data.calls.push((id, future));
            Ok(id as i32)
        },
    )
    .expect(ok);
    l.func_wrap(
        "tsumugi",
        "storage_get",
        |mut c: Caller<'_, Data>, k: i32, k_len: i32| -> Result<i32, Error> {
            let key = read_string(&c, k, k_len, MAX_NAME_BYTES)?;
            let reply = c.data().host.storage_get(key);
            set_reply(&mut c, reply)
        },
    )
    .expect(ok);
    l.func_wrap(
        "tsumugi",
        "storage_set",
        |mut c: Caller<'_, Data>, k: i32, k_len: i32, v: i32, v_len: i32| -> Result<i32, Error> {
            let key = read_string(&c, k, k_len, MAX_NAME_BYTES)?;
            let value = read_string(&c, v, v_len, MAX_ARG_BYTES)?;
            let reply = c.data().host.storage_set(key, value);
            set_reply(&mut c, reply)
        },
    )
    .expect(ok);
    l.func_wrap(
        "tsumugi",
        "read_reply",
        |mut c: Caller<'_, Data>, dst: i32| -> Result<(), Error> {
            let reply = std::mem::take(&mut c.data_mut().reply);
            write_bytes(&mut c, dst, &reply)
        },
    )
    .expect(ok);
    l
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// まだ終わっていない(ホストの API 呼び出しの結果を待っている)。
    Running,
    /// 完了。操作の結果の JSON。
    Done(String),
    /// スクリプトの失敗。1 行のメッセージ。
    Script(String),
    /// メモリ上限を超えた。
    Memory,
}

/// 1 回の実行の、上限の勘定。スクリプトの時間は、ゲストを動かした時間だけを数える(ホストの待ちは含めない)。
pub struct Budget {
    limits: Limits,
    pub started: Instant,
    pub spent: Duration,
    cancel: Cancel,
    host: Arc<dyn Host>,
}

impl Budget {
    pub fn new(host: Arc<dyn Host>, limits: Limits, cancel: Cancel) -> Self {
        Self {
            limits,
            started: Instant::now(),
            spent: Duration::ZERO,
            cancel,
            host,
        }
    }

    /// 続けてはいけない理由があれば、その `RunError`。
    pub fn check(&self) -> Option<RunError> {
        if self.cancel.is_cancelled() {
            Some(RunError::Cancelled)
        } else if self.host.call_limit_hit() {
            Some(RunError::ApiLimit)
        } else if self.started.elapsed() > self.limits.total {
            Some(RunError::TotalTimeout)
        } else if self.spent > self.limits.script {
            Some(RunError::ScriptTimeout)
        } else {
            None
        }
    }
}

pub struct Sandbox {
    store: Store<Data>,
    instance: Instance,
    /// 動かした燃料の単位の数。
    pub slices: u64,
}

impl Sandbox {
    pub fn new(host: Arc<dyn Host>, limits: &Limits, budget: &mut Budget) -> Result<Self, RunError> {
        let s = shared();
        Self::from_module(&s.engine, &s.module, &s.linker, host, limits, budget)
    }

    fn from_module(
        engine: &Engine,
        module: &Module,
        linker: &Linker<Data>,
        host: Arc<dyn Host>,
        limits: &Limits,
        budget: &mut Budget,
    ) -> Result<Self, RunError> {
        let data = Data {
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory + WASM_MEMORY_HEADROOM)
                .instances(1)
                .memories(1)
                .build(),
            host,
            calls: Vec::new(),
            next_id: 0,
            reply: Vec::new(),
            started: Instant::now(),
        };
        let mut store = Store::new(engine, data);
        store.limiter(|d| &mut d.limits);
        store.set_fuel(FUEL_SLICE).map_err(|_| RunError::Panicked)?;
        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|_| RunError::Panicked)?;
        let mut sandbox = Self {
            store,
            instance,
            slices: 0,
        };
        // リアクターは、使う前に `_initialize` を呼ぶ(あれば)。
        if sandbox.instance.get_func(&sandbox.store, "_initialize").is_some() {
            sandbox.call::<(), ()>("_initialize", (), budget)?;
        }
        Ok(sandbox)
    }

    /// ゲストの関数を、燃料の単位に区切って呼ぶ。単位が尽きるたびに、上限を確かめる。
    fn call<P: WasmParams, R: WasmResults>(
        &mut self,
        name: &str,
        params: P,
        budget: &mut Budget,
    ) -> Result<R, RunError> {
        let func: TypedFunc<P, R> = self
            .instance
            .get_typed_func(&self.store, name)
            .map_err(|_| RunError::Panicked)?;
        self.store.set_fuel(FUEL_SLICE).map_err(|_| RunError::Panicked)?;
        let mut slice = Instant::now();
        let mut step = func.call_resumable(&mut self.store, params);
        loop {
            self.slices += 1;
            budget.spent += slice.elapsed();
            match step {
                Ok(TypedResumableCall::Finished(v)) => return Ok(v),
                Ok(TypedResumableCall::OutOfFuel(paused)) => {
                    if let Some(stop) = budget.check() {
                        return Err(stop);
                    }
                    self.store.set_fuel(FUEL_SLICE).map_err(|_| RunError::Panicked)?;
                    slice = Instant::now();
                    step = paused.resume(&mut self.store);
                }
                // ホスト関数のエラー(境界の検査に失敗した)も、ゲストの trap も、1 回の失敗にする。
                Ok(TypedResumableCall::HostTrap(_)) => return Err(RunError::Panicked),
                Err(e) => {
                    return Err(match e.as_trap_code() {
                        // ゲストのスタックを使い切った。QuickJS 自身の検査が先に効かなかった場合の保険。
                        Some(wasmi::TrapCode::StackOverflow) => {
                            RunError::Script("RangeError: Maximum call stack size exceeded".into())
                        }
                        _ => budget.check().unwrap_or(RunError::Panicked),
                    });
                }
            }
        }
    }

    fn memory(&self) -> Result<Memory, RunError> {
        self.instance
            .get_memory(&self.store, "memory")
            .ok_or(RunError::Panicked)
    }

    /// 文字列をゲストのメモリに置く。
    fn put(&mut self, text: &str, budget: &mut Budget) -> Result<(i32, i32), RunError> {
        let len = i32::try_from(text.len()).map_err(|_| RunError::Panicked)?;
        let ptr: i32 = self.call("alloc", len, budget)?;
        self.memory()?
            .write(&mut self.store, ptr as u32 as usize, text.as_bytes())
            .map_err(|_| RunError::Panicked)?;
        Ok((ptr, len))
    }

    fn out(&mut self, budget: &mut Budget) -> Result<String, RunError> {
        let ptr: i32 = self.call("out_ptr", (), budget)?;
        let len: i32 = self.call("out_len", (), budget)?;
        let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
        if len > MAX_OUT_BYTES {
            return Err(RunError::Panicked);
        }
        let end = ptr.checked_add(len).ok_or(RunError::Panicked)?;
        let bytes = self
            .memory()?
            .data(&self.store)
            .get(ptr..end)
            .map(<[u8]>::to_vec)
            .ok_or(RunError::Panicked)?;
        String::from_utf8(bytes).map_err(|_| RunError::Panicked)
    }

    fn outcome(&mut self, code: i32, budget: &mut Budget) -> Result<Outcome, RunError> {
        match code {
            0 => Ok(Outcome::Running),
            1 => Ok(Outcome::Done(self.out(budget)?)),
            2 => Ok(Outcome::Script(self.out(budget)?)),
            3 => Ok(Outcome::Memory),
            _ => Err(RunError::Panicked),
        }
    }

    pub fn init(&mut self, code: &str, limits: &Limits, budget: &mut Budget) -> Result<Outcome, RunError> {
        let (ptr, len) = self.put(code, budget)?;
        let memory = i32::try_from(limits.memory).map_err(|_| RunError::Panicked)?;
        let stack = i32::try_from(limits.stack).map_err(|_| RunError::Panicked)?;
        let code: i32 = self.call("init", (ptr, len, memory, stack), budget)?;
        self.outcome(code, budget)
    }

    pub fn start(&mut self, action: &str, input: &str, budget: &mut Budget) -> Result<Outcome, RunError> {
        let (ap, al) = self.put(action, budget)?;
        let (ip, il) = self.put(input, budget)?;
        let code: i32 = self.call("start", (ap, al, ip, il), budget)?;
        self.outcome(code, budget)
    }

    pub fn resolve(&mut self, id: u32, reply: &str, budget: &mut Budget) -> Result<Outcome, RunError> {
        let (ptr, len) = self.put(reply, budget)?;
        let code: i32 = self.call("resolve", (id as i32, ptr, len), budget)?;
        self.outcome(code, budget)
    }

    /// ゲストが登録した、まだ受け取っていない API 呼び出しを取り出す。
    pub fn take_calls(&mut self) -> Vec<(u32, HostFuture)> {
        std::mem::take(&mut self.store.data_mut().calls)
    }
}
```

- [ ] **Step 5: テストが通ることを確かめる**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib plugin::sandbox 2>&1 | tail -20; echo exit=${PIPESTATUS[0]}
```

Expected: 5 件とも通る。`exit=0`。

失敗したときの扱い:
- **コンパイルエラー**: wasmi / rquickjs の細かい型の違いを直す。直した内容を台帳に `Ruling:` で残す。
- **`the_guest_imports_only_the_expected_functions` が落ちる**: ゲストが想定外の import を要求している(差分がそのまま表示される)。止めて報告する(設計の前提が崩れる。ホストに実装する関数を増やす判断は、台帳に `Ruling:` で残す)。
- **`an_endless_wasm_loop_is_cut_between_fuel_slices` が `slices > 1` で落ちる**: 燃料切れからの再開が動いていない。**止めて報告する**(設計の前提が崩れる)。
- **`budget.spent` が 250 ms を超える**: 1 単位が長すぎる。`FUEL_SLICE` を下げて再計測し、決めた値と、1 単位の実測の時間を台帳に残す。
- **`an_action_runs_to_completion` などが `Panicked` になる**: ゲストの import が足りない、またはホスト関数の型が合わない。`cargo test ... -- --nocapture` と、wasmi のエラーの文言を見る。

- [ ] **Step 6: 1 単位の長さを記録する**

```bash
cargo test --lib plugin::sandbox::tests::an_endless_wasm_loop_is_cut_between_fuel_slices -- --nocapture 2>&1 | tail -5
```

テストの末尾に一時的に `eprintln!("slices={} spent={:?}", sandbox.slices, budget.spent);` を足して実行し、1 単位あたりの時間(`spent / slices`)を台帳に残してから、その行を消す。

- [ ] **Step 7: コミット**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri && cargo +stable fmt --all
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/build.rs src-tauri/src/plugin/mod.rs src-tauri/src/plugin/sandbox.rs
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "feat(plugin): wasmi でゲストを動かすサンドボックスを足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: `execute` をサンドボックスに置き換える

**Files:**
- Modify: `src-tauri/src/plugin/engine.rs`(`tests` モジュールは**変更しない**)
- Modify: `src-tauri/Cargo.toml`(`rquickjs` を 2 か所とも消す)

**Interfaces:**
- Consumes: Task 2 の `Sandbox`、`Budget`、`Outcome`(上の Produces のとおり)
- Produces: `engine.rs` の公開物は**変えない**: `Host`、`HostFuture`、`Limits`、`Cancel`、`RunError`、`execute(code: String, action_id: String, input: String, host: Arc<dyn Host>, limits: Limits, cancel: Cancel) -> Result<String, RunError>`

- [ ] **Step 1: 既存のテストが、置き換え前に通ることを確かめる(基準)**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib plugin::engine 2>&1 | tail -8; echo exit=${PIPESTATUS[0]}
```

Expected: `15 passed`、`exit=0`(まだネイティブの QuickJS での実行)。

- [ ] **Step 2: `engine.rs` の非テスト部分(1〜312 行目)を置き換える**

ファイルの先頭から `#[cfg(test)]` の直前までを、次の内容に**まるごと**置き換える(`#[cfg(test)] mod tests { ... }` は 1 文字も変えない):

```rust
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
```

- [ ] **Step 3: `Cargo.toml` から `rquickjs` を消す**

`src-tauri/Cargo.toml` の 2 行を消す: `[dependencies]` の `rquickjs = { version = "=0.15.0", features = ["futures"] }`(その直前にコメント行があれば、それも)と、Android の節の `rquickjs = { version = "=0.15.0", features = ["futures", "bindgen"] }`(直前の「Android には rquickjs の生成済みバインディングが無いので…」のコメント行も)。

- [ ] **Step 4: 既存のテストが、変更なしで通ることを確かめる**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib plugin:: 2>&1 | tail -15; echo exit=${PIPESTATUS[0]}
```

Expected: `plugin::` の全件(engine の 15 件を含む)が通る。`exit=0`。

失敗したときの扱い(テスト本体は直さない。直すのは実装):
- **`deep_recursion_is_a_script_error`** が `Panicked` や別の文言になる: QuickJS のスタック検査が wasm で効いていない可能性がある。Task 2 の `call` の `StackOverflow` の分岐が効いているか(`wasmi::TrapCode` の経路)、`Config::set_max_recursion_depth` / `set_max_stack_height` を `shared()` の `config` に足して、QuickJS 自身の検査が先に効くようにする。決めた値と理由を台帳に残す。
- **`memory_limit_is_enforced`** が `Panicked` になる: ゲストの線形メモリの上限(`WASM_MEMORY_HEADROOM`)に、QuickJS の上限より先に当たっている。`WASM_MEMORY_HEADROOM` を増やす。
- **`endless_scripts_are_interrupted`** の一部が通らない: `FUEL_SLICE` の単位ごとに `budget.check()` が呼ばれているか確かめる。
- **`waiting_for_the_host_is_not_script_time`** が `ScriptTimeout`: ゲストの起動(`init`)の時間が 100 ms を超えている。起動の実測を台帳に残し、止めて報告する(設計に関わる)。

- [ ] **Step 5: ライブラリ全体と、clippy を通す**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo +stable fmt --all && cargo test --lib 2>&1 | tail -6; echo exit=${PIPESTATUS[0]}
cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings 2>&1 | tail -5; echo exit=${PIPESTATUS[0]}
```

Expected: どちらも `exit=0`。`cargo test --lib` 全体で `tts::external::tests::an_unreachable_engine_is_reported_as_unreachable` が落ちたら、既知の不安定なテスト(単独で通る。今回の変更とは無関係)なので、単独で再実行して報告に書く。

- [ ] **Step 6: コミット**

```bash
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/plugin/engine.rs
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "feat(plugin): プラグインの実行を wasm のゲストに置き換える (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 境界、失敗、分離のテストを足す

**Files:**
- Modify: `src-tauri/src/plugin/sandbox.rs`(`tests` に追加)
- Modify: `src-tauri/src/plugin/engine.rs`(`tests` の**末尾に追加**。既存のテストは変えない)

**Interfaces:**
- Consumes: Task 2・3 の `Sandbox`、`Budget`、`execute`、`FakeHost`(`crate::plugin::testutil`)
- Produces: なし(テストのみ)。実装に不足が見つかったら、このタスクで直す

- [ ] **Step 1: 失敗するテストを書く(`sandbox.rs` の `tests` に追加)**

`sandbox.rs` の `mod tests` の末尾に足す:

```rust
    /// 悪意のあるゲストを想定する: ポインタと長さは信用せず、ホストは落ちずにその呼び出しを失敗にする。
    #[test]
    fn hostile_pointers_and_lengths_fail_the_call_without_hurting_the_host() {
        let cases: [(i32, i32, i32, i32); 5] = [
            (-16, 64, 0, 0),         // 末尾の外(0xFFFFFFF0)
            (0, i32::MAX, 0, 0),     // 巨大な長さ
            (0, -1, 0, 0),           // 0xFFFFFFFF
            (65_500, 100, 0, 0),     // メモリ(1 ページ = 65536)をまたぐ
            (0, 4, -8, 100),         // 引数の 2 つ目が範囲外
        ];
        for (a, b, c, d) in cases {
            let (mut sandbox, mut budget) = wat_sandbox(Limits::default());
            let r = sandbox.call::<(i32, i32, i32, i32), i32>("api", (a, b, c, d), &mut budget);
            assert_eq!(r, Err(RunError::Panicked), "{a} {b} {c} {d}");
            assert!(sandbox.take_calls().is_empty(), "{a} {b} {c} {d}");
        }
        let (mut sandbox, mut budget) = wat_sandbox(Limits::default());
        assert_eq!(
            sandbox.call::<(i32, i32), i32>("get", (-16, 64), &mut budget),
            Err(RunError::Panicked)
        );
        // 応答の書き込み先が範囲外のときも、同じ(trap のあとのインスタンスは使い回さず、作り直す)。
        let (mut sandbox, mut budget) = wat_sandbox(Limits::default());
        let n = sandbox
            .call::<(i32, i32), i32>("get", (0, 0), &mut budget)
            .unwrap();
        assert!(n > 0);
        assert_eq!(
            sandbox.call::<i32, ()>("reply", -16, &mut budget),
            Err(RunError::Panicked)
        );
    }

    #[test]
    fn a_trap_in_the_guest_is_a_panicked_run_and_the_next_run_works() {
        let (mut sandbox, mut budget) = wat_sandbox(Limits::default());
        assert_eq!(
            sandbox.call::<(), ()>("boom", (), &mut budget),
            Err(RunError::Panicked)
        );
        let (mut next, mut budget) = rig(Limits::default());
        next.init(&action("return {}"), &Limits::default(), &mut budget)
            .unwrap();
        assert_eq!(
            next.start("a", "{}", &mut budget),
            Ok(Outcome::Done("{}".into()))
        );
    }
```

(`get` は、空のキー `(0, 0)` で `FakeHost::storage_get` が `{"ok":null}`(長さ > 0)を返すので、`n > 0` になる。)

- [ ] **Step 2: 失敗するテストを書く(`engine.rs` の `tests` の末尾に追加)**

`engine.rs` の `mod tests` の最後の `}` の直前に足す:

```rust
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
            run("return { message: typeof globalThis.leaked }").await.unwrap(),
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

    /// 日本語と絵文字(UTF-8 の複数バイト、サロゲートペア)が、入力、保存領域、戻り値で壊れない。
    #[tokio::test]
    async fn non_ascii_text_survives_the_boundary() {
        let text = "\u{65e5}\u{672c}\u{8a9e}\u{1f600}";
        let (r, _) = run_code(
            action(
                "await tsumugi.storage.set('k', '\\u65e5\\u672c\\u8a9e\\ud83d\\ude00'); \
                 return { message: await tsumugi.storage.get('k'), echoed: input.t }",
            ),
            Limits::default(),
        )
        .await;
        // 入力は固定(`{"x":2}`)なので、`echoed` は無い。保存領域の往復だけを見る。
        assert_eq!(r.unwrap(), format!(r#"{{"message":"{text}"}}"#));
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

    /// 速度の回帰の検知用。測った値(起動 約 5 ms、JSON 200 件 約 30 ms)の 10 倍以上の余裕を持たせる。
    #[tokio::test]
    async fn startup_and_json_work_stay_within_a_loose_budget() {
        let t = std::time::Instant::now();
        run("return {}").await.unwrap();
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        let t = std::time::Instant::now();
        run("const a = []; for (let i = 0; i < 200; i++) a.push({ id: 'n' + i, text: 'x'.repeat(50), n: i }); return { message: String(JSON.parse(JSON.stringify(a)).length) }")
            .await
            .unwrap();
        assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed());
    }
```

注: `non_ascii_text_survives_the_boundary` の `echoed: input.t` は、固定の入力 `{"x":2}` に `t` が無いので `undefined` になり、`JSON.stringify` が落とす。期待値に現れないのはこのため(コメントのとおり)。

- [ ] **Step 3: テストを実行する**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib plugin:: -- --nocapture 2>&1 | grep -v "^warning" | tail -40; echo exit=${PIPESTATUS[0]}
```

Expected: すべて通る。`stackTraceLimit input:` の行の結果(`Ok` か `Err(...)`)を台帳に残す(ネイティブでは abort の見込みの入力が、ゲストの中でどうなるかの、初めての実測)。

失敗したときの扱い(実装を直す):
- **`hostile_pointers...` で `Panicked` にならずに通る**: `read_bytes` の検査が足りない。検査を直す。
- **`non_ascii...` が文字化けする**: `put`(ゲストへの書き込み)か `out`(読み出し)が、バイト数と文字数を取り違えている。
- **`a_one_mebibyte_reply...` が失敗する**: `MAX_ARG_BYTES` / `MAX_OUT_BYTES` の上限か、ゲストの線形メモリの上限(`WASM_MEMORY_HEADROOM`)に当たっている。

- [ ] **Step 4: コミット**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri && cargo +stable fmt --all
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add src-tauri/src/plugin/sandbox.rs src-tauri/src/plugin/engine.rs
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "test(plugin): wasm の境界と失敗と分離のテストを足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: CI(ゲストのビルドと、成果物の取り出し)

**Files:**
- Create: `.github/workflows/plugin-guest.yml`
- Create: `.github/actions/fetch-plugin-guest/action.yml`
- Modify: `.github/workflows/test.yml`、`release.yml`、`nightly.yml`、`local-translate-build.yml`

**Interfaces:**
- Consumes: Task 1 の `scripts/build-plugin-guest.sh`(`src-tauri/plugin-guest/dist/guest.wasm` を作る)
- Produces: 成果物 `plugin-guest`(`guest.wasm` 1 ファイル)。再利用ワークフロー `./.github/workflows/plugin-guest.yml`(`workflow_call`)と、コンポジットアクション `./.github/actions/fetch-plugin-guest`(成果物を `src-tauri/plugin-guest/dist/` に置く)

CI は、push しないと実行できない。このタスクの検証は、`actionlint` と YAML の構文確認まで。実際の実行は、利用者が CI を見て確かめる(結果を待たない)。

- [ ] **Step 1: 再利用ワークフローを書く**

`.github/workflows/plugin-guest.yml`:

```yaml
name: plugin-guest

# プラグインのゲスト(wasm、Issue #559)をビルドして、成果物 `plugin-guest` に置く。
# 他のワークフローが `uses: ./.github/workflows/plugin-guest.yml` で呼び、成果物を使うジョブは
# `./.github/actions/fetch-plugin-guest` で取り出す。バイナリはリポジトリに置かない。
# wasi-sdk の版とハッシュは scripts/build-plugin-guest.sh が固定して検証する。
on:
  workflow_call:

permissions:
  contents: read

jobs:
  build:
    runs-on: ubuntu-24.04
    timeout-minutes: 20
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v4

      # dtolnay/rust-toolchain@stable is an intentionally moving branch that always
      # resolves the current stable Rust release, so it is left unpinned by design.
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: wasm32-wasip1

      - name: Build the guest
        run: scripts/build-plugin-guest.sh

      - name: Show the hash
        run: sha256sum src-tauri/plugin-guest/dist/guest.wasm | tee -a "$GITHUB_STEP_SUMMARY"

      - uses: actions/upload-artifact@043fb46d1a93c77aae656e7c1c64a875d1fc6a0a # v7.0.1
        with:
          name: plugin-guest
          path: src-tauri/plugin-guest/dist/guest.wasm
          if-no-files-found: error
          retention-days: 7
```

(キャッシュは使わない: wasi-sdk の取得と数十秒のビルドで足りる。`rust-cache` を足すと Actions のキャッシュの上限 10 GB に影響する(Issue #710)ので足さない。)

- [ ] **Step 2: コンポジットアクションを書く**

`.github/actions/fetch-plugin-guest/action.yml`:

```yaml
name: fetch-plugin-guest
description: プラグインのゲスト(wasm、Issue #559)の成果物を取り出す。plugin-guest ジョブが先に終わっていること。

runs:
  using: composite
  steps:
    - uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333 # v8.0.2
      with:
        name: plugin-guest
        path: src-tauri/plugin-guest/dist
```

- [ ] **Step 3: 使うジョブを書き換える(スクリプトで、決まった形に)**

一時的なスクリプト(コミットしない)を書いて実行する。やることは、対象のジョブごとに(1)`needs` に `plugin-guest` を足す(無ければ作る)、(2)最初の `actions/checkout` のステップの**直後**に `./.github/actions/fetch-plugin-guest` のステップを足す、(3)ワークフローの末尾に `plugin-guest:` ジョブ(`uses: ./.github/workflows/plugin-guest.yml`)を足す。

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
python3 - <<'EOF'
import re

TARGETS = {
    ".github/workflows/test.yml": ["rust-test", "clippy", "rust-coverage", "e2e", "android-build"],
    ".github/workflows/release.yml": ["release", "android"],
    ".github/workflows/nightly.yml": ["build", "android"],
    ".github/workflows/local-translate-build.yml": ["check"],
}
FETCH = "- uses: ./.github/actions/fetch-plugin-guest"

def indent_of(line):
    return len(line) - len(line.lstrip(" "))

for path, jobs in TARGETS.items():
    lines = open(path, encoding="utf-8").read().split("\n")
    start = lines.index("jobs:")
    # ジョブの範囲(`  name:` から、次の `  name:` の前まで)
    heads = [(i, l[2:-1]) for i, l in enumerate(lines)
             if i > start and re.fullmatch(r"  [A-Za-z0-9_-]+:", l)]
    ranges = {name: (i, heads[k + 1][0] if k + 1 < len(heads) else len(lines))
              for k, (i, name) in enumerate(heads)}
    edits = []  # (行番号, 追加する行のリスト, 置き換えるか)
    for job in jobs:
        a, b = ranges[job]
        # needs
        needs_i = next((i for i in range(a, b) if re.match(r"    needs:", lines[i])), None)
        if needs_i is None:
            edits.append((a + 1, ["    needs: plugin-guest"], False))
        else:
            value = lines[needs_i].split(":", 1)[1].strip()
            if value.startswith("["):
                items = [x.strip() for x in value.strip("[]").split(",") if x.strip()]
            else:
                items = [value]
            lines[needs_i] = "    needs: [" + ", ".join(items + ["plugin-guest"]) + "]"
        # checkout の直後(ステップの終わり)
        c = next(i for i in range(a, b) if "uses: actions/checkout@" in lines[i])
        ind = indent_of(lines[c]) - 2  # `- uses:` の `-` の位置
        j = c + 1
        while j < b and (lines[j].strip() == "" or indent_of(lines[j]) > ind):
            j += 1
        # 空行は、次のステップの前に残す
        k = j
        while lines[k - 1].strip() == "":
            k -= 1
        edits.append((k, [" " * ind + FETCH], False))
    for pos, new, _ in sorted(edits, key=lambda e: -e[0]):
        lines[pos:pos] = new
    # plugin-guest ジョブはファイルの末尾に足す(`jobs:` の直後に入れると、先頭のジョブの説明コメントと離れる)
    while lines and lines[-1] == "":
        lines.pop()
    lines += [
        "",
        "  # プラグインのゲスト(wasm、Issue #559)。Rust をビルドするジョブが成果物を使う。",
        "  plugin-guest:",
        "    uses: ./.github/workflows/plugin-guest.yml",
        "",
    ]
    open(path, "w", encoding="utf-8").write("\n".join(lines))
    print("edited", path)
EOF
git diff --stat .github/workflows
```

Expected: 4 つのファイルが変わる。`git diff .github/workflows` を読み、次を確かめる:
- 各対象ジョブの `needs` に `plugin-guest` が入っている(`needs: changes` → `needs: [changes, plugin-guest]` など)
- 各対象ジョブの最初の `actions/checkout` のステップの直後に、同じ字下げで `- uses: ./.github/actions/fetch-plugin-guest` が入っている(`with:` を持つ checkout の場合は、`with:` の後ろ)
- 各ワークフローの末尾に `plugin-guest:` ジョブが入っている(`jobs:` の最後のジョブの後ろ)

スクリプトが期待どおりに動かなかったら、スクリプトを直さずに、`git checkout .github/workflows` で戻して、手で同じ編集をする。

- [ ] **Step 4: `test.yml` の `changes` フィルターを確かめる**

`changes` ジョブの `code` フィルターは `'**'` から docs と Markdown を除く形なので、`scripts/`、`src-tauri/plugin-guest/`、`.github/` の変更は `code: true` になる。**変更は不要**。確かめるだけ:

```bash
grep -n "'\*\*'\|'!docs\|'!\*\*/\*.md'" .github/workflows/test.yml
```

Expected: 上の 3 行がそのまま残っている。

- [ ] **Step 5: bindgen の指定を消す**

`rquickjs-sys` の bindgen のための指定(`BINDGEN_EXTRA_CLANG_ARGS_*` と、その直前のコメント 1 行)を、4 つのワークフローから消す。

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
python3 - <<'EOF'
import re
for path in [".github/workflows/test.yml", ".github/workflows/release.yml", ".github/workflows/nightly.yml"]:
    lines = open(path, encoding="utf-8").read().split("\n")
    out = []
    for line in lines:
        if "rquickjs-sys(プラグイン、Issue #559)の bindgen" in line:
            continue
        if re.match(r"\s+BINDGEN_EXTRA_CLANG_ARGS_[a-z0-9_]+:", line):
            continue
        out.append(line)
    open(path, "w", encoding="utf-8").write("\n".join(out))
EOF
grep -rn "BINDGEN\|rquickjs" .github/ | head
```

Expected: `grep` が何も出さない(`llama.cpp` の指定は `BINDGEN` を使っていないので影響しない)。もし `BINDGEN` が残り、`rquickjs` 以外の理由(llama.cpp など)のコメントが付いているなら、消さずに残して報告する。

- [ ] **Step 6: 検証する**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
actionlint .github/workflows/*.yml .github/actions/fetch-plugin-guest/action.yml 2>&1 | head -30; echo exit=${PIPESTATUS[0]}
python3 -c "import yaml,glob; [yaml.safe_load(open(f)) for f in glob.glob('.github/workflows/*.yml')+['.github/actions/fetch-plugin-guest/action.yml']]; print('yaml ok')"
```

Expected: `actionlint` が `exit=0`(新しい指摘が無い。もともとあった指摘は、このブランチの前後で増えていないことを `git stash` を使わずに、`git show HEAD:.github/workflows/test.yml | actionlint -` などで比べる)。`yaml ok`。

- [ ] **Step 7: コミット**

```bash
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add .github
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "ci(plugin): ゲストの wasm を CI でビルドして成果物にする (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: ドキュメントとライセンス表示

**Files:**
- Modify: `CLAUDE.md`
- Modify: `licenses/supplement.json`、`licenses/overrides/README.md`
- Create: `licenses/overrides/WebAssembly-wasi-libc-LICENSE*.txt`(調べた結果に応じて)
- Modify: `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`(「残るリスク」)
- Modify: `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`(実測の追記)

**Interfaces:**
- Consumes: Task 1〜5 の結果(ゲストのビルド手順、実測の値、台帳の `Ruling:`)
- Produces: なし

- [ ] **Step 1: wasi-libc のライセンスを調べる**

wasi-sdk 24 のアーカイブには、wasi-libc のライセンス本文が入っていない(確認済み: `LICENSE` を含むファイルが無い)。wasi-libc のリポジトリの、wasi-sdk 24 が指すコミットを調べ、本文を取る。

```bash
D=/tmp/claude-1000/s/404791526496/scratchpad/wasi-libc-license && mkdir -p $D && cd $D
gh api 'repos/WebAssembly/wasi-sdk/contents/src/wasi-libc?ref=wasi-sdk-24' --jq '{type, sha, submodule_git_url}'
```

出力の `sha` が wasi-libc のコミット。そのコミットのリポジトリ直下の `LICENSE`、`LICENSE-MIT`、`LICENSE-APACHE`、`LICENSE-APACHE-LLVM`(あるもの)を取得する:

```bash
SHA=<上で得た sha>
gh api "repos/WebAssembly/wasi-libc/contents/?ref=$SHA" --jq '.[] | select(.name | test("LICENSE|COPYING|NOTICE")) | .name'
for f in <上で出たファイル名>; do gh api "repos/WebAssembly/wasi-libc/contents/$f?ref=$SHA" --jq .content | base64 -d > "$f"; done
head -30 LICENSE
```

Expected: `LICENSE` に、複数のライセンス(Apache-2.0 WITH LLVM-exception、Apache-2.0、MIT、CC0 など、`libc-bottom-half` と `dlmalloc` などの分担)の説明がある。**宣言と本文の種類が一致することを確かめる**(`licenses/overrides/README.md` の注意)。ゲストが実際にリンクする部分(`libc-bottom-half`、`libc-top-half` の musl、`dlmalloc` など)の条件を、本文から読み取って、台帳に書く。判断できない条件があれば、止めて利用者に報告する(法的な判断を自分でしない)。

- [ ] **Step 2: ライセンス本文を置く**

取得したファイルを `licenses/overrides/` に、既存の命名(`<組織>-<リポジトリ>-<ファイル名>.txt`)で置く。例: `licenses/overrides/WebAssembly-wasi-libc-LICENSE.txt`。`licenses/overrides/README.md` の表に、取得元(リポジトリとコミットの先頭 12 文字)の行を足す。

- [ ] **Step 3: `supplement.json` を直す**

`licenses/supplement.json` を読み、次のとおり直す:

1. `rustTextOverrides` の `"https://github.com/DelSkayn/rquickjs.git"` の行: 本体の依存から `rquickjs` が消えたので、`cargo-about` の一覧に出なくなる。**消さずに、ビルドが通るかを確かめてから**消す(残しても害は無いかを、`frontend/scripts/generate-rust-licenses.mjs` の挙動で確かめる: 未使用のエントリがエラーになるなら消す)。
2. `components` の `QuickJS-NG (rquickjs)` の行は**残す**(ゲストに入っている)。そのすぐ後ろに、ゲストに入るものを足す:
   - `rquickjs`(MIT、`https://github.com/DelSkayn/rquickjs`、本文は `licenses/overrides/DelSkayn-rquickjs-LICENSE.txt`)
   - `wasi-libc`(Step 1 で確かめた条件、`https://github.com/WebAssembly/wasi-libc`、`files` は Step 2 で置いたファイル)

`components` の既存の項目と同じ形(`name` / `license` / `url` / `files`)で書く。

- [ ] **Step 4: ライセンス生成が通ることを確かめる**

`cargo-about` 0.8.4 が入っていれば:

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/frontend
node scripts/generate-rust-licenses.mjs 2>&1 | tail -10; echo exit=${PIPESTATUS[0]}
```

Expected: `exit=0`。`wasmi` と、その依存(`wasmi_core`、`wasmi_collections` など)のライセンスが許可リスト(`src-tauri/about.toml`)に無くて失敗したら、条件を確かめてから許可リストに足すか、止めて報告する(CLAUDE.md: 「許可リストに無いライセンスは、条件を確かめてから足す」)。`cargo-about` が無ければ、その旨を報告に書き、CI の `licenses` ジョブで確かめる。

- [ ] **Step 5: `CLAUDE.md` を直す**

`CLAUDE.md` を読み、次のとおり直す:

1. 「`rquickjs` の Android ビルドは bindgen を使う。…」で始まる段落を**まるごと消す**(`rquickjs` は本体の依存から消えた)。
2. 「`plugin/` — プラグイン(実験的、…)」の項目の次の部分を直す:
   - 「利用者の JavaScript を QuickJS(`rquickjs`)で実行する。`engine.rs`(1 回の実行と上限。呼び出しのたびにランタイムを作り直す)・`runtime.rs`(専用スレッド。`rquickjs` の future は `Send` でない)」を、次に置き換える:
     「利用者の JavaScript を、wasm にした QuickJS(ゲスト)で実行する(分離の設計は `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`)。`sandbox.rs`(wasmi の層。燃料の小さな単位で実行して、取り消しと時間の上限を確かめる。ゲストに渡す WASI は 9 個だけで、境界のポインタと長さは信用せず検査する)・`engine.rs`(1 回の実行と上限。ゲストが登録した API 呼び出しをホストが実行して結果を戻す。呼び出しのたびにゲストのインスタンスを作り直す)・`runtime.rs`(専用スレッド)」
   - 「**`rquickjs` の `rust-alloc` / `allocator` feature を有効にしない**(メモリ上限が黙って効かなくなる。テストが検出する)。」を、「**ゲスト(`src-tauri/plugin-guest`)の `rquickjs` の `rust-alloc` / `allocator` feature を有効にしない**(メモリ上限が黙って効かなくなる。`engine.rs` の `memory_limit_is_enforced` が検出する)。**ゲストの wasm(`src-tauri/plugin-guest/dist/guest.wasm`)は git の管理外**で、`scripts/build-plugin-guest.sh` が作る(wasi-sdk 24.0 を、ハッシュを検証して取得する。要るのは `curl`、`tar`、rustup のターゲット `wasm32-wasip1`)。CI は `plugin-guest` ジョブが作った成果物を、Rust をビルドするジョブが取り出す。無いと `build.rs` が止まる。」に置き換える。
3. 「Commands」の節の、`cd src-tauri && cargo test` の行の前に、次を足す:
   「`scripts/build-plugin-guest.sh  # 初回と、src-tauri/plugin-guest を変えたあとに 1 回。プラグインの wasm のゲストを作る(cargo test や cargo tauri dev の前に要る)`」

- [ ] **Step 6: 設計書に実測を追記する**

`docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md` の「残るリスク」の、`QuickJS の脆弱性の履歴は未調査` の項目を、「QuickJS は wasm のゲストの中で動き、乗っ取られてもトークンには届かない(`2026-12-26-issue-559-plugin-wasm-isolation-design.md`)。wasmi 自体の欠陥と、境界の実装ミスへの歯止めは無い」に直す。

`docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md` の末尾に節「## 実装の結果」を足し、台帳の `Ruling:` と実測を書く: 燃料の 1 単位の長さ(Task 2 Step 6)、`FUEL_SLICE` の値、`Config` に足した値(あれば)、`an_input_that_aborts_native_quickjs_does_not_hurt_the_host` の結果、起動と JSON の実測、ゲストの wasm の大きさ、wasi-libc の条件(Step 1)、ゲストのビルドの再現性(同じソースを 2 回ビルドして `sha256sum` が一致するか。一致しなければ、その旨と理由の推測を書く)。

再現性は、ここで実際に確かめる:

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation
scripts/build-plugin-guest.sh | tail -1
rm -rf src-tauri/plugin-guest/target/cargo
scripts/build-plugin-guest.sh | tail -1
```

Expected: 2 回のハッシュが一致するか、しないかを、そのまま記録する。

- [ ] **Step 7: 全体を確かめる**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation/src-tauri
cargo test --lib 2>&1 | tail -6; echo exit=${PIPESTATUS[0]}
cargo +stable fmt --all --check; echo fmt=$?
cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings 2>&1 | tail -3; echo clippy=${PIPESTATUS[0]}
```

Expected: 3 つとも 0。`tts::external::tests::an_unreachable_engine_is_reported_as_unreachable` の不安定な失敗は、単独で通るなら報告に書く。

Android の確認(`cargo check --lib --target aarch64-linux-android`)は、`CLAUDE.md` の手順(NDK r27c、`ANDROID_NDK_ROOT`、`CC_<target>` など)を満たせるときだけ行う。`wasmi` と `getrandom` の型の確認が目的。満たせなければ、行っていないと報告に書く(armv7 の実行は、もともと未確認)。

- [ ] **Step 8: コミット**

```bash
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation add CLAUDE.md licenses docs
git -C /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/wasm-isolation commit -m "docs(plugin): wasm 分離の手順とライセンス表示を足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

## 完了のあと

- push と PR は、利用者の確認を取ってから行う。PR 本文に `Fixes #559` を書かない(Issue は閉じない)。PR 本文は `.github/pull_request_template.md` の構成に手で合わせ、末尾に `🤖 Generated with [Claude Code](https://claude.com/claude-code)` を付ける。
- push したあとの CI は、見に行かない(利用者が見る)。CI で初めて確かめられるもの(ゲストのビルドのジョブ、成果物の受け渡し、Windows と macOS のジョブ、Android のビルド)は、PR 本文の「検証」に「未確認(CI で確認)」と書く。
- Issue #559 の「別プロセス/サンドボックスへの分離」のチェックは、PR がマージされ、CI が通ってから、利用者の確認を取って更新する。
- 速度の測定(デスクトップと Android のエミュレーター x86_64)は、このプランの範囲外で、CI で確かめられない。実機相当の確認は、PR のあとに別途行う(armv7 は未確認のまま)。
