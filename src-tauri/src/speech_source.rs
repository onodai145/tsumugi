//! 読み上げの 1 発話ぶんの音源(Issue #703)。断片を後から足せる。次の断片が未着の間は無音を出して終わらず、
//! 入力(`SourceFeeder`)が閉じられて残りを出し切ったら終わる。

use rodio::{ChannelCount, SampleRate, Source};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

/// 渡した標本と、鳴らした標本の数(差し込んだ無音は含めない)。
#[derive(Default)]
struct Counts {
    pushed: AtomicU64,
    played: AtomicU64,
}

/// 断片の入れ口。drop すると入力が閉じる。
pub struct SourceFeeder {
    tx: mpsc::Sender<Vec<f32>>,
    counts: Arc<Counts>,
    /// 1 秒ぶんの標本の数(全チャンネル)。
    per_second: u64,
}

impl SourceFeeder {
    /// `samples` の長さは、チャンネル数の倍数。
    pub fn push(&self, samples: Vec<f32>) {
        self.counts
            .pushed
            .fetch_add(samples.len() as u64, Ordering::Relaxed);
        // 再生側が先に捨てられていても構わない(停止されたとき)。
        let _ = self.tx.send(samples);
    }

    /// 渡したのに、まだ鳴っていない長さ。
    pub fn ahead(&self) -> Duration {
        let pushed = self.counts.pushed.load(Ordering::Relaxed);
        let played = self.counts.played.load(Ordering::Relaxed);
        Duration::from_secs_f64(pushed.saturating_sub(played) as f64 / self.per_second as f64)
    }
}

/// `spent` を最初に確保しておく数(1 断片 ≒ 1 秒なので、これを超える発話はまれ)。
const SPENT_CAPACITY: usize = 256;

pub struct StreamingSource {
    rx: mpsc::Receiver<Vec<f32>>,
    current: Vec<f32>,
    /// `current` の、次に出す位置。
    pos: usize,
    /// 出し終えた断片。音が鳴っている間は解放しないよう、音源を捨てるまで持っておく。音源は rodio が
    /// 音声コールバックの中で捨てるので、解放は発話の終わりにまとめて起きる(合計は発話 1 つぶんで、
    /// 全体を 1 つのバッファで持つのと同じ)。
    spent: Vec<Vec<f32>>,
    /// 出しかけの無音フレームの残り。ステレオで、左右がずれないようにする。
    silence_left: u16,
    channels: ChannelCount,
    sample_rate: SampleRate,
    counts: Arc<Counts>,
}

pub fn streaming_source(
    channels: ChannelCount,
    sample_rate: SampleRate,
) -> (SourceFeeder, StreamingSource) {
    let (tx, rx) = mpsc::channel();
    let counts = Arc::new(Counts::default());
    (
        SourceFeeder {
            tx,
            counts: counts.clone(),
            per_second: u64::from(sample_rate.get()) * u64::from(channels.get()),
        },
        StreamingSource {
            counts,
            rx,
            current: Vec::new(),
            pos: 0,
            spent: Vec::with_capacity(SPENT_CAPACITY),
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
            if let Some(&s) = self.current.get(self.pos) {
                self.pos += 1;
                self.counts.played.fetch_add(1, Ordering::Relaxed);
                return Some(s);
            }
            match self.rx.try_recv() {
                Ok(chunk) => {
                    let done = std::mem::replace(&mut self.current, chunk);
                    self.spent.push(done);
                    self.pos = 0;
                }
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

    #[test]
    fn silence_is_inserted_in_whole_frames_so_stereo_channels_do_not_swap() {
        let (feeder, mut s) = streaming_source(stereo(), rate(24_000));
        assert_eq!(s.next(), Some(0.0)); // 無音フレームの左
        feeder.push(vec![0.5, -0.5]); // 左フレームの途中で届いても、
        assert_eq!(s.next(), Some(0.0)); // 無音フレームの右を先に出し切る
        assert_eq!(s.next(), Some(0.5));
        assert_eq!(s.next(), Some(-0.5));
    }

    /// 音声コールバックの中で解放しないよう、出し終えた断片は音源を捨てるまで持っておく。
    #[test]
    fn finished_chunks_are_kept_until_the_source_is_dropped() {
        let (feeder, mut s) = streaming_source(mono(), rate(24_000));
        for v in [0.1, 0.2, 0.3] {
            feeder.push(vec![v; 3]);
        }
        for _ in 0..9 {
            s.next();
        }
        let kept: usize = s.spent.iter().map(Vec::len).sum();
        assert_eq!(kept, 6, "出し終えた 2 断片を、まだ解放していない");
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
        let whole = render(1);
        assert!(
            whole.iter().filter(|s| s.abs() > 0.01).count() > 8_000,
            "実際に音が出ている(空どうしの一致ではない)"
        );
        assert_eq!(whole, render(8));
    }
}
