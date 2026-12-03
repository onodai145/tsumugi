use super::DbTls;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use specta::Type;

/// note cacheのバックエンド選択(Issue #115 Phase 2/3)。パスワードはここに含まず、
/// OS keyringへ別途保存する(`session`モジュール参照。Postgres/MySQLで単一スロットを共用)。
/// `tls`(Issue #540)は、無い設定 JSON では既定値(`Prefer` + CA なし = 従来の挙動)になる。
/// CA 証明書は公開情報なので、キーリングではなくここ(設定 JSON)に持つ。
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CacheBackendConfig {
    #[default]
    Sqlite,
    Postgres {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default)]
        tls: DbTls,
    },
    MySql {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default)]
        tls: DbTls,
    },
}

impl CacheBackendConfig {
    /// 保存・接続の前に、`tls` の CA(PEM)を検証して正規化する(`DbTls::validated`)。
    pub fn with_validated_tls(self, android: bool) -> Result<Self> {
        Ok(match self {
            CacheBackendConfig::Sqlite => CacheBackendConfig::Sqlite,
            CacheBackendConfig::Postgres {
                host,
                port,
                database,
                user,
                tls,
            } => CacheBackendConfig::Postgres {
                host,
                port,
                database,
                user,
                tls: tls.validated(android)?,
            },
            CacheBackendConfig::MySql {
                host,
                port,
                database,
                user,
                tls,
            } => CacheBackendConfig::MySql {
                host,
                port,
                database,
                user,
                tls: tls.validated(android)?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::DbTlsMode;

    /// `tls` が無い古い設定 JSON は `Prefer` + CA なしで読め、同じ挙動のまま保存し直せる(後方互換)。
    #[test]
    fn legacy_json_without_tls_reads_as_prefer_and_roundtrips() {
        let legacy = r#"{"type":"postgres","host":"db","port":5432,"database":"t","user":"u"}"#;
        let cfg: CacheBackendConfig = serde_json::from_str(legacy).unwrap();
        let CacheBackendConfig::Postgres { tls, .. } = &cfg else {
            panic!("not postgres: {cfg:?}")
        };
        assert_eq!(tls.mode, DbTlsMode::Prefer);
        assert_eq!(tls.ca_pem, None);

        let again: CacheBackendConfig =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(again, cfg);

        let legacy_my = r#"{"type":"mySql","host":"db","port":3306,"database":"t","user":"u"}"#;
        let cfg: CacheBackendConfig = serde_json::from_str(legacy_my).unwrap();
        assert!(matches!(
            cfg,
            CacheBackendConfig::MySql { ref tls, .. } if tls.mode == DbTlsMode::Prefer
        ));
    }

    #[test]
    fn tls_is_serialized_in_camel_case() {
        let cfg = CacheBackendConfig::MySql {
            host: "db".into(),
            port: 3306,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls {
                mode: DbTlsMode::VerifyFull,
                ca_pem: Some("x".into()),
            },
        };
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(
            json.contains(r#""tls":{"mode":"verifyFull","caPem":"x"}"#),
            "{json}"
        );
    }

    #[test]
    fn with_validated_tls_normalizes_postgres_and_mysql_and_leaves_sqlite() {
        let cfg = CacheBackendConfig::Postgres {
            host: "db".into(),
            port: 5432,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls {
                mode: DbTlsMode::Prefer,
                ca_pem: Some("  \n ".into()),
            },
        };
        let CacheBackendConfig::Postgres { tls, .. } = cfg.with_validated_tls(false).unwrap()
        else {
            panic!()
        };
        assert_eq!(tls.ca_pem, None);

        assert_eq!(
            CacheBackendConfig::Sqlite.with_validated_tls(true).unwrap(),
            CacheBackendConfig::Sqlite
        );

        let bad = CacheBackendConfig::MySql {
            host: "db".into(),
            port: 3306,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls {
                mode: DbTlsMode::VerifyCa,
                ca_pem: Some("not a pem".into()),
            },
        };
        assert!(bad.with_validated_tls(false).is_err());
    }
}
