# 追いつかないときに読み上げを少し遅くする Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 内蔵エンジンの読み上げで、生成が追いつかなくなりそうなときに、声の高さを変えずに最大 5% ゆっくり再生して、無音が入らないようにする。

**Architecture:** 引き伸ばしは新しいモジュール `speech_stretch.rs`(`wsola` を包む)に置く。ワーカーは、再生を始めた後に渡す断片に「生成の速さ・残り・断片の長さ」(`Pace`)を添える。再生の準備側(`sound.rs`、音声コールバックの外)が、先に溜まっている長さを音源から読み、倍率を決めて引き伸ばす。

**Tech Stack:** Rust / tokio、rodio 0.22、`wsola` 0.3.0。

**Spec:** `docs/superpowers/specs/2026-11-30-speech-adaptive-tempo-design.md`

## Global Constraints

- ブランチは `feat/issue-703-streaming-speech`。push は指示があるまでしない。
- 依存は `wsola = "=0.3.0"` だけを足す。
- 倍率は `k = clamp(r × 1.05 − (ahead − d) / R, 1.0, 1.05)`。`r` は直近 3 断片の生成時間 ÷ 音声の長さ、`d` は 1 断片の長さ、`R` は未生成の長さ。`R = 0` なら 1.0。再生を始める前に渡す断片は 1.0。
- 対象は内蔵エンジンの PCM だけ。WAV(外部エンジン・一括)は加工しない。内蔵の発話は、倍率が 1.0 でも最初から最後まで引き伸ばし器を通す。
- 音声コールバックの中で、引き伸ばし・確保・ブロックをしない。
- 再生の打ち切りは「全体の長さ × 1.05 + 5 秒」。長さが分からなければ 60 秒。
- 再生を始める判定(`Progress::ready`)、先読み、停止、失敗の数え方は変えない。
- `cargo` は `CARGO_BUILD_JOBS=4` と `systemd-run --user --scope -q -p MemoryMax=6G -p MemoryHigh=5G` を付けて実行する。
- コミットメッセージは件名のみ(Co-Authored-By の行だけ付ける)。

## Review Focus

- 生成が速い発話の音が、実質的に変わらないこと(長さも中身も)。
- 引き伸ばし器の窓(30 ms)より短い音声が、失われないこと。
- 停止・失敗のとき、引き伸ばし器に残った音が後から鳴らないこと。
- 断片の途中で形式が変わったときの、今の失敗の扱いが変わらないこと。
- 長い発話を 5% 遅くしても、再生の打ち切りに掛からないこと。

---

### Task 1: 引き伸ばしのモジュール

**Files:**
- Create: `src-tauri/src/speech_stretch.rs`
- Modify: `src-tauri/src/lib.rs`(`mod speech_stretch;` を `mod speech_source;` の次に)
- Modify: `src-tauri/Cargo.toml`(`[dependencies]` に `wsola = "=0.3.0"`)、`src-tauri/Cargo.lock`

**Interfaces:**
- Produces:
  - `pub const MAX_STRETCH: f64 = 1.05;`
  - `#[derive(Debug, Clone, Copy, PartialEq)] pub struct Pace { pub ratio: f64, pub remaining: Duration, pub chunk: Duration }`
  - `#[derive(Debug)] pub struct SpeechPiece { pub audio: AudioData, pub pace: Option<Pace> }`
  - `pub fn stretch_factor(pace: &Pace, ahead: Duration) -> f32`
  - `pub struct Stretcher` / `Stretcher::new(channels: rodio::ChannelCount, sample_rate: rodio::SampleRate) -> Result<Self, String>` / `push(&mut self, samples: &[f32], factor: f32) -> Vec<f32>` / `finish(&mut self) -> Vec<f32>`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/speech_stretch.rs` を、テストだけで作る(`lib.rs` に `mod speech_stretch;` を足す):

```rust
//! 読み上げが追いつかないときに、声の高さを変えずに少し遅くする(Issue #703)。

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::{NonZeroU16, NonZeroU32};
    use std::time::Duration;

    const RATE: u32 = 24_000;
    const CHUNK: usize = 24_064;

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }
    fn pace(ratio: f64, remaining: f64) -> Pace {
        Pace {
            ratio,
            remaining: secs(remaining),
            chunk: secs(1.0),
        }
    }
    fn stretcher() -> Stretcher {
        Stretcher::new(NonZeroU16::new(1).unwrap(), NonZeroU32::new(RATE).unwrap()).unwrap()
    }
    /// 決まった雑音(どの位置も他と似ないので、引き伸ばし器が取り違えない)。
    fn noise(n: usize) -> Vec<f32> {
        let mut x = 0x2545_F491u32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) - 0.5
            })
            .collect()
    }
    fn sine(n: usize, hz: f32) -> Vec<f32> {
        (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
            .collect()
    }
    fn run(input: &[f32], factor: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut s = stretcher();
        let mut out = Vec::new();
        for (i, c) in input.chunks(CHUNK).enumerate() {
            out.extend(s.push(c, factor(i)));
        }
        out.extend(s.finish());
        out
    }

    #[test]
    fn the_factor_stays_at_one_while_generation_keeps_up() {
        assert_eq!(stretch_factor(&pace(0.6, 30.0), secs(1.0)), 1.0);
        assert_eq!(stretch_factor(&pace(2.0, 0.0), secs(0.0)), 1.0, "残りがない");
        assert_eq!(
            stretch_factor(&pace(1.0, 10.0), secs(5.0)),
            1.0,
            "先に十分溜まっている"
        );
    }

    #[test]
    fn the_factor_grows_when_behind_and_is_capped() {
        // 1.0 × 1.05 − (1 − 1) / 30 = 1.05
        assert!((stretch_factor(&pace(1.0, 30.0), secs(1.0)) - 1.05).abs() < 1e-6);
        // 1.0 × 1.05 − (1.9 − 1) / 30 = 1.02
        assert!((stretch_factor(&pace(1.0, 30.0), secs(1.9)) - 1.02).abs() < 1e-6);
        assert_eq!(stretch_factor(&pace(2.0, 30.0), secs(0.0)), 1.05);
    }

    #[test]
    fn at_normal_speed_the_middle_of_the_audio_is_unchanged() {
        let x = noise(CHUNK * 3);
        let y = run(&x, |_| 1.0);
        assert!(y.len() >= x.len() && y.len() < x.len() + 720, "{}", y.len());
        for i in 720..x.len() - 720 {
            assert!((x[i] - y[i]).abs() < 1e-3, "{i}: {} {}", x[i], y[i]);
        }
    }

    #[test]
    fn slowing_makes_it_longer_without_changing_the_pitch() {
        let x = sine(CHUNK * 4, 200.0);
        let y = run(&x, |_| 1.05);
        let grown = y.len() as f64 / x.len() as f64;
        assert!((grown - 1.05).abs() < 0.01, "{grown}");
        let crossings = |v: &[f32]| v.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let hz = |v: &[f32]| crossings(v) as f64 * RATE as f64 / v.len() as f64;
        assert!((hz(&y) - hz(&x)).abs() < 2.0, "{} {}", hz(&y), hz(&x));
    }

    #[test]
    fn changing_the_factor_mid_stream_does_not_make_the_waveform_jump() {
        let x = sine(CHUNK * 4, 200.0);
        let y = run(&x, |i| if i == 1 || i == 2 { 1.05 } else { 1.0 });
        // 200 Hz・振幅 0.5 の正弦波が、1 標本で変わる最大の量。
        let step = 0.5 * std::f32::consts::TAU * 200.0 / RATE as f32;
        for (i, w) in y[720..y.len() - 720].windows(2).enumerate() {
            assert!((w[1] - w[0]).abs() <= step * 1.5, "{i}: {} {}", w[0], w[1]);
        }
    }

    #[test]
    fn audio_shorter_than_the_window_is_not_lost() {
        let x = sine(200, 200.0);
        let mut s = stretcher();
        let mut out = s.push(&x, 1.0);
        out.extend(s.finish());
        assert_eq!(out, x);
    }
}
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib speech_stretch`
Expected: コンパイルエラー(`Pace`・`stretch_factor`・`Stretcher` が無い)

- [ ] **Step 3: 実装する**

`Cargo.toml` の `[dependencies]` に足す:

```toml
# 読み上げが追いつかないときの引き伸ばし(Issue #703)。版を固定する。上げるときは差分を読む。
wsola = "=0.3.0"
```

`speech_stretch.rs` のテストの前に書く:

```rust
use crate::tts::engine::AudioData;
use rodio::{ChannelCount, SampleRate};
use std::time::Duration;
use wsola::TimeStretch;

/// 遅くする上限(長さの倍率)。
pub const MAX_STRETCH: f64 = 1.05;
/// 生成の速さに掛ける余裕。
const PACE_MARGIN: f64 = 1.05;

/// 再生を始めた後の、生成の進み具合。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// 直近の断片の、生成時間 ÷ 音声の長さ。
    pub ratio: f64,
    /// まだ作っていない音声の長さ。
    pub remaining: Duration,
    /// 1 断片の長さ。
    pub chunk: Duration,
}

/// ワーカーから再生へ渡す断片。
#[derive(Debug)]
pub struct SpeechPiece {
    pub audio: AudioData,
    /// 引き伸ばしの判断に使う。再生を始める前の分と、分からないときは `None`(等速)。
    pub pace: Option<Pace>,
}

/// 次の断片の長さを何倍にするか。`ahead` は、再生に渡してまだ鳴っていない長さ。
pub fn stretch_factor(pace: &Pace, ahead: Duration) -> f32 {
    let remaining = pace.remaining.as_secs_f64();
    if remaining <= 0.0 {
        return 1.0;
    }
    let spare = ahead.as_secs_f64() - pace.chunk.as_secs_f64();
    (pace.ratio * PACE_MARGIN - spare / remaining).clamp(1.0, MAX_STRETCH) as f32
}

/// 1 発話ぶんの引き伸ばし器。断片の境目をまたいで状態を持つ。
pub struct Stretcher {
    inner: TimeStretch,
    /// まだ何も出力していない間の入力。窓より短い音声を失わないため。
    unplayed: Option<Vec<f32>>,
}

impl Stretcher {
    pub fn new(channels: ChannelCount, sample_rate: SampleRate) -> Result<Self, String> {
        let inner = TimeStretch::new(sample_rate, channels).map_err(|e| e.to_string())?;
        Ok(Self {
            inner,
            unplayed: Some(Vec::new()),
        })
    }

    /// `factor` 倍の長さにして返す(1.0 は等速)。出力は 30〜40 ms 遅れる。
    pub fn push(&mut self, samples: &[f32], factor: f32) -> Vec<f32> {
        // wsola の tempo は速さの倍率(小さいほど長くなる)。
        self.inner.set_tempo(1.0 / factor);
        self.inner.push(samples);
        let out = self.pull();
        if !out.is_empty() {
            self.unplayed = None;
        } else if let Some(raw) = &mut self.unplayed {
            raw.extend_from_slice(samples);
        }
        out
    }

    /// 持ち越している残りを出し切る。
    pub fn finish(&mut self) -> Vec<f32> {
        self.inner.set_draining();
        let out = self.pull();
        match self.unplayed.take() {
            Some(raw) if out.is_empty() => raw,
            _ => out,
        }
    }

    fn pull(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; self.inner.min_output_buff_size()];
        while let Ok(n) = self.inner.pull(&mut buf) {
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        out
    }
}
```

(Task 2 で使うまで `dead_code` の警告が出る。`lib.rs` の `mod` 行の直前に `#[allow(dead_code)]` は付けず、Task 2 と同じコミットの前には clippy を実行しない。)

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test --lib speech_stretch`
Expected: 6 passed

- [ ] **Step 5: コミットする**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/lib.rs src-tauri/src/speech_stretch.rs
git commit -m "feat(tts): 読み上げを声の高さを変えずに引き伸ばす処理を追加する"
```

---

### Task 2: 再生の経路につなぐ

**Files:**
- Modify: `src-tauri/src/speech_source.rs`(先に溜まっている長さ)
- Modify: `src-tauri/src/sound.rs`(`speak` の入力と引き伸ばし)
- Modify: `src-tauri/src/tts/manager.rs`(`Progress::pace`、`SpeechOutput`、打ち切りの長さ、テストの偽の出力)

**Interfaces:**
- Consumes: Task 1 の `SpeechPiece`・`Pace`・`stretch_factor`・`Stretcher`・`MAX_STRETCH`
- Produces:
  - `SourceFeeder::ahead(&self) -> Duration`
  - `SpeechOutput::speak(&self, audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome`

- [ ] **Step 1: 失敗するテストを書く**

`speech_source.rs` の `mod tests`:

```rust
    #[test]
    fn ahead_counts_audio_not_yet_played_and_ignores_inserted_silence() {
        let (feeder, mut s) = streaming_source(stereo(), rate(24_000));
        assert_eq!(feeder.ahead(), Duration::ZERO);
        assert_eq!(s.next(), Some(0.0)); // 未着の間の無音は数えない
        assert_eq!(s.next(), Some(0.0));
        feeder.push(vec![0.1; 48_000]); // ステレオ 1 秒
        assert_eq!(feeder.ahead(), Duration::from_secs(1));
        for _ in 0..24_000 {
            s.next();
        }
        assert_eq!(feeder.ahead(), Duration::from_millis(500));
    }
```

`sound.rs` の `mod tests`:

```rust
    #[tokio::test]
    async fn pcm_is_stretched_only_when_it_is_behind() {
        use crate::speech_stretch::{Pace, SpeechPiece};
        use std::time::Duration;
        let piece = |pace| SpeechPiece {
            audio: AudioData::Pcm {
                sample_rate: 24_000,
                channels: 1,
                samples: vec![1_000; 48_000],
            },
            pace,
        };
        let behind = Pace {
            ratio: 2.0,
            remaining: Duration::from_secs(1_000),
            chunk: Duration::from_secs(2),
        };
        for (second, expect) in [(None, 96_000usize), (Some(behind), 98_400)] {
            let (p, cmds) = SoundPlayer::new_with_commands_for_test();
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            tx.send(piece(None)).unwrap();
            tx.send(piece(second)).unwrap();
            drop(tx);
            let speaking = tokio::spawn(async move { p.speak(rx).await });
            let (played, done) = tokio::task::spawn_blocking(move || {
                let Ok(Cmd::Speak { source, done }) =
                    cmds.recv_timeout(std::time::Duration::from_secs(5))
                else {
                    panic!("Speak が届かない");
                };
                // 未着の間の無音(0)は数えない。
                (source.filter(|s| *s != 0.0).count(), done)
            })
            .await
            .unwrap();
            drop(done);
            speaking.await.unwrap();
            assert!(
                played.abs_diff(expect) < 1_000,
                "second={second:?}: {played} (期待 {expect})"
            );
        }
    }
```

```rust
    #[tokio::test]
    async fn a_stopped_speech_does_not_play_what_the_stretcher_still_holds() {
        use crate::speech_stretch::SpeechPiece;
        let (p, cmds) = SoundPlayer::new_with_commands_for_test();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tx.send(SpeechPiece {
            audio: AudioData::Pcm {
                sample_rate: 24_000,
                channels: 1,
                samples: vec![1_000; 48_000],
            },
            pace: None,
        })
        .unwrap();
        let speaking = tokio::spawn(async move { p.speak(rx).await });
        let (source, done) = tokio::task::spawn_blocking(move || {
            let Ok(Cmd::Speak { source, done }) =
                cmds.recv_timeout(std::time::Duration::from_secs(5))
            else {
                panic!("Speak が届かない");
            };
            (source, done)
        })
        .await
        .unwrap();
        assert!(done.send(SpeakOutcome::Stopped).is_ok());
        assert_eq!(speaking.await.unwrap(), SpeakOutcome::Stopped);
        drop(tx);
        let played = source.filter(|s| *s != 0.0).count();
        assert!(played < 48_000, "残りを出し切っている: {played}");
    }
```

同じ `mod tests` の `a_bad_later_chunk_stops_the_speech_and_fails` は、送る値を `SpeechPiece { audio: …, pace: None }` に包む。

`tts/manager.rs` の `mod tests`:

- 偽の出力 4 つ(`FakeOutput`・`HangingOutput`・`RaceOutput`・`ScriptOutput`)の `speak` の引数を `UnboundedReceiver<SpeechPiece>` にし、中身は `a.audio` を見る。
- `ScriptOutput` に `paces: Mutex<Vec<Option<Pace>>>` を足し、受け取るたびに `a.pace` を積む(`Script::new` で `paces: Default::default()`)。積むのは、`Out::Audio` を送る前。
- `the_playback_timeout_is_the_audio_length_plus_a_margin_and_has_a_fallback` の期待値を、`Duration::from_millis(1250)` から `Duration::from_millis(1300)` にする(1 秒 × 1.05 + 250 ms)。
- テストを足す:

```rust
    #[test]
    fn the_pace_uses_the_last_three_chunks() {
        let mut p = Progress::default();
        assert_eq!(p.pace(), None);
        for render in [2_000, 500, 500, 500] {
            p.add(&chunk("x", 1_000, 10_000, Some(render)));
        }
        assert_eq!(
            p.pace(),
            Some(Pace {
                ratio: 0.5,
                remaining: Duration::from_secs(6),
                chunk: Duration::from_secs(1),
            })
        );
    }

    #[tokio::test]
    async fn pieces_get_a_pace_only_after_playback_starts() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("c1".into()));
        job.send("c2", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Audio("c2".into()));
        let paces = s.ctx.output.paces.lock().unwrap().clone();
        assert_eq!(
            paces,
            vec![
                None,
                Some(Pace {
                    ratio: 0.5,
                    remaining: Duration::from_secs(1),
                    chunk: Duration::from_secs(1),
                }),
            ]
        );
        w.abort();
    }
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd src-tauri && cargo test --lib tts::manager`
Expected: コンパイルエラー(`ahead`・`pace`・`SpeechPiece` を受ける `speak` が無い)

- [ ] **Step 3: 実装する**

`speech_source.rs`:

- `use std::sync::atomic::{AtomicU64, Ordering};` と `use std::sync::Arc;` を足す。
- 共有の数え手を作る:

```rust
/// 渡した標本と、鳴らした標本の数(差し込んだ無音は含めない)。
#[derive(Default)]
struct Counts {
    pushed: AtomicU64,
    played: AtomicU64,
}
```

- `SourceFeeder` を `{ tx: mpsc::Sender<Vec<f32>>, counts: Arc<Counts>, per_second: u64 }` にする。`per_second` は `u64::from(sample_rate.get()) * u64::from(channels.get())`。`push` は `counts.pushed.fetch_add(samples.len() as u64, Ordering::Relaxed)` の後に送る。次を足す:

```rust
    /// 渡したのに、まだ鳴っていない長さ。
    pub fn ahead(&self) -> Duration {
        let pushed = self.counts.pushed.load(Ordering::Relaxed);
        let played = self.counts.played.load(Ordering::Relaxed);
        Duration::from_secs_f64(pushed.saturating_sub(played) as f64 / self.per_second as f64)
    }
```

- `StreamingSource` に `counts: Arc<Counts>` を足し、`next` で実際の標本を返すとき(`self.pos += 1;` の後)に `self.counts.played.fetch_add(1, Ordering::Relaxed);` する。無音を返す経路では数えない。

`sound.rs`:

- `use crate::speech_stretch::{stretch_factor, SpeechPiece, Stretcher};`
- `decode_chunk` を、引き伸ばしも行う関数に置き換える:

```rust
/// 断片をデコードし、内蔵エンジンの PCM は引き伸ばし器に通す。音声コールバックではなく、専用のスレッドで行う。
async fn prepare_piece(
    piece: SpeechPiece,
    mut stretcher: Option<Stretcher>,
    ahead: std::time::Duration,
) -> Result<(Samples, Option<Stretcher>), String> {
    tokio::task::spawn_blocking(move || {
        let pcm = matches!(piece.audio, AudioData::Pcm { .. });
        let (channels, rate, samples) = to_samples(piece.audio)?;
        if !pcm {
            return Ok(((channels, rate, samples), stretcher));
        }
        let factor = piece.pace.map_or(1.0, |p| stretch_factor(&p, ahead));
        let mut s = match stretcher.take() {
            Some(s) => s,
            None => Stretcher::new(channels, rate)?,
        };
        let out = s.push(&samples, factor);
        Ok(((channels, rate, out), Some(s)))
    })
    .await
    .unwrap_or_else(|_| Err("デコード処理が中断しました".into()))
}
```

- `speak` の引数を `mut input: UnboundedReceiver<SpeechPiece>` にする。最初の断片は `prepare_piece(first, None, Duration::ZERO)`、以降は `prepare_piece(piece, stretcher.take(), feeder.ahead())` を使い、返った `Option<Stretcher>` を持ち続ける。入力が閉じたら、`drop(feeder)` の前に残りを出し切る:

```rust
        if let Some(mut s) = stretcher.take() {
            feeder.push(s.finish());
        }
        drop(feeder);
```

停止・失敗で抜ける経路では、`finish` を呼ばない(残りは鳴らさず捨てる)。形式が変わったときの失敗の扱いは、今のまま。

`tts/manager.rs`:

- `use crate::speech_stretch::{Pace, SpeechPiece, MAX_STRETCH};`。`AudioData` の `use` は、使わなくなれば外す。
- `Progress` に `recent: VecDeque<(Duration, Duration)>`(生成時間、音声の長さ。最大 3 個)を足し、`add` で両方があるときに積んで、3 個を超えたら先頭を捨てる。次を足す:

```rust
    /// 再生を始めた後の、引き伸ばしの判断材料。長さや生成時間が分からなければ `None`。
    fn pace(&self) -> Option<Pace> {
        let total = self.total?;
        if self.unknown_length || self.unmeasured {
            return None;
        }
        let render: Duration = self.recent.iter().map(|(render, _)| *render).sum();
        let audio: Duration = self.recent.iter().map(|(_, audio)| *audio).sum();
        if audio.is_zero() {
            return None;
        }
        Some(Pace {
            ratio: render.as_secs_f64() / audio.as_secs_f64(),
            remaining: total.saturating_sub(self.buffered),
            chunk: self.recent.back()?.1,
        })
    }
```

- `playback_timeout` の `Some(d) => d + self.playback_margin` を `Some(d) => d.mul_f64(MAX_STRETCH) + self.playback_margin` にし、コメントに「引き伸ばすと最大 1.05 倍になる」を足す。
- `SpeechOutput::speak` と `SoundPlayer` の実装の引数を `UnboundedReceiver<SpeechPiece>` にする。
- 断片を渡すところを、次にする:

```rust
            Event::Chunk(Some(chunk)) => {
                progress.add(&chunk);
                if let Some(tx) = &audio_tx {
                    // 再生を始める前の分は、引き伸ばさない。
                    let pace = if playing.is_some() {
                        progress.pace()
                    } else {
                        None
                    };
                    let _ = tx.send(SpeechPiece {
                        audio: chunk.audio,
                        pace,
                    });
                }
            }
```

- [ ] **Step 4: 通ることを確認する**

Run: `cd src-tauri && cargo test`
Expected: 失敗 0

Run: `cd src-tauri && cargo +stable fmt --all --check && cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`
Expected: 指摘なし

Run: `cd src-tauri && for i in $(seq 1 20); do cargo test --lib -q speech || break; done`
Expected: 20 回とも成功

- [ ] **Step 5: コミットする**

```bash
git add src-tauri/src/speech_source.rs src-tauri/src/sound.rs src-tauri/src/tts/manager.rs
git commit -m "feat(tts): 生成が追いつかないときに読み上げを少し遅く再生する"
```

---

### Task 3: 文書

**Files:**
- Modify: `docs/superpowers/specs/2026-11-30-issue-703-streaming-speech-design.md`
- Modify: `CLAUDE.md`

- [ ] **Step 1: 元の設計書を直す**

§5 の「鳴り始めた後に、安全係数ぶんより遅くなったら、無音が入って続く。打ち切らず、溜め直しもしない。」を、次にする:

```text
- 鳴り始めた後に追いつかなくなりそうなときは、最大 5% ゆっくり再生して埋める(`2026-11-30-speech-adaptive-tempo-design.md`)。足りなければ無音が入って続く。打ち切らず、溜め直しもしない。
```

§7 の「全体の長さ + 5 秒」を「全体の長さ × 1.05 + 5 秒」にする。

- [ ] **Step 2: `CLAUDE.md` の `tts/` の記述を直す**

「再生は、残りの生成が追いつく量(`Progress::ready`、安全係数 `START_SAFETY`)が溜まってから始める。」の後に足す:

```text
鳴り始めた後に追いつかなくなりそうなら、内蔵エンジンの PCM は、声の高さを変えずに最大 5% ゆっくりする(`speech_stretch.rs`、`wsola =0.3.0`。倍率は、再生の準備側が音源の「先に溜まっている長さ」と断片に添えた `Pace` から決める。内蔵の発話は等速でも必ず引き伸ばし器を通し、WAV は通さない。設計は `docs/superpowers/specs/2026-11-30-speech-adaptive-tempo-design.md`)。
```

再生の打ち切りの「音声の長さ + 5 秒」を「音声の長さ × 1.05 + 5 秒」にする。

- [ ] **Step 3: コミットする**

```bash
git add CLAUDE.md docs/superpowers/specs/2026-11-30-issue-703-streaming-speech-design.md
git commit -m "docs(tts): 追いつかないときの低速再生を反映する"
```

---

### Task 4: Pixel のデバッグ版で確かめる

**Files:** なし(コードは変えない。計測用の一時ログは、ビルド後に戻す)

- [ ] **Step 1: 一時ログを足してビルドし、入れる**

`sound.rs` の `prepare_piece` で、倍率が 1.0 を超えたら `eprintln!("TS703 stretch factor={factor:.3} ahead={:.2}", ahead.as_secs_f64())` を出す。既存の計測ログ(開始・断片ごとの生成時間)も足す。`src-tauri` で Android の arm64 デバッグ APK をビルドし(JDK 21、NDK r27c、`ANDROID_NDK_ROOT` を指定、メモリ上限つき。開始前に空きとスワップを確かめる)、libc++ と 16KB の検査を通してから `adb install -r` する。ビルド後にソースを `git checkout` で戻す。

- [ ] **Step 2: 合成を続けて測る**

利用者にロック解除を頼み、普段使いのアプリを止めてよいか確かめてから、長文を繰り返し流して録音する(15 分または熱の状態 2 まで)。

Expected: 録音に、差し込まれた無音がないこと(再生にかかった時間と、引き伸ばし後の長さが合う)。遅くした回数と倍率を数える。生成の速さが、前回の測定と比べて悪化していないこと。

- [ ] **Step 3: 一時ログのない版を入れ直し、利用者に聞いてもらう**

Expected: 利用者が、聞こえ方に問題がないと答える。
