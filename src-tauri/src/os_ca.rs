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

/// Android の JNI は同期でブロックするので、`spawn_blocking` に入れる。デスクトップの `os_ca_pem()` は
/// 何もせず `None` を返すだけなので、そのまま呼ぶ。
#[cfg(target_os = "android")]
async fn os_ca_pem_blocking() -> Option<String> {
    tokio::task::spawn_blocking(os_ca_pem).await.ok().flatten()
}

#[cfg(not(target_os = "android"))]
async fn os_ca_pem_blocking() -> Option<String> {
    os_ca_pem()
}

/// OS の CA(DER)のうち、rustls が信頼の起点(trust anchor)として使えるものだけを残す。
/// sqlx は、渡された PEM の証明書を 1 件でも足せないと接続全体を失敗させる(デスクトップの OS のルートは、
/// 読めないものを警告で飛ばす)。そこで、足せないものは渡す前に除く。判定は sqlx と同じ `RootCertStore::add`。
#[cfg(any(target_os = "android", test))]
fn keep_usable_roots(ders: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    use rustls::pki_types::CertificateDer;
    ders.into_iter()
        .filter(|der| {
            rustls::RootCertStore::empty()
                .add(CertificateDer::from(der.as_slice()))
                .is_ok()
        })
        .collect()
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

#[cfg(target_os = "android")]
mod android {
    use crate::domain::der_to_pem;
    use jni::errors::Error as JniError;
    use jni::objects::{JByteArray, JObject};
    use jni::refs::Reference;
    use jni::{jni_sig, jni_str, Env, JValue};

    /// `KeyStore.aliases()` を回す回数の上限。`nextElement` が失敗し続けても無限に回らないようにする。
    const MAX_ALIASES: usize = 4096;

    pub(super) fn os_ca_pem() -> Option<String> {
        match os_ca_der() {
            Ok(ders) if !ders.is_empty() => {
                let total = ders.len();
                let usable = super::keep_usable_roots(ders);
                if usable.len() < total {
                    log::warn!(
                        "Android の OS の CA {total} 件のうち {} 件は、rustls が使えないので除いた",
                        total - usable.len()
                    );
                }
                log::info!(
                    "Android の OS の CA を {total} 件取り出し、{} 件を使う",
                    usable.len()
                );
                if usable.is_empty() {
                    None
                } else {
                    Some(der_to_pem(&usable))
                }
            }
            Ok(_) => {
                log::warn!("Android の OS の CA が 0 件だった。設定の CA(PEM)だけで検証する");
                None
            }
            Err(e) => {
                log::warn!(
                    "Android の OS の CA を取り出せなかった: {e}。設定の CA(PEM)だけで検証する"
                );
                None
            }
        }
    }

    /// `tls.rs` の `init_android()` と同じく、tao が `ndk_context` に入れた JavaVM を借りる(`ndk_context` は初期化しない)。
    fn os_ca_der() -> Result<Vec<Vec<u8>>, String> {
        let ctx = ndk_context::android_context();
        // SAFETY: tao が `initialize_android_context` で入れた、プロセスの間ずっと有効な JavaVM のポインタ。
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
        vm.attach_current_thread(|env| -> Result<Vec<Vec<u8>>, JniError> {
            let result = collect_ca_der(env);
            // 保留中の Java の例外を残さない(次の JNI 呼び出しや、他のコードを壊さないため)。
            if env.exception_check() {
                env.exception_clear();
            }
            result
        })
        .map_err(|e| e.to_string())
    }

    /// `KeyStore.getInstance("AndroidCAStore")` の全 alias の証明書(DER)。システム CA とユーザー CA の両方が入る。
    fn collect_ca_der(env: &mut Env<'_>) -> Result<Vec<Vec<u8>>, JniError> {
        let class = env.find_class(jni_str!("java/security/KeyStore"))?;
        let kind = env.new_string("AndroidCAStore")?;
        let keystore = env
            .call_static_method(
                &class,
                jni_str!("getInstance"),
                jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
                &[JValue::Object(&kind)],
            )?
            .l()?;
        // `load(null, null)`: 入力ストリームもパスワードも無い(AndroidCAStore は OS が持つ)。
        env.call_method(
            &keystore,
            jni_str!("load"),
            jni_sig!("(Ljava/io/InputStream;[C)V"),
            &[
                JValue::Object(&JObject::null()),
                JValue::Object(&JObject::null()),
            ],
        )?;
        let aliases = env
            .call_method(
                &keystore,
                jni_str!("aliases"),
                jni_sig!("()Ljava/util/Enumeration;"),
                &[],
            )?
            .l()?;

        let mut out = Vec::new();
        let mut skipped = 0usize;
        // 上限に達する前に `hasMoreElements` が偽になれば、`false`(全部回った)。
        let mut hit_cap = true;
        for _ in 0..MAX_ALIASES {
            let more = env
                .call_method(&aliases, jni_str!("hasMoreElements"), jni_sig!("()Z"), &[])?
                .z()?;
            if !more {
                hit_cap = false;
                break;
            }
            // alias ごとにローカル参照を解放する(既定の上限 512 を、130 件超の alias で超えるため)。
            let one = env.with_local_frame(16, |env| -> Result<Option<Vec<u8>>, JniError> {
                let alias = env
                    .call_method(
                        &aliases,
                        jni_str!("nextElement"),
                        jni_sig!("()Ljava/lang/Object;"),
                        &[],
                    )?
                    .l()?;
                let cert = env
                    .call_method(
                        &keystore,
                        jni_str!("getCertificate"),
                        jni_sig!("(Ljava/lang/String;)Ljava/security/cert/Certificate;"),
                        &[JValue::Object(&alias)],
                    )?
                    .l()?;
                if cert.is_null() {
                    return Ok(None);
                }
                let encoded = env
                    .call_method(&cert, jni_str!("getEncoded"), jni_sig!("()[B"), &[])?
                    .l()?;
                let encoded = env.cast_local::<JByteArray>(encoded)?;
                Ok(Some(env.convert_byte_array(&encoded)?))
            });
            match one {
                Ok(Some(der)) => out.push(der),
                Ok(None) => {}
                Err(e) => {
                    // 1 件の失敗で全部を捨てない。例外を消して、次の alias へ進む。
                    if env.exception_check() {
                        env.exception_clear();
                    }
                    skipped += 1;
                    log::debug!("AndroidCAStore の alias を 1 件飛ばした: {e}");
                }
            }
        }
        if hit_cap {
            log::warn!(
                "AndroidCAStore の alias が上限({MAX_ALIASES} 件)に達したので、残りは読まなかった"
            );
        }
        if skipped > 0 {
            log::warn!("AndroidCAStore の alias を {skipped} 件飛ばした(読み出しに失敗)");
        }
        Ok(out)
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

    fn der_of(pem: &str) -> Vec<u8> {
        CertificateDer::pem_slice_iter(pem.as_bytes())
            .next()
            .unwrap()
            .unwrap()
            .as_ref()
            .to_vec()
    }

    /// sqlx は、渡された PEM の証明書を 1 件でも `RootCertStore` に足せないと、接続全体を失敗させる。
    /// OS の CA のうち rustls が使えないものは、渡す前に除く(OEM や古いユーザー CA の変則的な証明書で、
    /// 正しい設定の接続まで巻き込まれないため)。
    #[test]
    fn keep_usable_roots_drops_ders_rustls_cannot_use() {
        let good = der_of(&TestPki::new(&["127.0.0.1"]).ca_pem);
        let other = der_of(&TestPki::unrelated_ca_pem());
        let kept = keep_usable_roots(vec![
            vec![1, 2, 3],
            good.clone(),
            vec![],
            other.clone(),
            b"not a certificate".to_vec(),
        ]);
        assert_eq!(kept, vec![good, other]);
        assert!(keep_usable_roots(vec![vec![0xff; 8]]).is_empty());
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
