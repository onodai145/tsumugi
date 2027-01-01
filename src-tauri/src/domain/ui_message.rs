//! 画面に出す文章(Issue #782)。Rust はコードと引数だけを渡し、文言はフロントが持つ。
//! 保存ファイル(予約投稿)にも入るので、`Deserialize` も持つ。

use crate::domain::MmlReason;
use crate::error::Error;
use crate::plugin::manifest::HeaderProblem;
use crate::plugin::output::OutputProblem;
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
    /// OS の音声合成が使えない(デーモンや声が無い、など)。`detail` にパスや本文を入れない
    SpeechOsUnavailable {
        detail: String,
    },
    SpeechOsFailed {
        detail: String,
    },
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

    // 設定の検証
    /// 外部サービスの URL。`field` があれば、項目名を前に付ける
    ExternalUrl {
        field: Option<UrlField>,
        problem: UrlProblem,
    },
    /// 信頼しようとした URL プレビューの取得先が、保存されている値と違う
    ProxyUrlChanged,
    SpeechUrlEmpty,
    SpeechUrlInvalid,
    SpeechUrlScheme,
    SpeechUrlNoHost,
    SpeechUrlCredentials,
    SpeechUrlQueryFragment,
    SpeechSpeedRange {
        #[specta(type = specta_typescript::Number)]
        min: f64,
        #[specta(type = specta_typescript::Number)]
        max: f64,
    },
    SpeechVolumeRange {
        #[specta(type = specta_typescript::Number)]
        min: f64,
        #[specta(type = specta_typescript::Number)]
        max: f64,
    },
    SpeechVoiceIdTooLong,

    // 設定の取り込み。`detail` / `host` はファイル由来の値を含むので、画面では文章としてだけ出す。
    ImportFileTooLarge,
    ImportNotJson {
        detail: String,
    },
    ImportNotSettingsFile,
    ImportNewerVersion {
        version: u32,
    },
    ImportUnsupportedVersion {
        version: u32,
    },
    ImportInvalidContent {
        detail: String,
    },
    ImportDuplicateId {
        target: ImportTarget,
    },
    ImportInvalidTql {
        detail: String,
    },
    ImportInvalidHost {
        host: String,
    },
    ImportDuplicateAccount,
    ImportAccountIdConflict,
    ImportAccountIdTokenConflict,
    ImportColumnUnknownAccount,
    ImportColumnUnknownGroup,
    ImportPaneUnknownGroup,
    KeyringUnreadableForImport,

    // MCP
    McpUnsupported,
    McpAccountNotFound,
    McpListenFailed {
        port: u16,
        detail: String,
    },
    McpTokenFailed {
        detail: String,
    },
    McpPortTooLow {
        min: u16,
    },

    // 予約投稿(クライアント側)
    ScheduledExpired,
    ScheduledUnknownResult,
    ScheduledRetryFailed {
        detail: String,
    },
    ScheduledTimeout,
    ScheduledNetworkUnknown,
    ScheduledPosting,
    ScheduledNotYetDue,
    ScheduledInPast,
    ScheduledCancelWhilePosting,

    // ノートの操作・ファイル
    FetchDestinationBlocked,
    FetchDestinationBlockedByImportedProxy,
    FileTooLarge {
        max_mb: u32,
    },
    FileTooLargeChooseSmaller {
        max_mb: u32,
    },
    UnsupportedFileType,
    ClipboardNoImage {
        detail: String,
    },
    ClipboardReadFailed {
        detail: String,
    },
    PngHeaderFailed {
        detail: String,
    },
    PngEncodeFailed {
        detail: String,
    },
    PngFinishFailed {
        detail: String,
    },

    // MML。`position` は画面に出す値(1 始まり)。
    MmlInvalid {
        position: u32,
        reason: MmlReason,
    },

    /// ほかのエラー(通信や OS の英語のメッセージ)をそのまま出す
    Detail {
        detail: String,
    },
    // プラグイン(Issue #559)
    PluginHeader {
        problem: HeaderProblem,
    },
    /// ファイルを読めない、書けない、UTF-8 でない
    PluginFile,
    /// 全体スイッチかプラグインが無効、または操作が無い
    PluginDisabled,
    PluginBusy,
    PluginCancelled,
    PluginPanicked {
        name: String,
    },
    /// 構文エラーや例外。`detail` はスクリプト由来なので、画面では文章としてだけ出す。
    PluginScript {
        name: String,
        detail: String,
    },
    PluginLimit {
        name: String,
        limit: PluginLimit,
    },
    PluginResult {
        name: String,
        problem: OutputProblem,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PluginLimit {
    ScriptTime,
    TotalTime,
    Memory,
    ApiCalls,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SpeechBadResponse {
    Other,
    NotJsonObject,
    NotWav,
    TooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UrlField {
    SearchEngine,
    SummalyProxy,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UrlProblem {
    TooLong,
    Whitespace,
    Invalid,
    Scheme,
    NoHost,
    Credentials,
    NeedsQuery,
    QueryInHost,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ImportTarget {
    Account,
    Group,
    Column,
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

/// ログ用。画面の文言ではなく、フロントと同じコードと引数を出す。
impl std::fmt::Display for UiMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match serde_json::to_string(self) {
            Ok(json) => f.write_str(&json),
            Err(_) => write!(f, "{self:?}"),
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
