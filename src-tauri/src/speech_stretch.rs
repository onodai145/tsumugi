//! 読み上げが追いつかないときに、声の高さを変えずに少し遅くする(Issue #703)。

use crate::tts::engine::AudioData;
use rodio::{ChannelCount, SampleRate};
use std::time::Duration;
use wsola::TimeStretch;

/// 遅くする上限(長さの倍率)。聞き比べで 10% は気にならず、実機で途切れた回は 10% で足りる計算だった。
pub const MAX_STRETCH: f64 = 1.10;
/// 生成の速さに掛ける余裕。
const PACE_MARGIN: f64 = 1.05;

/// 再生を始めた後の、生成の進み具合。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// 直近の断片の、生成時間 ÷ 音声の長さ。
    pub ratio: f64,
    /// ワーカーがまだ受け取っていない音声の長さ(先読みした項目では、生成済みでも残りに数える)。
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

/// 次の断片の長さを何倍にするか。`ahead` は、まだ鳴っていない長さ(今渡す断片を含む)。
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
        assert_eq!(
            stretch_factor(&pace(2.0, 0.0), secs(0.0)),
            1.0,
            "残りがない"
        );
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
        assert_eq!(stretch_factor(&pace(2.0, 30.0), secs(0.0)), 1.10);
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
        let y = run(&x, |_| 1.10);
        let grown = y.len() as f64 / x.len() as f64;
        assert!((grown - 1.10).abs() < 0.01, "{grown}");
        let crossings = |v: &[f32]| v.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let hz = |v: &[f32]| crossings(v) as f64 * RATE as f64 / v.len() as f64;
        assert!((hz(&y) - hz(&x)).abs() < 2.0, "{} {}", hz(&y), hz(&x));
    }

    #[test]
    fn changing_the_factor_mid_stream_does_not_make_the_waveform_jump() {
        let x = sine(CHUNK * 4, 200.0);
        let y = run(&x, |i| if i == 1 || i == 2 { 1.10 } else { 1.0 });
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
