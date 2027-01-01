//! WAV を返す OS の音声合成(Windows・macOS・Android)を `SpeechEngine` にする。

use super::types::{OsError, OsVoice};
use super::voice::{default_voice, requested, selectable, to_voice, VoiceCache, RELIST_AFTER};
use super::wav::scale_volume;
use super::LangFn;
use crate::error::Result;
use crate::tts::engine::{SpeechEngine, SynthParams, Voice};
use async_trait::async_trait;
use std::time::Duration;

/// OS の音声合成のうち、WAV を返すもの。
#[async_trait]
pub trait WavBackend: Send + Sync + 'static {
    async fn list(&self) -> std::result::Result<Vec<OsVoice>, OsError>;
    /// `voice` は `list` にあった名前。`speed` は話速(1.0 が標準)。音量は呼び出し側で掛ける。
    async fn synthesize(
        &self,
        text: &str,
        voice: &str,
        speed: f32,
    ) -> std::result::Result<Vec<u8>, OsError>;
    /// 指定が無いときに、先に選ぶ声の名前。
    fn preferred(&self) -> &'static [&'static str] {
        &[]
    }
}

pub struct WavEngine<B: WavBackend> {
    backend: B,
    lang: LangFn,
    cache: VoiceCache,
    relist_after: Duration,
}

impl<B: WavBackend> WavEngine<B> {
    pub fn new(backend: B, lang: LangFn) -> Self {
        Self {
            backend,
            lang,
            cache: VoiceCache::default(),
            relist_after: RELIST_AFTER,
        }
    }

    async fn list(&self) -> Result<Vec<OsVoice>> {
        let voices = selectable(self.backend.list().await?, (self.lang)());
        self.cache.store(&voices);
        Ok(voices)
    }

    /// `voice_id` の声を選ぶための一覧。
    async fn voices_for(&self, voice_id: &str) -> Result<Vec<OsVoice>> {
        if let Some(voices) = self.cache.usable(voice_id, self.relist_after) {
            return Ok(voices);
        }
        // 取り直せなければ、直近の一覧で読む。
        match self.list().await {
            Ok(voices) => Ok(voices),
            Err(e) => self.cache.last().ok_or(e),
        }
    }

    #[cfg(test)]
    fn with_relist_after(mut self, interval: Duration) -> Self {
        self.relist_after = interval;
        self
    }

    /// 次の利用で、一覧を取り直す。
    fn forget(&self) {
        self.cache.clear();
    }
}

#[async_trait]
impl<B: WavBackend> SpeechEngine for WavEngine<B> {
    async fn voices(&self) -> Result<Vec<Voice>> {
        Ok(self.list().await?.iter().map(to_voice).collect())
    }

    async fn synthesize(&self, text: &str, voice_id: &str, p: &SynthParams) -> Result<Vec<u8>> {
        let voices = self.voices_for(voice_id).await?;
        let lang = (self.lang)();
        let Some(voice) = requested(voice_id, &voices)
            .or_else(|| default_voice(&voices, lang, self.backend.preferred()))
        else {
            self.forget();
            return Err(OsError::Unavailable("no voice for the display language".into()).into());
        };
        match self
            .backend
            .synthesize(text, &voice.name, p.speed_scale)
            .await
        {
            Ok(wav) => Ok(scale_volume(wav, p.volume)),
            Err(e) => {
                self.forget();
                Err(e.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::UiMessage;
    use crate::error::Error;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Fake {
        voices: Mutex<Vec<OsVoice>>,
        lists: std::sync::atomic::AtomicUsize,
        calls: Mutex<Vec<(String, String, f32)>>,
        fail: Mutex<bool>,
    }

    #[async_trait]
    impl WavBackend for Arc<Fake> {
        async fn list(&self) -> std::result::Result<Vec<OsVoice>, OsError> {
            self.lists.fetch_add(1, Ordering::SeqCst);
            Ok(self.voices.lock().unwrap().clone())
        }
        async fn synthesize(
            &self,
            text: &str,
            voice: &str,
            speed: f32,
        ) -> std::result::Result<Vec<u8>, OsError> {
            self.calls
                .lock()
                .unwrap()
                .push((text.into(), voice.into(), speed));
            if *self.fail.lock().unwrap() {
                return Err(OsError::Failed("boom".into()));
            }
            Ok(wav(&[100, -100]))
        }
    }

    fn wav(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&16_000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&data);
        v
    }

    fn voice(name: &str, language: &str) -> OsVoice {
        OsVoice {
            name: name.into(),
            language: language.into(),
            is_default: false,
            needs_network: false,
        }
    }

    fn engine(voices: Vec<OsVoice>) -> (Arc<Fake>, WavEngine<Arc<Fake>>) {
        let fake = Arc::new(Fake::default());
        *fake.voices.lock().unwrap() = voices;
        (fake.clone(), WavEngine::new(fake, Arc::new(|| "ja")))
    }

    const P: SynthParams = SynthParams {
        speed_scale: 1.5,
        volume: 0.5,
    };

    #[tokio::test]
    async fn the_engine_passes_the_resolved_voice_and_speed_and_scales_volume() {
        let (fake, engine) = engine(vec![voice("a", "ja"), voice("b", "ja")]);
        let out = engine.synthesize("こんにちは", "os:b", &P).await.unwrap();
        assert_eq!(out, wav(&[50, -50]));
        engine.synthesize("x", "os:gone", &P).await.unwrap();
        assert_eq!(
            *fake.calls.lock().unwrap(),
            [
                ("こんにちは".to_string(), "b".to_string(), 1.5),
                ("x".to_string(), "a".to_string(), 1.5),
            ]
        );
        assert_eq!(fake.lists.load(Ordering::SeqCst), 1, "一覧はキャッシュする");
    }

    #[tokio::test]
    async fn a_voice_added_while_running_is_picked_up() {
        let (fake, engine) = engine(vec![voice("a", "ja")]);
        let engine = engine.with_relist_after(std::time::Duration::ZERO);
        engine.synthesize("x", "os:b", &P).await.unwrap();
        fake.voices.lock().unwrap().push(voice("b", "ja"));
        engine.synthesize("x", "os:b", &P).await.unwrap();
        let used: Vec<_> = fake
            .calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.1.clone())
            .collect();
        assert_eq!(used, ["a", "b"]);
    }

    #[tokio::test]
    async fn a_voice_that_stays_missing_is_not_relisted_for_every_note() {
        let (fake, engine) = engine(vec![voice("a", "ja")]);
        for _ in 0..3 {
            engine.synthesize("x", "os:gone", &P).await.unwrap();
        }
        assert_eq!(fake.lists.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_engine_lists_selectable_voices_and_refreshes_each_time() {
        let (fake, engine) = engine(vec![voice("a", "ja")]);
        assert_eq!(engine.voices().await.unwrap()[0].id, "os:a");
        fake.voices.lock().unwrap().push(voice("b", "ja"));
        assert_eq!(engine.voices().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn the_engine_is_unavailable_without_a_voice_for_the_language() {
        let (fake, engine) = engine(vec![voice("en", "en-US")]);
        let e = engine.synthesize("x", "", &P).await.unwrap_err();
        assert!(
            matches!(e, Error::Localized(UiMessage::SpeechOsUnavailable { .. })),
            "{e}"
        );
        assert!(fake.calls.lock().unwrap().is_empty());
        // 後から声が入れば、次の読み上げで使う。
        fake.voices.lock().unwrap().push(voice("j", "ja"));
        engine.synthesize("x", "", &P).await.unwrap();
        assert_eq!(fake.calls.lock().unwrap()[0].1, "j");
    }

    #[tokio::test]
    async fn the_engine_relists_after_a_failed_synthesis() {
        let (fake, engine) = engine(vec![voice("a", "ja")]);
        *fake.fail.lock().unwrap() = true;
        let e = engine.synthesize("x", "", &P).await.unwrap_err();
        assert!(
            matches!(e, Error::Localized(UiMessage::SpeechOsFailed { .. })),
            "{e}"
        );
        *fake.fail.lock().unwrap() = false;
        engine.synthesize("x", "", &P).await.unwrap();
        assert_eq!(fake.lists.load(Ordering::SeqCst), 2);
    }
}
