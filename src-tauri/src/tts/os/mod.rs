//! OS 標準の音声合成(Issue #837、設計は `docs/superpowers/specs/2027-01-01-issue-837-os-tts-design.md`)。
//! WAV を返す OS(Windows・macOS・Android)は `wav_engine` の `WavBackend`、Linux は自分で鳴らす経路
//! (`engine::DirectSpeech`)で実装する。

// Android のプラグインは Android だけの依存で、ホストでは単体でテストできない(cargo が feature の解決で
// panic する)。ホストで確かめられる部分(Kotlin との型と、失敗の分類)だけを、本体のテストで読み込む。
#[cfg(target_os = "android")]
pub mod android;
#[cfg(test)]
#[allow(dead_code)] // テストで使わない型もある。
#[path = "../../../plugins/tauri-plugin-os-tts/src/error.rs"]
mod android_plugin_error;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../plugins/tauri-plugin-os-tts/src/models.rs"]
mod android_plugin_models;
#[cfg(any(target_os = "macos", all(test, unix)))]
pub mod say;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
pub mod ssip;
pub mod types;
pub mod voice;
// WAV を返す OS と、それを確かめるテストでだけ使う。
#[cfg(any(windows, target_os = "macos", target_os = "android", test))]
pub mod wav;
#[cfg(any(windows, target_os = "macos", target_os = "android", test))]
pub mod wav_engine;
#[cfg(windows)]
pub mod windows;

use crate::domain::UiMessage;
use crate::error::{Error, Result};
use crate::tts::engine::SpeechEngine;
use std::sync::Arc;
pub use types::OsError;
#[cfg(windows)]
use types::OsVoice;

/// いまの表示言語(`ja` など)。OS の既定の声を選ぶのに使う。
pub type LangFn = Arc<dyn Fn() -> &'static str + Send + Sync>;

/// OS 標準の音声合成の入口。`AppState` が 1 つ持つ(声の一覧などを、読み上げと設定画面で共有する)。
pub struct OsSpeech {
    engine: Option<Arc<dyn SpeechEngine>>,
}

impl OsSpeech {
    /// 非対応。`AppState` の既定で、テストもこれ。
    pub fn unsupported() -> Self {
        Self { engine: None }
    }

    /// この OS の実装を選ぶ。対応していない OS は、`unsupported` と同じになる。
    pub fn new(app: &tauri::AppHandle, lang: LangFn) -> Self {
        Self {
            engine: platform_engine(app, lang),
        }
    }

    pub fn engine(&self) -> Result<Arc<dyn SpeechEngine>> {
        self.engine
            .clone()
            .ok_or_else(|| OsError::Unavailable("not supported on this OS".into()).into())
    }
}

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
fn platform_engine(_app: &tauri::AppHandle, lang: LangFn) -> Option<Arc<dyn SpeechEngine>> {
    Some(Arc::new(ssip::SsipEngine::from_env(lang)))
}

#[cfg(target_os = "macos")]
fn platform_engine(app: &tauri::AppHandle, lang: LangFn) -> Option<Arc<dyn SpeechEngine>> {
    use tauri::Manager;
    let dir = app.path().app_cache_dir().ok()?.join("os-tts");
    let backend = say::SayBackend::new("/usr/bin/say".into(), dir);
    Some(Arc::new(wav_engine::WavEngine::new(backend, lang)))
}

// --- Windows ---
/// WinRT の呼び出しを打ち切るまでの時間。
#[cfg(windows)]
const WINRT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// ブロッキングの WinRT の呼び出しを、別のスレッドで時間の上限つきで行う。
#[cfg(windows)]
async fn winrt<T: Send + 'static>(
    call: impl FnOnce() -> std::result::Result<T, OsError> + Send + 'static,
) -> std::result::Result<T, OsError> {
    tokio::time::timeout(WINRT_TIMEOUT, tokio::task::spawn_blocking(call))
        .await
        .map_err(|_| OsError::Failed("timeout".into()))?
        .map_err(|_| OsError::Failed("synthesis thread failed".into()))?
}

#[cfg(windows)]
struct WinRtBackend;

#[cfg(windows)]
#[async_trait::async_trait]
impl wav_engine::WavBackend for WinRtBackend {
    async fn list(&self) -> std::result::Result<Vec<OsVoice>, OsError> {
        winrt(self::windows::list_voices).await
    }

    async fn synthesize(
        &self,
        text: &str,
        voice: &str,
        speed: f32,
    ) -> std::result::Result<Vec<u8>, OsError> {
        let (text, voice) = (text.to_string(), voice.to_string());
        winrt(move || self::windows::synthesize(&text, &voice, speed)).await
    }
}

#[cfg(windows)]
fn platform_engine(_app: &tauri::AppHandle, lang: LangFn) -> Option<Arc<dyn SpeechEngine>> {
    Some(Arc::new(wav_engine::WavEngine::new(WinRtBackend, lang)))
}
// --- /Windows ---

#[cfg(target_os = "android")]
fn platform_engine(app: &tauri::AppHandle, lang: LangFn) -> Option<Arc<dyn SpeechEngine>> {
    let backend = android::AndroidBackend::new(app.clone());
    Some(Arc::new(wav_engine::WavEngine::new(backend, lang)))
}

#[cfg(target_os = "ios")]
fn platform_engine(_app: &tauri::AppHandle, _lang: LangFn) -> Option<Arc<dyn SpeechEngine>> {
    None
}

impl From<OsError> for Error {
    fn from(e: OsError) -> Self {
        crate::tts::invalid(match e {
            OsError::Unavailable(detail) => UiMessage::SpeechOsUnavailable { detail },
            OsError::Failed(detail) => UiMessage::SpeechOsFailed { detail },
        })
    }
}
