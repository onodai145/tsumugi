//! TLS の検証を OS に任せる設定(Issue #539)。
//!
//! reqwest 0.13 は `Client` を作るときに自分で OS の検証器(`rustls-platform-verifier`)を組み立てる。
//! WebSocket(`tokio-tungstenite`)にはその仕組みが無いので、ここで同じ検証器を使う
//! `rustls::ClientConfig` を作って渡す。暗号プロバイダは `ring` だけ。

#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};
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

/// 検証器を使える状態か。デスクトップでは常に使える(`Client` や `ClientConfig` を作るときに OS のストアを読む)。
/// Android は `init_android()` が成功するまで使えない。
#[cfg(not(target_os = "android"))]
fn platform_ready() -> bool {
    true
}

#[cfg(target_os = "android")]
fn platform_ready() -> bool {
    ANDROID_READY.load(Ordering::Acquire)
}

/// Android の JNI の初期化に成功したか。
#[cfg(target_os = "android")]
static ANDROID_READY: AtomicBool = AtomicBool::new(false);

/// 検証器が使える状態でなければ `Err` にする。
///
/// Android の `rustls-platform-verifier` は、`ClientConfig` を作る段階では JNI を触らず、最初の TLS ハンドシェイクで
/// 初期化済みかを `expect` で確かめる。初期化に失敗したままだと、`ClientConfig` が作れてもハンドシェイクで panic するので、
/// WebSocket はその前にここで止めて、通常の接続エラー(再接続のバックオフ)に乗せる。
fn ensure_ready(ready: bool) -> Result<(), rustls::Error> {
    if ready {
        Ok(())
    } else {
        Err(rustls::Error::General(
            "プラットフォームの証明書検証器が初期化されていない".to_owned(),
        ))
    }
}

/// OS の CA 証明書から検証器を作れるかの事前確認(起動時に 1 回)。
///
/// reqwest 0.13 は `Client` を作るときに OS の検証器を組み立てる。Linux で CA バンドルが 1 つも読めない環境(最小構成の
/// ディストリビューションの AppImage など)では、その時点で失敗し、`AppState::new` などの `expect` が理由を言わずに
/// panic する。その前にここで原因を説明する。Android は JNI の初期化が済むまで確かめられないので対象外。
pub(crate) fn preflight() -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        ClientConfig::with_platform_verifier().map(drop).map_err(|e| {
            format!(
                "OS の CA 証明書を読み込めない({e})。ca-certificates を入れるか、SSL_CERT_FILE / SSL_CERT_DIR で CA バンドルを指す"
            )
        })
    }
    #[cfg(target_os = "android")]
    {
        Ok(())
    }
}

/// WebSocket 用の `ClientConfig`(OS の検証器)。作れたら 1 回だけ作って使い回す。
static WS_CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

/// WebSocket 用の TLS コネクタ(OS の検証器)。
///
/// 作れなかったとき(Android の初期化が済んでいない・失敗した、デスクトップで CA が読めないなど)は `Err` を返す。
/// 失敗は覚えず、次の呼び出しで作り直す(再接続のたびに試す)。
pub(crate) fn ws_connector() -> Result<Connector, rustls::Error> {
    ensure_ready(platform_ready())?;
    if let Some(config) = WS_CONFIG.get() {
        return Ok(Connector::Rustls(config.clone()));
    }
    let config = Arc::new(ClientConfig::with_platform_verifier()?);
    let config = WS_CONFIG.get_or_init(|| config).clone();
    Ok(Connector::Rustls(config))
}

/// Android で、`rustls-platform-verifier` の Kotlin コンポーネントを呼ぶための JNI の初期化。
///
/// tao が `ndk_context` に Application コンテキストと JavaVM を入れてあるので、それを借りる
/// (`ndk_context` は初期化しない)。reqwest の `Client` を作る前、WebSocket の最初の接続の前に、
/// 1 回だけ呼ぶ。失敗しても落とさず、呼び出し側がログに残す。失敗したままだと、WebSocket は `ws_connector()` が `Err` を返して
/// 接続エラーになるが、reqwest の https は上流が最初のハンドシェイクで panic する(`Err` にできない)。
#[cfg(target_os = "android")]
pub(crate) fn init_android() -> Result<(), String> {
    use jni::objects::JObject;

    let ctx = ndk_context::android_context();
    // SAFETY: tao が `initialize_android_context` で入れた、プロセスの間ずっと有効な JavaVM のポインタ。
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        // SAFETY: tao が保持する Application の jobject(グローバル参照)。JNI はグローバル参照も同じように
        // 受け取る。`JObject` は Drop を持たず(jni 0.22.4 で確認。Drop があるのは `Global` / `Auto` / `Weak`)、
        // 参照を消さないので、tao の参照を壊さない。このクロージャの外へは持ち出さない
        // (`init_with_env` は自分で `new_global_ref` して持つ)。
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    })
    .map_err(|e| e.to_string())?;
    ANDROID_READY.store(true, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod test_support {
    /// テストのバイナリが始まる前に暗号プロバイダを導入する(`reqwest::Client::new()` を使うテストのため)。
    #[ctor::ctor(unsafe)]
    fn install_provider_before_tests() {
        super::install_crypto_provider();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_crypto_provider_is_idempotent() {
        install_crypto_provider();
        install_crypto_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }

    /// reqwest の `system-proxy` を足すと、Windows / macOS のシステムプロキシを使い始め、プロキシ越しではホスト名の検査
    /// (`net_guard`)が効かなくなる範囲が広がる。0.12(`default-features = false`)は使っていなかったので、足さない(Issue #539)。
    #[test]
    fn reqwest_does_not_enable_system_proxy() {
        let manifest = include_str!("../Cargo.toml");
        let line = manifest
            .lines()
            .find(|l| l.trim_start().starts_with("reqwest = "))
            .expect("Cargo.toml に reqwest の行が無い");
        assert!(!line.contains("system-proxy"), "{line}");
    }

    #[test]
    fn ensure_ready_rejects_an_uninitialized_verifier() {
        assert!(ensure_ready(true).is_ok());
        assert!(ensure_ready(false).is_err());
    }

    /// 子プロセスで走らせる本体。`SSL_CERT_FILE` が空のファイルのとき、CA が読めないことを `preflight` が説明つきで返す。
    #[cfg(target_os = "linux")]
    #[test]
    fn preflight_child_without_ca_bundle() {
        if std::env::var_os("TSUMUGI_TEST_NO_CA_CHILD").is_none() {
            return;
        }
        let err = preflight().expect_err("CA が無いのに preflight が通った");
        assert!(err.contains("SSL_CERT_FILE"), "{err}");
    }

    /// CA バンドルが無い環境では、起動時に原因を言って止まる(reqwest 0.13 は `Client` を作るときに CA が空だと失敗するので、
    /// 何も言わずに `expect` で落ちるより、先に確認して理由を伝える)。環境変数はプロセス全体のものなので、子プロセスで試す。
    #[cfg(target_os = "linux")]
    #[test]
    fn preflight_reports_a_missing_ca_bundle() {
        let empty =
            std::env::temp_dir().join(format!("tsumugi-empty-ca-{}.pem", std::process::id()));
        std::fs::write(&empty, "").unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tls::tests::preflight_child_without_ca_bundle",
                "--nocapture",
            ])
            .env("TSUMUGI_TEST_NO_CA_CHILD", "1")
            .env("SSL_CERT_FILE", &empty)
            .env("SSL_CERT_DIR", "/nonexistent-tsumugi-ca-dir")
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&empty);
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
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
        let (
            Ok(tokio_tungstenite::Connector::Rustls(a)),
            Ok(tokio_tungstenite::Connector::Rustls(b)),
        ) = (ws_connector(), ws_connector())
        else {
            panic!("ws_connector が作れない");
        };
        assert!(std::sync::Arc::ptr_eq(&a, &b));
    }
}
