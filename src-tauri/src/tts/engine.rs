//! 音声合成エンジンの境界(Issue #625)。実体は `external.rs`(外部の VOICEVOX 互換エンジン)で、
//! 段階2で内蔵 CORE を同じ trait で足す。テストでは偽の実装に差し替える。

use crate::error::Result;
use async_trait::async_trait;
use serde::Serialize;
use specta::Type;
use std::time::Duration;

/// 選べる声。`id` はエンジン固有の不透明な文字列(VOICEVOX ではスタイルの数値 ID)。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub id: String,
    /// 表示名(例 `ずんだもん（ノーマル）`)。
    pub label: String,
}

/// 合成のパラメーター。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynthParams {
    pub speed_scale: f32,
    pub volume: f32,
}

/// 音声の断片の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioData {
    /// WAV のファイル全体(外部エンジン)。再生の前にデコードする。
    Wav(Vec<u8>),
    /// 16bit PCM(内蔵エンジン)。ステレオは左右交互。
    Pcm {
        sample_rate: u32,
        channels: u16,
        samples: Vec<i16>,
    },
}

/// エンジンが順に送る断片。
#[derive(Debug, Clone)]
pub struct SpeechChunk {
    pub audio: AudioData,
    /// この断片の音声の長さ。読めなければ `None`。
    pub duration: Option<Duration>,
    /// 発話全体の長さ。分からなければ `None`。
    pub total: Option<Duration>,
    /// この断片の生成にかかった時間。分からなければ `None`(生成の完了まで再生を始めない)。
    pub render_time: Option<Duration>,
}

/// 断片の送り先。上限なし(送信で待たない)。受け手がいなくなると送信が失敗するので、そこで生成をやめる。
pub type ChunkSink = tokio::sync::mpsc::UnboundedSender<SpeechChunk>;

/// 自分で鳴らすエンジン(Issue #837。Linux の speech-dispatcher は、音声をクライアントに返さない)。
/// ワーカーは、この経路のエンジンでは先読みも読み上げレーンも使わず、1 件を話し終えるまで待つ。
#[async_trait]
pub trait DirectSpeech: Send + Sync {
    /// `text` を自分で鳴らし、話し終えるまで待つ。`stop` が完了したら(送り手の drop を含む)、自分の読み上げを
    /// 取り消して戻る。他のクライアントに取り消された場合は `Ok`。
    async fn speak(
        &self,
        text: &str,
        voice_id: &str,
        p: &SynthParams,
        started: tokio::sync::oneshot::Sender<()>,
        stop: tokio::sync::oneshot::Receiver<()>,
    ) -> Result<()>;
}

#[async_trait]
pub trait SpeechEngine: Send + Sync + 'static {
    /// 選べる声の一覧(設定画面用)。
    async fn voices(&self) -> Result<Vec<Voice>>;
    /// 自分で鳴らすエンジンなら、その経路。`Some` のとき、`synthesize` / `synthesize_stream` は使わない。
    fn direct(&self) -> Option<&dyn DirectSpeech> {
        None
    }
    /// `text` を `voice_id` の声で合成し、WAV のバイト列を返す。
    async fn synthesize(&self, text: &str, voice_id: &str, p: &SynthParams) -> Result<Vec<u8>>;
    /// 断片に分けて合成し、`sink` に順に送る。既定は、`synthesize` の WAV を断片 1 個として送る。
    async fn synthesize_stream(
        &self,
        text: &str,
        voice_id: &str,
        p: &SynthParams,
        sink: ChunkSink,
    ) -> Result<()> {
        let wav = self.synthesize(text, voice_id, p).await?;
        let duration = wav_duration(&wav);
        // 受け手がいないのは打ち切りで、エンジンの失敗ではない。
        let _ = sink.send(SpeechChunk {
            audio: AudioData::Wav(wav),
            duration,
            total: duration,
            render_time: None,
        });
        Ok(())
    }
}

/// WAV(PCM)の再生時間をヘッダから読む。読めなければ `None`。`data` チャンクのサイズが実際のバイト数より
/// 大きい(ストリーミングの WAV は 0xFFFFFFFF を入れることがある)ときは、残りのバイト数で数える。
pub(crate) fn wav_duration(wav: &[u8]) -> Option<Duration> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?))
    };
    let mut byte_rate: Option<u32> = None;
    let mut pos = 12usize;
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32_at(pos + 4)? as usize;
        let body = pos + 8;
        if id == b"fmt " {
            if size < 16 || body + 16 > wav.len() {
                return None;
            }
            byte_rate = Some(u32_at(body + 8)?);
        } else if id == b"data" {
            let rate = byte_rate.filter(|r| *r > 0)?;
            let len = size.min(wav.len() - body);
            return Some(Duration::from_secs_f64(len as f64 / rate as f64));
        }
        pos = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 秒ぶん(8kHz・モノラル・16bit)の WAV。
    fn one_second_wav() -> Vec<u8> {
        let data = vec![0u8; 16_000];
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

    struct WholeWav(std::result::Result<Vec<u8>, ()>);

    #[async_trait]
    impl SpeechEngine for WholeWav {
        async fn voices(&self) -> Result<Vec<Voice>> {
            Ok(vec![])
        }
        async fn synthesize(&self, _t: &str, _v: &str, _p: &SynthParams) -> Result<Vec<u8>> {
            self.0.clone().map_err(|_| {
                crate::tts::invalid(crate::domain::UiMessage::SpeechUnreachable {
                    detail: String::new(),
                })
            })
        }
    }

    const P: SynthParams = SynthParams {
        speed_scale: 1.0,
        volume: 1.0,
    };

    #[tokio::test]
    async fn the_default_stream_sends_the_whole_wav_as_one_chunk_with_its_length() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        WholeWav(Ok(one_second_wav()))
            .synthesize_stream("a", "1", &P, tx)
            .await
            .unwrap();
        let c = rx.recv().await.unwrap();
        assert_eq!(c.audio, AudioData::Wav(one_second_wav()));
        assert_eq!(c.duration, Some(Duration::from_secs(1)));
        assert_eq!(c.total, Some(Duration::from_secs(1)));
        assert_eq!(c.render_time, None);
        assert!(rx.recv().await.is_none(), "断片は 1 個で、送り先は閉じる");
    }

    #[tokio::test]
    async fn the_default_stream_sends_nothing_when_synthesis_fails() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let r = WholeWav(Err(())).synthesize_stream("a", "1", &P, tx).await;
        assert!(r.is_err());
        assert!(rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn the_default_stream_is_not_an_error_when_nobody_listens() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        drop(rx);
        assert!(WholeWav(Ok(one_second_wav()))
            .synthesize_stream("a", "1", &P, tx)
            .await
            .is_ok());
    }
}
