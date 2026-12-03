//! 型付きエラー。ネットワーク/レート/権限/APIエラーを正規化し、
//! `serde` でフロントへ返せる形にする（token 等の機微情報は含めない）。

use serde::Serialize;
use specta::Type;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error, Serialize, Type)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum Error {
    /// ネットワーク到達不可・タイムアウト等
    #[error("network error: {0}")]
    Network(String),

    /// 認証失敗・トークン無効（HTTP 401 / Misskey の認証系エラー）
    #[error("unauthorized: {0}")]
    Unauthorized(String),

    /// 権限不足（HTTP 403）
    #[error("forbidden: {0}")]
    Forbidden(String),

    /// レート制限（HTTP 429）
    #[error("rate limited")]
    RateLimited,

    /// リソースが存在しない（HTTP 404 / Misskey NO_SUCH_*）
    #[error("not found: {0}")]
    NotFound(String),

    /// 上記以外の Misskey API エラー（endpoint と Misskey エラーコードを含める）
    #[error("api error: {0}")]
    Api(String),

    /// keyring 等シークレットストアの失敗
    #[error("secret store error: {0}")]
    Secret(String),

    /// ローカル DB（SQLite）の失敗
    #[error("db error: {0}")]
    Db(String),

    /// 入力・状態の不整合（未知の session_id、未登録アカウント等）
    #[error("invalid: {0}")]
    Invalid(String),
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Error::Network(format!("timeout: {e}"))
        } else if e.is_connect() {
            Error::Network(format!("connect: {e}"))
        } else {
            Error::Network(e.to_string())
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Api(format!("json: {e}"))
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e.to_string())
    }
}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Error::Db(format!("database error: {e}"))
    }
}

impl Error {
    /// DB への接続時のエラー(Issue #540)。TLS の検証失敗などは `TLS error:` を付けて、
    /// 接続不能(タイムアウトなど)と区別できる文面にする。`Error` の variant は増やさない。
    pub(crate) fn from_db_connect(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::Tls(_) => Error::Db(format!("TLS error: {e}")),
            e => Error::from(e),
        }
    }
}

/// 設定ファイル(JSON)の読み書き失敗。DBエラーと同種のローカル永続化失敗として扱う。
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Db(e.to_string())
    }
}

#[cfg(test)]
mod db_connect_tests {
    use super::*;

    #[test]
    fn tls_errors_are_marked_and_other_errors_are_not() {
        let tls = Error::from_db_connect(sqlx::Error::Tls("bad certificate".into()));
        assert!(tls.to_string().contains("TLS error:"), "{tls}");
        assert!(tls.to_string().contains("bad certificate"), "{tls}");

        let other = Error::from_db_connect(sqlx::Error::PoolTimedOut);
        assert!(!other.to_string().contains("TLS error:"), "{other}");
        assert!(other.to_string().contains("database error:"), "{other}");
    }
}
