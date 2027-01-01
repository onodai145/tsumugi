//! Android の読み上げ。`tauri-plugin-os-tts`(Kotlin の `TextToSpeech`)に WAV を作らせる(Issue #837)。

use super::types::{OsError, OsVoice};
use super::wav_engine::WavBackend;
use async_trait::async_trait;
use tauri_plugin_os_tts::{Error as PluginError, OsTtsExt};

/// プラグインの失敗の文面は、Kotlin が決めた固定の英語(本文やパスを含まない)。
fn os_error(e: PluginError) -> OsError {
    match e {
        PluginError::Unavailable(detail) => OsError::Unavailable(detail),
        PluginError::Failed(detail) => OsError::Failed(detail),
    }
}

/// プラグインの呼び出しはブロックするので、別のスレッドで行う。時間の上限は Kotlin 側にある。
async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, OsError> + Send + 'static,
) -> Result<T, OsError> {
    tokio::task::spawn_blocking(call)
        .await
        .map_err(|_| OsError::Failed("synthesis thread failed".into()))?
}

pub struct AndroidBackend {
    app: tauri::AppHandle,
}

impl AndroidBackend {
    pub fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }
}

#[async_trait]
impl WavBackend for AndroidBackend {
    async fn list(&self) -> Result<Vec<OsVoice>, OsError> {
        let app = self.app.clone();
        blocking(move || {
            let voices = app.os_tts().voices().map_err(os_error)?;
            Ok(voices
                .into_iter()
                .map(|v| OsVoice {
                    name: v.name,
                    language: v.language,
                    is_default: v.is_default,
                    needs_network: v.needs_network,
                })
                .collect())
        })
        .await
    }

    async fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<u8>, OsError> {
        let app = self.app.clone();
        let (text, voice) = (text.to_string(), voice.to_string());
        // 停止でこの future が捨てられてもクロージャは最後まで走るので、ファイルは中で読んで消す。
        blocking(move || {
            let path = app
                .os_tts()
                .synthesize(&text, &voice, speed)
                .map_err(os_error)?;
            let wav = std::fs::read(&path);
            let _ = std::fs::remove_file(&path);
            wav.map_err(|e| OsError::Failed(format!("synthesis output: {}", e.kind())))
        })
        .await
    }
}
