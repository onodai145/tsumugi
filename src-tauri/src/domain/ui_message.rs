//! 画面に出す文章(Issue #782)。Rust はコードと引数だけを渡し、文言はフロントが持つ。
//! 保存ファイル(予約投稿)にも入るので、`Deserialize` も持つ。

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
    ReportTooLong { max: u32 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn localized_error_wire_shape() {
        let e: Error = UiMessage::ReportTooLong { max: 2048 }.into();
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"kind": "localized", "message": {"code": "reportTooLong", "max": 2048}})
        );
    }
}
