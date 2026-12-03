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
    Ok(Some(pem.to_string()))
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
        assert_eq!(t.ca_pem.as_deref(), Some(two.trim()));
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
}
