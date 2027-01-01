//! OS 標準の音声合成(Issue #837、設計は `docs/superpowers/specs/2027-01-01-issue-837-os-tts-design.md`)。
//! WAV を返す OS(Windows・macOS・Android)は `wav_engine` の `WavBackend`、Linux は自分で鳴らす経路
//! (`engine::DirectSpeech`)で実装する。

// TODO(Task 5): 配線したら外す。
#![allow(dead_code)]

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
pub mod ssip;
pub mod types;
pub mod voice;
pub mod wav;
pub mod wav_engine;

use crate::domain::UiMessage;
use crate::error::Error;
use std::sync::Arc;
pub use types::{OsError, OsVoice};

/// いまの表示言語(`ja` など)。OS の既定の声を選ぶのに使う。
pub type LangFn = Arc<dyn Fn() -> &'static str + Send + Sync>;

impl From<OsError> for Error {
    fn from(e: OsError) -> Self {
        crate::tts::invalid(match e {
            OsError::Unavailable(detail) => UiMessage::SpeechOsUnavailable { detail },
            OsError::Failed(detail) => UiMessage::SpeechOsFailed { detail },
        })
    }
}
