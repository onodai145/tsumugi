//! 読み上げ(Issue #625)。エンジン(`engine` / `external`)・キュー(`queue`)・ワーカー(`manager` / `runtime`)。
//! 再生は `crate::sound::SoundPlayer` の読み上げレーンが担う。Tauri への依存は `runtime` と
//! `commands::speech` に閉じる(`translate/` と同じ流儀)。

pub mod engine;
pub mod external;
pub mod manager;
pub mod os;
pub mod queue;
pub mod runtime;
pub mod voicevox;

use crate::domain::UiMessage;
use crate::error::Error;

/// 読み上げの失敗(コードと引数は `UiMessage` の `Speech*`)。
pub fn invalid(message: UiMessage) -> Error {
    message.into()
}
