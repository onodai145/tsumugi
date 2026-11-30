# 読み上げの逐次生成と先読み Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 内蔵 VOICEVOX CORE の逐次生成と、次のノートの先読み合成を足し、読み上げが早く鳴り始めるようにする。

**Architecture:** エンジンは音声を「断片の流れ」として `sink` に送る(内蔵は約 1 秒ごと、外部は WAV 1 個)。ワーカーは断片を再生側のチャネルに流し、足りる量が溜まったら再生を始める。再生は発話ごとに 1 本の自前の `Source`。先読みはキューの先頭をのぞき見て、生成を早めに始めるだけ。

**Tech Stack:** Rust、tokio(mpsc / spawn / select)、rodio 0.22、libloading(VOICEVOX CORE 0.17.1 の C API)。

**Spec:** `docs/superpowers/specs/2026-11-30-issue-703-streaming-speech-design.md`

## Global Constraints

- ブランチは `feat/issue-703-streaming-speech`。`main` では作業しない。
- 変えないもの: キューの積み方と上限、フロントエンド、コマンド、設定、TS バインディング、`tts/external.rs`、連続 3 回の失敗で `Error` にする規則。依存クレートは追加しない。
- `unsafe` は `src-tauri/src/tts/voicevox/ffi.rs` に閉じ込める。
- 1 断片 = 94 フレーム。フレームレートは 93.75/秒。安全係数 1.2。再生の余白 5 秒、長さが不明なときの上限 60 秒。
- 利用者向けの文面とログに、本文・パス・URL を出さない。
- コミットメッセージは件名 1 行(`type(scope): 件名`)と、末尾の `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` だけ。`--no-verify` は使わない。コミットが失敗したら止めて報告する。
- ビルドの前に `free -h` で空きとスワップを見る。`cargo` は `CARGO_BUILD_JOBS=4` を付け、`systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G` の下で実行する。`CARGO_TARGET_DIR` を `/tmp` にしない。
- 整形は `cd src-tauri && cargo +stable fmt --all`。

以下の `cargo test` は、すべて `src-tauri/` で次の形で実行する(`<filter>` は各ステップに書く)。

```sh
CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib <filter>
```

## Review Focus

テストで固定する、壊れやすい状況(かっこ内は担当タスク)。

- 溜めている最中(再生開始の前)の停止: 何も鳴らさず、生成を打ち切る(Task 5)。
- 断片が 1 個も出ないまま成功した生成: 固まらず、次の項目へ進む(Task 5)。
- 生成タスクの途中の panic: 失敗として数え、ワーカーは動き続ける(Task 5)。
- 同じノート ID で、声やパラメーターが違う項目: 先読みを使わない(Task 6)。
- 無音を挟んだステレオの音源: チャンネルがずれない(Task 3)。

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/src/tts/engine.rs` | `AudioData` / `SpeechChunk` / `ChunkSink`、`synthesize_stream` の既定実装、`wav_duration`(manager から移す) |
| `src-tauri/src/tts/voicevox/ffi.rs` | `CoreBackend::render_stream`、`RenderedChunk`、`FRAME_RATE` |
| `src-tauri/src/tts/voicevox/engine.rs` | `CoreEngine::synthesize_stream` |
| `src-tauri/src/speech_source.rs`(新規) | 断片を受け取りながら鳴る `Source` |
| `src-tauri/src/speech_lane.rs` | `start` を任意の `Source` に広げる |
| `src-tauri/src/sound.rs` | `speak` が断片の受け口を受け取る |
| `src-tauri/src/tts/queue.rs` | `peek`、`SpeechItem: PartialEq` |
| `src-tauri/src/tts/manager.rs` | 再生開始の判定、断片の中継、停止・失敗・タイムアウト、先読み |

---

### Task 1: 断片の型と、`synthesize_stream` の既定実装

**Files:**
- Modify: `src-tauri/src/tts/engine.rs`
- Modify: `src-tauri/src/tts/manager.rs:24-52`(`wav_duration` を削除して import する)

**Interfaces:**
- Produces:
  - `pub enum AudioData { Wav(Vec<u8>), Pcm { sample_rate: u32, channels: u16, samples: Vec<i16> } }`(`Debug, Clone, PartialEq, Eq`)
  - `pub struct SpeechChunk { pub audio: AudioData, pub duration: Option<Duration>, pub total: Option<Duration>, pub render_time: Option<Duration> }`
  - `pub type ChunkSink = tokio::sync::mpsc::UnboundedSender<SpeechChunk>;`
  - `SpeechEngine::synthesize_stream(&self, text: &str, voice_id: &str, p: &SynthParams, sink: ChunkSink) -> Result<()>`
  - `pub(crate) fn wav_duration(wav: &[u8]) -> Option<Duration>`(`tts::engine`)

- [ ] **Step 1: 失敗するテストを書く**(`engine.rs` の末尾)

```rust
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
            self.0
                .clone()
                .map_err(|_| crate::tts::invalid(crate::tts::ERR_UNREACHABLE))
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
```

- [ ] **Step 2: 失敗を確認** — filter `tts::engine`。Expected: コンパイルエラー(`AudioData` などが無い)。

- [ ] **Step 3: 実装する**

`engine.rs` の `use` に `use std::time::Duration;` を足し、`SynthParams` の下に次を足す。

```rust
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
```

trait の `synthesize` の下に足す。

```rust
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
```

`manager.rs` の `wav_duration` 関数(24〜52 行、doc コメントを含む)を、そのまま `engine.rs` の末尾(テストの前)へ移し、`std::time::Duration` を `Duration` にする。`manager.rs` は `use super::engine::{wav_duration, SpeechEngine};` にする(manager の `wav_duration_*` テストはそのまま通る)。

- [ ] **Step 4: 通ることを確認** — filter `tts::`。Expected: PASS。
- [ ] **Step 5: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/tts/engine.rs src-tauri/src/tts/manager.rs
git commit -m "feat(tts): 音声を断片で受け渡す型を追加する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: 内蔵エンジンの逐次生成

**Files:**
- Modify: `src-tauri/src/tts/voicevox/ffi.rs`
- Modify: `src-tauri/src/tts/voicevox/engine.rs`

**Interfaces:**
- Consumes: Task 1 の `AudioData` / `SpeechChunk` / `ChunkSink` / `synthesize_stream`。
- Produces:
  - `pub const FRAME_RATE: f64 = 93.75;`(`ffi.rs`)
  - `pub struct RenderedChunk { pub pcm: Vec<i16>, pub frames: usize, pub total_frames: usize, pub render_time: Duration }`
  - `CoreBackend::render_stream(&self, query_json: &str, style_id: u32, chunk_frames: usize, on_chunk: &mut dyn FnMut(RenderedChunk) -> bool) -> Result<(), CoreError>`
  - `pub const CHUNK_FRAMES: usize = 94;`(`voicevox/engine.rs`)

- [ ] **Step 1: 失敗するテストを書く**(`voicevox/engine.rs` の tests)

`Fake` を次のように変える。

```rust
    #[derive(Default)]
    struct Fake {
        loaded: Mutex<Vec<PathBuf>>,
        queries: Mutex<Vec<String>>,
        fail_synthesis: AtomicBool,
        panic_in_synthesis: AtomicBool,
        /// `render_stream` が `on_chunk` を呼んだ回数。
        rendered: AtomicUsize,
        /// 各断片を送る直前に呼ぶ。
        during_render: Mutex<Option<Box<dyn Fn() + Send>>>,
        /// `audio_query` の出力の周波数とステレオ(0 は既定の 24000)。
        rate: AtomicUsize,
        stereo: AtomicBool,
    }
```

`Fake::audio_query` を差し替え、`render_stream` を足す。

```rust
        fn audio_query(&self, text: &str, style_id: u32) -> std::result::Result<String, CoreError> {
            let rate = match self.rate.load(Ordering::SeqCst) {
                0 => 24_000,
                r => r,
            };
            let stereo = self.stereo.load(Ordering::SeqCst);
            Ok(format!(
                r#"{{"speedScale":1.0,"volumeScale":1.0,"outputSamplingRate":{rate},"outputStereo":{stereo},"text":"{text}","style":{style_id}}}"#
            ))
        }
        /// 3 断片(94・94・12 フレーム = 全体 200 フレーム)。
        fn render_stream(
            &self,
            query_json: &str,
            _style_id: u32,
            chunk_frames: usize,
            on_chunk: &mut dyn FnMut(RenderedChunk) -> bool,
        ) -> std::result::Result<(), CoreError> {
            if self.panic_in_synthesis.load(Ordering::SeqCst) {
                panic!("boom");
            }
            if self.fail_synthesis.load(Ordering::SeqCst) {
                return Err(CoreError::Synthesis("fake".into()));
            }
            self.queries.lock().unwrap().push(query_json.to_string());
            let total = 200usize;
            let mut start = 0;
            let mut index = 0i16;
            while start < total {
                let frames = chunk_frames.min(total - start);
                if let Some(f) = self.during_render.lock().unwrap().as_ref() {
                    f();
                }
                self.rendered.fetch_add(1, Ordering::SeqCst);
                index += 1;
                if !on_chunk(RenderedChunk {
                    pcm: vec![index; 4],
                    frames,
                    total_frames: total,
                    render_time: Duration::from_millis(10),
                }) {
                    break;
                }
                start += frames;
            }
            Ok(())
        }
```

テストを足す(`AudioData` / `SpeechChunk` / `RenderedChunk` / `FRAME_RATE` は、Step 4 で本体が import するので `use super::*` で入る)。

```rust
    async fn collect(
        engine: &CoreEngine,
        voice: &str,
    ) -> (Result<()>, Vec<SpeechChunk>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let r = engine
            .synthesize_stream("こんにちは", voice, &params(), tx)
            .await;
        let mut out = vec![];
        while let Some(c) = rx.recv().await {
            out.push(c);
        }
        (r, out)
    }

    fn seconds(frames: usize) -> Duration {
        Duration::from_secs_f64(frames as f64 / FRAME_RATE)
    }

    #[tokio::test]
    async fn it_streams_pcm_chunks_in_order_with_their_lengths() {
        let s = setup(true);
        let (r, chunks) = collect(&s.engine, "3").await;
        r.unwrap();
        assert_eq!(chunks.len(), 3);
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(
                c.audio,
                AudioData::Pcm {
                    sample_rate: 24_000,
                    channels: 1,
                    samples: vec![i as i16 + 1; 4]
                }
            );
            assert_eq!(c.total, Some(seconds(200)));
            assert_eq!(c.render_time, Some(Duration::from_millis(10)));
        }
        assert_eq!(chunks[0].duration, Some(seconds(94)));
        assert_eq!(chunks[2].duration, Some(seconds(12)));
        let q: serde_json::Value =
            serde_json::from_str(&s.fake.queries.lock().unwrap()[0]).unwrap();
        assert_eq!(q["speedScale"].as_f64().unwrap(), 1.5);
        assert!((q["volumeScale"].as_f64().unwrap() - 0.8).abs() < 1e-6);
    }

    #[tokio::test]
    async fn the_pcm_format_follows_the_audio_query() {
        let s = setup(true);
        s.fake.rate.store(48_000, Ordering::SeqCst);
        s.fake.stereo.store(true, Ordering::SeqCst);
        let (r, chunks) = collect(&s.engine, "3").await;
        r.unwrap();
        assert!(matches!(
            chunks[0].audio,
            AudioData::Pcm {
                sample_rate: 48_000,
                channels: 2,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn rendering_stops_when_nobody_listens() {
        let s = setup(true);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let rx = Mutex::new(Some(rx));
        // 最初の断片を作っている間に、受け手がいなくなる。
        *s.fake.during_render.lock().unwrap() = Some(Box::new(move || {
            rx.lock().unwrap().take();
        }));
        s.engine
            .synthesize_stream("a", "3", &params(), tx)
            .await
            .unwrap();
        assert_eq!(s.fake.rendered.load(Ordering::SeqCst), 1, "残りは作らない");
    }

    #[tokio::test]
    async fn the_backend_stays_loaded_for_the_whole_stream() {
        let s = setup(true);
        let engine = s.engine.clone();
        let unloaded = Arc::new(AtomicUsize::new(0));
        let u = unloaded.clone();
        *s.fake.during_render.lock().unwrap() = Some(Box::new(move || {
            if engine.unload_if_idle(Instant::now() + IDLE_UNLOAD * 2, IDLE_UNLOAD) {
                u.fetch_add(1, Ordering::SeqCst);
            }
        }));
        let (r, chunks) = collect(&s.engine, "3").await;
        r.unwrap();
        assert_eq!(chunks.len(), 3);
        assert_eq!(unloaded.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_streaming_failure_and_a_panic_become_errors() {
        let s = setup(true);
        s.fake.fail_synthesis.store(true, Ordering::SeqCst);
        let (r, chunks) = collect(&s.engine, "3").await;
        assert!(matches!(r, Err(Error::Invalid(m)) if m == crate::tts::ERR_BAD_RESPONSE));
        assert!(chunks.is_empty());
        s.fake.fail_synthesis.store(false, Ordering::SeqCst);
        s.fake.panic_in_synthesis.store(true, Ordering::SeqCst);
        let (r, _) = collect(&s.engine, "3").await;
        assert!(matches!(r, Err(Error::Invalid(m)) if m == crate::tts::ERR_ENGINE_LOAD));
        let (r, _) = collect(&s.engine, "abc").await;
        assert!(matches!(r, Err(Error::Invalid(m)) if m == crate::tts::ERR_NO_VOICE));
    }
```

- [ ] **Step 2: 失敗を確認** — filter `tts::voicevox`。Expected: コンパイルエラー(`RenderedChunk` が無い)。

- [ ] **Step 3: `ffi.rs` を実装する**

`use std::path::Path;` の下に `use std::time::Duration;` を足し、`CoreError` の下に足す。

```rust
/// CORE のフレームレート(`VOICEVOX_FRAME_RATE`)。秒数 = フレーム数 ÷ これ。
pub const FRAME_RATE: f64 = 93.75;

/// `render_stream` が 1 回ごとに渡すもの。
#[derive(Debug, Clone)]
pub struct RenderedChunk {
    /// 16bit PCM。周波数とチャンネル数は AudioQuery の指定どおり。
    pub pcm: Vec<i16>,
    /// この断片のフレーム数。
    pub frames: usize,
    /// 発話全体のフレーム数。
    pub total_frames: usize,
    /// `render` にかかった時間。
    pub render_time: Duration,
}
```

`CoreBackend` に足す。

```rust
    /// AudioQuery から中間表現を作り、`chunk_frames` ずつ PCM にして `on_chunk` に渡す。
    /// `on_chunk` が `false` を返したら、残りは作らない(`Ok`)。
    fn render_stream(
        &self,
        query_json: &str,
        style_id: u32,
        chunk_frames: usize,
        on_chunk: &mut dyn FnMut(RenderedChunk) -> bool,
    ) -> Result<(), CoreError>;
```

`mod native` の中を次のとおり変える。`use super::{CoreBackend, CoreError, RenderedChunk};` にし、構造体を足す(公式ヘッダの `VoicevoxAudioFeatureSlice` と同じ順)。

```rust
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AudioFeatureSlice {
        audio_feature: *const c_void,
        start_offset: usize,
        end: usize,
        end_is_inclusive: bool,
        clamp: bool,
        allow_start_exceeds_end: bool,
    }
```

`Api` にフィールドを足す。

```rust
        synthesizer_create_audio_feature: unsafe extern "C" fn(
            *const c_void,
            *const c_char,
            u32,
            SynthesisOptions,
            *mut *mut c_void,
        ) -> Code,
        audio_feature_len: unsafe extern "C" fn(*const c_void) -> usize,
        audio_feature_slice: unsafe extern "C" fn(
            *const c_void,
            usize,
            usize,
            bool,
            bool,
            bool,
            *mut AudioFeatureSlice,
        ) -> Code,
        synthesizer_render: unsafe extern "C" fn(
            *const c_void,
            AudioFeatureSlice,
            *mut usize,
            *mut *mut u8,
        ) -> Code,
        audio_feature_delete: unsafe extern "C" fn(*mut c_void),
```

`api()` の `Api { … }` に足す。

```rust
            synthesizer_create_audio_feature: sym!("voicevox_synthesizer_create_audio_feature"),
            audio_feature_len: sym!("voicevox_audio_feature_len"),
            audio_feature_slice: sym!("voicevox_audio_feature_slice"),
            synthesizer_render: sym!("voicevox_synthesizer_render"),
            audio_feature_delete: sym!("voicevox_audio_feature_delete"),
```

`NativeCore` の定義の前に、解放のガードを足す。

```rust
    /// 中間表現。途中で抜けても(エラー・打ち切り・panic)、必ず解放する。
    struct Feature {
        api: &'static Api,
        ptr: *mut c_void,
    }

    impl Drop for Feature {
        fn drop(&mut self) {
            // SAFETY: `ptr` は `create_audio_feature` が返した有効なポインタで、ここで 1 度だけ解放する。
            unsafe { (self.api.audio_feature_delete)(self.ptr) };
        }
    }
```

`impl CoreBackend for NativeCore` の `synthesis` の下に足す。

```rust
        fn render_stream(
            &self,
            query_json: &str,
            style_id: u32,
            chunk_frames: usize,
            on_chunk: &mut dyn FnMut(RenderedChunk) -> bool,
        ) -> Result<(), CoreError> {
            // 発話の生成が終わるまで持ち続ける(途中で VVM が外されないようにする)。
            let _serial = self.lock_state();
            let q = CString::new(query_json)
                .map_err(|_| CoreError::Synthesis("query contains NUL".into()))?;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            // SAFETY: `q` は呼び出しの間生きている。`ptr` は出力先。
            let code = unsafe {
                (self.api.synthesizer_create_audio_feature)(
                    self.synthesizer,
                    q.as_ptr(),
                    style_id,
                    (self.api.make_default_synthesis_options)(),
                    &mut ptr,
                )
            };
            check(self.api, code, "audio feature", CoreError::Synthesis)?;
            let feature = Feature { api: self.api, ptr };
            // SAFETY: `feature.ptr` は有効。
            let total = unsafe { (self.api.audio_feature_len)(feature.ptr) };
            let step = chunk_frames.max(1);
            let mut start = 0;
            while start < total {
                let end = start.saturating_add(step).min(total);
                let mut slice = AudioFeatureSlice {
                    audio_feature: std::ptr::null(),
                    start_offset: 0,
                    end: 0,
                    end_is_inclusive: false,
                    clamp: false,
                    allow_start_exceeds_end: false,
                };
                // SAFETY: `feature.ptr` は有効で、`slice` は出力先。
                let code = unsafe {
                    (self.api.audio_feature_slice)(
                        feature.ptr,
                        start,
                        end,
                        false,
                        false,
                        false,
                        &mut slice,
                    )
                };
                check(self.api, code, "audio slice", CoreError::Synthesis)?;
                let began = std::time::Instant::now();
                let mut len: usize = 0;
                let mut out: *mut u8 = std::ptr::null_mut();
                // SAFETY: `slice` は、生きている `feature` を指す。
                let code = unsafe {
                    (self.api.synthesizer_render)(self.synthesizer, slice, &mut len, &mut out)
                };
                check(self.api, code, "render", CoreError::Synthesis)?;
                let render_time = began.elapsed();
                let pcm = if len == 0 {
                    // 長さ 0 のときの出力は CORE の静的な領域なので、解放しない。
                    Vec::new()
                } else {
                    // SAFETY: 成功時の `out` は、CORE が確保した `len` バイト。コピーしてから解放する。
                    let bytes = unsafe { std::slice::from_raw_parts(out, len) };
                    let pcm = bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| i16::from_le_bytes(*c))
                        .collect();
                    unsafe { (self.api.bytes_free)(out) };
                    pcm
                };
                if !on_chunk(RenderedChunk {
                    pcm,
                    frames: end - start,
                    total_frames: total,
                    render_time,
                }) {
                    break;
                }
                start = end;
            }
            Ok(())
        }
```

- [ ] **Step 4: `voicevox/engine.rs` を実装する**

`use` を `use super::ffi::{CoreBackend, CoreError, RenderedChunk, FRAME_RATE};` と `use crate::tts::engine::{AudioData, ChunkSink, SpeechChunk, SpeechEngine, SynthParams, Voice};` にし、定数と関数を足す。

```rust
/// 1 断片のフレーム数(約 1 秒)。
pub const CHUNK_FRAMES: usize = 94;

/// AudioQuery が指定する PCM の周波数とチャンネル数。
fn pcm_format(query_json: &str) -> Result<(u32, u16)> {
    let q: serde_json::Value =
        serde_json::from_str(query_json).map_err(|_| invalid(ERR_BAD_RESPONSE))?;
    let rate = q["outputSamplingRate"]
        .as_u64()
        .and_then(|r| u32::try_from(r).ok())
        .filter(|r| *r > 0)
        .ok_or_else(|| invalid(ERR_BAD_RESPONSE))?;
    let stereo = q["outputStereo"]
        .as_bool()
        .ok_or_else(|| invalid(ERR_BAD_RESPONSE))?;
    Ok((rate, if stereo { 2 } else { 1 }))
}

fn frames_duration(frames: usize) -> Duration {
    Duration::from_secs_f64(frames as f64 / FRAME_RATE)
}
```

今の `synthesize` の前半(声の ID の変換〜`vvm_path`)と、`join` の失敗の扱いを、`impl CoreEngine` の関数にまとめる。

```rust
    /// 声と取得状態を確かめて、スタイル ID と VVM のパスを返す。
    fn prepare(&self, voice_id: &str) -> Result<(u32, std::path::PathBuf)> {
        // 声の ID は、スタイル ID の数値。空・数値でない・カタログにない ID は、ロードより前に弾く。
        let style: u32 = voice_id.trim().parse().map_err(|_| invalid(ERR_NO_VOICE))?;
        let (vvm, _, _) = catalog()
            .voice(style)
            .ok_or_else(|| invalid(ERR_NO_VOICE))?;
        let assets = self
            .inner
            .assets
            .as_ref()
            .ok_or_else(|| invalid(ERR_UNSUPPORTED))?;
        if self.inner.paused.load(Ordering::SeqCst)
            || !self.inner.store.engine_ready(assets)
            || !self.inner.store.vvm_ready(vvm)
        {
            return Err(invalid(ERR_NOT_READY));
        }
        Ok((style, self.inner.store.vvm_path(&vvm.id)))
    }

    /// CPU を使う同期処理を専用のスレッドで動かす。その間は、モデルを解放しない。
    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let inner = self.inner.clone();
        let joined = tokio::task::spawn_blocking(move || {
            let _busy = InFlight::new(&inner);
            f(&inner)
        })
        .await;
        match joined {
            Ok(r) => r,
            // ネイティブ側の panic。アプリを落とさず、失敗として扱う(次の合成で、バックエンドを作り直す)。
            Err(_) => {
                self.unload();
                Err(invalid(ERR_ENGINE_LOAD))
            }
        }
    }
```

`impl SpeechEngine for CoreEngine` の `synthesize` を差し替え、`synthesize_stream` を足す。

```rust
    async fn synthesize(&self, text: &str, voice_id: &str, p: &SynthParams) -> Result<Vec<u8>> {
        let (style, vvm_path) = self.prepare(voice_id)?;
        let (text, p) = (text.to_string(), *p);
        self.blocking(move |inner| {
            let backend = inner.backend()?;
            backend.load_voice_model(&vvm_path).map_err(core_err)?;
            let query = backend.audio_query(&text, style).map_err(core_err)?;
            let query = apply_params(&query, &p)?;
            backend.synthesis(&query, style).map_err(core_err)
        })
        .await
    }

    async fn synthesize_stream(
        &self,
        text: &str,
        voice_id: &str,
        p: &SynthParams,
        sink: ChunkSink,
    ) -> Result<()> {
        let (style, vvm_path) = self.prepare(voice_id)?;
        let (text, p) = (text.to_string(), *p);
        self.blocking(move |inner| {
            // 始まる前に打ち切られていたら、何もロードしない。
            if sink.is_closed() {
                return Ok(());
            }
            let backend = inner.backend()?;
            backend.load_voice_model(&vvm_path).map_err(core_err)?;
            let query = backend.audio_query(&text, style).map_err(core_err)?;
            let query = apply_params(&query, &p)?;
            let (sample_rate, channels) = pcm_format(&query)?;
            backend
                .render_stream(&query, style, CHUNK_FRAMES, &mut |c: RenderedChunk| {
                    sink.send(SpeechChunk {
                        audio: AudioData::Pcm {
                            sample_rate,
                            channels,
                            samples: c.pcm,
                        },
                        duration: Some(frames_duration(c.frames)),
                        total: Some(frames_duration(c.total_frames)),
                        render_time: Some(c.render_time),
                    })
                    .is_ok()
                })
                .map_err(core_err)
        })
        .await
    }
```

- [ ] **Step 5: 実物のテストを足す**(`ffi.rs` の `real_tests`)

```rust
    #[test]
    #[ignore]
    fn the_streamed_pcm_matches_the_whole_synthesis() {
        let p = PathBuf::from(
            std::env::var("TSUMUGI_TEST_PROBE").expect("TSUMUGI_TEST_PROBE を設定してください"),
        );
        let core = NativeCore::load(
            &p.join("core/voicevox_core-linux-x64-0.17.1/lib/libvoicevox_core.so"),
            &p.join(
                "ort/voicevox_onnxruntime-linux-x64-1.17.3/lib/libvoicevox_onnxruntime.so.1.17.3",
            ),
            &p.join("dict/open_jtalk_dic_utf_8-1.11"),
            default_cpu_threads(),
        )
        .expect("load");
        core.load_voice_model(&p.join("0.vvm")).expect("load vvm");
        let base = core
            .audio_query(
                "この音声は、ボイスボックスを使用して、出力されています。",
                3,
            )
            .expect("audio_query");
        for (speed, volume) in [(1.0, 1.0), (1.3, 0.5)] {
            let mut q: serde_json::Value = serde_json::from_str(&base).unwrap();
            q["speedScale"] = serde_json::json!(speed);
            q["volumeScale"] = serde_json::json!(volume);
            let q = q.to_string();
            let whole: Vec<i16> = core.synthesis(&q, 3).expect("synthesis")[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| i16::from_le_bytes(*c))
                .collect();
            let mut streamed = vec![];
            let mut chunks = 0;
            core.render_stream(&q, 3, 94, &mut |c| {
                chunks += 1;
                streamed.extend(c.pcm);
                true
            })
            .expect("render_stream");
            assert!(chunks > 1, "{chunks}");
            assert_eq!(streamed.len(), whole.len());
            let max = streamed
                .iter()
                .zip(&whole)
                .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
                .max()
                .unwrap();
            assert!(max <= 1, "speed {speed} volume {volume}: {max}");
        }
        // 打ち切れる。
        let mut chunks = 0;
        core.render_stream(&base, 3, 94, &mut |_| {
            chunks += 1;
            false
        })
        .expect("cancel");
        assert_eq!(chunks, 1);
    }
```

- [ ] **Step 6: 通ることを確認** — filter `tts::voicevox`。Expected: PASS。続けて実物:

```sh
TSUMUGI_TEST_PROBE=$HOME/.cache/tsumugi-voicevox-probe CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib tts::voicevox::ffi -- --ignored --test-threads=1
```

Expected: 2 件 PASS。

- [ ] **Step 7: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/tts/voicevox/ffi.rs src-tauri/src/tts/voicevox/engine.rs
git commit -m "feat(tts): 内蔵エンジンで約1秒ごとに逐次生成する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: 断片を受け取りながら鳴る `Source`

**Files:**
- Create: `src-tauri/src/speech_source.rs`
- Modify: `src-tauri/src/lib.rs:26`(`mod speech_source;` を足す)
- Modify: `src-tauri/src/speech_lane.rs`(`start` を任意の `Source` に)

**Interfaces:**
- Produces:
  - `pub fn streaming_source(channels: ChannelCount, sample_rate: SampleRate) -> (SourceFeeder, StreamingSource)`
  - `SourceFeeder::push(&self, samples: Vec<f32>)`(drop で入力を閉じる)
  - `SpeechLane::start<S: rodio::Source + Send + 'static>(&mut self, player: Player, source: S, done: DoneTx)`

- [ ] **Step 1: 失敗するテストを書く**(`speech_source.rs` を新規作成し、まずテストだけ)

```rust
//! 読み上げの 1 発話ぶんの音源(Issue #703)。断片を後から足せる。次の断片が未着の間は無音を出して終わらず、
//! 入力(`SourceFeeder`)が閉じられて残りを出し切ったら終わる。

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Player;
    use std::num::{NonZeroU16, NonZeroU32};

    fn mono() -> ChannelCount {
        NonZeroU16::new(1).unwrap()
    }
    fn stereo() -> ChannelCount {
        NonZeroU16::new(2).unwrap()
    }
    fn rate(r: u32) -> SampleRate {
        NonZeroU32::new(r).unwrap()
    }

    #[test]
    fn it_yields_silence_while_waiting_and_ends_only_after_the_input_closes() {
        let (feeder, mut s) = streaming_source(mono(), rate(24_000));
        assert_eq!(s.next(), Some(0.0), "未着なら無音で、終わらない");
        feeder.push(vec![0.1, 0.2]);
        assert_eq!(s.next(), Some(0.1));
        assert_eq!(s.next(), Some(0.2));
        assert_eq!(s.next(), Some(0.0));
        feeder.push(vec![0.3]);
        drop(feeder);
        assert_eq!(s.next(), Some(0.3), "閉じても、残りは出し切る");
        assert_eq!(s.next(), None);
        assert_eq!(s.current_span_len(), None);
    }

    #[test]
    fn silence_is_inserted_in_whole_frames_so_stereo_channels_do_not_swap() {
        let (feeder, mut s) = streaming_source(stereo(), rate(24_000));
        assert_eq!(s.next(), Some(0.0)); // 無音フレームの左
        feeder.push(vec![0.5, -0.5]); // 左フレームの途中で届いても、
        assert_eq!(s.next(), Some(0.0)); // 無音フレームの右を先に出し切る
        assert_eq!(s.next(), Some(0.5));
        assert_eq!(s.next(), Some(-0.5));
    }

    #[test]
    fn a_player_is_not_empty_until_the_input_closes_and_everything_has_played() {
        let (player, mut out) = Player::new();
        let (feeder, source) = streaming_source(mono(), rate(8_000));
        player.append(source);
        feeder.push(vec![0.1; 100]);
        for _ in 0..5_000 {
            out.next();
        }
        assert!(!player.empty(), "入力が開いている間は終わらない");
        feeder.push(vec![0.1; 100]);
        drop(feeder);
        for _ in 0..5_000 {
            out.next();
        }
        assert!(player.empty());
    }

    /// ミキサー(再サンプリングする)を通しても、断片の分け方で出力が変わらない。
    #[test]
    fn splitting_the_input_into_chunks_does_not_change_the_resampled_output() {
        let samples: Vec<f32> = (0..4_800).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let render = |parts: usize| -> Vec<f32> {
            let (mixer, mut out) = rodio::mixer::mixer(mono(), rate(48_000));
            let player = Player::connect_new(&mixer);
            let (feeder, source) = streaming_source(mono(), rate(24_000));
            for part in samples.chunks(samples.len() / parts) {
                feeder.push(part.to_vec());
            }
            drop(feeder);
            player.append(source);
            (0..9_000).filter_map(|_| out.next()).collect()
        };
        assert_eq!(render(1), render(8));
    }
}
```

`lib.rs` の `mod speech_lane;` の下に `mod speech_source;` を足す。

- [ ] **Step 2: 失敗を確認** — filter `speech_source`。Expected: コンパイルエラー(`streaming_source` が無い)。

- [ ] **Step 3: 実装する**(`speech_source.rs` のテストの前)

```rust
use rodio::{ChannelCount, SampleRate, Source};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

/// 断片の入れ口。drop すると入力が閉じる。
pub struct SourceFeeder(mpsc::Sender<Vec<f32>>);

impl SourceFeeder {
    /// `samples` の長さは、チャンネル数の倍数。
    pub fn push(&self, samples: Vec<f32>) {
        // 再生側が先に捨てられていても構わない(停止されたとき)。
        let _ = self.0.send(samples);
    }
}

pub struct StreamingSource {
    rx: mpsc::Receiver<Vec<f32>>,
    current: std::vec::IntoIter<f32>,
    /// 出しかけの無音フレームの残り。ステレオで、左右がずれないようにする。
    silence_left: u16,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

pub fn streaming_source(
    channels: ChannelCount,
    sample_rate: SampleRate,
) -> (SourceFeeder, StreamingSource) {
    let (tx, rx) = mpsc::channel();
    (
        SourceFeeder(tx),
        StreamingSource {
            rx,
            current: Vec::new().into_iter(),
            silence_left: 0,
            channels,
            sample_rate,
        },
    )
}

/// 音声コールバックの中で呼ばれるので、待たない(`try_recv`)。
impl Iterator for StreamingSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.silence_left > 0 {
            self.silence_left -= 1;
            return Some(0.0);
        }
        loop {
            if let Some(s) = self.current.next() {
                return Some(s);
            }
            match self.rx.try_recv() {
                Ok(chunk) => self.current = chunk.into_iter(),
                Err(TryRecvError::Empty) => {
                    self.silence_left = self.channels.get() - 1;
                    return Some(0.0);
                }
                Err(TryRecvError::Disconnected) => return None,
            }
        }
    }
}

impl Source for StreamingSource {
    /// `None` は「終わるまで 1 つの区間」。再サンプリングが断片の境目で切れない。
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
```

`speech_lane.rs`: `use rodio::buffer::SamplesBuffer;` を `use rodio::Source;` にし、`start` を差し替える(テストモジュールの `use rodio::buffer::SamplesBuffer;` はそのまま)。

```rust
    /// 発話を始める。再生中の発話があれば、先に `Stopped` で終わらせる。
    pub fn start<S: Source + Send + 'static>(&mut self, player: Player, source: S, done: DoneTx) {
        self.finish(SpeakOutcome::Stopped);
        player.append(source);
        self.active = Some((player, done));
    }
```

- [ ] **Step 4: 通ることを確認** — filter `speech_`。Expected: PASS。`splitting_the_input…` が失敗した場合は、実装を変えて通そうとせず、止めて報告する(spec の「再サンプリングが途切れない」前提が崩れる)。
- [ ] **Step 5: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/speech_source.rs src-tauri/src/speech_lane.rs src-tauri/src/lib.rs
git commit -m "feat(tts): 断片を受け取りながら鳴る音源を追加する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 再生を始める時点の判定と、キューののぞき見

**Files:**
- Modify: `src-tauri/src/tts/queue.rs`
- Modify: `src-tauri/src/tts/manager.rs`

**Interfaces:**
- Produces:
  - `SpeechQueue::peek(&self) -> Option<&SpeechItem>`、`SpeechItem: PartialEq`
  - `manager.rs` 内の `Progress`: `add(&mut self, &SpeechChunk)`、`has_audio(&self) -> bool`、`ready(&self) -> bool`、`total(&self) -> Option<Duration>`

- [ ] **Step 1: 失敗するテストを書く**

`queue.rs` の tests:

```rust
    #[test]
    fn peek_shows_the_front_without_taking_it() {
        let mut q = SpeechQueue::new();
        assert!(q.peek().is_none());
        q.push(item("n1", "a"), 5);
        q.push(item("n2", "a"), 5);
        assert_eq!(q.peek().unwrap().note_id, "n1");
        assert_eq!(q.len(), 2);
        assert_eq!(q.pop().unwrap().note_id, "n1");
    }
```

`manager.rs` の tests(`use crate::tts::engine::{AudioData, SpeechChunk};` を足す):

```rust
    fn chunk(tag: &str, dur_ms: u64, total_ms: u64, render_ms: Option<u64>) -> SpeechChunk {
        SpeechChunk {
            audio: AudioData::Wav(tag.as_bytes().to_vec()),
            duration: Some(Duration::from_millis(dur_ms)),
            total: Some(Duration::from_millis(total_ms)),
            render_time: render_ms.map(Duration::from_millis),
        }
    }

    /// 20 秒の発話を 1 秒ずつ作るとき、何断片目で再生を始めるか。
    fn chunks_before_start(render_ms: u64) -> usize {
        let mut p = Progress::default();
        for n in 1..=20 {
            p.add(&chunk("x", 1_000, 20_000, Some(render_ms)));
            if p.ready() {
                return n;
            }
        }
        panic!("never ready");
    }

    #[test]
    fn playback_starts_on_the_first_chunk_when_generation_is_faster_than_playback() {
        assert_eq!(chunks_before_start(600), 1);
        assert_eq!(chunks_before_start(830), 1, "0.83 × 1.2 < 1");
    }

    #[test]
    fn playback_waits_for_enough_audio_when_generation_is_slower_than_playback() {
        // r = 1.7 × 1.2 = 2.04。B >= 1.04 × (20 - B) → B >= 10.2。
        assert_eq!(chunks_before_start(1_700), 11);
        // r = 1.0 × 1.2。B >= 0.2 × (20 - B) → B >= 3.34。
        assert_eq!(chunks_before_start(1_000), 4);
    }

    #[test]
    fn without_a_measurement_playback_waits_for_the_end_of_generation() {
        let mut p = Progress::default();
        assert!(!p.ready() && !p.has_audio());
        p.add(&chunk("x", 1_000, 1_000, None));
        assert!(p.has_audio());
        assert!(!p.ready());
        assert_eq!(p.total(), Some(Duration::from_secs(1)));
    }

    #[test]
    fn the_total_falls_back_to_the_sum_and_is_unknown_for_unreadable_audio() {
        let mut p = Progress::default();
        let mut c = chunk("x", 500, 0, None);
        c.total = None;
        p.add(&c);
        assert_eq!(p.total(), Some(Duration::from_millis(500)));
        c.duration = None;
        p.add(&c);
        assert_eq!(p.total(), None);
    }
```

- [ ] **Step 2: 失敗を確認** — filter `tts::`。Expected: コンパイルエラー。
- [ ] **Step 3: 実装する**

`queue.rs`: `SpeechItem` の derive を `#[derive(Debug, Clone, PartialEq)]` にし、`pop` の下に足す。

```rust
    /// 次に取り出す項目(取り出さない)。先読み用。
    pub fn peek(&self) -> Option<&SpeechItem> {
        self.items.front()
    }
```

`manager.rs`: `use super::engine::{wav_duration, SpeechChunk, SpeechEngine};` にし、`FALLBACK_PLAYBACK_TIMEOUT` の下に足す。

```rust
/// 生成の速さの見積もりに掛ける安全係数。実機の確認で調整する。
pub const START_SAFETY: f64 = 1.2;

/// 1 発話の生成の進み具合。再生を始める時点と、再生の打ち切りの長さを決める。
#[derive(Debug, Default)]
struct Progress {
    chunks: usize,
    /// ここまでの音声の長さの合計。
    buffered: std::time::Duration,
    /// ここまでの生成時間の合計。
    render_time: std::time::Duration,
    total: Option<std::time::Duration>,
    /// 長さの分からない断片があった。
    unknown_length: bool,
    /// 生成時間の分からない断片があった。
    unmeasured: bool,
}

impl Progress {
    fn add(&mut self, c: &SpeechChunk) {
        self.chunks += 1;
        match c.duration {
            Some(d) => self.buffered += d,
            None => self.unknown_length = true,
        }
        match c.render_time {
            Some(t) => self.render_time += t,
            None => self.unmeasured = true,
        }
        self.total = c.total.or(self.total);
    }

    fn has_audio(&self) -> bool {
        self.chunks > 0
    }

    /// 生成の途中で再生を始めてよいか。残りの生成が再生に追いつく量が溜まったら `true`。
    /// `r` = 生成時間 ÷ 音声の長さ × 安全係数、`B` = 溜まった長さ、`R` = 残り。`B >= (r - 1) × R`。
    fn ready(&self) -> bool {
        let Some(total) = self.total else {
            return false;
        };
        if self.unknown_length || self.unmeasured || self.buffered.is_zero() {
            return false;
        }
        let r = self.render_time.as_secs_f64() / self.buffered.as_secs_f64() * START_SAFETY;
        let remaining = total.saturating_sub(self.buffered).as_secs_f64();
        self.buffered.as_secs_f64() >= (r - 1.0) * remaining
    }

    /// 発話全体の長さ。分からなければ `None`。
    fn total(&self) -> Option<std::time::Duration> {
        self.total
            .or_else(|| (self.has_audio() && !self.unknown_length).then_some(self.buffered))
    }
}
```

- [ ] **Step 4: 通ることを確認** — filter `tts::`。Expected: PASS(`Progress` が未使用という警告は、Task 5 で消える)。
- [ ] **Step 5: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/tts/queue.rs src-tauri/src/tts/manager.rs
git commit -m "feat(tts): 再生を始める時点の判定とキューののぞき見を追加する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: ワーカーと再生を、断片の流れに切り替える

**Files:**
- Modify: `src-tauri/src/sound.rs`
- Modify: `src-tauri/src/tts/manager.rs`

**Interfaces:**
- Consumes: Task 1 の型、Task 3 の `streaming_source` / `SpeechLane::start`、Task 4 の `Progress`。
- Produces:
  - `SoundPlayer::speak(&self, input: tokio::sync::mpsc::UnboundedReceiver<AudioData>) -> SpeakOutcome`
  - `SpeechOutput::speak(&self, audio: tokio::sync::mpsc::UnboundedReceiver<AudioData>) -> SpeakOutcome`
  - `manager.rs`: `struct Generation { item, engine_key, rx, task }` と `Generation::start(ctx, &SpeechSettings, SpeechItem) -> Result<Generation>`
  - `handle_item(mgr, ctx, item)`(引数は今と同じ)

- [ ] **Step 1: 既存のテストの偽の出力を、新しい形に直す**(`manager.rs` の tests)

```rust
    #[async_trait]
    impl SpeechOutput for FakeOutput {
        async fn speak(&self, mut audio: UnboundedReceiver<AudioData>) -> SpeakOutcome {
            let mut bytes = vec![];
            while let Some(a) = audio.recv().await {
                match a {
                    AudioData::Wav(w) => bytes.extend(w),
                    AudioData::Pcm { .. } => unreachable!("偽のエンジンは WAV だけ"),
                }
            }
            self.played.lock().unwrap().push(bytes);
            SpeakOutcome::Finished
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
    }
```

`HangingOutput` と `RaceOutput` の `speak` の引数は `_audio: UnboundedReceiver<AudioData>` にする(本体は今のまま)。tests の `use` に `tokio::sync::mpsc::{self, UnboundedReceiver}` と `tokio::sync::oneshot` を足す。

`the_playback_timeout_is_the_audio_length_plus_a_margin_and_has_a_fallback` を差し替える。

```rust
    #[test]
    fn the_playback_timeout_is_the_audio_length_plus_a_margin_and_has_a_fallback() {
        let mgr = SpeechManager::new().with_playback_margin(Duration::from_millis(250));
        assert_eq!(
            mgr.playback_timeout(Some(Duration::from_secs(1))),
            Duration::from_millis(1250)
        );
        assert_eq!(
            mgr.playback_timeout(None),
            FALLBACK_PLAYBACK_TIMEOUT,
            "長さが分からなければ既定の上限"
        );
    }
```

- [ ] **Step 2: 失敗するテストを書く**(生成と再生を手で進める偽物)

```rust
    /// テストが手で進める生成。
    struct Job {
        text: String,
        sink: ChunkSink,
        finish: oneshot::Sender<crate::error::Result<()>>,
    }
    impl Job {
        fn send(&self, tag: &str, render_ms: Option<u64>, total_ms: u64) {
            let _ = self.sink.send(chunk(tag, 1_000, total_ms, render_ms));
        }
        /// 送り先を閉じて、生成を終える。
        fn done(self, r: crate::error::Result<()>) {
            let Job { sink, finish, .. } = self;
            drop(sink);
            let _ = finish.send(r);
        }
        /// ワーカーが生成を捨てるまで待つ。
        async fn cancelled(&self) {
            within(self.sink.closed()).await;
        }
    }

    struct ScriptEngine(mpsc::UnboundedSender<Job>);
    #[async_trait]
    impl SpeechEngine for ScriptEngine {
        async fn voices(&self) -> crate::error::Result<Vec<Voice>> {
            Ok(vec![])
        }
        async fn synthesize(
            &self,
            _t: &str,
            _v: &str,
            _p: &SynthParams,
        ) -> crate::error::Result<Vec<u8>> {
            unreachable!("ワーカーは synthesize_stream だけを呼ぶ")
        }
        async fn synthesize_stream(
            &self,
            text: &str,
            _v: &str,
            _p: &SynthParams,
            sink: ChunkSink,
        ) -> crate::error::Result<()> {
            let (finish, done) = oneshot::channel();
            let _ = self.0.send(Job {
                text: text.into(),
                sink,
                finish,
            });
            done.await.expect("テストが終え方を指定する(捨てると panic = ネイティブの異常の再現)")
        }
    }

    #[derive(Debug, PartialEq)]
    enum Out {
        Start,
        Audio(String),
        End,
    }

    /// 出力のできごとを順に流す偽の出力。`gate` に許可を足すと、再生が終わる。
    struct ScriptOutput {
        events: mpsc::UnboundedSender<Out>,
        gate: tokio::sync::Semaphore,
        fail: std::sync::atomic::AtomicBool,
        stops: AtomicUsize,
    }
    #[async_trait]
    impl SpeechOutput for ScriptOutput {
        async fn speak(&self, mut audio: UnboundedReceiver<AudioData>) -> SpeakOutcome {
            let _ = self.events.send(Out::Start);
            if self.fail.load(Ordering::SeqCst) {
                return SpeakOutcome::Failed("device".into());
            }
            while let Some(a) = audio.recv().await {
                if let AudioData::Wav(w) = a {
                    let _ = self
                        .events
                        .send(Out::Audio(String::from_utf8_lossy(&w).into_owned()));
                }
            }
            self.gate.acquire().await.unwrap().forget();
            let _ = self.events.send(Out::End);
            SpeakOutcome::Finished
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct ScriptCtx {
        settings: Mutex<SpeechSettings>,
        engine: Arc<ScriptEngine>,
        output: Arc<ScriptOutput>,
        statuses: Mutex<Vec<SpeechStatus>>,
    }
    impl WorkerContext for ScriptCtx {
        fn settings(&self) -> SpeechSettings {
            self.settings.lock().unwrap().clone()
        }
        fn engine(&self, _s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
            Ok(self.engine.clone())
        }
        fn output(&self) -> Arc<dyn SpeechOutput> {
            self.output.clone()
        }
        fn emit_status(&self, s: SpeechStatus) {
            self.statuses.lock().unwrap().push(s);
        }
    }

    struct Script {
        mgr: Arc<SpeechManager>,
        ctx: Arc<ScriptCtx>,
        jobs: UnboundedReceiver<Job>,
        out: UnboundedReceiver<Out>,
    }

    async fn within<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(3), f)
            .await
            .expect("timeout")
    }

    impl Script {
        fn new() -> Self {
            let (jobs_tx, jobs) = mpsc::unbounded_channel();
            let (out_tx, out) = mpsc::unbounded_channel();
            let ctx = Arc::new(ScriptCtx {
                settings: Mutex::new(SpeechSettings {
                    enabled: true,
                    external_url: "http://x".into(),
                    ..Default::default()
                }),
                engine: Arc::new(ScriptEngine(jobs_tx)),
                output: Arc::new(ScriptOutput {
                    events: out_tx,
                    gate: tokio::sync::Semaphore::new(0),
                    fail: Default::default(),
                    stops: Default::default(),
                }),
                statuses: Default::default(),
            });
            Self {
                mgr: Arc::new(SpeechManager::new()),
                ctx,
                jobs,
                out,
            }
        }
        /// `run_loop` を動かす。
        fn run(&self) -> tokio::task::JoinHandle<()> {
            tokio::spawn(run_loop(self.mgr.clone(), self.ctx.clone()))
        }
        fn enqueue(&self, note: &str) {
            self.mgr.enqueue(item(note, "a"), 20);
        }
        async fn job(&mut self) -> Job {
            within(self.jobs.recv()).await.unwrap()
        }
        async fn out(&mut self) -> Out {
            within(self.out.recv()).await.unwrap()
        }
        /// 少し待っても、出力にも生成にも何も起きないこと。
        async fn quiet(&mut self) {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(self.out.try_recv().is_err(), "出力にできごとがある");
            assert!(self.jobs.try_recv().is_err(), "生成が始まっている");
        }
        fn finish_playback(&self) {
            self.ctx.output.gate.add_permits(1);
        }
        fn statuses(&self) -> Vec<SpeechStatus> {
            self.ctx.statuses.lock().unwrap().clone()
        }
    }

    #[tokio::test]
    async fn fast_generation_starts_playing_on_the_first_chunk() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("c1".into()));
        job.send("c2", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Audio("c2".into()));
        job.done(Ok(()));
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok]);
        w.abort();
    }

    #[tokio::test]
    async fn slow_generation_holds_playback_until_enough_is_buffered() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        // 全体 4 秒、1 秒の生成に 1 秒: r = 1.2 → B >= 0.2 × (4 - B) → 1 秒で足りる。
        // 1 秒の生成に 3 秒: r = 3.6 → B >= 2.6 × (4 - B) → B >= 2.9 → 3 断片。
        job.send("c1", Some(3_000), 4_000);
        job.send("c2", Some(3_000), 4_000);
        s.quiet().await;
        job.send("c3", Some(3_000), 4_000);
        assert_eq!(s.out().await, Out::Start);
        for tag in ["c1", "c2", "c3"] {
            assert_eq!(s.out().await, Out::Audio(tag.into()));
        }
        w.abort();
    }

    #[tokio::test]
    async fn stopping_while_buffering_plays_nothing_and_cancels_generation() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(5_000), 20_000);
        s.quiet().await;
        s.mgr.stop_all();
        job.cancelled().await;
        s.quiet().await;
        assert!(s.statuses().is_empty(), "打ち切りは数えない");
        w.abort();
    }

    #[tokio::test]
    async fn stopping_during_playback_stops_the_output_and_cancels_generation() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        s.mgr.stop_all();
        job.cancelled().await;
        assert_eq!(s.ctx.output.stops.load(Ordering::SeqCst), 1);
        w.abort();
    }

    #[tokio::test]
    async fn a_failure_after_some_audio_still_plays_it_and_counts_once() {
        let mut s = Script::new();
        let w = s.run();
        for n in 0..FAIL_THRESHOLD {
            s.enqueue(&format!("n{n}"));
        }
        for n in 0..FAIL_THRESHOLD {
            let job = s.job().await;
            assert_eq!(job.text, format!("text-n{n}"));
            // 遅いので溜めている。失敗したら、受け取った分を鳴らす。
            job.send("c1", Some(5_000), 20_000);
            job.done(Err(crate::tts::invalid(crate::tts::ERR_BAD_RESPONSE)));
            assert_eq!(s.out().await, Out::Start);
            assert_eq!(s.out().await, Out::Audio("c1".into()));
            s.finish_playback();
            assert_eq!(s.out().await, Out::End);
        }
        assert!(
            matches!(&s.statuses()[..], [SpeechStatus::Error { .. }]),
            "{:?}",
            s.statuses()
        );
        w.abort();
    }

    #[tokio::test]
    async fn a_generation_without_any_chunk_moves_on_to_the_next_item() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        s.job().await.done(Ok(()));
        let job = s.job().await;
        assert_eq!(job.text, "text-n2");
        s.quiet().await;
        w.abort();
    }

    #[tokio::test]
    async fn a_panicking_generation_is_a_failure_and_the_worker_continues() {
        let mut s = Script::new();
        let w = s.run();
        for n in 0..=FAIL_THRESHOLD {
            s.enqueue(&format!("n{n}"));
        }
        for _ in 0..FAIL_THRESHOLD {
            // `finish` を使わずに捨てると、偽のエンジンが panic する。
            drop(s.job().await);
        }
        within(async {
            while s.statuses().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        assert!(matches!(&s.statuses()[..], [SpeechStatus::Error { .. }]));
        s.enqueue("after");
        assert_eq!(s.job().await.text, "text-after");
        w.abort();
    }

    #[tokio::test]
    async fn an_output_failure_cancels_generation_without_counting() {
        let mut s = Script::new();
        s.ctx.output.fail.store(true, Ordering::SeqCst);
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        job.cancelled().await;
        assert!(s.statuses().is_empty());
        w.abort();
    }
```

- [ ] **Step 3: 失敗を確認** — filter `tts::manager`。Expected: コンパイルエラー。

- [ ] **Step 4: `sound.rs` を実装する**

`use` を直す。`use crate::speech_source::{streaming_source, StreamingSource};` と `use crate::tts::engine::AudioData;`、`use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};`、`use std::num::{NonZeroU16, NonZeroU32};` を足す。

`Cmd::Speak` を `Speak { source: StreamingSource, done: DoneTx },` にし、再生スレッドの `Cmd::Speak` の腕を差し替える。

```rust
                    Cmd::Speak { source, done } => {
                        lane.start(Player::connect_new(handle.mixer()), source, done);
                    }
```

`decode_fully` の下に足す。

```rust
type Samples = (ChannelCount, SampleRate, Vec<f32>);

/// 断片をサンプル列にする。WAV のデコードは、ここ(音声コールバックの外)で済ませる。
fn to_samples(audio: AudioData) -> Result<Samples, String> {
    match audio {
        AudioData::Pcm {
            sample_rate,
            channels,
            samples,
        } => {
            let channels = NonZeroU16::new(channels).ok_or("チャンネル数が 0 です")?;
            let rate = NonZeroU32::new(sample_rate).ok_or("周波数が 0 です")?;
            let samples = samples.into_iter().map(|s| s as f32 / 32768.0).collect();
            Ok((channels, rate, samples))
        }
        AudioData::Wav(bytes) => match decode_fully(bytes) {
            DecodeOutcome::Ready(buf) => {
                let (channels, rate) = (buf.channels(), buf.sample_rate());
                Ok((channels, rate, buf.collect()))
            }
            DecodeOutcome::Invalid(e) => Err(format!("デコードに失敗: {e}")),
            DecodeOutcome::Panicked => Err("デコード処理がパニックしました".into()),
        },
    }
}

async fn decode_chunk(audio: AudioData) -> Result<Samples, String> {
    tokio::task::spawn_blocking(move || to_samples(audio))
        .await
        .unwrap_or_else(|_| Err("デコード処理が中断しました".into()))
}
```

`speak` を差し替える。

```rust
    /// 読み上げの音声を断片で受け取りながら、読み上げレーンで再生し、終わる(または止められる・失敗する)まで
    /// 待つ(Issue #625・#703)。`input` が閉じられると、残りを出し切って終わる。通知音(`play`)とは Mixer 上で
    /// ミックスされる。途中でこの future を捨てる場合は、`stop_speech` も呼ぶ。
    pub async fn speak(&self, mut input: UnboundedReceiver<AudioData>) -> SpeakOutcome {
        let Some(first) = input.recv().await else {
            return SpeakOutcome::Finished;
        };
        let (channels, rate, samples) = match decode_chunk(first).await {
            Ok(s) => s,
            Err(e) => return SpeakOutcome::Failed(e),
        };
        let (feeder, source) = streaming_source(channels, rate);
        feeder.push(samples);
        let (done, mut done_rx) = tokio::sync::oneshot::channel();
        if self.tx.send(Cmd::Speak { source, done }).is_err() {
            return SpeakOutcome::Failed("再生スレッドが終了しているため再生できません".into());
        }
        let ended = || SpeakOutcome::Failed("再生スレッドが終了しました".into());
        loop {
            let next = tokio::select! {
                biased;
                r = &mut done_rx => return r.unwrap_or_else(|_| ended()),
                next = input.recv() => next,
            };
            let Some(audio) = next else { break };
            let failed = match decode_chunk(audio).await {
                Ok((c, r, samples)) if c == channels && r == rate => {
                    feeder.push(samples);
                    continue;
                }
                Ok(_) => "断片の形式が途中で変わりました".to_string(),
                Err(e) => e,
            };
            self.stop_speech();
            return SpeakOutcome::Failed(failed);
        }
        drop(feeder);
        done_rx.await.unwrap_or_else(|_| ended())
    }
```

`use tokio::sync::mpsc::UnboundedReceiver;` を足す。テスト `speak_on_a_player_without_a_thread_fails_instead_of_hanging` を差し替える。

```rust
    #[tokio::test]
    async fn speak_on_a_player_without_a_thread_fails_instead_of_hanging() {
        let p = SoundPlayer::new_for_test();
        let pcm = AudioData::Pcm {
            sample_rate: 24_000,
            channels: 1,
            samples: vec![0; 10],
        };
        // 壊れた WAV と、正しい PCM(再生スレッドが無い)の両方。
        for audio in [AudioData::Wav(vec![0, 1, 2]), pcm] {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            tx.send(audio).unwrap();
            let r = tokio::time::timeout(std::time::Duration::from_secs(2), p.speak(rx)).await;
            assert!(
                matches!(r, Ok(crate::speech_lane::SpeakOutcome::Failed(_))),
                "{r:?}"
            );
        }
        p.stop_speech(); // 受信側がいなくても panic しない
    }

    #[tokio::test]
    async fn speaking_an_empty_input_finishes_at_once() {
        let p = SoundPlayer::new_for_test();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        drop(tx);
        assert_eq!(p.speak(rx).await, crate::speech_lane::SpeakOutcome::Finished);
    }
```

ファイル先頭の doc コメントの「読み上げ(Issue #625)は…」の段落に、「音声は断片で受け取り、発話ごとの `StreamingSource`(`speech_source.rs`)に流す(Issue #703)。」を足す。

- [ ] **Step 5: `manager.rs` を実装する**

`use` を次にする。

```rust
use super::engine::{AudioData, ChunkSink, SpeechChunk, SpeechEngine};
use crate::domain::{SpeechEngineKind, SpeechSettings};
use std::future::Future;
use std::pin::Pin;
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::task::JoinHandle;
use tokio::time::Instant;
```

(`ChunkSink` はテストだけが使うので、本体の `use` で未使用になる場合は tests の `use` に移す。`wav_duration` は本体では使わなくなるので、tests の `use crate::tts::engine::wav_duration;` に移す。)

`SpeechOutput` を差し替える。

```rust
#[async_trait]
pub trait SpeechOutput: Send + Sync {
    /// 断片を受け取りながら再生して、終わる(または止められる・失敗する)まで待つ。
    async fn speak(&self, audio: UnboundedReceiver<AudioData>) -> SpeakOutcome;
    /// 再生中の読み上げを止める。
    fn stop(&self);
}

#[async_trait]
impl SpeechOutput for crate::sound::SoundPlayer {
    async fn speak(&self, audio: UnboundedReceiver<AudioData>) -> SpeakOutcome {
        crate::sound::SoundPlayer::speak(self, audio).await
    }
    fn stop(&self) {
        self.stop_speech();
    }
}
```

`playback_timeout` を差し替える。

```rust
    /// 再生の完了を待つ上限。音声の長さ + 余白。長さが分からなければ既定の上限。
    fn playback_timeout(&self, total: Option<std::time::Duration>) -> std::time::Duration {
        match total {
            Some(d) => d + self.playback_margin,
            None => FALLBACK_PLAYBACK_TIMEOUT,
        }
    }
```

`handle_item` を、次の全体に差し替える。

```rust
/// エンジンの設定のうち、生成結果が変わるもの。
type EngineKey = (SpeechEngineKind, String);

fn engine_key(s: &SpeechSettings) -> EngineKey {
    (s.engine.clone(), s.external_url.clone())
}

/// 走っている(または終わった)生成。drop すると打ち切る。
pub(crate) struct Generation {
    item: SpeechItem,
    engine_key: EngineKey,
    rx: UnboundedReceiver<SpeechChunk>,
    task: JoinHandle<Result<()>>,
}

impl Drop for Generation {
    fn drop(&mut self) {
        // 外部エンジンはリクエストが中断する。内蔵は `rx` が閉じるので、次の断片の境目でやめる。
        self.task.abort();
    }
}

impl Generation {
    fn start(ctx: &dyn WorkerContext, settings: &SpeechSettings, item: SpeechItem) -> Result<Self> {
        let engine = ctx.engine(settings)?;
        let (sink, rx) = mpsc::unbounded_channel();
        let job = item.clone();
        let task = tokio::spawn(async move {
            engine
                .synthesize_stream(&job.text, &job.voice_id, &job.params, sink)
                .await
        });
        Ok(Self {
            item,
            engine_key: engine_key(settings),
            rx,
            task,
        })
    }
}

type Playback<'a> = Pin<Box<dyn Future<Output = SpeakOutcome> + Send + 'a>>;

async fn playback_end(p: &mut Option<Playback<'_>>) -> SpeakOutcome {
    match p {
        Some(f) => f.await,
        None => std::future::pending().await,
    }
}

async fn deadline_passed(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn fail(mgr: &SpeechManager, ctx: &dyn WorkerContext, e: String) {
    log::warn!("読み上げ: 合成に失敗しました: {e}");
    if let Some(st) = mgr.record_failure(e) {
        ctx.emit_status(st);
    }
}

enum Event {
    Stopped,
    Chunk(Option<SpeechChunk>),
    Played(SpeakOutcome),
    TimedOut,
}

/// 1件を処理する。失敗してもパニックも早期リターンもせず、状態に反映するだけ(ノートの受信を妨げない)。
pub(crate) async fn handle_item(mgr: &SpeechManager, ctx: &dyn WorkerContext, item: SpeechItem) {
    let epoch = mgr.epoch();
    // 全体・カラムのオン・オフは、積む前(`enqueue_note_core`)と、オフにしたとき(`stop_all` /
    // `remove_column`)に処理済み。ここで `enabled` を見ないのは、設定画面の「試し聞き」を、
    // 全体スイッチがオフでも鳴らすため。
    let settings = ctx.settings();
    let mut generation = match Generation::start(ctx, &settings, item) {
        Ok(g) => g,
        Err(e) => {
            fail(mgr, ctx, e.to_string());
            return;
        }
    };

    let output = ctx.output();
    // 再生側へのチャネルが、そのまま「再生前の溜め」になる。
    let (audio_tx, audio_rx) = mpsc::unbounded_channel();
    let mut audio_tx = Some(audio_tx);
    let mut audio_rx = Some(audio_rx);
    let mut playing: Option<Playback<'_>> = None;
    let mut deadline: Option<Instant> = None;
    let mut progress = Progress::default();

    loop {
        let generating = audio_tx.is_some();
        let event = tokio::select! {
            biased;
            _ = mgr.wait_stopped(epoch) => Event::Stopped,
            c = generation.rx.recv(), if generating => Event::Chunk(c),
            r = playback_end(&mut playing) => Event::Played(r),
            _ = deadline_passed(deadline) => Event::TimedOut,
        };
        match event {
            // 停止された。生成は `Generation` の drop で打ち切る。`stop_all` と `stop_speech` が、`Speak` が
            // 再生スレッドに届く直前に割り込むと空振りするので、再生を始めていたら、もう一度 `stop()` を送る。
            Event::Stopped => {
                if playing.is_some() {
                    output.stop();
                }
                return;
            }
            Event::Chunk(Some(chunk)) => {
                progress.add(&chunk);
                if let Some(tx) = &audio_tx {
                    let _ = tx.send(chunk.audio);
                }
            }
            Event::Chunk(None) => {
                // 生成が終わった。再生側の入力を閉じる。
                audio_tx = None;
                match (&mut generation.task).await {
                    Ok(Ok(())) => {
                        if let Some(st) = mgr.record_success() {
                            ctx.emit_status(st);
                        }
                    }
                    Ok(Err(e)) => fail(mgr, ctx, e.to_string()),
                    Err(_) => fail(mgr, ctx, crate::tts::ERR_ENGINE_LOAD.to_string()),
                }
            }
            // 出力の失敗はエンジンの失敗ではない。状態には反映せず、ログに残して次へ進む。生成の途中なら打ち切る。
            Event::Played(outcome) => {
                if let SpeakOutcome::Failed(m) = outcome {
                    log::warn!("読み上げ: 再生に失敗しました: {m}");
                }
                return;
            }
            // 出力デバイスが壊れる・切断されると、再生が終わらないまま戻らない。ワーカーが無期限に止まらないよう、
            // 音声の長さ + 余白で打ち切って、出力を止める(再生スレッドは、次の命令でデバイスを開き直す)。
            Event::TimedOut => {
                log::warn!("読み上げ: 再生が終わらないため中断しました(出力デバイスの異常の可能性)");
                output.stop();
                return;
            }
        }

        let generating = audio_tx.is_some();
        if playing.is_none() && progress.has_audio() && (!generating || progress.ready()) {
            if let Some(rx) = audio_rx.take() {
                playing = Some(output.speak(rx));
            }
        }
        if !generating {
            if playing.is_none() {
                // 何も鳴らすものがない(最初の断片より前の失敗など)。
                return;
            }
            // 打ち切りの時計は、生成の完了と再生の開始の、遅い方から始める。
            if deadline.is_none() {
                deadline = Some(Instant::now() + mgr.playback_timeout(progress.total()));
            }
        }
    }
}
```

モジュール先頭の doc コメントの 2 行目を `//! 「取り出す → 断片を生成しながら再生 → 完了待ち → 次へ」を繰り返すループ(Issue #703)。` にする。

- [ ] **Step 6: 通ることを確認** — filter `tts::` と `sound`、`speech_`。Expected: PASS(既存のテストを含む)。
- [ ] **Step 7: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/sound.rs src-tauri/src/tts/manager.rs
git commit -m "feat(tts): 生成しながら読み上げを再生する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: 次のノートの先読み

**Files:**
- Modify: `src-tauri/src/tts/manager.rs`

**Interfaces:**
- Consumes: Task 4 の `SpeechQueue::peek` / `SpeechItem: PartialEq`、Task 5 の `Generation`。
- Produces: `handle_item_with(mgr, ctx, item, prefetch: &mut Option<Generation>)`。`handle_item` はテスト用の薄いラッパになる。

- [ ] **Step 1: 失敗するテストを書く**

```rust
    #[tokio::test]
    async fn the_next_item_is_generated_during_playback_and_reused() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        let first = s.job().await;
        first.send("a1", Some(500), 2_000);
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("a1".into()));
        s.quiet().await; // 今の項目を作っている間は、先読みしない
        first.done(Ok(()));
        let second = s.job().await;
        assert_eq!(second.text, "text-n2");
        second.send("b1", Some(500), 1_000);
        second.done(Ok(()));
        s.quiet().await; // 1 件目の再生が終わるまで、2 件目は鳴らさない
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("b1".into()));
        s.quiet().await; // 作り直さない
        w.abort();
    }

    /// 1 件目の生成を終えて再生中にする。
    async fn play_first(s: &mut Script) {
        let first = s.job().await;
        first.send("a1", Some(500), 1_000);
        first.done(Ok(()));
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("a1".into()));
    }

    #[tokio::test]
    async fn an_item_queued_during_playback_is_prefetched() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        play_first(&mut s).await;
        s.enqueue("n2");
        assert_eq!(s.job().await.text, "text-n2");
        w.abort();
    }

    #[tokio::test]
    async fn only_one_item_is_prefetched() {
        let mut s = Script::new();
        let w = s.run();
        for n in ["n1", "n2", "n3"] {
            s.enqueue(n);
        }
        play_first(&mut s).await;
        let second = s.job().await;
        second.send("b1", Some(500), 1_000);
        second.done(Ok(()));
        s.quiet().await;
        w.abort();
    }

    #[tokio::test]
    async fn the_prefetch_of_a_removed_column_is_discarded() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        play_first(&mut s).await;
        let second = s.job().await;
        s.mgr.remove_column("a");
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        second.cancelled().await;
        s.quiet().await;
        w.abort();
    }

    #[tokio::test]
    async fn stop_all_discards_the_prefetch_at_once() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        play_first(&mut s).await;
        let second = s.job().await;
        s.mgr.stop_all();
        second.cancelled().await;
        w.abort();
    }

    #[tokio::test]
    async fn a_changed_engine_setting_discards_the_prefetch() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        play_first(&mut s).await;
        let stale = s.job().await;
        s.ctx.settings.lock().unwrap().external_url = "http://y".into();
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        stale.cancelled().await;
        assert_eq!(s.job().await.text, "text-n2", "作り直す");
        w.abort();
    }

    #[tokio::test]
    async fn a_prefetch_is_not_used_for_a_different_item_with_the_same_note_id() {
        let mut s = Script::new();
        // `handle_item_with` を直接呼ぶ(キューの重複排除を避けて、中身だけ違う項目を渡す)。
        s.mgr.enqueue(item("n2", "a"), 5);
        let mut prefetch = None;
        let (mgr, ctx) = (s.mgr.clone(), s.ctx.clone());
        let first = tokio::spawn(async move {
            handle_item_with(&mgr, ctx.as_ref(), item("n1", "a"), &mut prefetch).await;
            prefetch
        });
        s.job().await.done(Ok(()));
        let stale = s.job().await;
        let prefetch = within(first).await.unwrap();
        assert!(prefetch.is_some());
        let mut changed = item("n2", "a");
        changed.params.speed_scale = 2.0;
        let (mgr, ctx) = (s.mgr.clone(), s.ctx.clone());
        s.mgr.pop_for_test();
        let second = tokio::spawn(async move {
            let mut prefetch = prefetch;
            handle_item_with(&mgr, ctx.as_ref(), changed, &mut prefetch).await;
        });
        stale.cancelled().await;
        s.job().await.done(Ok(()));
        within(second).await.unwrap();
    }

    #[tokio::test]
    async fn a_prefetch_failure_counts_only_when_the_item_is_consumed() {
        let mut s = Script::new();
        let w = s.run();
        // 先に 2 回失敗させる。
        for n in ["f1", "f2"] {
            s.enqueue(n);
            s.job()
                .await
                .done(Err(crate::tts::invalid(crate::tts::ERR_BAD_RESPONSE)));
        }
        s.mgr.enqueue(item("n1", "a"), 20);
        s.mgr.enqueue(item("n2", "b"), 20);
        play_first(&mut s).await; // 成功。失敗の数は 0 に戻る
        s.job()
            .await
            .done(Err(crate::tts::invalid(crate::tts::ERR_BAD_RESPONSE)));
        s.mgr.remove_column("b"); // 取り出される前に消えた
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        for n in ["g1", "g2"] {
            s.enqueue(n);
            s.job()
                .await
                .done(Err(crate::tts::invalid(crate::tts::ERR_BAD_RESPONSE)));
        }
        s.enqueue("g3");
        let third = s.job().await;
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok], "捨てた失敗は数えない");
        drop(third);
        w.abort();
    }
```

- [ ] **Step 2: 失敗を確認** — filter `tts::manager`。Expected: コンパイルエラー(`handle_item_with` が無い)。

- [ ] **Step 3: 実装する**

`SpeechManager` に足す(`pop` の下)。

```rust
    /// 次に取り出す項目の写し(取り出さない)。
    fn peek(&self) -> Option<SpeechItem> {
        self.state.lock().unwrap().queue.peek().cloned()
    }
```

`impl Generation` に足す。

```rust
    fn matches(&self, item: &SpeechItem, key: &EngineKey) -> bool {
        self.item == *item && self.engine_key == *key
    }
```

`handle_item` を `handle_item_with` に改名して引数を足し、ラッパを残す。

```rust
/// 先読みを持ち越さない `handle_item_with`(テスト用)。
#[cfg(test)]
pub(crate) async fn handle_item(mgr: &SpeechManager, ctx: &dyn WorkerContext, item: SpeechItem) {
    handle_item_with(mgr, ctx, item, &mut None).await;
}

/// 1件を処理する。失敗してもパニックも早期リターンもせず、状態に反映するだけ(ノートの受信を妨げない)。
/// 今の項目の生成が終わったら、次の項目の生成を `prefetch` に始めておく。
pub(crate) async fn handle_item_with(
    mgr: &SpeechManager,
    ctx: &dyn WorkerContext,
    item: SpeechItem,
    prefetch: &mut Option<Generation>,
) {
```

生成を始める部分を差し替える(中身が一致しない先読みは、`filter` で捨ててから作り直す)。

```rust
    let settings = ctx.settings();
    let key = engine_key(&settings);
    let ready = prefetch.take().filter(|g| g.matches(&item, &key));
    let mut generation = match ready {
        Some(g) => g,
        None => match Generation::start(ctx, &settings, item) {
            Ok(g) => g,
            Err(e) => {
                fail(mgr, ctx, e.to_string());
                return;
            }
        },
    };
```

`Event` に `Wake` を足し、`select!` の最後の腕にする。

```rust
            // 再生中に積まれた項目を、先読みする。
            _ = mgr.wake.notified(), if !generating && prefetch.is_none() => Event::Wake,
```

`match event` に `Event::Wake => {}` を足す。`Event::Stopped` の腕に `*prefetch = None;` を足す。`select!` のあとの `if !generating {` の先頭に足す(失敗の記録より後なので、`Error` で空になったキューは先読みしない)。

```rust
            if prefetch.is_none() {
                if let Some(next) = mgr.peek() {
                    // 作れなければ、取り出したときにもう一度試して、そこで失敗を数える。
                    *prefetch = Generation::start(ctx, &ctx.settings(), next).ok();
                }
            }
```

`run_loop` を差し替える。

```rust
/// ワーカーのループ。待ち行列から1件ずつ取り出して処理する。呼び出し側が spawn する。
pub async fn run_loop(mgr: Arc<SpeechManager>, ctx: Arc<dyn WorkerContext>) {
    let mut prefetch = None;
    loop {
        let item = loop {
            if let Some(i) = mgr.pop() {
                break i;
            }
            // 待ち行列が空なら、先読みした項目は消えている(カラムのオフ・停止)ので捨てる。
            prefetch = None;
            mgr.wake.notified().await;
        };
        handle_item_with(&mgr, ctx.as_ref(), item, &mut prefetch).await;
    }
}
```

`Generation` は `handle_item_with` の引数に出るので、`pub(crate)` のままにする。

- [ ] **Step 4: 通ることを確認** — filter `tts::`。Expected: PASS。
- [ ] **Step 5: コミット**

```sh
cargo +stable fmt --all
git add src-tauri/src/tts/manager.rs
git commit -m "feat(tts): 次のノートを先読みして合成する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 7: ドキュメントと全体の確認

**Files:**
- Modify: `CLAUDE.md`(`tts/` の項)

- [ ] **Step 1: `CLAUDE.md` の `tts/` の記述を直す**
  - 「`queue.rs`…・`manager.rs`(`SpeechManager` と、「取り出す → 合成 → 再生 → 次へ」のループ。」を「取り出す → 断片を生成しながら再生 → 次へ」にする。
  - 同じ括弧内に追記する: 「エンジンは `synthesize_stream` で断片を送る(内蔵は 94 フレーム ≒ 1 秒ごと、外部は WAV 1 個)。再生は、残りの生成が追いつく量(`Progress::ready`、安全係数 `START_SAFETY`)が溜まってから始める。生成が終わったら、キューの先頭を取り出さずに 1 件だけ先読みする(中身とエンジン設定が一致するときだけ使う)。成否は生成の完了で数え、打ち切った生成と捨てた先読みは数えない。」
  - 「再生の打ち切り」の記述を「生成の完了と再生の開始の遅い方から、音声の長さ + 5 秒」にする。
  - 再生の記述に「発話ごとに 1 本の `speech_source.rs`(未着の間は無音、入力が閉じて出し切ったら終了)」を足す。
- [ ] **Step 2: 全テストと clippy**

```sh
cd src-tauri
cargo +stable fmt --all --check
CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test
CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings
git status --short ../frontend/src/bindings
```

Expected: すべて成功。bindings に差分がないこと。

- [ ] **Step 3: Android でビルドが通ることを確認**
  `CLAUDE.md` の「To build llama.cpp for Android locally」の環境変数(`ANDROID_NDK_ROOT`=r27c、`ANDROID_PLATFORM=android-26`、`CC_*` / `CXX_*` / `AR_*`)を設定して `cargo check --lib --target aarch64-linux-android`。NDK が無くて実行できない場合は、その旨を PR に書く。

- [ ] **Step 4: 実物の CORE の確認**

```sh
TSUMUGI_TEST_PROBE=$HOME/.cache/tsumugi-voicevox-probe CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib tts::voicevox::ffi -- --ignored --test-threads=1
```

- [ ] **Step 5: アプリでの確認**(仮想ディスプレイ。`WAYLAND_DISPLAY` を unset し、`dbus-run-session` と短いパスの `XDG_*` で隔離する。メモリ `reference-isolated-instance-needs-short-xdg-path` と `tauri-single-instance-blocks-xdg-isolated-verification` の手順に従う)。確かめること: 内蔵エンジンの試し聞きで合成と再生が完走する(ログにエラーがない)、停止が効く。自分で起動したプロセスは PID を指定して止める。実行できない場合は、その旨を報告する。

- [ ] **Step 6: コミット**

```sh
git add CLAUDE.md
git commit -m "docs: 読み上げの逐次生成と先読みを CLAUDE.md に反映する" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

- [ ] **Step 7: 利用者に実機確認を依頼する**(Pixel 8 Pro: 鳴り始めるまでの時間、冷えた状態で途切れないか、熱がある状態の挙動、無音を挟んだときのノイズの有無)。push と PR は、利用者の指示を待つ。
