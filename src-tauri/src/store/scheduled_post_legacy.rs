//! 古い版が予約投稿のファイルに書いた固定文(Issue #782)。読み込み時にコードへ変換する。

use crate::domain::UiMessage;

pub fn to_message(text: &str) -> Option<UiMessage> {
    match text {
        "投稿結果が不明です。投稿されたか確認してください" => {
            Some(UiMessage::ScheduledUnknownResult)
        }
        "通信がタイムアウトしました。投稿されたか確認してください" => {
            Some(UiMessage::ScheduledTimeout)
        }
        "通信エラーのため投稿結果が不明です。投稿されたか確認してください" => {
            Some(UiMessage::ScheduledNetworkUnknown)
        }
        _ => None,
    }
}
