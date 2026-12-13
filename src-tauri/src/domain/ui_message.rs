//! 画面に出す文章(Issue #782)。Rust はコードと引数だけを渡し、文言はフロントが持つ。
//! 保存ファイル(予約投稿)にも入るので、`Deserialize` も持つ。

use crate::error::Error;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UiMessage {
    /// 「このソースはまだ未対応です」
    ColumnSourceUnsupported,
    /// 「TQLカラムには from 節を含むクエリが必要です」
    ColumnTqlNeedsFrom,
    /// 「from 節に1つ以上ソースが必要です」
    ColumnNeedsSource,
    /// 「mentions ソースは現在未対応です」
    ColumnMentionsUnsupported,
    /// 「有効なソースがありません」
    ColumnNoValidSource,
    /// 「通報の内容を入力してください」
    ReportEmpty,
    /// 「通報の内容は{max}文字以内にしてください」
    ReportTooLong {
        max: u32,
    },

    // ローカル翻訳
    /// モデルが未取得か、読み込めない
    TranslateModelNotReady,
    TranslateTextTooLong,
    TranslateLangUnsupported,
    /// このビルド・プラットフォームはローカル翻訳に対応していない
    TranslateUnsupported,

    // 読み上げ。`detail` は外部エンジンや OS の英語のメッセージ(無ければ空)。
    SpeechNotConfigured,
    SpeechUnreachable {
        detail: String,
    },
    SpeechBadResponse {
        reason: SpeechBadResponse,
        detail: String,
    },
    SpeechNoVoice,
    SpeechTextTooLong,
    /// エンジン一式、または選んだ声が未取得
    SpeechCoreNotReady,
    /// ロードの失敗の詳細はパスを含むことがあるので、画面には渡さない
    SpeechCoreLoadFailed,
    SpeechCoreUnsupported,
    SpeechHttpClientFailed {
        detail: String,
    },

    // 取得と削除
    LicenseConsentRequired,
    TermsConsentRequired,
    DownloadCancelled,
    DownloadHttp {
        status: u16,
    },
    DownloadNetwork,
    DownloadHashMismatch,
    DownloadSizeMismatch,
    DownloadNoSpace,
    DownloadBadResponse,
    DownloadIo,
    ArchiveUnsafe,
    ArchiveTooLarge,
    ArchiveMissingFile,
    ArchiveBadFormat,
    ArchiveIo,
    AlreadyDownloading,
    DeleteInProgress,
    ModelAlreadyInstalled,
    AlreadyInstalled,
    UnknownPackTarget,
    CannotDeleteWhileDownloading,
    ModelDeleteFailed,
    PackDeleteFailed,

    /// ほかのエラー(通信や OS の英語のメッセージ)をそのまま出す
    Detail {
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SpeechBadResponse {
    Other,
    NotJsonObject,
    NotWav,
    TooLarge,
}

/// 状態の型(読み上げなど)は、エラーから作る。
impl From<&Error> for UiMessage {
    fn from(e: &Error) -> Self {
        match e {
            Error::Localized(message) => message.clone(),
            other => UiMessage::Detail {
                detail: other.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn a_status_message_keeps_the_code_or_the_original_text() {
        let coded: Error = UiMessage::SpeechNoVoice.into();
        assert_eq!(UiMessage::from(&coded), UiMessage::SpeechNoVoice);
        assert_eq!(
            UiMessage::from(&Error::Network("boom".into())),
            UiMessage::Detail {
                detail: "network error: boom".into()
            }
        );
    }

    #[test]
    fn localized_error_wire_shape() {
        let e: Error = UiMessage::ReportTooLong { max: 2048 }.into();
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"kind": "localized", "message": {"code": "reportTooLong", "max": 2048}})
        );
    }
}
