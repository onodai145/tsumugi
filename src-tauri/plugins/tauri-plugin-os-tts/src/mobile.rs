use crate::error::{rejected, Error, Result};
use crate::models::{SynthesizeRequest, SynthesizeResponse, Voice, VoicesResponse};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::PathBuf;
use tauri::{
    plugin::{mobile::PluginInvokeError, Builder, PluginHandle, TauriPlugin},
    Manager, Runtime,
};

/// プラグインを初期化する。
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::<R>::new("os-tts")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.onodai.tsumugi.ostts", "OsTtsPlugin")?;
            app.manage(OsTts(handle));
            Ok(())
        })
        .build()
}

/// [`tauri::AppHandle`] などから音声合成へアクセスする拡張。
pub trait OsTtsExt<R: Runtime> {
    fn os_tts(&self) -> &OsTts<R>;
}

impl<R: Runtime, T: Manager<R>> OsTtsExt<R> for T {
    fn os_tts(&self) -> &OsTts<R> {
        self.state::<OsTts<R>>().inner()
    }
}

/// どちらの呼び出しも、Kotlin が結果を返すまでブロックする(Kotlin は 30 秒で打ち切る)。
/// メインスレッドから呼ばないこと。
pub struct OsTts<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> OsTts<R> {
    fn call<T: DeserializeOwned>(&self, command: &str, payload: impl Serialize) -> Result<T> {
        self.0
            .run_mobile_plugin(command, payload)
            .map_err(|e| match e {
                PluginInvokeError::InvokeRejected(r) => rejected(r.code.as_deref(), r.message),
                // それ以外の文面は、何が入るか分からないので出さない。
                _ => Error::Failed("plugin call failed".into()),
            })
    }

    pub fn voices(&self) -> Result<Vec<Voice>> {
        Ok(self.call::<VoicesResponse>("voices", ())?.voices)
    }

    /// `voice` の声で `text` を合成し、WAV のパスを返す。呼び出し側が読んで消す。
    pub fn synthesize(&self, text: &str, voice: &str, rate: f32) -> Result<PathBuf> {
        let request = SynthesizeRequest { text, voice, rate };
        Ok(self.call::<SynthesizeResponse>("synthesize", request)?.path)
    }
}
