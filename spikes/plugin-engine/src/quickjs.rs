use crate::{Deadline, Outcome, MEMORY_LIMIT};
use rquickjs::{
    async_with, function::Async, AsyncContext, AsyncRuntime, CatchResultExt, Function, Promise,
};
use std::time::Duration;

async fn setup(deadline: &Deadline) -> rquickjs::Result<(AsyncRuntime, AsyncContext)> {
    let rt = AsyncRuntime::new()?;
    rt.set_memory_limit(MEMORY_LIMIT).await;
    rt.set_max_stack_size(256 * 1024).await;
    let d = deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || d.expired())))
        .await;
    let ctx = AsyncContext::full(&rt).await?;
    async_with!(ctx => |ctx| {
        let fetch = Function::new(ctx.clone(), Async(|| async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            "ok"
        }))?;
        ctx.globals().set("host_fetch", fetch)?;
        let hang = Function::new(ctx.clone(), Async(|| async {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            "never"
        }))?;
        ctx.globals().set("host_hang", hang)?;
        Ok::<_, rquickjs::Error>(())
    })
    .await
    .expect("setup job")?;
    Ok((rt, ctx))
}

/// `body` は async 関数の本体。
async fn eval_within(ctx: &AsyncContext, body: &str, limit: Duration) -> Result<String, String> {
    let code = format!("(async () => {{ {body} }})().then(String)");
    let fut = async_with!(ctx => |ctx| {
        let promise: Promise = ctx.eval(code).catch(&ctx).map_err(|e| e.to_string())?;
        promise.into_future::<String>().await.catch(&ctx).map_err(|e| e.to_string())
    });
    match tokio::time::timeout(limit, fut).await {
        Err(_) => Err("host timeout".into()),
        Ok(Err(job)) => Err(format!("job error: {job:?}")),
        Ok(Ok(r)) => r.map_err(|e: String| e.lines().next().unwrap_or("").to_string()),
    }
}

async fn eval(ctx: &AsyncContext, body: &str) -> Result<String, String> {
    eval_within(ctx, body, Duration::from_secs(5)).await
}

async fn must_stop(ctx: &AsyncContext, deadline: &Deadline, body: &str) -> Outcome {
    deadline.reset();
    let stopped = match eval(ctx, body).await {
        Ok(v) => return Err(format!("returned instead of stopping: {v}")),
        Err(e) => e,
    };
    deadline.reset();
    match eval(ctx, "return 1 + 1").await {
        Ok(v) if v == "2" => Ok(format!("stopped: {stopped}")),
        other => Err(format!(
            "stopped ({stopped}) but context unusable: {other:?}"
        )),
    }
}

pub async fn run(check: &str) -> Outcome {
    let deadline = Deadline::new();
    let (_rt, ctx) = setup(&deadline).await.map_err(|e| e.to_string())?;
    let fill = "const a = []; while (true) a.push('x'.repeat(1024) + a.length)";
    match check {
        "basic" => eval(&ctx, "return 1 + 1").await,
        "globals" => {
            eval(
                &ctx,
                "return ['require','std','os','fetch','process','XMLHttpRequest','setTimeout']\
             .map(n => n + ':' + typeof globalThis[n]).join(' ')",
            )
            .await
        }
        "async_host" => eval(&ctx, "return await host_fetch()").await,
        "async_timeout" => {
            match eval_within(&ctx, "return await host_hang()", Duration::from_millis(500)).await {
                Err(e) if e == "host timeout" => {}
                other => return Err(format!("host call was not cancelled: {other:?}")),
            }
            deadline.reset();
            eval(&ctx, "return 1 + 1")
                .await
                .map(|v| format!("cancelled, context reused: {v}"))
        }
        "loop" => must_stop(&ctx, &deadline, "while (true) {}").await,
        "loop_catch" => {
            must_stop(
                &ctx,
                &deadline,
                "while (true) { try { while (true) {} } catch (e) {} }",
            )
            .await
        }
        "loop_after_await" => {
            must_stop(&ctx, &deadline, "await host_fetch(); while (true) {}").await
        }
        "loop_nested_async" => {
            must_stop(
                &ctx,
                &deadline,
                "await new Promise(() => { const f = () => Promise.resolve().then(f); f(); })",
            )
            .await
        }
        "memory" => must_stop(&ctx, &deadline, fill).await,
        "memory_catch" => {
            must_stop(
                &ctx,
                &deadline,
                &format!("while (true) {{ try {{ {fill} }} catch (e) {{}} }}"),
            )
            .await
        }
        "recursion" => {
            must_stop(
                &ctx,
                &deadline,
                "function f(n) { return 1 + f(n + 1) } return f(0)",
            )
            .await
        }
        "native_pattern" => {
            must_stop(&ctx, &deadline, "return /^(a+)+b$/.test('a'.repeat(40))").await
        }
        "native_builtin" => {
            must_stop(
                &ctx,
                &deadline,
                "const a = []; a.length = 4294967295; return a.indexOf(1)",
            )
            .await
        }
        "require_file" => {
            std::fs::write("spike_probe.js", "export default 'read-from-disk'")
                .map_err(|e| e.to_string())?;
            let r = eval(&ctx, "return (await import('./spike_probe.js')).default").await;
            let _ = std::fs::remove_file("spike_probe.js");
            match r {
                Ok(v) => Err(format!("script loaded a local file: {v}")),
                Err(e) => Ok(format!("blocked: {e}")),
            }
        }
        _ => Err(format!("unknown check {check}")),
    }
}
