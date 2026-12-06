use serde::{Deserialize, Serialize};
use specta::Type;

/// 他アプリの共有シート(Android の ACTION_SEND/ACTION_SEND_MULTIPLE)から受け取った内容
/// (Issue #116)。`text` はテキスト共有時のみ、`file_paths` は画像/動画共有時のみ埋まる
/// (アプリの一時キャッシュディレクトリへコピー済みの絶対パス)。
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareReceived {
    pub text: Option<String>,
    pub file_paths: Vec<String>,
}

/// 共有で受け取った内容を、画面に返す形にしたもの。パスは含まず、許可の表の識別子と表示名だけを持つ。
#[derive(Debug, Clone, Serialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedContent {
    pub text: Option<String>,
    pub files: Vec<crate::file_grants::GrantedFile>,
}
