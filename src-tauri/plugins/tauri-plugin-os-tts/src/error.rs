//! 失敗の種類。文面は Kotlin が決めた固定の英語で、本文やパスを含めない。

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// 端末の音声合成が使えない(初期化できない)。
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Failed(String),
}

/// Kotlin の `reject` の、コードと文面から失敗の種類を決める。
pub fn rejected(code: Option<&str>, message: Option<String>) -> Error {
    let message = message.unwrap_or_else(|| "rejected".into());
    if code == Some("unavailable") {
        Error::Unavailable(message)
    } else {
        Error::Failed(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejection_keeps_its_kind_and_message() {
        let unavailable = rejected(Some("unavailable"), Some("initialization failed".into()));
        assert!(matches!(unavailable, Error::Unavailable(m) if m == "initialization failed"));
        let failed = rejected(None, None);
        assert!(matches!(failed, Error::Failed(m) if m == "rejected"));
    }
}
