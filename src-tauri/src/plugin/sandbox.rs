//! wasm のゲスト(QuickJS)を wasmi で動かす(Issue #559)。権限は確かめない: すべて `Host` 側で確かめる。
//! 設計は `docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md`。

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

    // --- WASI: 必要な 10 個だけ。ファイル、ソケット、環境変数は渡さない。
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
    l.func_wrap(
        WASI,
        "fd_write",
        |_a: i32, _b: i32, _c: i32, _d: i32| -> i32 { EBADF },
    )
    .expect(ok);
    l.func_wrap(WASI, "fd_close", |_a: i32| -> i32 { EBADF })
        .expect(ok);
    l.func_wrap(
        WASI,
        "fd_seek",
        |_a: i32, _b: i64, _c: i32, _d: i32| -> i32 { EBADF },
    )
    .expect(ok);
    l.func_wrap(WASI, "fd_fdstat_get", |_a: i32, _b: i32| -> i32 { EBADF })
        .expect(ok);
    // dlmalloc などが、待ちの途中で譲る。単一スレッドなので、何もしない(副作用が無い)。
    l.func_wrap(WASI, "sched_yield", || -> i32 { 0 }).expect(ok);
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
    pub fn new(
        host: Arc<dyn Host>,
        limits: &Limits,
        budget: &mut Budget,
    ) -> Result<Self, RunError> {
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
        if sandbox
            .instance
            .get_func(&sandbox.store, "_initialize")
            .is_some()
        {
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
        // 1 単位で終わる呼び出しが続いても、上限を超えたあとは動かさない。
        if let Some(stop) = budget.check() {
            return Err(stop);
        }
        let func: TypedFunc<P, R> = self
            .instance
            .get_typed_func(&self.store, name)
            .map_err(|_| RunError::Panicked)?;
        self.store
            .set_fuel(FUEL_SLICE)
            .map_err(|_| RunError::Panicked)?;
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
                    self.store
                        .set_fuel(FUEL_SLICE)
                        .map_err(|_| RunError::Panicked)?;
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

    pub fn init(
        &mut self,
        code: &str,
        limits: &Limits,
        budget: &mut Budget,
    ) -> Result<Outcome, RunError> {
        let (ptr, len) = self.put(code, budget)?;
        let memory = i32::try_from(limits.memory).map_err(|_| RunError::Panicked)?;
        let stack = i32::try_from(limits.stack).map_err(|_| RunError::Panicked)?;
        let code: i32 = self.call("init", (ptr, len, memory, stack), budget)?;
        self.outcome(code, budget)
    }

    pub fn start(
        &mut self,
        action: &str,
        input: &str,
        budget: &mut Budget,
    ) -> Result<Outcome, RunError> {
        let (ap, al) = self.put(action, budget)?;
        let (ip, il) = self.put(input, budget)?;
        let code: i32 = self.call("start", (ap, al, ip, il), budget)?;
        self.outcome(code, budget)
    }

    pub fn resolve(
        &mut self,
        id: u32,
        reply: &str,
        budget: &mut Budget,
    ) -> Result<Outcome, RunError> {
        let (ptr, len) = self.put(reply, budget)?;
        let code: i32 = self.call("resolve", (id as i32, ptr, len), budget)?;
        self.outcome(code, budget)
    }

    /// ゲストが登録した、まだ受け取っていない API 呼び出しを取り出す。
    pub fn take_calls(&mut self) -> Vec<(u32, HostFuture)> {
        std::mem::take(&mut self.store.data_mut().calls)
    }
}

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
        let module = Module::new(&shared.engine, wat::parse_str(WAT).unwrap()).unwrap();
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

    /// ゲストが要求する import は、10 個の WASI と、`tsumugi` の 4 個だけ(権限を広げる関数が増えたら気づく)。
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
            "wasi_snapshot_preview1.sched_yield",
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
        assert!(
            budget.spent < Duration::from_millis(250),
            "{:?}",
            budget.spent
        );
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
        let code =
            action("const r = await tsumugi.api('x', { a: 1 }); return { message: String(r.n) }");
        sandbox
            .init(&code, &Limits::default(), &mut budget)
            .unwrap();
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

    /// 悪意のあるゲストを想定する: ポインタと長さは信用せず、ホストは落ちずにその呼び出しを失敗にする。
    #[test]
    fn hostile_pointers_and_lengths_fail_the_call_without_hurting_the_host() {
        let cases: [(i32, i32, i32, i32); 5] = [
            (-16, 64, 0, 0),     // 末尾の外(0xFFFFFFF0)
            (0, i32::MAX, 0, 0), // 巨大な長さ
            (0, -1, 0, 0),       // 0xFFFFFFFF
            (65_500, 100, 0, 0), // メモリ(1 ページ = 65536)をまたぐ
            (0, 4, -8, 100),     // 引数の 2 つ目が範囲外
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

    /// 上限を超えたあとは、1 単位の燃料で終わる呼び出しでも、実行の前に止まる(燃料が尽きるまで気づかない、を避ける)。
    #[test]
    fn a_call_is_refused_once_the_script_time_is_already_spent() {
        let (mut sandbox, mut budget) = wat_sandbox(short());
        budget.spent = Duration::from_secs(1);
        assert_eq!(
            sandbox.call::<(i32, i32), i32>("get", (0, 0), &mut budget),
            Err(RunError::ScriptTimeout)
        );
        let (mut sandbox, mut budget) = wat_sandbox(short());
        assert!(sandbox
            .call::<(i32, i32), i32>("get", (0, 0), &mut budget)
            .is_ok());
    }

    /// ゲストに渡した入力は、使い終わったら解放される(解放しないと、繰り返しでゲストのメモリを使い切る)。
    #[test]
    fn inputs_handed_to_the_guest_are_freed() {
        // 見たいのはメモリの解放なので、時間では打ち切らない(カバレッジ計測の下では遅く、既定の 5 秒を超える)。
        let limits = Limits {
            script: Duration::from_secs(600),
            total: Duration::from_secs(600),
            ..Limits::default()
        };
        let (mut sandbox, mut budget) = rig(limits);
        sandbox
            .init(&action("return {}"), &limits, &mut budget)
            .unwrap();
        let big = "x".repeat(1024 * 1024);
        // 解放しないと 120 MiB になり、ゲストの線形メモリの上限(約 96 MiB)を超えて失敗する。
        for i in 0..120 {
            assert_eq!(
                sandbox.resolve(9999, &big, &mut budget),
                Ok(Outcome::Running),
                "round {i}"
            );
        }
    }
}
