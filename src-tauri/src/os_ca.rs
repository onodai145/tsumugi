//! DB 接続(sqlx)の検証系の TLS モードで信頼する CA(Issue #741)。
//!
//! sqlx の TLS ルートは `rustls-native-certs` で、Android では OS の CA(システム CA・ユーザー CA)を 0 件しか読めない
//! (探索先が合わない)。そこで Android では、`java.security.KeyStore("AndroidCAStore")` から OS の CA を取り出して、
//! 設定の CA(PEM)と連結して sqlx に渡す。デスクトップは sqlx が OS のストアを自分で読むので、何も足さない。

use crate::domain::DbTls;

/// OS の CA と、設定の CA(PEM)を連結する。どちらも無ければ `None`。純粋な関数。
pub(crate) fn merge_root_pems(os: Option<String>, user: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [os.as_deref(), user]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

/// sqlx に渡すルート(PEM)。検証系のモードのときだけ、OS の CA(Android のみ)+ 設定の CA。
/// `Prefer` / `Require` は証明書を検証しないので、何も渡さず、OS の CA も取り出さない。
pub(crate) async fn root_pem_for_connect(tls: &DbTls) -> Option<String> {
    if !tls.mode.verifies() {
        return None;
    }
    merge_root_pems(os_ca_pem_blocking().await, tls.ca_pem.as_deref())
}

/// Android の JNI は同期でブロックするので、`spawn_blocking` に入れる。デスクトップでは何もしない。
#[cfg(target_os = "android")]
async fn os_ca_pem_blocking() -> Option<String> {
    tokio::task::spawn_blocking(os_ca_pem).await.ok().flatten()
}

#[cfg(not(target_os = "android"))]
async fn os_ca_pem_blocking() -> Option<String> {
    None
}

/// Android の OS の CA(システム CA とユーザー CA)を PEM にして返す。Android 以外は `None`。
/// 取り出せなかったときも `None`(警告を出す)。検証は省かない: ルートは設定の CA だけになり、足りなければ接続が失敗する。
pub(crate) fn os_ca_pem() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::os_ca_pem()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DbTls, DbTlsMode};
    use crate::tls_testutil::TestPki;
    use rustls::pki_types::{pem::PemObject, CertificateDer};

    fn count(pem: &str) -> usize {
        CertificateDer::pem_slice_iter(pem.as_bytes())
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap()
            .len()
    }

    #[test]
    fn merge_returns_none_when_nothing_is_given() {
        assert_eq!(merge_root_pems(None, None), None);
        assert_eq!(merge_root_pems(Some("  \n".into()), Some("")), None);
    }

    #[test]
    fn merge_passes_a_single_source_through_trimmed() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        assert_eq!(
            merge_root_pems(None, Some(&format!("\n{p}\n"))).as_deref(),
            Some(p.trim())
        );
        assert_eq!(
            merge_root_pems(Some(format!(" {p} ")), None).as_deref(),
            Some(p.trim())
        );
    }

    #[test]
    fn merge_concatenates_os_and_user_certificates() {
        let a = TestPki::new(&["127.0.0.1"]).ca_pem;
        let b = TestPki::unrelated_ca_pem();
        let merged = merge_root_pems(Some(a.clone()), Some(&b)).unwrap();
        assert_eq!(count(&merged), 2);
        assert!(!merged.contains("\n\n"), "blank line in {merged:?}");
    }

    fn tls(mode: DbTlsMode, ca_pem: Option<&str>) -> DbTls {
        DbTls {
            mode,
            ca_pem: ca_pem.map(str::to_string),
        }
    }

    /// `Prefer` / `Require` は証明書を検証しないので、設定の CA があっても何も渡さない。
    #[tokio::test]
    async fn non_verify_modes_pass_nothing() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            assert_eq!(
                root_pem_for_connect(&tls(mode, Some(&p))).await,
                None,
                "{mode:?}"
            );
            assert_eq!(
                root_pem_for_connect(&tls(mode, None)).await,
                None,
                "{mode:?}"
            );
        }
    }

    /// デスクトップでは OS の CA を足さないので、検証系のモードは設定の CA だけを渡す(従来と同じ)。
    /// CA が無ければ `None`(OS のストアは sqlx が自分で読む)。
    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn verify_modes_pass_only_the_configured_ca_on_desktop() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_eq!(
                root_pem_for_connect(&tls(mode, Some(&p))).await.as_deref(),
                Some(p.trim()),
                "{mode:?}"
            );
            assert_eq!(
                root_pem_for_connect(&tls(mode, None)).await,
                None,
                "{mode:?}"
            );
        }
        assert_eq!(os_ca_pem(), None);
    }
}
