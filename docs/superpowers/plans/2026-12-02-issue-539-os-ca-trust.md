# 全 OS で TLS の検証を OS に任せる(Issue #539) 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** REST と WebSocket の TLS 検証を全 OS で `rustls-platform-verifier` に任せ、Android でも OS・ユーザーが入れた私的 CA を信頼できるようにする。

**Architecture:** `reqwest` を 0.13(`rustls-no-provider` + `ring`)に上げ、reqwest 側の検証器は reqwest 自身が OS 検証にする。WebSocket は `tls.rs` が作る `rustls::ClientConfig`(OS 検証)を `connect_async_tls_with_config` に渡す。Android は Kotlin コンポーネント(公式 Maven)と JNI 初期化(`ndk_context` の Application コンテキスト)、Network Security Config(`src="user"`)を足す。

**Tech Stack:** Rust(reqwest 0.13、tokio-tungstenite 0.30、rustls 0.23 + ring、rustls-platform-verifier 0.7、jni 0.22、ndk-context 0.1)、Gradle(Kotlin DSL)、Android Network Security Config。

**Spec:** `docs/superpowers/specs/2026-12-02-issue-539-os-ca-trust-design.md`

## Global Constraints

- 暗号プロバイダは `ring` のみ。`aws-lc-rs` / `aws-lc-sys` を依存木に入れない(`cargo tree -i aws-lc-rs` が空であること)。
- reqwest の feature は `default-features = false` + `rustls-no-provider` + 現状どおりの `json` / `multipart` / `stream`。0.13 で分かれた `query`(使用箇所あり)と `system-proxy`(システムプロキシの尊重)を足す。`charset` / `http2` は足さない(現状どおり)。
- 検証の無効化(`danger_accept_invalid_certs` など)と、アプリ内の CA 追加設定は作らない。
- `ndk_context` を初期化しない(tao が初期化済み。二重初期化は `assert!` でアプリが落ちる)。
- `gen/android/.../generated/` は編集しない。編集してよいのは `gen/android/app/build.gradle.kts`、`app/proguard-rules.pro`、`AndroidManifest.xml`、`res/xml/`。
- reqwest の `Client` を作る前に、暗号プロバイダを導入済みにする(`rustls-no-provider` は未導入だと `build()` でパニックする)。
- コミットは件名 1 行のみ・Conventional Commits 形式(`Co-Authored-By` は別途付く)。`--no-verify` は使わない。`git commit` が失敗・タイムアウトしたら止めてユーザーに報告する。
- Android のビルド確認では `ANDROID_NDK_ROOT=<r27c>` と `ANDROID_PLATFORM=android-26` を必ず export する(CLAUDE.md)。メモリが厳しいときは `CARGO_BUILD_JOBS=4` と `systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G` を付ける。`free -h` で free とスワップを見てから始める。
- 実画面・エミュレーターの確認は Xvfb 越しにする(`WAYLAND_DISPLAY` も unset)。自分で起動した開発サーバー・エミュレーターは、タスクの終わりまでに自分で kill する(正確な PID のみ。`pkill` / `killall` は使わない)。

## Spec からの変更点(ユーザーに伝える)

spec の「私的 CA の結合テスト(`src-tauri/tests/` の別プロセス)」は作らない。理由: `api` / `net_guard` / `stream` は private モジュールで、`tests/` から届かず、公開範囲を広げる必要がある。さらに `rcgen` が依存木に無く、新しい依存が要る。代わりに、既存の E2E(`e2e/scripts/run-app.sh` が私的 CA を `SSL_CERT_FILE` で渡し、https の Misskey に REST と WebSocket で接続する)を、Linux の私的 CA の検証にする(Task 5)。Task 5 で spec の「テスト」節を同じ内容に直す。

## Review Focus

実装で見落としやすい入力・状況(いずれも spec が黙っている部分)。

1. **暗号プロバイダ未導入のまま `Client` を作る**: `rustls-no-provider` はパニックする。本番は `run()` の先頭で導入、テストは `ctor` で導入する(Task 1)。`reqwest::Client::new()` は 48 か所のテストで使われている。
2. **Android で初期化に失敗した・まだ終わっていない**: アプリは落とさず、接続がエラーになるだけにする。WebSocket は `RunOutcome::Disconnected`(再接続のバックオフに乗る)、ログに残す(Task 3、4)。
3. **`ws://`(平文)への接続でも `Connector::Rustls` を渡す**: `wrap_stream` が `Mode::Plain` ではそのまま返すこと。既存の stream のテスト(`ws` スキーム)がこれを通す(Task 3)。
4. **システムプロキシ**: `system-proxy` を落とすと、Windows / macOS のシステムプロキシが無視される。`net_guard.rs` のコメント(プロキシ使用時のホスト名検証の制限)の前提が崩れる(Task 2)。
5. **CA バンドルが無い Linux**: `ws_connector()` が `Err` を返しても、パニックにしない(Task 1 のテストは CA バンドルのある環境前提。CI の ubuntu に `ca-certificates` がある)。
6. **R8**: リリースビルドで Kotlin コンポーネントが削られ、起動時に `ClassNotFoundException` になる(Task 4 の keep ルールと、リリースビルドの確認)。

---

### Task 1: `tls.rs`(暗号プロバイダ・WebSocket 用の設定)と依存の追加

reqwest はまだ 0.12 のまま、検証の経路も変えない。この Task では土台だけを足す。

**Files:**
- Create: `src-tauri/src/tls.rs`
- Modify: `src-tauri/Cargo.toml`(依存の追加)
- Modify: `src-tauri/src/lib.rs`(`mod tls;`、`run()` の先頭)

**Interfaces:**
- Produces: `pub(crate) fn tls::install_crypto_provider()`(何度呼んでもパニックしない)、`pub(crate) fn tls::ws_connector() -> Result<tokio_tungstenite::Connector, rustls::Error>`。後続の Task 2・3・4 が使う。

- [ ] **Step 1: 依存を足す**

`src-tauri/Cargo.toml` の `[dependencies]` に追加する(`tokio-tungstenite` の行の直後)。

```toml
# TLS の検証を OS に任せる(Issue #539)。reqwest(0.13 以降)と WebSocket が同じ検証器を使う。
# 暗号プロバイダは ring だけ(aws-lc-sys の C ビルドを増やさない)。reqwest は rustls-no-provider で
# 使うので、起動時に tls::install_crypto_provider() で ring を導入する。
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }
rustls-platform-verifier = "0.7"
```

`[dev-dependencies]` に追加する(`Cargo.lock` に 1.0.14 が既にある)。

```toml
# rustls-no-provider の reqwest は、暗号プロバイダを導入する前に Client を作るとパニックする。
# reqwest::Client::new() を使うテストが多いので、テストのバイナリが始まる前に導入する(tls.rs)。
ctor = "1"
```

- [ ] **Step 2: 失敗するテストを書く(`tls.rs` を作る。実装はまだ無い)**

`src-tauri/src/tls.rs`:

```rust
//! TLS の検証を OS に任せる設定(Issue #539)。
//!
//! reqwest 0.13 は `Client` を作るときに自分で OS の検証器(`rustls-platform-verifier`)を組み立てる。
//! WebSocket(`tokio-tungstenite`)にはその仕組みが無いので、ここで同じ検証器を使う
//! `rustls::ClientConfig` を作って渡す。暗号プロバイダは `ring` だけ。

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_crypto_provider_is_idempotent() {
        install_crypto_provider();
        install_crypto_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn ws_connector_builds_on_desktop() {
        install_crypto_provider();
        assert!(matches!(
            ws_connector(),
            Ok(tokio_tungstenite::Connector::Rustls(_))
        ));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn ws_connector_is_cached() {
        install_crypto_provider();
        let (Ok(tokio_tungstenite::Connector::Rustls(a)), Ok(tokio_tungstenite::Connector::Rustls(b))) =
            (ws_connector(), ws_connector())
        else {
            panic!("ws_connector が作れない");
        };
        assert!(std::sync::Arc::ptr_eq(&a, &b));
    }
}
```

`src-tauri/src/lib.rs` の `mod stream;`(31 行目付近)の次に `mod tls;` を足す。

- [ ] **Step 3: テストが失敗することを確認する**

Run: `cd src-tauri && cargo test --lib tls::`
Expected: コンパイルエラー(`cannot find function install_crypto_provider` / `ws_connector`)。(初回は `Cargo.lock` が更新され、依存の取得で時間がかかる。)

- [ ] **Step 4: 実装する**

`tls.rs` の先頭のコメントの直後(`#[cfg(test)] mod tests` の前)に追加する。

```rust
use std::sync::{Arc, OnceLock};

use rustls::ClientConfig;
use rustls_platform_verifier::ConfigVerifierExt;
use tokio_tungstenite::Connector;

/// 暗号プロバイダ(ring)をプロセスの既定にする。何度呼んでもよい。
///
/// reqwest 0.13(`rustls-no-provider`)は、既定のプロバイダが無いまま `Client` を作るとパニックするので、
/// `run()` の先頭、reqwest の `Client` を作るより前に呼ぶ。導入済みの `Err` は目的を満たしているので無視する。
pub(crate) fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// WebSocket 用の `ClientConfig`(OS の検証器)。作れたら 1 回だけ作って使い回す。
static WS_CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

/// WebSocket 用の TLS コネクタ(OS の検証器)。
///
/// 作れなかったとき(Android の初期化がまだ・失敗など)は `Err` を返す。失敗は覚えず、次の呼び出しで
/// 作り直す(再接続のたびに試す)。
pub(crate) fn ws_connector() -> Result<Connector, rustls::Error> {
    if let Some(config) = WS_CONFIG.get() {
        return Ok(Connector::Rustls(config.clone()));
    }
    let config = Arc::new(ClientConfig::with_platform_verifier()?);
    let config = WS_CONFIG.get_or_init(|| config).clone();
    Ok(Connector::Rustls(config))
}

#[cfg(test)]
mod test_support {
    /// テストのバイナリが始まる前に暗号プロバイダを導入する(`reqwest::Client::new()` を使うテストのため)。
    #[ctor::ctor(unsafe)]
    fn install_provider_before_tests() {
        super::install_crypto_provider();
    }
}
```

`src-tauri/src/lib.rs` の `pub fn run() {` の最初の行(`let builder = specta_builder();` の前)に追加する。

```rust
    // reqwest 0.13(rustls-no-provider)の Client を作る前に暗号プロバイダを導入する(Issue #539)。
    tls::install_crypto_provider();
```

- [ ] **Step 5: テストが通ることを確認する**

Run: `cd src-tauri && cargo test --lib tls::`
Expected: 3 件 PASS。

Run: `cd src-tauri && cargo test --lib 2>&1 | tail -5`
Expected: 全体が PASS(既存のテストが壊れていない。時間がかかる)。

Run: `cd src-tauri && cargo tree -i aws-lc-rs 2>&1 | head -3`
Expected: `package ID specification ... did not match any packages`(= 依存木に無い)。

Run: `cd src-tauri && cargo +stable fmt --all && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: 警告なし。

- [ ] **Step 6: Commit**

```bash
git add src-tauri/src/tls.rs src-tauri/src/lib.rs src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -m "feat(tls): 暗号プロバイダとWebSocket用のOS検証コネクタを追加(Issue #539)"
```

---

### Task 2: reqwest を 0.13 に上げる

**Files:**
- Modify: `src-tauri/Cargo.toml`(reqwest の行とコメント)
- Modify: `src-tauri/Cargo.lock`
- Modify(必要なら): reqwest の API 変更に追従する箇所(コンパイルエラーの出た所)

**Interfaces:**
- Consumes: `tls::install_crypto_provider()`(Task 1。`run()` とテストで導入済み)。
- Produces: reqwest 0.13。以後の `Client` は OS 検証になる。`api::client::build_http_client` / `net_guard::build_fetch_client` のシグネチャは変えない。

- [ ] **Step 1: Cargo.toml を書き換える**

`src-tauri/Cargo.toml` の `reqwest` の直前にある長いコメント(`# rustls-tls-native-roots(...` から `# 証明書という最低限のフロアが確保される。` まで)と `reqwest = {...}` の行を、次に置き換える。

```toml
# reqwest 0.13 は Client を作るときに rustls-platform-verifier(OS の検証器)を組み立てる(Issue #539)。
# Android も OS のストア(システム CA・ユーザー CA)を使うので、webpki-roots の併用は不要になった。
# 暗号プロバイダは ring だけにしたいので、rustls-no-provider を使い、起動時に tls::install_crypto_provider()
# で導入する(導入前に Client を作るとパニックする)。query は url_preview / tts で使う。
# system-proxy は Windows / macOS のシステムプロキシを尊重する(0.12 までの挙動)。
reqwest = { version = "0.13", default-features = false, features = ["json", "multipart", "stream", "query", "rustls-no-provider", "system-proxy"] }
```

- [ ] **Step 2: ビルドして、API の変更を洗い出す**

Run: `cd src-tauri && cargo check --all-targets 2>&1 | tail -40`
Expected: reqwest 由来のコンパイルエラーがあれば、その箇所だけ直す。事前調査では、次の API は 0.13 でも同じ形で使える: `ClientBuilder::{user_agent, connect_timeout, timeout, read_timeout, redirect, dns_resolver(Arc<R>)}`、`redirect::Policy::{custom, none}`、`multipart::{Form, Part}`、`Response::bytes_stream`、`RequestBuilder::{json, query, multipart, header}`、`reqwest::dns::{Resolve, Name, Resolving, Addrs}`。エラーが無ければ何も直さない。

- [ ] **Step 3: 全テストを通す**

Run: `cd src-tauri && cargo test --lib 2>&1 | tail -8`
Expected: 全体が PASS。`rustls-no-provider` のパニック(`No rustls crypto provider is configured`)が出たら、`tls.rs` の `ctor` が効いていない。`#[ctor::ctor(unsafe)]` の書き方と `cfg(test)` を確認する。

Run: `cd src-tauri && cargo tree -i aws-lc-rs 2>&1 | head -3 ; cargo tree --target all -i reqwest 2>&1 | head -8`
Expected: 1 つ目は「did not match」。2 つ目は reqwest 0.13.x が 1 本だけ(0.12 が残っていないこと)。

- [ ] **Step 4: 整形・clippy**

Run: `cd src-tauri && cargo +stable fmt --all && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: 警告なし。

- [ ] **Step 5: Commit**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri
git commit -m "build(deps): reqwestを0.13に上げてTLS検証をOSに任せる(Issue #539)"
```

---

### Task 3: WebSocket を OS 検証のコネクタで繋ぐ

**Files:**
- Modify: `src-tauri/Cargo.toml`(tokio-tungstenite の feature とコメント)
- Modify: `src-tauri/src/stream/connection.rs:713` 付近

**Interfaces:**
- Consumes: `tls::ws_connector() -> Result<Connector, rustls::Error>`(Task 1)。

- [ ] **Step 1: tokio-tungstenite の feature を整理する**

`Cargo.toml` の `tokio-tungstenite` の直前のコメント(`# reqwestと同じ理由で...` から `# 両feature併用時は...加算される)。` まで)と行を、次に置き換える。

```toml
# WebSocket の TLS は tls.rs の ws_connector()(OS の検証器)を必ず渡す(Issue #539)。Connector::Rustls は
# 内部の __rustls-tls feature でしか使えず、それを有効にする公開 feature がルート証明書のクレートごと
# 引くので、依存木に既にある webpki-roots 側を選んでいる(コネクタを渡すので、ルートは使われない)。
tokio-tungstenite = { version = "0.30.0", default-features = false, features = ["connect", "rustls-tls-webpki-roots"] }
```

- [ ] **Step 2: 接続を置き換える**

`src-tauri/src/stream/connection.rs` の `let ws = match tokio_tungstenite::connect_async(request).await {`(713 行目)の直前に追加する。

```rust
    // OS の検証器でコネクタを作る。作れなかったら(Android の初期化がまだ・失敗など)、
    // パニックにせず、他の接続失敗と同じ再接続の流れに乗せる。
    let connector = match crate::tls::ws_connector() {
        Ok(connector) => connector,
        Err(e) => {
            log::warn!("[{account_id}] ws tls setup failed: {e}");
            return RunOutcome::Disconnected;
        }
    };
```

713 行目を次に置き換える(`match` の腕は変えない)。

```rust
    let ws = match tokio_tungstenite::connect_async_tls_with_config(
        request,
        None,
        false,
        Some(connector),
    )
    .await
    {
```

- [ ] **Step 3: テストを通す**

Run: `cd src-tauri && cargo test --lib stream:: 2>&1 | tail -8`
Expected: PASS。`ws` スキームの既存テストが通ることで、平文の接続でも `Connector::Rustls` を渡せること(`Mode::Plain` はそのまま返る)を確認する。

Run: `cd src-tauri && cargo test --lib 2>&1 | tail -5`
Expected: 全体が PASS。

- [ ] **Step 4: 整形・clippy・Commit**

Run: `cd src-tauri && cargo +stable fmt --all && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: 警告なし。

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/stream/connection.rs
git commit -m "feat(stream): WebSocketの検証をOSの検証器に任せる(Issue #539)"
```

---

### Task 4: Android の組み込み(JNI 初期化・Gradle・Network Security Config・R8)

**Files:**
- Modify: `src-tauri/Cargo.toml`(`[target.'cfg(target_os = "android")'.dependencies]` に `ndk-context`)
- Modify: `src-tauri/src/tls.rs`(`init_android`)
- Modify: `src-tauri/src/lib.rs`(`setup` の中)
- Modify: `src-tauri/gen/android/app/build.gradle.kts`
- Modify: `src-tauri/gen/android/app/proguard-rules.pro`
- Create: `src-tauri/gen/android/app/src/main/res/xml/network_security_config.xml`
- Modify: `src-tauri/gen/android/app/src/main/AndroidManifest.xml`

**Interfaces:**
- Produces: `#[cfg(target_os = "android")] pub(crate) fn tls::init_android() -> Result<(), String>`(`setup` の中、`AppState::new` の前で 1 回呼ぶ)。

- [ ] **Step 1: 依存を足す**

`Cargo.toml` の `[target.'cfg(target_os = "android")'.dependencies]`(`jni = "0.22"` の次)に追加する。

```toml
# rustls-platform-verifier の JNI 初期化に、tao が初期化済みの Application コンテキストを借りる(tls.rs)。
# ndk_context を自分で初期化してはいけない(二重初期化は assert! でアプリが落ちる)。
ndk-context = "0.1"
```

- [ ] **Step 2: `init_android` を書く**

`src-tauri/src/tls.rs` の `ws_connector` の後(`#[cfg(test)] mod test_support` の前)に追加する。

```rust
/// Android で、`rustls-platform-verifier` の Kotlin コンポーネントを呼ぶための JNI の初期化。
///
/// tao が `ndk_context` に Application コンテキストと JavaVM を入れてあるので、それを借りる
/// (`ndk_context` は初期化しない)。reqwest の `Client` を作る前、WebSocket の最初の接続の前に、
/// 1 回だけ呼ぶ。失敗しても落とさず、呼び出し側がログに残す(以後の TLS 接続がエラーになるだけ)。
#[cfg(target_os = "android")]
pub(crate) fn init_android() -> Result<(), String> {
    use jni::objects::JObject;

    let ctx = ndk_context::android_context();
    // SAFETY: tao が `initialize_android_context` で入れた、プロセスの間ずっと有効な JavaVM のポインタ。
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        // SAFETY: tao が保持する Application の jobject(グローバル参照)。ここでは借りるだけで、
        // 解放しない(`JObject` はローカル参照の薄い包みで、Drop で参照を消さない)。
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
    .map_err(|e| e.to_string())
}
```

`JObject::from_raw` / `JavaVM::from_raw` / `attach_current_thread` の形は、`jni` 0.22.4 のソース(`src/objects/jobject.rs:138`、`src/vm/java_vm.rs:422,488`)で確認済み。`JObject` が Drop で参照を消さないことは、`jni-0.22.4/src/objects/jobject.rs` で確認してから進める(消す実装なら、`init_with_env` に渡す前に `env.new_local_ref` で複製する)。

- [ ] **Step 3: `setup` の中で呼ぶ**

`src-tauri/src/lib.rs` の `AppState::new(Box::new(KeyringStore), ...)`(482 行目付近)の直前に追加する。

```rust
            // Android の OS 検証器(Kotlin コンポーネント)を使えるようにする(Issue #539)。
            // reqwest の Client は AppState::new で作るので、その前に終えておく。
            #[cfg(target_os = "android")]
            if let Err(e) = tls::init_android() {
                log::error!("android platform verifier init failed: {e}");
            }
```

- [ ] **Step 4: Android 向けのコンパイルを確認する**

先に `free -h` で free とスワップを確認する。NDK の場所を探し、export する。

Run: `ls ~/Android/Sdk/ndk/`
Expected: `27.2.*`(r27c)のディレクトリがある。

Run(`<r27c>` は上で見つけたパスに置き換える):
```bash
export ANDROID_NDK_ROOT=<r27c> ANDROID_NDK_HOME=<r27c> NDK_HOME=<r27c> ANDROID_PLATFORM=android-26
BIN=<r27c>/toolchains/llvm/prebuilt/linux-x86_64/bin
export PATH="$BIN:$PATH" CC_aarch64_linux_android=$BIN/aarch64-linux-android26-clang CXX_aarch64_linux_android=$BIN/aarch64-linux-android26-clang++ AR_aarch64_linux_android=$BIN/llvm-ar
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo check --lib --target aarch64-linux-android
```
Expected: エラー無し。`jni` のシグネチャ(`from_raw` の引数・`attach_current_thread` の戻り値・`init_with_env` の引数)でエラーが出たら、`jni-0.22.4` と `rustls-platform-verifier-0.7.1/src/android.rs` のソースに合わせて `init_android` だけを直す。

Run: `cd src-tauri && cargo tree --target aarch64-linux-android -i aws-lc-rs 2>&1 | head -3`
Expected: 「did not match」。

- [ ] **Step 5: Gradle に Kotlin コンポーネントを足す**

`src-tauri/gen/android/app/build.gradle.kts` の末尾(`apply(from = "tauri.build.gradle.kts")` の前)に追加する。

```kotlin
// rustls-platform-verifier(Issue #539)の Kotlin コンポーネント。Rust 側の証明書検証が JNI で呼ぶ。
// バージョンは Cargo.lock の rustls-platform-verifier-android に必ず合わせる(違うと実行時にクラッシュする)。
repositories {
    maven {
        url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
    }
}

abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    companion object {
        const val CRATE_NAME = "rustls-platform-verifier-android"
    }

    override fun obtain(): String {
        val version = parameters.lockFile.get().asFile.readLines().let { lines ->
            val nameIdx = lines.indexOfFirst { it.trim() == "name = \"$CRATE_NAME\"" }
            if (nameIdx < 0) {
                null
            } else {
                lines.drop(nameIdx + 1)
                    .firstOrNull { it.trimStart().startsWith("version = ") }
                    ?.substringAfter('"', "")
                    ?.substringBefore('"', "")
                    ?.takeIf { it.isNotEmpty() }
            }
        }
        return version ?: error("$CRATE_NAME not found in Cargo.lock")
    }
}

val rustlsPlatformVerifierVersion = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(layout.projectDirectory.file("../../../Cargo.lock"))
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        // 公式の README は group を resolutionStrategy では `org.rustls`、依存の宣言では `rustls` と書いていて
        // 食い違うので、名前だけで判定する(group は問わない)。
        if (requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion.get())
            because("native component version must be identical to version of ${RustlsVersion.CRATE_NAME}")
        }
    }
}
```

`dependencies { ... }` ブロックに 1 行足す。

```kotlin
    implementation("rustls:rustls-platform-verifier")
```

`implementation` の group(`rustls`)が Maven の実際の group と合っているかは、Step 8 のビルドで確認する(解決に失敗したら、公式リポジトリの Maven のディレクトリ構成で group を確かめて直す)。

- [ ] **Step 6: R8 の keep ルールを足す**

`src-tauri/gen/android/app/proguard-rules.pro` の末尾に追加する(リリースビルドは `isMinifyEnabled = true`。公式の README の指定)。

```text
# rustls-platform-verifier(Issue #539)。JNI からしか使われないので、R8 に削られないようにする。
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
```

`build.gradle.kts` の `release` の `proguardFiles` に `proguard-rules.pro` が含まれていることを確認する(含まれていなければ足す)。

- [ ] **Step 7: Network Security Config を足す**

`src-tauri/gen/android/app/src/main/res/xml/network_security_config.xml`(`file_paths.xml` と同じディレクトリ):

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- システムとユーザーが入れた CA を信頼する(Issue #539)。WebView が直接読む画像などで、
     私的 CA のサーバーを開けるようにする。デスクトップの WebView が OS のストアを信頼するのと揃える。
     Rust 側(REST・WebSocket)の検証は OS の検証器が行い、この設定は使われない。 -->
<network-security-config>
    <base-config>
        <trust-anchors>
            <certificates src="system" />
            <certificates src="user" />
        </trust-anchors>
    </base-config>
</network-security-config>
```

`AndroidManifest.xml` の `<application` に属性を足す(`android:usesCleartextTraffic` の行は変えない)。

```xml
        android:networkSecurityConfig="@xml/network_security_config"
```

- [ ] **Step 8: Android をビルドする**

先に `free -h` を確認する。

Run: `cd src-tauri && JAVA_HOME=/usr/lib/jvm/java-21-openjdk cargo tauri android build --debug --target x86_64`
Expected: 成功。Gradle が `rustls:rustls-platform-verifier:<Cargo.lock のバージョン>` を取得して解決できること。解決に失敗したら、`group` の食い違い(Step 5 の注記)を直す。

- [ ] **Step 9: Commit**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/tls.rs src-tauri/src/lib.rs src-tauri/gen/android/app
git commit -m "feat(android): TLS検証をOSの検証器に任せる組み込みを追加(Issue #539)"
```

---

### Task 5: 検証・ドキュメント

**Files:**
- Modify: `docs/superpowers/specs/2026-12-02-issue-539-os-ca-trust-design.md`(テスト節)
- Modify: `CLAUDE.md`(`tls.rs` の記述、`Cargo.toml` のコメントの言及があれば直す)
- Modify(あれば): `docs/guide/user-guide.md`

- [ ] **Step 1: Linux の私的 CA を E2E で確認する**

`e2e/README.md` の手順(セットアップと実行順)に従って、既存のスイートを実行する。`run-app.sh` が `SSL_CERT_FILE` で私的 CA を渡し、https の Misskey に REST と WebSocket で接続する。
Expected: スイートが PASS(接続が通る=私的 CA が OS の検証器で信頼される)。CSP の違反も出ない。
(`Xvfb` / `dbus-run-session` などが孤児で残ったら、`ps aux` で PID を見て 1 つずつ `kill` する。名前での一括 kill はしない。)

- [ ] **Step 2: 負の確認(Linux)**

`SSL_CERT_FILE` に私的 CA を含めない状態で、同じ私的サーバーに繋ぐと、接続が失敗する(検証を黙って通さない)ことを確かめる。E2E の `run-app.sh` で、CA を追記する部分を外した一時的なコピーを使うか、`TSUMUGI_DEBUG_*` 無しの通常起動(Xvfb 越し)で、私的サーバーのアカウント追加が証明書エラーになることを見る。
Expected: 証明書エラー(接続不可)。

- [ ] **Step 3: Android エミュレーターで確認する**

`free -h` で free とスワップを見てから、メモリの記録(Android emulator environment)の手順で AVD を起動する(AVD はコピーして使う。独自 CA は `wrap.SSL_CERT_FILE` ではなく、今回はシステム CA / ユーザー CA に実際に入れる)。MiAuth は gen-token API で承認する。

| # | 確認 | 期待 |
|---|---|---|
| 1 | CA を入れる前に、私的サーバーのアカウントを追加する | 証明書エラーで失敗する |
| 2 | システム CA に入れて、REST(ログイン・タイムライン)と WebSocket(ストリーミング)を使う | 繋がる |
| 3 | ユーザー CA(設定画面から入れた CA)に入れ替えて同じことをする | 繋がる |
| 4 | 公開 CA のサーバー(`misskey.omhnc.net` など)に繋ぐ | 従来どおり繋がる |
| 5 | 私的 CA のサーバーのアバター・添付画像が WebView に表示される | 表示される(Network Security Config) |
| 6 | リリースビルド(R8 有効)で 2〜4 を繰り返す | 同じ(起動時の `ClassNotFoundException` が無い) |

(`logcat` に `rustls-platform-verifier` の初期化エラー `android platform verifier init failed` が出ていないことも確認する。)

エミュレーターと一時的なプロセスは、確認が終わったら自分で kill する(正確な PID のみ)。

- [ ] **Step 4: spec のテスト節を直す**

`docs/superpowers/specs/2026-12-02-issue-539-os-ca-trust-design.md` の「テスト」節の「私的 CA の結合テスト」の箇条書きを、次に置き換える。

```markdown
- **私的 CA(Linux)**: 既存の E2E(`e2e/`)を私的 CA の検証にする。`run-app.sh` が `SSL_CERT_FILE` で私的 CA を渡し、https の Misskey に REST と WebSocket で接続する。CA を渡さない状態では接続が失敗することも確かめる。(`api` / `net_guard` / `stream` は private モジュールで `tests/` から届かず、`rcgen` が依存木に無いので、別プロセスの結合テストは作らない。)
```

- [ ] **Step 5: CLAUDE.md を更新する**

`CLAUDE.md` の `src-tauri/src` の構成に、`tls.rs` の項目を 1 つ足す(`net_guard.rs` の項目の近く)。

```markdown
- `tls.rs` — TLS の検証を全 OS で OS の検証器(`rustls-platform-verifier`)に任せる(Issue #539)。reqwest 0.13 は `Client` を作るときに自分でその検証器を組み立てる。暗号プロバイダは `ring` だけで、reqwest は `rustls-no-provider` で使うので、`run()` の先頭で `install_crypto_provider()` を呼んでから `Client` を作る(導入前に作るとパニックする。テストは `ctor` で導入する)。WebSocket には `ws_connector()`(`rustls::ClientConfig`)を `connect_async_tls_with_config` に渡す。Android は、Kotlin コンポーネント(`gen/android/app/build.gradle.kts` が公式 Maven から取得。バージョンは `Cargo.lock` の `rustls-platform-verifier-android` に合わせる)と、`init_android()`(`setup` の中、`AppState::new` の前。`ndk_context` の Application コンテキストを借りるだけで、初期化はしない)が要る。R8 の keep ルールは `proguard-rules.pro`。`network_security_config.xml` は WebView のためにユーザー CA を信頼する。Linux は OS の CA バンドルを起動時に 1 回だけ読み、`webpki-roots` の下限は無い。`sqlx`(DB キャッシュ)は対象外で `webpki-roots` のまま。
```

また、CLAUDE.md にある「`reqwest` / `webpki-roots` の併用」を前提にした記述があれば直す。

Run: `grep -n -i -E 'webpki|native-certs|openssl-probe|rustls-tls' CLAUDE.md docs/design/*.md docs/guide/user-guide.md | head`
Expected: ヒットした箇所が、変更後の事実(OS 検証のみ)と食い違っていたら直す。食い違いが無ければ何もしない。

- [ ] **Step 6: ユーザーガイドを確認する**

Run: `grep -n -E '自己署名|独自CA|私的CA|証明書' docs/guide/user-guide.md | head`
Expected: 私的 CA の扱いに触れた記述があれば、「OS(Android はシステム CA とユーザー CA)に入れた CA を信頼する」に直す。記述が無ければ何も足さない。

- [ ] **Step 7: 最終確認と Commit**

Run: `cd src-tauri && cargo test --lib 2>&1 | tail -5 && cargo +stable fmt --all --check && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: PASS・警告なし。

```bash
git add docs CLAUDE.md
git commit -m "docs(tls): OS検証への移行に合わせてspecとCLAUDE.mdを更新(Issue #539)"
```

- [ ] **Step 8: PR を作る(ユーザーの指示があるとき)**

ブランチを push して `gh pr create` で PR を作る。本文は `.github/pull_request_template.md` の構成に手で合わせ、`Closes #539` を入れる(番号参照だけでは自動クローズされない)。マージは `gh pr merge --merge`(通常のマージコミット)。push 後に CI を待つ処理はしない(ユーザーが見る)。
