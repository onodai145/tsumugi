use serde::de::DeserializeOwned;
use std::path::PathBuf;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Manager, Runtime,
};

use crate::haptic_cache;
use crate::models::{HapticPattern, PlayHapticAudioRequest, VibrateRequest};

/// 触覚入りの音を書くキャッシュのサブディレクトリ名。Kotlin 側(`HapticsPlugin.kt` の `AUDIO_DIR_NAME`)と一致させること。
const AUDIO_CACHE_DIR: &str = "haptic-audio";

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Haptics<R>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin("com.onodai.tsumugi.haptics", "HapticsPlugin")?;
    let audio_dir = app.path().app_cache_dir()?.join(AUDIO_CACHE_DIR);
    Ok(Haptics { handle, audio_dir })
}

pub struct Haptics<R: Runtime> {
    handle: PluginHandle<R>,
    audio_dir: PathBuf,
}

impl<R: Runtime> Haptics<R> {
    pub fn vibrate(&self, pattern: HapticPattern) -> crate::Result<()> {
        self.handle
            .run_mobile_plugin("vibrate", VibrateRequest { pattern })
            .map_err(Into::into)
    }

    /// 触覚入りの音声(ogg)を、触覚つきで再生する(Issue #592)。
    /// `haptics_enabled` が false のときは触覚をミュートして音だけ鳴らす。
    ///
    /// 音声は、キャッシュのファイルに書いて(`haptic_cache::store`。同じ内容は再利用する)、パスだけを Kotlin に渡す
    /// (Issue #652: バイト列を base64 の JSON で渡すと、メインスレッドで取り込みとデコードが走って UI が止まる)。
    /// ファイルの書き込みと SHA-256 は呼び出したスレッドで行うので、async のワーカーでなく `spawn_blocking` から呼ぶこと。
    ///
    /// Kotlin 側が再生を始めたら `Ok`、失敗(書き込み・準備エラーや、Kotlin 側の 5 秒の準備タイムアウト)なら `Err`。
    /// 呼び出しは同期でブロックする。Rust 側にタイムアウトはなく、Kotlin が必ず結果を返すことに依存する
    /// (`HapticAudioPlayer` が、どの経路でも 1 回だけ返す)。
    pub fn play_haptic_audio(&self, data: &[u8], haptics_enabled: bool) -> crate::Result<()> {
        let file = haptic_cache::store(&self.audio_dir, data)?;
        let path = file.to_str().ok_or(crate::Error::NonUtf8Path)?.to_owned();
        self.handle
            .run_mobile_plugin(
                "playHapticAudio",
                PlayHapticAudioRequest {
                    path,
                    haptics_enabled,
                },
            )
            .map_err(Into::into)
    }
}
