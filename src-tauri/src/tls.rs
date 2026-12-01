//! TLS の検証を OS に任せる設定(Issue #539)。
//!
//! reqwest 0.13 は `Client` を作るときに自分で OS の検証器(`rustls-platform-verifier`)を組み立てる。
//! WebSocket(`tokio-tungstenite`)にはその仕組みが無いので、ここで同じ検証器を使う
//! `rustls::ClientConfig` を作って渡す。暗号プロバイダは `ring` だけ。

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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "stream/connection.rs が使うまで(Task 3 で外す)")
)]
static WS_CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

/// WebSocket 用の TLS コネクタ(OS の検証器)。
///
/// 作れなかったとき(Android の初期化がまだ・失敗など)は `Err` を返す。失敗は覚えず、次の呼び出しで
/// 作り直す(再接続のたびに試す)。
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "stream/connection.rs が使うまで(Task 3 で外す)")
)]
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
