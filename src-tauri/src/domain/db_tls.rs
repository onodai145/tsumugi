//! キャッシュ DB(Postgres / MySQL)への接続の TLS 設定(Issue #540)。sqlx には依存しない。
//! sqlx の `PgSslMode` / `MySqlSslMode` への対応は、各バックエンドが持つ。

use crate::error::{Error, Result};
use rustls::pki_types::{pem::PemObject, CertificateDer};
use serde::{Deserialize, Serialize};
use specta::Type;

/// TLS のモード。Postgres と MySQL / MariaDB で同じ意味にする。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DbTlsMode {
    /// TLS が使えれば使い、使えなければ平文(現状。証明書は検証しない)。
    #[default]
    Prefer,
    /// TLS 必須。証明書は検証しない(盗聴は防げるが、中間者攻撃は防げない)。
    Require,
    /// TLS 必須 + 証明書(CA)を検証する。ホスト名は見ない。
    VerifyCa,
    /// TLS 必須 + 証明書と、接続先のホスト名を検証する。
    VerifyFull,
}

impl DbTlsMode {
    /// サーバー証明書を検証するモードか。
    pub fn verifies(self) -> bool {
        matches!(self, DbTlsMode::VerifyCa | DbTlsMode::VerifyFull)
    }
}

/// 接続の TLS 設定。`#[serde(default)]` なので、欠けた項目は既定値(`Prefer` + CA なし)になる。
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DbTls {
    pub mode: DbTlsMode,
    /// 追加で信頼する CA 証明書(PEM)。検証系のモードでだけ使う。OS のストアの CA に足される。
    pub ca_pem: Option<String>,
}

impl DbTls {
    /// 保存・接続の前に呼ぶ。`ca_pem` を検証して前後の空白を落とす(空白だけなら `None`)。
    /// `android` が真で検証系のモードのとき、`ca_pem` が無ければ `Error::Invalid`
    /// (Android は sqlx が OS の CA を読めないので、必ず失敗する接続を待たせない)。
    pub fn validated(mut self, android: bool) -> Result<Self> {
        self.ca_pem = match self.ca_pem.as_deref() {
            Some(raw) => validate_ca_pem(raw)?,
            None => None,
        };
        if android && self.mode.verifies() && self.ca_pem.is_none() {
            return Err(Error::Invalid(
                "CA certificate (PEM) is required on Android when verifying the server certificate"
                    .into(),
            ));
        }
        Ok(self)
    }

    /// sqlx に渡す CA。検証系のモードのときだけ返す(`Prefer` / `Require` は証明書を検証しない)。
    pub fn ca_pem_for_connect(&self) -> Option<&str> {
        if self.mode.verifies() {
            self.ca_pem.as_deref()
        } else {
            None
        }
    }
}

/// CA 証明書(PEM)を検証し、前後の空白を落として返す。空白だけなら `None`。
/// 証明書が 1 件以上読めること。秘密鍵(`PRIVATE KEY`)を含む入力は、設定 JSON に鍵を残さないため拒否する。
fn validate_ca_pem(raw: &str) -> Result<Option<String>> {
    let pem = raw.trim();
    if pem.is_empty() {
        return Ok(None);
    }
    if pem.contains("PRIVATE KEY") {
        return Err(Error::Invalid(
            "CA certificate (PEM) must not contain a private key".into(),
        ));
    }
    let certs = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| Error::Invalid(format!("invalid CA certificate (PEM): {e}")))?;
    if certs.is_empty() {
        return Err(Error::Invalid(
            "no certificate found in the CA certificate (PEM)".into(),
        ));
    }
    // 入力をそのまま保存せず、読めた証明書だけから PEM を作り直す。証明書以外の内容(PEM でない
    // 秘密の断片・コメント・他の種類の PEM)が、設定 JSON に残らないようにするため。
    Ok(Some(der_to_pem(&certs)))
}

/// 証明書(DER)を、PEM(`CERTIFICATE`、64 文字で折り返し、LF)に直して、空行なしで連結する。
/// 設定の CA(PEM)の正規化と、Android の OS の CA(JNI で取り出した DER)の両方で使う。
pub(crate) fn der_to_pem(ders: &[impl AsRef<[u8]>]) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    ders.iter()
        .map(|der| {
            let b64 = STANDARD.encode(der.as_ref());
            let body = b64
                .as_bytes()
                .chunks(64)
                .map(|line| std::str::from_utf8(line).expect("base64 is ASCII"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tls_testutil::TestPki;

    fn pem() -> String {
        TestPki::new(&["127.0.0.1"]).ca_pem
    }

    #[test]
    fn default_is_prefer_without_ca() {
        let t = DbTls::default();
        assert_eq!(t.mode, DbTlsMode::Prefer);
        assert_eq!(t.ca_pem, None);
    }

    #[test]
    fn only_verify_modes_verify() {
        assert!(!DbTlsMode::Prefer.verifies());
        assert!(!DbTlsMode::Require.verifies());
        assert!(DbTlsMode::VerifyCa.verifies());
        assert!(DbTlsMode::VerifyFull.verifies());
    }

    #[test]
    fn serde_uses_camel_case_and_defaults_missing_fields() {
        let t: DbTls = serde_json::from_str(r#"{"mode":"verifyFull","caPem":"x"}"#).unwrap();
        assert_eq!(t.mode, DbTlsMode::VerifyFull);
        assert_eq!(t.ca_pem.as_deref(), Some("x"));
        // 欠けた項目は既定値。
        let t: DbTls = serde_json::from_str("{}").unwrap();
        assert_eq!(t, DbTls::default());
        let t: DbTls = serde_json::from_str(r#"{"mode":"require"}"#).unwrap();
        assert_eq!(t.ca_pem, None);
    }

    #[test]
    fn validated_accepts_a_certificate_and_trims_it() {
        // `pem()` は呼ぶたびに別の証明書を作るので、1 回だけ作って使い回す。
        let p = pem();
        let padded = format!("\n  {p}  \n");
        let t = DbTls {
            mode: DbTlsMode::VerifyCa,
            ca_pem: Some(padded),
        }
        .validated(false)
        .unwrap();
        assert_eq!(t.ca_pem.as_deref(), Some(p.trim()));
    }

    #[test]
    fn validated_accepts_several_certificates() {
        let two = format!("{}\n{}", pem(), TestPki::unrelated_ca_pem());
        let t = DbTls {
            mode: DbTlsMode::VerifyCa,
            ca_pem: Some(two.clone()),
        }
        .validated(false)
        .unwrap();
        // 保存される形(空行なしで連結)ではなく、同じ 2 件の証明書が読めることを確かめる。
        let read = |pem: &str| -> Vec<CertificateDer<'static>> {
            CertificateDer::pem_slice_iter(pem.as_bytes())
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        let saved = t.ca_pem.unwrap();
        assert_eq!(read(&saved), read(&two));
        assert_eq!(read(&saved).len(), 2);
    }

    #[test]
    fn validated_treats_blank_as_unset() {
        for raw in ["", "   ", "\n\t\n"] {
            let t = DbTls {
                mode: DbTlsMode::Prefer,
                ca_pem: Some(raw.into()),
            }
            .validated(false)
            .unwrap();
            assert_eq!(t.ca_pem, None, "{raw:?}");
        }
    }

    #[test]
    fn validated_rejects_text_without_a_certificate() {
        for raw in [
            "hello",
            "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----",
        ] {
            let err = DbTls {
                mode: DbTlsMode::VerifyCa,
                ca_pem: Some(raw.into()),
            }
            .validated(false)
            .unwrap_err();
            assert!(
                matches!(err, crate::error::Error::Invalid(_)),
                "{raw:?}: {err}"
            );
        }
    }

    #[test]
    fn validated_rejects_a_private_key_even_next_to_a_certificate() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let raw = format!("{}\n{}", pki.ca_pem, pki.server_key_pem);
        let err = DbTls {
            mode: DbTlsMode::VerifyCa,
            ca_pem: Some(raw),
        }
        .validated(false)
        .unwrap_err();
        assert!(err.to_string().contains("private key"), "{err}");
    }

    /// 証明書以外の内容(PEM でない秘密の断片、コメント、他の種類の PEM)は保存しない。
    /// 読めた証明書だけから PEM を作り直して保存する(設定 JSON に秘密を残さないため)。
    #[test]
    fn validated_keeps_only_the_certificates_and_drops_everything_else() {
        let p = pem();
        let noisy = format!(
            "subject=CN=my-ca\nPrivate-Lines: 14\nsecret-body-AAAA\n{p}\n-----BEGIN PUBLIC KEY-----\nBBBB\n-----END PUBLIC KEY-----\ntrailing secret\n"
        );
        let t = DbTls {
            mode: DbTlsMode::VerifyCa,
            ca_pem: Some(noisy),
        }
        .validated(false)
        .unwrap();
        let saved = t.ca_pem.unwrap();
        for leaked in [
            "Private-Lines",
            "secret-body",
            "trailing secret",
            "PUBLIC KEY",
            "subject=",
        ] {
            assert!(!saved.contains(leaked), "{leaked:?} leaked into {saved:?}");
        }
        // 証明書そのものは、同じものとして読み直せる。
        let before: Vec<_> = CertificateDer::pem_slice_iter(p.as_bytes())
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        let after: Vec<_> = CertificateDer::pem_slice_iter(saved.as_bytes())
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn android_requires_a_ca_for_verify_modes_only() {
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            let err = DbTls { mode, ca_pem: None }.validated(true).unwrap_err();
            assert!(matches!(err, crate::error::Error::Invalid(_)), "{err}");
            // PEM があれば通る。
            DbTls {
                mode,
                ca_pem: Some(pem()),
            }
            .validated(true)
            .unwrap();
        }
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            DbTls { mode, ca_pem: None }.validated(true).unwrap();
        }
        // デスクトップでは PEM なしでも通る(OS のストアを使う)。
        DbTls {
            mode: DbTlsMode::VerifyFull,
            ca_pem: None,
        }
        .validated(false)
        .unwrap();
    }

    #[test]
    fn ca_pem_is_passed_to_connect_only_for_verify_modes() {
        let p = pem();
        for (mode, expected) in [
            (DbTlsMode::Prefer, None),
            (DbTlsMode::Require, None),
            (DbTlsMode::VerifyCa, Some(p.as_str())),
            (DbTlsMode::VerifyFull, Some(p.as_str())),
        ] {
            let t = DbTls {
                mode,
                ca_pem: Some(p.clone()),
            };
            assert_eq!(t.ca_pem_for_connect(), expected, "{mode:?}");
        }
    }

    /// DER を PEM に直して読み直すと、同じ証明書が読める。複数件も、空行なしで連結される。
    #[test]
    fn der_to_pem_roundtrips_one_and_several_certificates() {
        let a = pem();
        let b = TestPki::unrelated_ca_pem();
        let read = |pem: &str| -> Vec<CertificateDer<'static>> {
            CertificateDer::pem_slice_iter(pem.as_bytes())
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        let ders: Vec<CertificateDer<'static>> = [read(&a), read(&b)].concat();

        let one = der_to_pem(&ders[..1]);
        assert_eq!(read(&one), ders[..1].to_vec());
        assert!(one.starts_with("-----BEGIN CERTIFICATE-----\n"));
        assert!(one.ends_with("-----END CERTIFICATE-----"));

        let two = der_to_pem(&ders);
        assert_eq!(read(&two), ders);
        assert!(!two.contains("\n\n"), "blank line in {two:?}");

        // 生のバイト列(`Vec<u8>`)も受け取れる(Android の JNI は `Vec<u8>` で返す)。
        let raw: Vec<Vec<u8>> = ders.iter().map(|d| d.as_ref().to_vec()).collect();
        assert_eq!(der_to_pem(&raw), two);
    }
}
