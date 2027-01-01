//! Windows の読み上げ。WinRT の `SpeechSynthesizer` で WAV を作る(Issue #837)。
//! どちらの関数もブロッキングなので、`spawn_blocking` から呼ぶ。
//! `super::types` と `windows` クレートだけに依存する(Windows 向けに単独で型検査できるように)。

use super::types::{OsError, OsVoice};
use windows::core::HSTRING;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;

/// `detail` は HRESULT だけにする(OS の文面は言語が変わり、本文を含むこともある)。
fn failed(e: windows::core::Error) -> OsError {
    OsError::Failed(format!("hresult 0x{:08X}", e.code().0 as u32))
}

pub fn list_voices() -> Result<Vec<OsVoice>, OsError> {
    (|| {
        // 声が 1 つも無い端末では既定の声も無い。一覧は空にして、呼び出し側で「使えない」にする。
        let default = SpeechSynthesizer::DefaultVoice().and_then(|v| v.Id()).ok();
        let mut voices = Vec::new();
        for voice in SpeechSynthesizer::AllVoices()? {
            voices.push(OsVoice {
                name: voice.DisplayName()?.to_string(),
                language: voice.Language()?.to_string(),
                is_default: Some(voice.Id()?) == default,
                needs_network: false,
            });
        }
        Ok(voices)
    })()
    .map_err(failed)
}

pub fn synthesize(text: &str, voice: &str, speed: f32) -> Result<Vec<u8>, OsError> {
    let synthesizer = SpeechSynthesizer::new().map_err(failed)?;
    let mut found = None;
    for candidate in SpeechSynthesizer::AllVoices().map_err(failed)? {
        if candidate.DisplayName().map_err(failed)?.to_string() == voice {
            found = Some(candidate);
            break;
        }
    }
    let found = found.ok_or_else(|| OsError::Failed("voice not found".into()))?;
    (|| {
        synthesizer.SetVoice(&found)?;
        synthesizer.Options()?.SetSpeakingRate(f64::from(speed))?;
        // 平文として合成する(本文の記号を SSML と解釈させない)。
        let stream = synthesizer
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
            .get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let loaded = reader.LoadAsync(size)?.get()?;
        let mut wav = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut wav)?;
        Ok(wav)
    })()
    .map_err(failed)
}
