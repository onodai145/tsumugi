//! 読み上げのワーカー(Issue #625)。キューと状態を持つ `SpeechManager` と、
//! 「取り出す → 断片を生成しながら再生 → 完了待ち → 次へ」を繰り返すループ(Issue #703)。
//! エンジン・出力・設定・イベント送信は `WorkerContext` の裏に隠し、Tauri なしで単体テストできる。

use super::engine::{DirectSpeech, SpeechChunk, SpeechEngine};
use super::queue::{PushOutcome, SpeechItem, SpeechQueue};
use crate::domain::{SpeechEngineKind, SpeechSettings, UiMessage};
use crate::error::{Error, Result};
use crate::speech_lane::SpeakOutcome;
use crate::speech_stretch::{Pace, SpeechPiece, MAX_STRETCH};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::sync::{oneshot, watch, Notify};
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// 連続でこの回数、合成に失敗したら、エンジンに繋がらない状態(`Error`)とみなして待ち項目を捨てる。
pub const FAIL_THRESHOLD: u32 = 3;
/// 音声の長さに足す余白。この時間を過ぎても再生が終わらなければ、出力が壊れたとみなして打ち切る。
pub const PLAYBACK_MARGIN: std::time::Duration = std::time::Duration::from_secs(5);
/// WAV の長さが読めなかったときの、再生の待ち時間の上限。
pub const FALLBACK_PLAYBACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// 自分で鳴らすエンジンは音声の長さが分からないので、読み上げが始まってから、1 文字あたりこの秒数(÷ 話速)で
/// 打ち切りの上限を見積もる(espeak-ng の漢字は 1 文字に約 0.74 秒かかる)。
pub const DIRECT_SECS_PER_CHAR: f64 = 1.0;
/// 自分で鳴らすエンジンの読み上げが始まるまで(他のクライアントの読み上げを待つ間)の上限。
pub const DIRECT_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);
/// 自分で鳴らすエンジンに停止を伝えてから、戻るのを待つ上限。
pub const DIRECT_STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
/// 設定画面の「試し聞き」を積むときの擬似カラム ID(実在のカラムの待ち項目とは混ざらない)。
/// この項目の失敗は、連続回数を待たずに知らせる。
pub const TEST_COLUMN_ID: &str = "__test__";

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
    /// 直近の断片の(生成時間、音声の長さ)。引き伸ばしの判断に使う。
    recent: VecDeque<(std::time::Duration, std::time::Duration)>,
}

/// 引き伸ばしの判断に使う、直近の断片の数。
const PACE_WINDOW: usize = 3;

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
        if let (Some(render), Some(audio)) = (c.render_time, c.duration) {
            self.recent.push_back((render, audio));
            if self.recent.len() > PACE_WINDOW {
                self.recent.pop_front();
            }
        }
    }

    /// 再生を始めた後の、引き伸ばしの判断材料。長さや生成時間が分からなければ `None`。
    fn pace(&self) -> Option<Pace> {
        let total = self.total?;
        if self.unknown_length || self.unmeasured {
            return None;
        }
        let render: std::time::Duration = self.recent.iter().map(|(render, _)| *render).sum();
        let audio: std::time::Duration = self.recent.iter().map(|(_, audio)| *audio).sum();
        if audio.is_zero() {
            return None;
        }
        Some(Pace {
            ratio: render.as_secs_f64() / audio.as_secs_f64(),
            remaining: total.saturating_sub(self.buffered),
            chunk: self.recent.back()?.1,
        })
    }

    fn has_audio(&self) -> bool {
        self.chunks > 0
    }

    /// 生成の途中で再生を始めてよいか。残りの生成が再生に追いつく量が溜まったら `true`。
    /// `r` = 生成時間 ÷ 音声の長さ × 安全係数、`B` = 溜まった長さ、`R` = 残り、`d` = 1 断片の長さ(受け取った断片の平均)。
    /// `B >= max(r - 1, 0) × R + d`。`d` は、断片が、再生がその断片の先頭に届く前にできていないといけないぶん。
    fn ready(&self) -> bool {
        let Some(total) = self.total else {
            return false;
        };
        if self.unknown_length || self.unmeasured || self.buffered.is_zero() {
            return false;
        }
        let r = self.render_time.as_secs_f64() / self.buffered.as_secs_f64() * START_SAFETY;
        let remaining = total.saturating_sub(self.buffered).as_secs_f64();
        let buffered = self.buffered.as_secs_f64();
        let chunk = buffered / self.chunks as f64;
        buffered >= (r - 1.0).max(0.0) * remaining + chunk
    }

    /// 発話全体の長さ。分からなければ `None`。
    fn total(&self) -> Option<std::time::Duration> {
        self.total
            .or_else(|| (self.has_audio() && !self.unknown_length).then_some(self.buffered))
    }
}

/// 読み上げの状態(設定画面に見せる)。状態が変わったときだけ `SpeechStatusChanged` で通知する。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SpeechStatus {
    /// まだ一度も合成していない。
    Unknown,
    /// 直近の合成が成功した。
    Ok,
    /// 連続して合成に失敗している。
    Error { message: UiMessage },
}

/// 合成した音声の出力先。本番は `SoundPlayer` の読み上げレーン。
#[async_trait]
pub trait SpeechOutput: Send + Sync {
    /// 断片を受け取りながら再生して、終わる(または止められる・失敗する)まで待つ。
    async fn speak(&self, audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome;
    /// 再生中の読み上げを止める。
    fn stop(&self);
}

#[async_trait]
impl SpeechOutput for crate::sound::SoundPlayer {
    async fn speak(&self, audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome {
        crate::sound::SoundPlayer::speak(self, audio).await
    }
    fn stop(&self) {
        self.stop_speech();
    }
}

/// ワーカーが外の世界を見るための窓口。本番は `runtime::AppContext`(`AppHandle` 経由)、テストは偽の実装。
pub trait WorkerContext: Send + Sync {
    fn settings(&self) -> SpeechSettings;
    fn engine(&self, settings: &SpeechSettings) -> Result<Arc<dyn SpeechEngine>>;
    fn output(&self) -> Arc<dyn SpeechOutput>;
    fn emit_status(&self, status: SpeechStatus);
}

struct State {
    queue: SpeechQueue,
    status: SpeechStatus,
    /// 連続した合成の失敗回数。成功で 0 に戻る。
    failures: u32,
}

/// キューと状態。`AppState.speech` に常駐する(依存を持たないので `AppState::new` のシグネチャは変わらない)。
pub struct SpeechManager {
    state: Mutex<State>,
    wake: Notify,
    /// `stop_all` のたびに増える世代。合成中に停止されたかを、合成の前後の差で検出する。
    epoch: AtomicU64,
    /// 音声の長さに足す、再生の待ち時間の余白(テストで短くできる)。
    playback_margin: std::time::Duration,
    /// `stop_all` で、再生を待っているワーカーを起こす(`wait_stopped`)。
    stopped: Notify,
    /// 自分で鳴らすエンジンが読み上げ中か(`stop_and_wait`)。
    direct_active: watch::Sender<bool>,
    /// 自分で鳴らすエンジンの読み上げが始まるまでの上限(テストで短くできる)。
    direct_wait: std::time::Duration,
}

impl Default for SpeechManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SpeechManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State {
                queue: SpeechQueue::new(),
                status: SpeechStatus::Unknown,
                failures: 0,
            }),
            wake: Notify::new(),
            epoch: AtomicU64::new(0),
            playback_margin: PLAYBACK_MARGIN,
            stopped: Notify::new(),
            direct_active: watch::Sender::new(false),
            direct_wait: DIRECT_WAIT_LIMIT,
        }
    }

    #[cfg(test)]
    fn with_direct_wait(mut self, limit: std::time::Duration) -> Self {
        self.direct_wait = limit;
        self
    }

    #[cfg(test)]
    fn with_playback_margin(mut self, margin: std::time::Duration) -> Self {
        self.playback_margin = margin;
        self
    }

    /// 再生の完了を待つ上限。音声の長さ(引き伸ばすと最大 `MAX_STRETCH` 倍)+ 余白。長さが分からなければ既定の上限。
    fn playback_timeout(&self, total: Option<std::time::Duration>) -> std::time::Duration {
        match total {
            Some(d) => d.mul_f64(MAX_STRETCH) + self.playback_margin,
            None => FALLBACK_PLAYBACK_TIMEOUT,
        }
    }

    /// 自分で鳴らすエンジンの、打ち切りの上限。文字数 × 1 文字の秒数 ÷ 話速 + 余白。
    fn direct_timeout(&self, text: &str, speed: f32) -> std::time::Duration {
        let secs = text.chars().count() as f64 * DIRECT_SECS_PER_CHAR / f64::from(speed.max(0.1));
        std::time::Duration::from_secs_f64(secs) + self.playback_margin
    }

    /// 待ち行列に積み、ワーカーを起こす。
    pub fn enqueue(&self, item: SpeechItem, column_limit: usize) -> PushOutcome {
        let outcome = self.state.lock().unwrap().queue.push(item, column_limit);
        if matches!(outcome, PushOutcome::Accepted { .. }) {
            // 起きているワーカーがいなくても、許可証が残るので、次の `notified()` はすぐ返る。
            self.wake.notify_one();
        }
        outcome
    }

    /// 指定カラムの待ち項目を消す。再生中・合成中の1件は止めない。
    pub fn remove_column(&self, column_id: &str) -> usize {
        let removed = self.state.lock().unwrap().queue.remove_column(column_id);
        if removed > 0 {
            // 先読みした項目が消えていないかを、ワーカーに確かめさせる。
            self.wake.notify_one();
        }
        removed
    }

    /// 待ち項目をすべて消し、合成中の項目の音声を捨てさせる(世代を進める)。再生中の音声は、呼び出し側が
    /// `SpeechOutput::stop` で止める。
    pub fn stop_all(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.state.lock().unwrap().queue.clear();
        self.stopped.notify_waiters();
    }

    /// アプリの終了用。止めてから、自分で鳴らすエンジンが取り消しを送り終えるまで、`limit` を上限に待つ
    /// (このエンジンは、アプリが終わっても読み続ける。他のエンジンはプロセスと一緒に止まる)。
    pub async fn stop_and_wait(&self, limit: std::time::Duration) {
        self.stop_all();
        let mut active = self.direct_active.subscribe();
        let _ = tokio::time::timeout(limit, active.wait_for(|a| !*a)).await;
    }

    /// `epoch` の後に `stop_all` が呼ばれる(世代が進む)まで待つ。すでに進んでいれば、すぐ戻る。
    async fn wait_stopped(&self, epoch: u64) {
        loop {
            // 先に待ち受けを登録してから世代を見る(確認と待機の間に `stop_all` が入っても、取りこぼさない)。
            let notified = self.stopped.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.epoch() != epoch {
                return;
            }
            notified.await;
        }
    }

    pub fn status(&self) -> SpeechStatus {
        self.state.lock().unwrap().status.clone()
    }

    fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn pop(&self) -> Option<SpeechItem> {
        self.state.lock().unwrap().queue.pop()
    }

    /// 次に取り出す項目の写し(取り出さない)。
    fn peek(&self) -> Option<SpeechItem> {
        self.state.lock().unwrap().queue.peek().cloned()
    }

    #[cfg(test)]
    fn pop_for_test(&self) -> Option<SpeechItem> {
        self.pop()
    }

    /// 他モジュールのテストから、待ち項目を1件取り出す(`pop_for_test` は同モジュール専用)。
    #[cfg(test)]
    pub(crate) fn pop_for_command_test(&self) -> Option<SpeechItem> {
        self.pop()
    }

    /// 合成に成功した。状態が `Ok` に変わったら、通知すべき新しい状態を返す。
    fn record_success(&self) -> Option<SpeechStatus> {
        let mut s = self.state.lock().unwrap();
        s.failures = 0;
        if s.status == SpeechStatus::Ok {
            return None;
        }
        s.status = SpeechStatus::Ok;
        Some(SpeechStatus::Ok)
    }

    /// 合成に失敗した。連続失敗が閾値に達して `Error` に変わったら、新しい状態を返し、待ち項目を捨てる。
    /// `report_now`(試し聞き)は、閾値の前でも、同じ状態でも、理由を返す(待ち項目は閾値まで残す)。
    fn record_failure(&self, message: UiMessage, report_now: bool) -> Option<SpeechStatus> {
        let mut s = self.state.lock().unwrap();
        s.failures = s.failures.saturating_add(1);
        let reached = s.failures >= FAIL_THRESHOLD;
        if !reached && !report_now {
            return None;
        }
        if reached {
            s.queue.clear();
        }
        let next = SpeechStatus::Error { message };
        // 既に `Error` なら、通知は出さない(文面は失敗のたびに変わりうるので、種類で比べる)。最新の文面は保持する。
        let already_error = matches!(s.status, SpeechStatus::Error { .. });
        s.status = next.clone();
        if already_error && !report_now {
            None
        } else {
            Some(next)
        }
    }
}

/// エンジンの設定のうち、生成結果が変わるもの。
type EngineKey = (SpeechEngineKind, String);

fn engine_key(s: &SpeechSettings) -> EngineKey {
    (s.engine, s.external_url.clone())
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
    fn start(engine: Arc<dyn SpeechEngine>, settings: &SpeechSettings, item: SpeechItem) -> Self {
        let (sink, rx) = mpsc::unbounded_channel();
        let job = item.clone();
        let task = tokio::spawn(async move {
            engine
                .synthesize_stream(&job.text, &job.voice_id, &job.params, sink)
                .await
        });
        Self {
            item,
            engine_key: engine_key(settings),
            rx,
            task,
        }
    }

    fn matches(&self, item: &SpeechItem, key: &EngineKey) -> bool {
        self.item == *item && self.engine_key == *key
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

fn fail(mgr: &SpeechManager, ctx: &dyn WorkerContext, item: &SpeechItem, e: &Error) {
    log::warn!("読み上げ: 合成に失敗しました: {e}");
    if let Some(st) = mgr.record_failure(e.into(), item.column_id == TEST_COLUMN_ID) {
        ctx.emit_status(st);
    }
}

enum Event {
    Stopped,
    Chunk(Option<SpeechChunk>),
    Played(SpeakOutcome),
    TimedOut,
    Wake,
}

/// 自分で鳴らすエンジンで 1 件を話し終えるまで待つ。停止か打ち切りでは、エンジンに停止を伝えて、
/// `DIRECT_STOP_GRACE` だけ戻るのを待つ(戻らなければ future を捨てる)。
async fn speak_direct(
    mgr: &SpeechManager,
    ctx: &dyn WorkerContext,
    engine: &dyn DirectSpeech,
    item: &SpeechItem,
    epoch: u64,
) {
    /// drop(戻る・future を捨てる・panic)で、読み上げ中の印を下ろす。
    struct Active<'a>(&'a watch::Sender<bool>);
    impl Drop for Active<'_> {
        fn drop(&mut self) {
            self.0.send_replace(false);
        }
    }
    mgr.direct_active.send_replace(true);
    let _active = Active(&mgr.direct_active);
    let (stop_tx, stop_rx) = oneshot::channel();
    let (started_tx, mut started_rx) = oneshot::channel();
    let speak = engine.speak(
        &item.text,
        &item.voice_id,
        &item.params,
        started_tx,
        stop_rx,
    );
    tokio::pin!(speak);
    // 始まるまでは順番待ちの上限で、始まったら本文の長さで打ち切る。
    let deadline = tokio::time::sleep(mgr.direct_wait);
    tokio::pin!(deadline);
    let mut waiting = true;
    let timed_out = loop {
        tokio::select! {
            biased;
            _ = mgr.wait_stopped(epoch) => break false,
            r = &mut speak => {
                match r {
                    Ok(()) => {
                        if let Some(st) = mgr.record_success() {
                            ctx.emit_status(st);
                        }
                    }
                    Err(e) => fail(mgr, ctx, item, &e),
                }
                return;
            }
            begun = &mut started_rx, if waiting => {
                waiting = false;
                // 知らせずに送り手が捨てられた場合は、順番待ちの上限のままにする。
                if begun.is_ok() {
                    let limit = mgr.direct_timeout(&item.text, item.params.speed_scale);
                    deadline.as_mut().reset(Instant::now() + limit);
                }
            }
            _ = &mut deadline => break true,
        }
    };
    let _ = stop_tx.send(());
    // 停止の後の結果は、成否に数えない(打ち切りは、下で失敗として数える)。
    let _ = tokio::time::timeout(DIRECT_STOP_GRACE, speak).await;
    if timed_out {
        log::warn!("読み上げ: 読み上げが終わらないため中断しました");
        let message = UiMessage::SpeechOsFailed {
            detail: "timeout".into(),
        };
        fail(mgr, ctx, item, &message.into());
    }
}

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
    let epoch = mgr.epoch();
    // 全体・カラムのオン・オフは、積む前(`enqueue_note_core`)と、オフにしたとき(`stop_all` /
    // `remove_column`)に処理済み。ここで `enabled` を見ないのは、設定画面の「試し聞き」を、
    // 全体スイッチがオフでも鳴らすため。
    let settings = ctx.settings();
    let key = engine_key(&settings);
    let engine = match ctx.engine(&settings) {
        Ok(e) => e,
        Err(e) => {
            *prefetch = None;
            fail(mgr, ctx, &item, &e);
            return;
        }
    };
    if let Some(direct) = engine.direct() {
        *prefetch = None;
        speak_direct(mgr, ctx, direct, &item, epoch).await;
        return;
    }
    let ready = prefetch.take().filter(|g| g.matches(&item, &key));
    let mut generation = match ready {
        Some(g) => g,
        None => Generation::start(engine, &settings, item),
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
            // 再生中に待ち行列が変わった(積まれた・消えた)ので、先読みを見直す。
            _ = mgr.wake.notified(), if !generating => Event::Wake,
        };
        match event {
            Event::Wake => {}
            // 停止された。生成は `Generation` の drop で打ち切る。`stop_all` と `stop_speech` が、`Speak` が
            // 再生スレッドに届く直前に割り込むと空振りするので、再生を始めていたら、もう一度 `stop()` を送る。
            Event::Stopped => {
                *prefetch = None;
                if playing.is_some() {
                    output.stop();
                }
                return;
            }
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
            Event::Chunk(None) => {
                // 生成が終わった。再生側の入力を閉じる。
                audio_tx = None;
                match (&mut generation.task).await {
                    Ok(Ok(())) => {
                        if let Some(st) = mgr.record_success() {
                            ctx.emit_status(st);
                        }
                    }
                    Ok(Err(e)) => fail(mgr, ctx, &generation.item, &e),
                    Err(_) => fail(
                        mgr,
                        ctx,
                        &generation.item,
                        &UiMessage::SpeechCoreLoadFailed.into(),
                    ),
                }
            }
            // 出力の失敗はエンジンの失敗ではない。ログに残し、生成の途中なら、鳴らさずに最後まで進めて成否を数える
            // (打ち切ると、出力が壊れている間、エンジンの成否がまったく記録されない)。
            Event::Played(SpeakOutcome::Failed(m)) => {
                log::warn!("読み上げ: 再生に失敗しました: {m}");
                if !generating {
                    return;
                }
                playing = None;
            }
            // 再生し終えた・止められた。生成の途中なら打ち切る。
            Event::Played(SpeakOutcome::Finished | SpeakOutcome::Stopped) => return,
            // 出力デバイスが壊れる・切断されると、再生が終わらないまま戻らない。ワーカーが無期限に止まらないよう、
            // 音声の長さ + 余白で打ち切って、出力を止める(再生スレッドは、次の命令でデバイスを開き直す)。
            Event::TimedOut => {
                log::warn!(
                    "読み上げ: 再生が終わらないため中断しました(出力デバイスの異常の可能性)"
                );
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
            // 先読みは、次の項目と一致するものだけを残す(消えた・設定が変わった項目の生成を続けない)。
            let next = mgr.peek();
            let settings = ctx.settings();
            let key = engine_key(&settings);
            if !matches!((&*prefetch, &next), (Some(g), Some(n)) if g.matches(n, &key)) {
                // 古い先読みを捨ててから、次の生成を始める。
                *prefetch = None;
                // 作れなければ、取り出したときにもう一度試して、そこで失敗を数える。自分で鳴らすエンジンは先読みしない。
                *prefetch = next.and_then(|n| {
                    let engine = ctx
                        .engine(&settings)
                        .ok()
                        .filter(|e| e.direct().is_none())?;
                    Some(Generation::start(engine, &settings, n))
                });
            }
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

/// ワーカーが panic で落ちたときの、再起動までの待ち(panic が続いても、busy loop にならない)。
pub const WORKER_RESTART_DELAY: std::time::Duration = std::time::Duration::from_secs(1);

/// ワーカーを監視つきで動かす。ワーカーの task が panic で落ちても、ログを残して再起動し、読み上げを続ける
/// (処理中だった1件は失われる)。呼び出し側が spawn する。
pub async fn run_supervised(
    mgr: Arc<SpeechManager>,
    ctx: Arc<dyn WorkerContext>,
    restart_delay: std::time::Duration,
) {
    loop {
        match tokio::spawn(run_loop(mgr.clone(), ctx.clone())).await {
            // `run_loop` は戻らないので、ここに来るのは通常は panic のとき。
            Ok(()) => return,
            Err(e) => {
                log::error!("読み上げ: ワーカーが異常終了しました。再起動します: {e}");
                tokio::time::sleep(restart_delay).await;
            }
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn bad_response_message() -> UiMessage {
        UiMessage::SpeechBadResponse {
            reason: crate::domain::SpeechBadResponse::Other,
            detail: String::new(),
        }
    }
    use crate::domain::SpeechSettings;
    use crate::speech_stretch::{Pace, SpeechPiece};
    use crate::tts::engine::wav_duration;
    use crate::tts::engine::{
        AudioData, ChunkSink, DirectSpeech, SpeechChunk, SpeechEngine, SynthParams, Voice,
    };
    use crate::tts::queue::SpeechItem;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::sync::mpsc::{self, UnboundedReceiver};
    use tokio::sync::oneshot;

    fn item(note: &str, col: &str) -> SpeechItem {
        SpeechItem {
            note_id: note.into(),
            column_id: col.into(),
            text: format!("text-{note}"),
            voice_id: "3".into(),
            params: SynthParams {
                speed_scale: 1.0,
                volume: 1.0,
            },
        }
    }

    /// 偽のエンジン。`fail` が真なら合成に失敗する。`on_synth` は合成の最中に呼ばれる(停止の競合の再現用)。
    struct FakeEngine {
        calls: Mutex<Vec<(String, String)>>,
        fail: Mutex<bool>,
        on_synth: Mutex<Option<Box<dyn Fn() + Send>>>,
    }
    impl FakeEngine {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                calls: Default::default(),
                fail: Mutex::new(false),
                on_synth: Mutex::new(None),
            })
        }
    }
    #[async_trait]
    impl SpeechEngine for FakeEngine {
        async fn voices(&self) -> crate::error::Result<Vec<Voice>> {
            Ok(vec![])
        }
        async fn synthesize(
            &self,
            text: &str,
            voice_id: &str,
            _p: &SynthParams,
        ) -> crate::error::Result<Vec<u8>> {
            self.calls
                .lock()
                .unwrap()
                .push((text.into(), voice_id.into()));
            if let Some(f) = self.on_synth.lock().unwrap().as_ref() {
                f();
            }
            if *self.fail.lock().unwrap() {
                // 実際の reqwest のエラーは、リクエスト URL(= 本文を含む)を文面に含む。失敗ごとに文面が変わっても、
                // 「状態が変わったとき」だけ通知できることを確かめるため、ここでも本文を含める。
                return Err(crate::tts::invalid(UiMessage::SpeechUnreachable {
                    detail: format!("down ({text})"),
                }));
            }
            Ok(format!("RIFF:{text}").into_bytes())
        }
    }

    #[derive(Default)]
    struct FakeOutput {
        played: Mutex<Vec<Vec<u8>>>,
        stops: AtomicUsize,
    }
    #[async_trait]
    impl SpeechOutput for FakeOutput {
        async fn speak(&self, mut audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome {
            let mut bytes = vec![];
            while let Some(a) = audio.recv().await {
                match a.audio {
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

    struct FakeCtx {
        settings: Mutex<SpeechSettings>,
        engine: Arc<FakeEngine>,
        output: Arc<FakeOutput>,
        statuses: Mutex<Vec<SpeechStatus>>,
    }
    impl FakeCtx {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                settings: Mutex::new(SpeechSettings {
                    enabled: true,
                    external_url: "http://x".into(),
                    ..Default::default()
                }),
                engine: FakeEngine::new(),
                output: Arc::new(FakeOutput::default()),
                statuses: Default::default(),
            })
        }
        fn played(&self) -> Vec<String> {
            self.output
                .played
                .lock()
                .unwrap()
                .iter()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .collect()
        }
    }
    impl WorkerContext for FakeCtx {
        fn settings(&self) -> SpeechSettings {
            self.settings.lock().unwrap().clone()
        }
        fn engine(&self, _s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
            Ok(self.engine.clone())
        }
        fn output(&self) -> Arc<dyn SpeechOutput> {
            self.output.clone()
        }
        fn emit_status(&self, status: SpeechStatus) {
            self.statuses.lock().unwrap().push(status);
        }
    }

    #[tokio::test]
    async fn a_successful_item_is_synthesized_with_its_voice_played_and_marks_ok_once() {
        let mgr = SpeechManager::new();
        let ctx = FakeCtx::new();
        handle_item(&mgr, ctx.as_ref(), item("n1", "a")).await;
        handle_item(&mgr, ctx.as_ref(), item("n2", "a")).await;

        assert_eq!(
            *ctx.engine.calls.lock().unwrap(),
            vec![
                ("text-n1".to_string(), "3".to_string()),
                ("text-n2".to_string(), "3".to_string())
            ]
        );
        assert_eq!(ctx.played(), ["RIFF:text-n1", "RIFF:text-n2"]);
        assert_eq!(
            *ctx.statuses.lock().unwrap(),
            vec![SpeechStatus::Ok],
            "状態が変わったときだけ1回通知する"
        );
        assert_eq!(mgr.status(), SpeechStatus::Ok);
    }

    #[tokio::test]
    async fn an_item_is_spoken_even_when_the_master_switch_is_off_so_the_try_button_works() {
        let mgr = SpeechManager::new();
        let ctx = FakeCtx::new();
        ctx.settings.lock().unwrap().enabled = false;
        handle_item(&mgr, ctx.as_ref(), item("n1", "__test__")).await;
        assert_eq!(
            ctx.played(),
            ["RIFF:text-n1"],
            "オフでも積まれた項目は読む(積む前の判定が責務)"
        );
    }

    #[tokio::test]
    async fn three_consecutive_failures_report_an_error_once_and_clear_the_queue() {
        let mgr = SpeechManager::new();
        let ctx = FakeCtx::new();
        *ctx.engine.fail.lock().unwrap() = true;
        for i in 0..5 {
            mgr.enqueue(item(&format!("q{i}"), "a"), 20);
        }
        for i in 0..FAIL_THRESHOLD {
            handle_item(&mgr, ctx.as_ref(), item(&format!("f{i}"), "a")).await;
        }
        let st = ctx.statuses.lock().unwrap().clone();
        assert_eq!(st.len(), 1, "閾値に達したときだけ1回: {st:?}");
        assert!(
            matches!(
                &st[0],
                SpeechStatus::Error {
                    message: UiMessage::SpeechUnreachable { .. }
                }
            ),
            "{st:?}"
        );
        assert!(
            mgr.pop_for_test().is_none(),
            "到達不能なら溜まった待ち項目は捨てる"
        );

        // さらに失敗しても、同じ状態なので再通知しない。
        handle_item(&mgr, ctx.as_ref(), item("f9", "a")).await;
        assert_eq!(ctx.statuses.lock().unwrap().len(), 1);

        // 回復したら Ok に戻る。
        *ctx.engine.fail.lock().unwrap() = false;
        handle_item(&mgr, ctx.as_ref(), item("ok", "a")).await;
        assert_eq!(ctx.statuses.lock().unwrap().last(), Some(&SpeechStatus::Ok));
        assert_eq!(ctx.played(), ["RIFF:text-ok"]);
    }

    #[tokio::test]
    async fn a_failed_try_is_reported_at_once_without_dropping_the_queue() {
        let mgr = SpeechManager::new();
        let ctx = FakeCtx::new();
        *ctx.engine.fail.lock().unwrap() = true;
        mgr.enqueue(item("q", "a"), 20);
        handle_item(&mgr, ctx.as_ref(), item("t1", TEST_COLUMN_ID)).await;
        let st = ctx.statuses.lock().unwrap().clone();
        assert!(
            matches!(
                st.as_slice(),
                [SpeechStatus::Error {
                    message: UiMessage::SpeechUnreachable { .. }
                }]
            ),
            "{st:?}"
        );
        assert!(mgr.pop_for_test().is_some(), "待ち項目は捨てない");
        // もう一度の試し聞きでも、理由を出す(理由が変わっていることがある)。
        handle_item(&mgr, ctx.as_ref(), item("t2", TEST_COLUMN_ID)).await;
        assert_eq!(ctx.statuses.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_failure_below_the_threshold_does_not_change_the_status() {
        let mgr = SpeechManager::new();
        let ctx = FakeCtx::new();
        *ctx.engine.fail.lock().unwrap() = true;
        handle_item(&mgr, ctx.as_ref(), item("f1", "a")).await;
        handle_item(&mgr, ctx.as_ref(), item("f2", "a")).await;
        assert!(ctx.statuses.lock().unwrap().is_empty());
        // 途中で成功すれば、失敗の連続は数え直す。
        *ctx.engine.fail.lock().unwrap() = false;
        handle_item(&mgr, ctx.as_ref(), item("ok", "a")).await;
        *ctx.engine.fail.lock().unwrap() = true;
        handle_item(&mgr, ctx.as_ref(), item("f3", "a")).await;
        handle_item(&mgr, ctx.as_ref(), item("f4", "a")).await;
        assert_eq!(
            *ctx.statuses.lock().unwrap(),
            vec![SpeechStatus::Ok],
            "成功で 0 に戻っているので、あと1回失敗しても Error にならない"
        );
    }

    #[tokio::test]
    async fn stopping_while_synthesizing_discards_the_audio() {
        let mgr = Arc::new(SpeechManager::new());
        let ctx = FakeCtx::new();
        let m2 = mgr.clone();
        *ctx.engine.on_synth.lock().unwrap() = Some(Box::new(move || m2.stop_all()));
        handle_item(&mgr, ctx.as_ref(), item("n1", "a")).await;
        assert!(
            ctx.played().is_empty(),
            "合成中に停止されたら、できあがった音声は再生しない"
        );
        assert!(
            ctx.statuses
                .lock()
                .unwrap()
                .iter()
                .all(|s| !matches!(s, SpeechStatus::Error { .. })),
            "停止は失敗ではない"
        );
    }

    #[tokio::test]
    async fn stop_all_clears_the_queue() {
        let mgr = SpeechManager::new();
        mgr.enqueue(item("n1", "a"), 5);
        mgr.stop_all();
        assert!(mgr.pop_for_test().is_none());
    }

    #[tokio::test]
    async fn remove_column_drops_only_that_columns_pending_items() {
        let mgr = SpeechManager::new();
        mgr.enqueue(item("a1", "a"), 5);
        mgr.enqueue(item("b1", "b"), 5);
        assert_eq!(mgr.remove_column("a"), 1);
        assert_eq!(mgr.pop_for_test().unwrap().note_id, "b1");
    }

    /// 再生が永遠に終わらない出力(出力デバイスが壊れた・切断されたときの再現)。
    #[derive(Default)]
    struct HangingOutput {
        stops: AtomicUsize,
    }
    #[async_trait]
    impl SpeechOutput for HangingOutput {
        async fn speak(&self, _audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome {
            std::future::pending().await
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// 1秒ぶん(8kHz・モノラル・16bit)の WAV。
    fn wav_of_one_second() -> Vec<u8> {
        let data = vec![0u8; 16_000];
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes()); // PCM
        v.extend_from_slice(&1u16.to_le_bytes()); // mono
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&16_000u32.to_le_bytes()); // byte rate
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&data);
        v
    }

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
        // r = 1.7 × 1.2 = 2.04。B >= 1.04 × (20 - B) + 1 → B >= 10.7。
        assert_eq!(chunks_before_start(1_700), 11);
        // r = 1.0 × 1.2。B >= 0.2 × (20 - B) + 1(1断片ぶん) → B >= 4.17。
        assert_eq!(chunks_before_start(1_000), 5);
    }

    #[test]
    fn playback_does_not_run_dry_when_generation_slows_by_the_safety_factor_after_the_start() {
        // 1 秒の断片を 20 個。開始後は、生成が安全係数ぶん遅くなるとする。
        for render_ms in [600, 850, 1_000, 1_100, 1_700] {
            let n = chunks_before_start(render_ms);
            let slowed = render_ms as f64 / 1_000.0 * START_SAFETY;
            for i in n + 1..=20 {
                // 再生開始から数えて、i 番目の断片ができる時刻と、再生がそこに届く時刻。
                let arrives = (i - n) as f64 * slowed;
                let needed = (i - 1) as f64;
                assert!(
                    arrives <= needed + 1e-9,
                    "render_ms={render_ms}: {n} 断片で開始すると、{i} 番目が {:.2} 秒間に合わない",
                    arrives - needed
                );
            }
        }
    }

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

    #[test]
    fn wav_duration_reads_the_length_from_the_header() {
        assert_eq!(
            wav_duration(&wav_of_one_second()),
            Some(Duration::from_secs(1))
        );
    }

    #[test]
    fn wav_duration_uses_the_remaining_bytes_when_the_data_size_is_unknown_or_too_big() {
        let mut w = wav_of_one_second();
        let at = w.len() - 16_000 - 4; // data チャンクのサイズ欄
        w[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes()); // ストリーミングの WAV は 0xFFFFFFFF を入れることがある
        assert_eq!(wav_duration(&w), Some(Duration::from_secs(1)));
    }

    #[test]
    fn wav_duration_is_none_for_garbage_or_a_truncated_header() {
        assert_eq!(wav_duration(b""), None);
        assert_eq!(wav_duration(b"RIFF:not a wav"), None);
        assert_eq!(wav_duration(&wav_of_one_second()[..30]), None);
    }

    #[test]
    fn the_playback_timeout_is_the_audio_length_plus_a_margin_and_has_a_fallback() {
        let mgr = SpeechManager::new().with_playback_margin(Duration::from_millis(250));
        assert_eq!(
            mgr.playback_timeout(Some(Duration::from_secs(1))),
            Duration::from_millis(1350)
        );
        assert_eq!(
            mgr.playback_timeout(None),
            FALLBACK_PLAYBACK_TIMEOUT,
            "長さが分からなければ既定の上限"
        );
    }

    #[tokio::test]
    async fn a_playback_that_never_finishes_is_cut_off_and_stopped_instead_of_wedging_the_worker() {
        struct WavEngine;
        #[async_trait]
        impl SpeechEngine for WavEngine {
            async fn voices(&self) -> crate::error::Result<Vec<Voice>> {
                Ok(vec![])
            }
            async fn synthesize(
                &self,
                _t: &str,
                _v: &str,
                _p: &SynthParams,
            ) -> crate::error::Result<Vec<u8>> {
                // 長さ 0 の WAV: 待ち時間は余白だけになる。
                let mut w = wav_of_one_second();
                w.truncate(44);
                Ok(w)
            }
        }
        struct HangCtx(Arc<HangingOutput>, Arc<FakeCtx>);
        impl WorkerContext for HangCtx {
            fn settings(&self) -> SpeechSettings {
                self.1.settings()
            }
            fn engine(&self, _s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
                Ok(Arc::new(WavEngine))
            }
            fn output(&self) -> Arc<dyn SpeechOutput> {
                self.0.clone()
            }
            fn emit_status(&self, s: SpeechStatus) {
                self.1.emit_status(s)
            }
        }
        let mgr = SpeechManager::new().with_playback_margin(Duration::from_millis(50));
        let out = Arc::new(HangingOutput::default());
        let ctx = HangCtx(out.clone(), FakeCtx::new());

        // 再生が戻らなくても、余白のぶんで打ち切って `stop()` し、次へ進める。
        tokio::time::timeout(
            Duration::from_secs(5),
            handle_item(&mgr, &ctx, item("n1", "a")),
        )
        .await
        .expect("再生が終わらなくても、ワーカーは先へ進む");
        assert_eq!(
            out.stops.load(Ordering::SeqCst),
            1,
            "打ち切ったら出力を止める(再生スレッドが壊れた出力デバイスを開き直すきっかけにもなる)"
        );
    }

    /// 「`Speak` が再生スレッドに届く直前に、停止が割り込む」競合の再現。この停止(`StopSpeech`)は `Speak` より先に
    /// 処理されて空振りする。`Speak` の**後**に届いた `stop()` だけが、再生を止められる。
    struct RaceOutput {
        mgr: Arc<SpeechManager>,
        started: std::sync::atomic::AtomicBool,
        stopped_after_start: tokio::sync::Notify,
    }
    #[async_trait]
    impl SpeechOutput for RaceOutput {
        async fn speak(&self, _audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome {
            self.mgr.stop_all(); // 世代が進む(本番では、この直後に `stop_speech` が走り、`Speak` より先に届く)
            self.started.store(true, Ordering::SeqCst);
            self.stopped_after_start.notified().await;
            SpeakOutcome::Stopped
        }
        fn stop(&self) {
            if self.started.load(Ordering::SeqCst) {
                self.stopped_after_start.notify_one();
            }
        }
    }

    #[tokio::test]
    async fn a_stop_that_lands_just_before_the_speak_command_still_silences_it() {
        struct RaceCtx(Arc<RaceOutput>, Arc<FakeCtx>);
        impl WorkerContext for RaceCtx {
            fn settings(&self) -> SpeechSettings {
                self.1.settings()
            }
            fn engine(&self, s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
                self.1.engine(s)
            }
            fn output(&self) -> Arc<dyn SpeechOutput> {
                self.0.clone()
            }
            fn emit_status(&self, s: SpeechStatus) {
                self.1.emit_status(s)
            }
        }
        let mgr = Arc::new(SpeechManager::new());
        let out = Arc::new(RaceOutput {
            mgr: mgr.clone(),
            started: Default::default(),
            stopped_after_start: Default::default(),
        });
        let ctx = RaceCtx(out, FakeCtx::new());
        // 世代が変わったら、`Speak` の後でもう一度 `stop()` を送る。これが無いと、再生は最後まで鳴る
        // (長さの読めない音声は、60 秒の上限まで戻らない)。
        tokio::time::timeout(
            Duration::from_secs(3),
            handle_item(&mgr, &ctx, item("n1", "a")),
        )
        .await
        .expect("停止が割り込んでも、再生を止めてワーカーは先へ進む");
    }

    /// 最初の1回だけ panic する窓口(Mutex の poison などで、ワーカーが落ちる場合の再現)。
    struct PanicOnceCtx {
        inner: Arc<FakeCtx>,
        panicked: std::sync::atomic::AtomicBool,
    }
    impl WorkerContext for PanicOnceCtx {
        fn settings(&self) -> SpeechSettings {
            if !self.panicked.swap(true, Ordering::SeqCst) {
                panic!("boom (simulated worker panic)");
            }
            self.inner.settings()
        }
        fn engine(&self, s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
            self.inner.engine(s)
        }
        fn output(&self) -> Arc<dyn SpeechOutput> {
            self.inner.output()
        }
        fn emit_status(&self, s: SpeechStatus) {
            self.inner.emit_status(s)
        }
    }

    #[tokio::test]
    async fn a_panicking_worker_is_restarted_and_keeps_speaking() {
        let mgr = Arc::new(SpeechManager::new());
        let inner = FakeCtx::new();
        let ctx = Arc::new(PanicOnceCtx {
            inner: inner.clone(),
            panicked: Default::default(),
        });
        let worker = tokio::spawn(run_supervised(mgr.clone(), ctx, Duration::from_millis(10)));
        mgr.enqueue(item("n1", "a"), 5); // 最初の1件は、処理中の panic で失われる
        mgr.enqueue(item("n2", "a"), 5);

        tokio::time::timeout(Duration::from_secs(5), async {
            while inner.played().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("panic のあとも、ワーカーが再起動して読み上げを続ける");
        assert_eq!(inner.played(), ["RIFF:text-n2"]);
        worker.abort();
    }

    #[tokio::test]
    async fn the_run_loop_speaks_queued_items_in_order() {
        let mgr = Arc::new(SpeechManager::new());
        let ctx = FakeCtx::new();
        let worker = tokio::spawn(run_loop(mgr.clone(), ctx.clone()));
        mgr.enqueue(item("n1", "a"), 5);
        mgr.enqueue(item("n2", "b"), 5);
        mgr.enqueue(item("n3", "a"), 5);

        tokio::time::timeout(Duration::from_secs(5), async {
            while ctx.played().len() < 3 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("3件とも再生される");
        assert_eq!(
            ctx.played(),
            ["RIFF:text-n1", "RIFF:text-n2", "RIFF:text-n3"]
        );
        worker.abort();
    }

    #[tokio::test]
    async fn an_engine_construction_error_counts_as_a_failure() {
        struct BadCtx(Arc<FakeCtx>);
        impl WorkerContext for BadCtx {
            fn settings(&self) -> SpeechSettings {
                self.0.settings()
            }
            fn engine(&self, _s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
                Err(UiMessage::SpeechNotConfigured.into())
            }
            fn output(&self) -> Arc<dyn SpeechOutput> {
                self.0.output()
            }
            fn emit_status(&self, s: SpeechStatus) {
                self.0.emit_status(s)
            }
        }
        let mgr = SpeechManager::new();
        let ctx = BadCtx(FakeCtx::new());
        for i in 0..FAIL_THRESHOLD {
            handle_item(&mgr, &ctx, item(&format!("n{i}"), "a")).await;
        }
        let st = ctx.0.statuses.lock().unwrap().clone();
        assert!(
            matches!(
                &st[..],
                [SpeechStatus::Error {
                    message: UiMessage::SpeechNotConfigured
                }]
            ),
            "{st:?}"
        );
    }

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
            done.await
                .expect("テストが終え方を指定する(捨てると panic = ネイティブの異常の再現)")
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
        paces: Mutex<Vec<Option<Pace>>>,
    }
    #[async_trait]
    impl SpeechOutput for ScriptOutput {
        async fn speak(&self, mut audio: UnboundedReceiver<SpeechPiece>) -> SpeakOutcome {
            let _ = self.events.send(Out::Start);
            if self.fail.load(Ordering::SeqCst) {
                return SpeakOutcome::Failed("device".into());
            }
            while let Some(a) = audio.recv().await {
                self.paces.lock().unwrap().push(a.pace);
                if let AudioData::Wav(w) = a.audio {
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

    /// テストが手で進める、直接経路の 1 件。
    struct DirectJob {
        text: String,
        voice: String,
        params: SynthParams,
        /// 終え方を指定する。エンジンの future が捨てられると閉じる。
        finish: oneshot::Sender<crate::error::Result<()>>,
        /// エンジンが停止を受けた。
        stopped: oneshot::Receiver<()>,
        /// 読み上げが始まったことを知らせる。
        started: oneshot::Sender<()>,
    }

    struct DirectEngine {
        jobs: mpsc::UnboundedSender<DirectJob>,
        ignore_stop: std::sync::atomic::AtomicBool,
        synth_calls: AtomicUsize,
    }
    #[async_trait]
    impl SpeechEngine for DirectEngine {
        async fn voices(&self) -> crate::error::Result<Vec<Voice>> {
            Ok(vec![])
        }
        async fn synthesize(
            &self,
            _t: &str,
            _v: &str,
            _p: &SynthParams,
        ) -> crate::error::Result<Vec<u8>> {
            self.synth_calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![])
        }
        fn direct(&self) -> Option<&dyn DirectSpeech> {
            Some(self)
        }
    }
    #[async_trait]
    impl DirectSpeech for DirectEngine {
        async fn speak(
            &self,
            text: &str,
            voice_id: &str,
            p: &SynthParams,
            started: oneshot::Sender<()>,
            stop: oneshot::Receiver<()>,
        ) -> crate::error::Result<()> {
            let (finish, done) = oneshot::channel();
            let (stopped_tx, stopped) = oneshot::channel();
            let _ = self.jobs.send(DirectJob {
                text: text.into(),
                voice: voice_id.into(),
                params: *p,
                finish,
                stopped,
                started,
            });
            tokio::select! {
                r = done => r.unwrap_or(Ok(())),
                _ = stop => {
                    let _ = stopped_tx.send(());
                    if self.ignore_stop.load(Ordering::SeqCst) {
                        std::future::pending::<()>().await;
                    }
                    Ok(())
                }
            }
        }
    }

    struct ScriptCtx {
        settings: Mutex<SpeechSettings>,
        engine: Arc<ScriptEngine>,
        /// エンジンの設定が `Os` のときに返す。
        direct: Arc<DirectEngine>,
        output: Arc<ScriptOutput>,
        statuses: Mutex<Vec<SpeechStatus>>,
    }
    impl WorkerContext for ScriptCtx {
        fn settings(&self) -> SpeechSettings {
            self.settings.lock().unwrap().clone()
        }
        fn engine(&self, s: &SpeechSettings) -> crate::error::Result<Arc<dyn SpeechEngine>> {
            if s.engine == SpeechEngineKind::Os {
                return Ok(self.direct.clone());
            }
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
        direct_jobs: UnboundedReceiver<DirectJob>,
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
            let (direct_tx, direct_jobs) = mpsc::unbounded_channel();
            let ctx = Arc::new(ScriptCtx {
                direct: Arc::new(DirectEngine {
                    jobs: direct_tx,
                    ignore_stop: Default::default(),
                    synth_calls: Default::default(),
                }),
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
                    paces: Default::default(),
                }),
                statuses: Default::default(),
            });
            Self {
                mgr: Arc::new(SpeechManager::new()),
                ctx,
                jobs,
                direct_jobs,
                out,
            }
        }
        /// エンジンを直接経路(OS 標準の Linux)にする。
        fn use_direct(&self) {
            self.ctx.settings.lock().unwrap().engine = SpeechEngineKind::Os;
        }
        async fn direct_job(&mut self) -> DirectJob {
            within(self.direct_jobs.recv()).await.unwrap()
        }
        /// 1 件だけを処理する。
        fn handle(&self, item: SpeechItem) -> tokio::task::JoinHandle<()> {
            let (mgr, ctx) = (self.mgr.clone(), self.ctx.clone());
            tokio::spawn(async move { handle_item(&mgr, ctx.as_ref(), item).await })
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

    #[tokio::test]
    async fn slow_generation_holds_playback_until_enough_is_buffered() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        // 全体 5 秒、1 秒の生成に 3 秒: r = 3.6 → B >= 2.6 × (5 - B) + 1 → B >= 3.9 → 4 断片
        // (5 個目を作り終える前に鳴り始める)。
        for tag in ["c1", "c2", "c3"] {
            job.send(tag, Some(3_000), 5_000);
        }
        s.quiet().await;
        job.send("c4", Some(3_000), 5_000);
        assert_eq!(s.out().await, Out::Start);
        for tag in ["c1", "c2", "c3", "c4"] {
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
            job.done(Err(crate::tts::invalid(bad_response_message())));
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

    /// 打ち切りの時計は、再生の開始ではなく、生成の完了と再生の開始の遅い方から始める。
    #[tokio::test]
    async fn the_playback_deadline_does_not_run_while_generation_is_still_going() {
        let mut s = Script::new();
        s.mgr = Arc::new(SpeechManager::new().with_playback_margin(Duration::from_millis(50)));
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        // 全体 100ms と余白 50ms。再生の開始から数えると、150ms で打ち切られる。
        let _ = job.sink.send(chunk("c1", 50, 100, Some(10)));
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("c1".into()));
        tokio::time::sleep(Duration::from_millis(400)).await;
        let _ = job.sink.send(chunk("c2", 50, 100, Some(10)));
        assert_eq!(s.out().await, Out::Audio("c2".into()));
        assert_eq!(s.ctx.output.stops.load(Ordering::SeqCst), 0);
        s.finish_playback();
        job.done(Ok(()));
        assert_eq!(s.out().await, Out::End);
        assert_eq!(s.ctx.output.stops.load(Ordering::SeqCst), 0);
        w.abort();
    }

    /// 出力の失敗はエンジンの失敗ではないので、生成は最後まで進めて、成否を数える。
    #[tokio::test]
    async fn an_output_failure_lets_generation_finish_and_counts_it() {
        let mut s = Script::new();
        s.ctx.output.fail.store(true, Ordering::SeqCst);
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        s.quiet().await; // 打ち切らない。鳴らし直しもしない。
        assert!(!job.sink.is_closed(), "生成は続いている");
        job.send("c2", Some(500), 3_000);
        job.done(Ok(()));
        s.enqueue("n2");
        assert_eq!(s.job().await.text, "text-n2", "次へ進む");
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok]);
        w.abort();
    }

    #[tokio::test]
    async fn engine_failures_are_counted_even_when_the_output_is_broken() {
        let mut s = Script::new();
        s.ctx.output.fail.store(true, Ordering::SeqCst);
        let w = s.run();
        for n in 0..FAIL_THRESHOLD {
            s.enqueue(&format!("n{n}"));
            let job = s.job().await;
            job.send("c1", Some(500), 3_000);
            assert_eq!(s.out().await, Out::Start);
            job.done(Err(crate::tts::invalid(bad_response_message())));
        }
        within(async {
            while s.statuses().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        assert!(matches!(&s.statuses()[..], [SpeechStatus::Error { .. }]));
        w.abort();
    }

    #[tokio::test]
    async fn stopping_after_an_output_failure_still_cancels_generation() {
        let mut s = Script::new();
        s.ctx.output.fail.store(true, Ordering::SeqCst);
        let w = s.run();
        s.enqueue("n1");
        let job = s.job().await;
        job.send("c1", Some(500), 3_000);
        assert_eq!(s.out().await, Out::Start);
        s.mgr.stop_all();
        job.cancelled().await;
        assert!(s.statuses().is_empty(), "打ち切りは数えない");
        w.abort();
    }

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
    async fn a_removed_prefetch_is_discarded_at_once_and_the_new_front_is_prefetched() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.mgr.enqueue(item("n2", "b"), 20);
        s.mgr.enqueue(item("n3", "a"), 20);
        play_first(&mut s).await;
        let second = s.job().await;
        assert_eq!(second.text, "text-n2");
        s.mgr.remove_column("b"); // 再生は終わらせないまま
        second.cancelled().await;
        assert_eq!(s.job().await.text, "text-n3");
        w.abort();
    }

    #[tokio::test]
    async fn a_prefetch_pushed_out_by_the_column_limit_is_replaced_at_once() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        play_first(&mut s).await;
        s.mgr.enqueue(item("n2", "a"), 1);
        let second = s.job().await;
        assert_eq!(second.text, "text-n2");
        s.mgr.enqueue(item("n3", "a"), 1); // 上限 1 なので n2 は捨てられる
        second.cancelled().await;
        assert_eq!(s.job().await.text, "text-n3");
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
                .done(Err(crate::tts::invalid(bad_response_message())));
        }
        s.mgr.enqueue(item("n1", "a"), 20);
        s.mgr.enqueue(item("n2", "b"), 20);
        play_first(&mut s).await; // 成功。失敗の数は 0 に戻る
        s.job()
            .await
            .done(Err(crate::tts::invalid(bad_response_message())));
        s.mgr.remove_column("b"); // 取り出される前に消えた
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        for n in ["g1", "g2"] {
            s.enqueue(n);
            s.job()
                .await
                .done(Err(crate::tts::invalid(bad_response_message())));
        }
        s.enqueue("g3");
        let third = s.job().await;
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok], "捨てた失敗は数えない");
        drop(third);
        w.abort();
    }

    // ---- 自分で鳴らす経路(Issue #837) ----

    #[tokio::test]
    async fn a_direct_engine_is_spoken_without_the_speech_lane() {
        let mut s = Script::new();
        s.use_direct();
        let w = s.handle(item("n1", "a"));
        let job = s.direct_job().await;
        assert_eq!((job.text.as_str(), job.voice.as_str()), ("text-n1", "3"));
        assert_eq!(job.params.speed_scale, 1.0);
        job.finish.send(Ok(())).unwrap();
        within(w).await.unwrap();
        assert!(s.out.try_recv().is_err(), "読み上げレーンは使わない");
        assert_eq!(s.statuses(), vec![SpeechStatus::Ok]);
    }

    #[tokio::test]
    async fn a_direct_engine_does_not_prefetch_the_next_item() {
        let mut s = Script::new();
        s.use_direct();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        let job = s.direct_job().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(s.direct_jobs.try_recv().is_err(), "次の項目を始めている");
        assert_eq!(s.ctx.direct.synth_calls.load(Ordering::SeqCst), 0);
        job.finish.send(Ok(())).unwrap();
        assert_eq!(s.direct_job().await.text, "text-n2");
        w.abort();
    }

    #[tokio::test]
    async fn stop_all_tells_the_direct_engine_to_stop_and_is_not_a_failure() {
        let mut s = Script::new();
        s.use_direct();
        let w = s.handle(item("n1", "a"));
        let job = s.direct_job().await;
        s.mgr.stop_all();
        within(job.stopped).await.unwrap();
        within(w).await.unwrap();
        assert!(s.statuses().is_empty(), "停止は成否に数えない");
    }

    #[tokio::test]
    async fn a_direct_engine_that_ignores_stop_is_abandoned_after_the_grace() {
        let mut s = Script::new();
        s.use_direct();
        s.ctx.direct.ignore_stop.store(true, Ordering::SeqCst);
        let w = s.handle(item("n1", "a"));
        let job = s.direct_job().await;
        let started = std::time::Instant::now();
        s.mgr.stop_all();
        tokio::time::timeout(Duration::from_secs(5), w)
            .await
            .expect("止まらないエンジンを待ち続けている")
            .unwrap();
        assert!(started.elapsed() >= DIRECT_STOP_GRACE);
        assert!(job.finish.is_closed(), "エンジンの future は捨てる");
    }

    #[tokio::test]
    async fn a_direct_timeout_stops_the_engine_and_counts_as_a_failure() {
        let mut s = Script::new();
        s.use_direct();
        s.mgr = Arc::new(SpeechManager::new().with_playback_margin(Duration::from_millis(20)));
        for i in 0..FAIL_THRESHOLD {
            let mut it = item(&format!("n{i}"), "a");
            it.text = String::new();
            let w = s.handle(it);
            let job = s.direct_job().await;
            job.started.send(()).unwrap();
            within(job.stopped).await.unwrap();
            within(w).await.unwrap();
        }
        assert_eq!(
            s.statuses(),
            vec![SpeechStatus::Error {
                message: UiMessage::SpeechOsFailed {
                    detail: "timeout".into()
                }
            }]
        );
    }

    #[test]
    fn the_direct_timeout_scales_with_length_and_speed() {
        let mgr = SpeechManager::new();
        let text = "あ".repeat(10);
        assert_eq!(mgr.direct_timeout(&text, 1.0), Duration::from_secs(15));
        assert_eq!(mgr.direct_timeout(&text, 2.0), Duration::from_secs(10));
    }

    #[test]
    fn the_direct_timeout_covers_slow_kanji_reading() {
        // 実測: espeak-ng は漢字だけの 96 文字に約 71 秒かかる。
        let limit = SpeechManager::new().direct_timeout(&"漢".repeat(96), 1.0);
        assert!(limit >= Duration::from_secs(80), "{limit:?}");
    }

    #[tokio::test]
    async fn waiting_for_other_speech_does_not_count_toward_the_direct_timeout() {
        let mut s = Script::new();
        s.use_direct();
        s.mgr = Arc::new(SpeechManager::new().with_playback_margin(Duration::from_millis(50)));
        let mut it = item("n1", "a");
        it.text = String::new();
        let w = s.handle(it);
        let mut job = s.direct_job().await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(job.stopped.try_recv().is_err(), "順番待ちを打ち切っている");
        job.started.send(()).unwrap();
        within(job.stopped).await.unwrap();
        within(w).await.unwrap();
    }

    #[tokio::test]
    async fn a_speech_that_never_starts_is_cut_off_after_the_wait_limit() {
        let mut s = Script::new();
        s.use_direct();
        s.mgr = Arc::new(SpeechManager::new().with_direct_wait(Duration::from_millis(50)));
        let w = s.handle(item("t", TEST_COLUMN_ID));
        let job = s.direct_job().await;
        within(job.stopped).await.unwrap();
        within(w).await.unwrap();
        assert!(matches!(
            s.statuses().as_slice(),
            [SpeechStatus::Error {
                message: UiMessage::SpeechOsFailed { .. }
            }]
        ));
    }

    #[tokio::test]
    async fn switching_to_a_direct_engine_while_playing_does_not_prefetch_it() {
        let mut s = Script::new();
        let w = s.run();
        s.enqueue("n1");
        s.enqueue("n2");
        let job = s.job().await;
        s.use_direct();
        job.send("c1", Some(500), 1_000);
        job.done(Ok(()));
        assert_eq!(s.out().await, Out::Start);
        assert_eq!(s.out().await, Out::Audio("c1".into()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(s.direct_jobs.try_recv().is_err(), "再生中に始めている");
        assert_eq!(
            s.ctx.direct.synth_calls.load(Ordering::SeqCst),
            0,
            "直接経路のエンジンを先読みに使っている"
        );
        s.finish_playback();
        assert_eq!(s.out().await, Out::End);
        assert_eq!(s.direct_job().await.text, "text-n2");
        w.abort();
    }

    #[tokio::test]
    async fn a_failed_try_on_the_direct_route_is_reported_at_once() {
        let mut s = Script::new();
        s.use_direct();
        let handled = s.handle(item("t", TEST_COLUMN_ID));
        let job = s.direct_job().await;
        let message = UiMessage::SpeechOsUnavailable { detail: "x".into() };
        let _ = job.finish.send(Err(message.into()));
        within(handled).await.unwrap();
        assert_eq!(s.ctx.statuses.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn stopping_for_exit_waits_until_the_direct_engine_has_cancelled() {
        let mut s = Script::new();
        s.use_direct();
        let handled = s.handle(item("n1", "a"));
        let mut job = s.direct_job().await;
        within(s.mgr.stop_and_wait(Duration::from_secs(1))).await;
        assert!(
            job.stopped.try_recv().is_ok(),
            "戻った時点で、エンジンは停止を受けている"
        );
        within(handled).await.unwrap();
        // 何も読んでいなければ、すぐ戻る。
        within(s.mgr.stop_and_wait(Duration::from_secs(60))).await;
    }

    #[tokio::test]
    async fn stopping_for_exit_gives_up_after_the_limit() {
        let mut s = Script::new();
        s.use_direct();
        s.ctx.direct.ignore_stop.store(true, Ordering::SeqCst);
        let handled = s.handle(item("n1", "a"));
        let _job = s.direct_job().await;
        let started = std::time::Instant::now();
        within(s.mgr.stop_and_wait(Duration::from_millis(50))).await;
        assert!(started.elapsed() < DIRECT_STOP_GRACE);
        handled.abort();
    }
}
