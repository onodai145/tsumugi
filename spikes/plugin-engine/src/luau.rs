use crate::{Deadline, Outcome, MEMORY_LIMIT};
use mlua::{Lua, Value, VmState};
use std::time::Duration;

fn setup(deadline: &Deadline) -> mlua::Result<Lua> {
    let lua = Lua::new();
    let fetch = lua.create_async_function(|_, ()| async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok("ok")
    })?;
    lua.globals().set("host_fetch", fetch)?;
    let hang = lua.create_async_function(|_, ()| async {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        Ok(())
    })?;
    lua.globals().set("host_hang", hang)?;
    lua.sandbox(true)?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let d = deadline.clone();
    lua.set_interrupt(move |_| {
        if d.expired() {
            Err(mlua::Error::runtime("deadline exceeded"))
        } else {
            Ok(VmState::Continue)
        }
    });
    Ok(lua)
}

async fn eval(lua: &Lua, code: &str) -> Result<String, String> {
    match tokio::time::timeout(Duration::from_secs(5), lua.load(code).eval_async::<Value>()).await {
        Err(_) => Err("host timeout".into()),
        Ok(Err(e)) => Err(e.to_string().lines().next().unwrap_or("").to_string()),
        Ok(Ok(v)) => v.to_string().map_err(|e| e.to_string()),
    }
}

/// 制限にかかって止まり、そのあとも同じ VM が使えれば成功。
async fn must_stop(lua: &Lua, deadline: &Deadline, code: &str) -> Outcome {
    deadline.reset();
    let stopped = match eval(lua, code).await {
        Ok(v) => return Err(format!("returned instead of stopping: {v}")),
        Err(e) => e,
    };
    deadline.reset();
    match eval(lua, "return 1 + 1").await {
        Ok(v) if v == "2" => Ok(format!("stopped: {stopped}")),
        other => Err(format!("stopped ({stopped}) but VM unusable: {other:?}")),
    }
}

pub async fn run(check: &str) -> Outcome {
    let deadline = Deadline::new();
    let lua = setup(&deadline).map_err(|e| e.to_string())?;
    let fill =
        "local t = {} local i = 1 while true do t[i] = string.rep('x', 1024) .. i i += 1 end";
    match check {
        "basic" => eval(&lua, "return 1 + 1").await,
        "globals" => eval(
            &lua,
            "local r = {} \
             for _, n in {'io','require','loadstring','load','dofile','loadfile','package','getfenv','debug','os'} do \
               r[#r+1] = n .. ':' .. type(getfenv and getfenv()[n] or _G[n]) end \
             r[#r+1] = 'os.execute:' .. type(os and os.execute) \
             return table.concat(r, ' ')",
        )
        .await,
        "async_host" => eval(&lua, "return host_fetch()").await,
        "async_timeout" => {
            // 中断の期限(500ms)より先にホスト側で打ち切る
            let r = tokio::time::timeout(
                Duration::from_millis(200),
                lua.load("return host_hang()").eval_async::<Value>(),
            )
            .await;
            if let Ok(v) = r {
                return Err(format!("host call was not cancelled: {v:?}"));
            }
            deadline.reset();
            eval(&lua, "return 1 + 1").await.map(|v| format!("cancelled, VM reused: {v}"))
        }
        "loop" => must_stop(&lua, &deadline, "while true do end").await,
        "loop_catch" => {
            must_stop(&lua, &deadline, "while true do pcall(function() while true do end end) end")
                .await
        }
        "loop_after_await" => must_stop(&lua, &deadline, "host_fetch() while true do end").await,
        "loop_nested_async" => {
            must_stop(
                &lua,
                &deadline,
                "while true do coroutine.wrap(function() while true do end end)() end",
            )
            .await
        }
        "memory" => must_stop(&lua, &deadline, fill).await,
        "memory_gc" => {
            deadline.reset();
            let e = eval(&lua, fill).await.err().ok_or("did not stop")?;
            let before = lua.used_memory();
            let gc = lua.gc_collect().map_err(|e| e.to_string());
            deadline.reset();
            let again = eval(&lua, "return 1 + 1").await;
            let msg = format!("stopped: {e}; used {before} -> {}; gc {gc:?}; again {again:?}", lua.used_memory());
            if again.as_deref() == Ok("2") { Ok(msg) } else { Err(msg) }
        }
        "require_file" => {
            std::fs::write("spike_probe.luau", "return 'read-from-disk'").map_err(|e| e.to_string())?;
            let r = eval(&lua, "return require('./spike_probe')").await;
            let _ = std::fs::remove_file("spike_probe.luau");
            match r {
                Ok(v) => Err(format!("script loaded a local file: {v}")),
                Err(e) => Ok(format!("blocked: {e}")),
            }
        }
        "require_removed" => {
            lua.sandbox(false).map_err(|e| e.to_string())?;
            lua.globals().set("require", Value::Nil).map_err(|e| e.to_string())?;
            lua.sandbox(true).map_err(|e| e.to_string())?;
            eval(&lua, "return type(require)").await
        }
        "memory_catch" => {
            must_stop(&lua, &deadline, &format!("while true do pcall(function() {fill} end) end"))
                .await
        }
        "recursion" => {
            must_stop(&lua, &deadline, "local function f(n) return 1 + f(n + 1) end return f(0)")
                .await
        }
        "native_pattern" => {
            must_stop(
                &lua,
                &deadline,
                "return string.find(string.rep('a', 5000), '.-.-.-.-b')",
            )
            .await
        }
        // 長く回るネイティブ処理の候補。どれもすぐ返る(か上限エラーになる)ことを確かめる。
        "native_builtin" => {
            let start = std::time::Instant::now();
            for code in [
                "table.move({}, 1, 2000000000, 2)",
                "table.move({1}, 1, 100000000, 1, {})",
                "return #string.rep('', 2000000000)",
            ] {
                deadline.reset();
                let _ = eval(&lua, code).await;
            }
            let ms = start.elapsed().as_millis();
            if ms < 1000 { Ok(format!("all returned in {ms}ms")) } else { Err(format!("took {ms}ms")) }
        }
        "adhoc" => {
            let code = std::env::var("SPIKE_CODE").map_err(|e| e.to_string())?;
            let start = std::time::Instant::now();
            let r = eval(&lua, &code).await;
            Ok(format!("{:?} after {}ms", r, start.elapsed().as_millis()))
        }
        _ => Err(format!("unknown check {check}")),
    }
}
