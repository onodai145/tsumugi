//! プラグインを実行する専用スレッド(Issue #559)。`rquickjs` の future は `Send` でないので、
//! current_thread の tokio ランタイムを持つスレッドで、1 件ずつ順に実行する。

use super::engine::{self, Cancel, Host, Limits, RunError};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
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
    /// 待ち行列に入った時刻。全体の上限は、ここから数える。
    queued: Instant,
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
            queued: Instant::now(),
            reply,
        })?;
        result.await.unwrap_or(Err(RunError::Panicked))
    }

    fn send(&self, job: Job) -> Result<(), RunError> {
        let mut tx = self.tx.lock().unwrap();
        let job = match tx.as_ref() {
            Some(tx) => match tx.try_send(job) {
                Ok(()) => return Ok(()),
                Err(mpsc::error::TrySendError::Full(_)) => return Err(RunError::Busy),
                // スレッドが終わっていたら、立て直す。
                Err(mpsc::error::TrySendError::Closed(job)) => job,
            },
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
                // 待っていた分は、全体の上限から引く。使い切っていたら、実行しない。
                let mut limits = job.limits;
                limits.total = limits.total.saturating_sub(job.queued.elapsed());
                if limits.total.is_zero() {
                    let _ = job.reply.send(Err(RunError::TotalTimeout));
                    continue;
                }
                // 1 件の panic でスレッドを落とさない。
                let result = catch_unwind(AssertUnwindSafe(|| {
                    runtime.block_on(engine::execute(
                        job.code,
                        job.action_id,
                        job.input,
                        job.host,
                        limits,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::testutil::FakeHost;
    use std::time::Duration;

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
            rt.run(
                &ticket,
                code,
                "a".into(),
                "{}".into(),
                host,
                Limits::default(),
            )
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

    /// 1 回の呼び出し全体の上限は、待ち行列に入った時点から数える(待っている間も含める)。
    #[tokio::test(flavor = "multi_thread")]
    async fn the_total_limit_includes_the_time_in_the_queue() {
        let rt = Arc::new(PluginRuntime::default());
        let host = Arc::new(FakeHost::default());
        let limits = |total_ms| Limits {
            script: Duration::from_millis(100),
            total: Duration::from_millis(total_ms),
            ..Limits::default()
        };
        let run = |body: &'static str, limits: Limits| {
            let ticket = rt.register("p");
            let rt = rt.clone();
            let host = host.clone();
            tokio::spawn(async move {
                rt.run(&ticket, code(body), "a".into(), "{}".into(), host, limits)
                    .await
            })
        };
        let first = run("await tsumugi.api('hang')", limits(400));
        settle().await;
        let second = run("return {}", limits(200));
        assert_eq!(first.await.unwrap(), Err(RunError::TotalTimeout));
        assert_eq!(second.await.unwrap(), Err(RunError::TotalTimeout));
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
