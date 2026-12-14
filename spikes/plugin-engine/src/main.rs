//! Issue #559 の使い捨て検証。項目ごとに子プロセスで実行し、ハングとクラッシュも結果にする。
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(feature = "luau")]
mod luau;
#[cfg(feature = "quickjs")]
mod quickjs;

pub const DEADLINE: Duration = Duration::from_millis(500);
pub const MEMORY_LIMIT: usize = 32 << 20;
const WATCHDOG: Duration = Duration::from_secs(20);

pub type Outcome = Result<String, String>;

/// 中断ハンドラと共有する期限。
#[derive(Clone)]
pub struct Deadline(Arc<Mutex<Instant>>);
impl Deadline {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Instant::now() + DEADLINE)))
    }
    pub fn reset(&self) {
        *self.0.lock().unwrap() = Instant::now() + DEADLINE;
    }
    pub fn expired(&self) -> bool {
        Instant::now() > *self.0.lock().unwrap()
    }
}

const CHECKS: &[&str] = &[
    "basic",
    "globals",
    "async_host",
    "async_timeout",
    "loop",
    "loop_catch",
    "loop_after_await",
    "loop_nested_async",
    "memory",
    "memory_catch",
    "recursion",
    "native_pattern",
    "native_builtin",
    #[cfg(feature = "luau")]
    "memory_gc",
    "require_file",
    #[cfg(feature = "luau")]
    "require_removed",
];

fn engines() -> Vec<&'static str> {
    [
        #[cfg(feature = "luau")]
        "luau",
        #[cfg(feature = "quickjs")]
        "quickjs",
    ]
    .to_vec()
}

fn run_child(engine: &str, check: &str) -> Outcome {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    rt.block_on(async {
        match engine {
            #[cfg(feature = "luau")]
            "luau" => luau::run(check).await,
            #[cfg(feature = "quickjs")]
            "quickjs" => quickjs::run(check).await,
            _ => Err(format!("unknown engine {engine}")),
        }
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 {
        // アプリでは tokio のワーカー(スタック 2MB)で動かすので、同じ大きさのスレッドで実行する。
        let (engine, check) = (args[1].clone(), args[2].clone());
        let result = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || run_child(&engine, &check))
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("panicked".into()));
        let (code, text) = match result {
            Ok(t) => (0, t),
            Err(t) => (1, t),
        };
        println!("{text}");
        std::process::exit(code);
    }
    println!(
        "target: {}-{}",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    for engine in engines() {
        for check in CHECKS {
            if engine != "luau" && ["memory_gc", "require_removed"].contains(check) {
                continue;
            }
            let start = Instant::now();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([engine, check])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let status = loop {
                if let Some(s) = child.try_wait().unwrap() {
                    break Some(s);
                }
                if start.elapsed() > WATCHDOG {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let mut out = String::new();
            let _ = child.stdout.take().unwrap().read_to_string(&mut out);
            let mut err = String::new();
            let _ = child.stderr.take().unwrap().read_to_string(&mut err);
            let verdict = match status {
                None => "HANG ",
                Some(s) if s.success() => "PASS ",
                Some(s) if s.code() == Some(1) => "FAIL ",
                Some(_) => "CRASH",
            };
            let detail = if out.trim().is_empty() {
                format!("{:?} {}", status, err.lines().last().unwrap_or(""))
            } else {
                out.trim().replace('\n', " / ")
            };
            let detail: String = detail.chars().take(200).collect();
            println!(
                "{verdict} {engine:8} {check:18} {:>6}ms  {detail}",
                start.elapsed().as_millis()
            );
        }
    }
}
