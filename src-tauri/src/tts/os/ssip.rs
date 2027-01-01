//! Linux の読み上げ。speech-dispatcher に SSIP を直接話す(Issue #837)。
//! speech-dispatcher は音声をクライアントに返さないので、`DirectSpeech`(自分で鳴らす経路)で実装する。
//! `spd-say` の停止に頼ると他のクライアントの読み上げを止める恐れがあるので、自分の接続から `CANCEL self` を送る。

use super::types::{OsError, OsVoice};
use super::voice::{requested, selectable, to_voice, VoiceCache, RELIST_AFTER};
use super::LangFn;
use crate::error::Result;
use crate::tts::engine::{DirectSpeech, SpeechEngine, SynthParams, Voice};
use async_trait::async_trait;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::sync::oneshot;
use unicode_normalization::UnicodeNormalization;

/// 1 つのコマンドの応答を待つ上限。
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// 声の一覧の取得全体の上限。
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
/// 起動した speech-dispatcher に、つなぎ直すまでの待ち(ミリ秒)。
const RECONNECT_DELAYS_MS: [u64; 5] = [50, 100, 200, 400, 800];

/// 接続先。`SPEECHD_ADDRESS`(`unix_socket:` のみ)、無ければ `$XDG_RUNTIME_DIR` の下の既定のソケット。
pub fn socket_path(
    speechd_address: Option<&str>,
    xdg_runtime_dir: Option<&str>,
) -> std::result::Result<PathBuf, OsError> {
    if let Some(address) = speechd_address.filter(|a| !a.is_empty()) {
        let (method, path) = address.split_once(':').unwrap_or((address, ""));
        if method != "unix_socket" {
            // 指定と違う相手に本文を送らない。
            return Err(OsError::Unavailable(
                "only unix_socket in SPEECHD_ADDRESS is supported".into(),
            ));
        }
        if !path.is_empty() {
            return Ok(PathBuf::from(path));
        }
    }
    match xdg_runtime_dir.filter(|d| !d.is_empty()) {
        Some(dir) => Ok(PathBuf::from(dir).join("speech-dispatcher/speechd.sock")),
        None => Err(OsError::Unavailable("XDG_RUNTIME_DIR is not set".into())),
    }
}

/// 話速(1.0 が標準)を SSIP の -100..=100 にする。
pub fn ssip_rate(speed: f32) -> i32 {
    (100.0 * speed.log2()).round().clamp(-100.0, 100.0) as i32
}

/// SSIP の音量は既定が最大の 100 なので、100% 未満のときだけ送る値を返す。
pub fn ssip_volume(volume: f32) -> Option<i32> {
    (volume < 1.0).then(|| (200.0 * volume - 100.0).round().clamp(-100.0, 100.0) as i32)
}

/// `SPEAK` の後に送る本文。行は CRLF、`.` で始まる行には `.` を足し、末尾は `.` だけの行。
pub fn ssip_body(text: &str) -> String {
    let mut body = String::new();
    for line in text.split('\n') {
        let line = line.replace('\r', "");
        if line.starts_with('.') {
            body.push('.');
        }
        body.push_str(&line);
        body.push_str("\r\n");
    }
    body.push_str(".\r\n");
    body
}

/// 出力モジュール(sd_generic)は、本文をシェルのコマンドに埋め込んで実行する。本文は他人の投稿なので、
/// 引用の中でもシェルが解釈しうる文字は空白にする。サーバーが本文を NFKC で正規化するので、
/// 全角などの別表記がすり抜けないように、同じ正規化をしてから置き換える。
fn shell_safe(text: &str) -> String {
    text.nfkc()
        .map(|c| {
            if matches!(c, '`' | '$' | '\\' | '"') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// `LIST SYNTHESIS_VOICES` の 1 行(`名前\t言語\t派生`)。espeak-ng の派生の声(名前に `+`。1 万件を超える)は除く。
pub fn parse_voice_line(line: &str) -> Option<OsVoice> {
    let mut fields = line.split('\t');
    let name = fields
        .next()
        .filter(|n| !n.is_empty() && !n.contains('+'))?;
    let language = fields.next().filter(|l| *l != "none").unwrap_or("");
    Some(OsVoice {
        name: name.into(),
        language: language.into(),
        is_default: false,
        needs_network: false,
    })
}

fn failed(what: &str) -> OsError {
    OsError::Failed(what.into())
}

/// 応答またはイベント(7xx)。
struct Message {
    code: u16,
    /// 最後の行より前の行の中身。
    data: Vec<String>,
}

impl Message {
    fn ok(&self) -> std::result::Result<(), OsError> {
        if (200..300).contains(&self.code) {
            Ok(())
        } else {
            Err(failed(&format!("ssip {}", self.code)))
        }
    }
}

struct Conn {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    reply_timeout: Duration,
    /// 読みかけのメッセージの行(待ちを中断しても失わない)。
    pending: Vec<String>,
    /// 自分のメッセージの読み上げが始まった(BEGIN を受けた)。
    began: bool,
    /// 自分のメッセージが終わった(END か CANCELED を受けた)。
    ended: bool,
}

impl Conn {
    fn new(stream: UnixStream, reply_timeout: Duration) -> Self {
        let (read, write) = stream.into_split();
        Self {
            lines: BufReader::new(read).lines(),
            write,
            reply_timeout,
            pending: Vec::new(),
            began: false,
            ended: false,
        }
    }

    /// 次の 1 メッセージ。中断しても(`select!` で捨てても)読んだ行は残る。
    async fn read(&mut self) -> std::result::Result<Message, OsError> {
        loop {
            let line = self
                .lines
                .next_line()
                .await
                .map_err(|_| failed("read error"))?
                .ok_or_else(|| failed("connection closed"))?;
            let code = line
                .get(..3)
                .and_then(|c| c.parse::<u16>().ok())
                .ok_or_else(|| failed("unexpected reply"))?;
            let rest = line.get(4..).unwrap_or("").to_string();
            if line.as_bytes().get(3) == Some(&b'-') {
                self.pending.push(rest);
                continue;
            }
            if code == 701 {
                self.began = true;
            }
            if matches!(code, 702 | 703) {
                self.ended = true;
            }
            return Ok(Message {
                code,
                data: std::mem::take(&mut self.pending),
            });
        }
    }

    /// コマンドの応答を待つ。先に届くイベントは記録だけする。
    async fn reply(&mut self) -> std::result::Result<Message, OsError> {
        let timeout = self.reply_timeout;
        tokio::time::timeout(timeout, async {
            loop {
                let message = self.read().await?;
                if !(700..800).contains(&message.code) {
                    return Ok(message);
                }
            }
        })
        .await
        .map_err(|_| failed("no reply"))?
    }

    async fn send(&mut self, data: &str) -> std::result::Result<(), OsError> {
        tokio::time::timeout(self.reply_timeout, self.write.write_all(data.as_bytes()))
            .await
            .map_err(|_| failed("write timeout"))?
            .map_err(|_| failed("write error"))
    }

    async fn command(&mut self, line: &str) -> std::result::Result<Message, OsError> {
        self.send(&format!("{line}\r\n")).await?;
        self.reply().await
    }

    /// 成功しなければ失敗にするコマンド。
    async fn set(&mut self, line: &str) -> std::result::Result<(), OsError> {
        self.command(line).await?.ok()
    }

    async fn quit(mut self) {
        let _ = self.command("QUIT").await;
    }
}

pub struct SsipEngine {
    address: std::result::Result<PathBuf, OsError>,
    spawn_program: PathBuf,
    lang: LangFn,
    reply_timeout: Duration,
    voices: VoiceCache,
    relist_after: Duration,
}

impl SsipEngine {
    pub fn from_env(lang: LangFn) -> Self {
        let var = |name| std::env::var(name).ok();
        Self::new(
            socket_path(
                var("SPEECHD_ADDRESS").as_deref(),
                var("XDG_RUNTIME_DIR").as_deref(),
            ),
            "speech-dispatcher".into(),
            lang,
            REPLY_TIMEOUT,
        )
    }

    fn new(
        address: std::result::Result<PathBuf, OsError>,
        spawn_program: PathBuf,
        lang: LangFn,
        reply_timeout: Duration,
    ) -> Self {
        Self {
            address,
            spawn_program,
            lang,
            reply_timeout,
            voices: VoiceCache::default(),
            relist_after: RELIST_AFTER,
        }
    }

    /// 接続する。speech-dispatcher が動いていなければ起動して、つなぎ直す。
    async fn connect(&self) -> std::result::Result<Conn, OsError> {
        let path = self.address.clone()?;
        if let Ok(stream) = UnixStream::connect(&path).await {
            return Ok(Conn::new(stream, self.reply_timeout));
        }
        let spawn = tokio::process::Command::new(&self.spawn_program)
            .arg("--spawn")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status();
        // 終了コードは見ない(起動済みでも 1 になる)。実行できなければ、ここで諦める。
        tokio::time::timeout(self.reply_timeout, spawn)
            .await
            .map_err(|_| OsError::Unavailable("speech-dispatcher did not start".into()))?
            .map_err(|_| OsError::Unavailable("speech-dispatcher is not installed".into()))?;
        for delay in RECONNECT_DELAYS_MS {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if let Ok(stream) = UnixStream::connect(&path).await {
                return Ok(Conn::new(stream, self.reply_timeout));
            }
        }
        Err(OsError::Unavailable(
            "cannot connect to speech-dispatcher".into(),
        ))
    }

    /// 接続して、名前と言語を伝える(言語で出力モジュールが決まり、声の一覧もそれに従う)。
    async fn open(&self) -> std::result::Result<Conn, OsError> {
        let mut conn = self.connect().await?;
        conn.set("SET self CLIENT_NAME unknown:tsumugi:speech")
            .await?;
        conn.set("SET self PRIORITY text").await?;
        conn.set(&format!("SET self LANGUAGE {}", (self.lang)()))
            .await?;
        Ok(conn)
    }

    async fn list(&self, conn: &mut Conn) -> std::result::Result<Vec<OsVoice>, OsError> {
        let reply = conn.command("LIST SYNTHESIS_VOICES").await?;
        reply.ok()?;
        let voices = reply.data.iter().filter_map(|l| parse_voice_line(l));
        let voices = selectable(voices.collect(), (self.lang)());
        self.voices.store(&voices);
        Ok(voices)
    }

    /// 読み上げの直前まで(接続と、声・話速・音量の指定)を済ませる。
    async fn prepare(&self, voice_id: &str, p: &SynthParams) -> std::result::Result<Conn, OsError> {
        let mut conn = self.open().await?;
        if !voice_id.is_empty() {
            // 存在しない名前はエラーにならないので、一覧にある名前だけを送る(制御文字を含む名前は一覧に無い)。
            let voices = match self.voices.usable(voice_id, self.relist_after) {
                Some(v) => v,
                // 取り直せなければ直近の一覧、それも無ければ OS の既定の声で読む。
                None => match self.list(&mut conn).await {
                    Ok(v) => v,
                    Err(_) => self.voices.last().unwrap_or_default(),
                },
            };
            if let Some(voice) = requested(voice_id, &voices) {
                // 設定できなくても、既定の声で読む。
                conn.command(&format!("SET self SYNTHESIS_VOICE {}", voice.name))
                    .await?;
            }
        }
        conn.set(&format!("SET self RATE {}", ssip_rate(p.speed_scale)))
            .await?;
        if let Some(volume) = ssip_volume(p.volume) {
            conn.set(&format!("SET self VOLUME {volume}")).await?;
        }
        conn.set("SET self NOTIFICATION ALL on").await?;
        Ok(conn)
    }
}

#[async_trait]
impl DirectSpeech for SsipEngine {
    async fn speak(
        &self,
        text: &str,
        voice_id: &str,
        p: &SynthParams,
        started: oneshot::Sender<()>,
        mut stop: oneshot::Receiver<()>,
    ) -> Result<()> {
        let mut conn = tokio::select! {
            biased;
            _ = &mut stop => return Ok(()),
            conn = self.prepare(voice_id, p) => conn?,
        };
        conn.command("SPEAK").await?.ok()?;
        conn.send(&ssip_body(&shell_safe(text))).await?;
        let followed = async {
            conn.reply().await?.ok()?;
            let mut started = Some(started);
            // BEGIN は、キュー投入の応答より先に届くこともある。
            loop {
                if conn.began {
                    if let Some(started) = started.take() {
                        let _ = started.send(());
                    }
                }
                if conn.ended {
                    break;
                }
                tokio::select! {
                    biased;
                    _ = &mut stop => {
                        // 自分の読み上げだけを取り消す。応答が返れば取り消されている(イベントは待たない)。
                        conn.set("CANCEL self").await?;
                        break;
                    }
                    message = conn.read() => {
                        message?;
                    }
                }
            }
            Ok::<_, OsError>(())
        }
        .await;
        if followed.is_err() {
            // 接続を閉じても speech-dispatcher は読み続けるので、取り消しを送っておく(応答は待たない)。
            let _ = conn.send("CANCEL self\r\n").await;
        }
        followed?;
        conn.quit().await;
        Ok(())
    }
}

#[async_trait]
impl SpeechEngine for SsipEngine {
    async fn voices(&self) -> Result<Vec<Voice>> {
        let voices = tokio::time::timeout(LIST_TIMEOUT, async {
            let mut conn = self.open().await?;
            let voices = self.list(&mut conn).await?;
            conn.quit().await;
            Ok::<_, OsError>(voices)
        })
        .await
        .map_err(|_| failed("timeout"))??;
        Ok(voices.iter().map(to_voice).collect())
    }

    async fn synthesize(&self, _text: &str, _voice_id: &str, _p: &SynthParams) -> Result<Vec<u8>> {
        Err(failed("this engine plays by itself").into())
    }

    fn direct(&self) -> Option<&dyn DirectSpeech> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::UiMessage;
    use crate::error::Error;
    use std::sync::{Arc, Mutex};
    use tokio::net::UnixListener;
    use tokio::sync::Notify;

    /// 偽サーバーの振る舞い。
    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        /// キューに入れた直後に END。
        Normal,
        /// `end.notify_one()` まで END を返さない。
        HoldEnd,
        /// 他のクライアントに取り消された。
        Canceled,
        /// キュー投入の応答より先に BEGIN と END が届く。
        EventsFirst,
        /// 何も返さない。
        Silent,
        /// 最初の行を受けたら切断する。
        Close,
        /// 本文の後だけ、応答を返さない。
        NoReplyToBody,
        /// `end.notify_one()` まで、BEGIN も返さない(他のクライアントの読み上げを待っている)。
        HoldBegin,
    }

    const VOICES: &[&str] = &[
        "Japanese\tja\tnone",
        "English (America)\ten-US\tnone",
        "English+Annie\ten\tAnnie",
    ];

    struct Server {
        path: PathBuf,
        received: Arc<Mutex<Vec<String>>>,
        end: Arc<Notify>,
        added: Arc<Mutex<Vec<&'static str>>>,
        task: tokio::task::JoinHandle<()>,
    }
    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
            let _ = std::fs::remove_file(&self.path);
        }
    }
    impl Server {
        fn start(mode: Mode) -> Self {
            let path = std::env::temp_dir().join(format!("ssip-{}.sock", uuid::Uuid::new_v4()));
            let listener = UnixListener::bind(&path).unwrap();
            let received = Arc::new(Mutex::new(Vec::new()));
            let end = Arc::new(Notify::new());
            let added = Arc::new(Mutex::new(Vec::new()));
            let (r, e, a) = (received.clone(), end.clone(), added.clone());
            let task = tokio::spawn(async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        return;
                    };
                    tokio::spawn(serve(stream, mode, r.clone(), e.clone(), a.clone()));
                }
            });
            Self {
                path,
                received,
                end,
                added,
                task,
            }
        }
        fn lines(&self) -> Vec<String> {
            self.received.lock().unwrap().clone()
        }
        fn engine(&self) -> SsipEngine {
            SsipEngine::new(
                Ok(self.path.clone()),
                "/bin/false".into(),
                Arc::new(|| "ja"),
                Duration::from_millis(500),
            )
        }
        async fn wait_for(&self, line: &str) {
            for _ in 0..200 {
                if self.lines().iter().any(|l| l == line) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{line} が届かない: {:?}", self.lines());
        }
    }

    async fn serve(
        stream: tokio::net::UnixStream,
        mode: Mode,
        received: Arc<Mutex<Vec<String>>>,
        end: Arc<Notify>,
        added: Arc<Mutex<Vec<&'static str>>>,
    ) {
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut in_data = false;
        let mut waiting_end = false;
        loop {
            let line = tokio::select! {
                l = lines.next_line() => match l {
                    Ok(Some(l)) => l,
                    _ => return,
                },
                _ = end.notified(), if waiting_end => {
                    waiting_end = false;
                    if mode == Mode::HoldBegin {
                        let _ = write.write_all(b"701-7\r\n701-1\r\n701 BEGIN\r\n").await;
                    }
                    let _ = write.write_all(b"702-7\r\n702-1\r\n702 END\r\n").await;
                    continue;
                }
            };
            received.lock().unwrap().push(line.clone());
            match mode {
                Mode::Silent => continue,
                Mode::Close => return,
                _ => {}
            }
            let reply: String = if in_data {
                if line != "." {
                    continue;
                }
                in_data = false;
                if mode == Mode::NoReplyToBody {
                    continue;
                }
                let queued = "225-7\r\n225 OK MESSAGE QUEUED\r\n";
                let begin = "701-7\r\n701-1\r\n701 BEGIN\r\n";
                let ended = "702-7\r\n702-1\r\n702 END\r\n";
                match mode {
                    Mode::HoldEnd => {
                        waiting_end = true;
                        format!("{queued}{begin}")
                    }
                    Mode::HoldBegin => {
                        waiting_end = true;
                        queued.to_string()
                    }
                    Mode::Canceled => format!("{queued}703-7\r\n703-1\r\n703 CANCELED\r\n"),
                    Mode::EventsFirst => format!("{begin}{ended}{queued}"),
                    _ => format!("{queued}{begin}{ended}"),
                }
            } else if line == "SPEAK" {
                in_data = true;
                "230 OK RECEIVING DATA\r\n".into()
            } else if line == "LIST SYNTHESIS_VOICES" {
                let mut out: String = VOICES
                    .iter()
                    .chain(added.lock().unwrap().iter())
                    .map(|v| format!("249-{v}\r\n"))
                    .collect();
                out.push_str("249 OK VOICE LIST SENT\r\n");
                out
            } else if line == "CANCEL self" {
                waiting_end = false;
                "213 OK CANCELED\r\n703-7\r\n703-1\r\n703 CANCELED\r\n".into()
            } else if line == "QUIT" {
                "231 HAPPY HACKING\r\n".into()
            } else {
                "208 OK\r\n".into()
            };
            if write.write_all(reply.as_bytes()).await.is_err() {
                return;
            }
        }
    }

    const P: SynthParams = SynthParams {
        speed_scale: 1.0,
        volume: 1.0,
    };

    /// 開始の知らせを見ないときの送り手。
    fn no_report() -> oneshot::Sender<()> {
        oneshot::channel().0
    }

    /// 停止しない(送り手を持ったままの)受け手。
    fn never() -> (oneshot::Sender<()>, oneshot::Receiver<()>) {
        oneshot::channel()
    }

    async fn speak(server: &Server, voice: &str) -> Result<()> {
        let (_keep, stop) = never();
        server
            .engine()
            .speak("こんにちは", voice, &P, no_report(), stop)
            .await
    }

    #[test]
    fn only_unix_socket_addresses_are_supported() {
        let ok = |a, x| socket_path(a, x).unwrap();
        assert_eq!(ok(Some("unix_socket:/x"), None), PathBuf::from("/x"));
        let default = PathBuf::from("/run/u/speech-dispatcher/speechd.sock");
        assert_eq!(ok(None, Some("/run/u")), default);
        assert_eq!(ok(Some("unix_socket:"), Some("/run/u")), default);
        for (a, x) in [
            (Some("inet_socket:host:6560"), Some("/run/u")),
            (None, None),
            (None, Some("")),
        ] {
            assert!(
                matches!(socket_path(a, x), Err(OsError::Unavailable(_))),
                "{a:?} {x:?}"
            );
        }
    }

    #[test]
    fn rate_and_volume_map_to_ssip_ranges() {
        assert_eq!(ssip_rate(1.0), 0);
        assert_eq!(ssip_rate(2.0), 100);
        assert_eq!(ssip_rate(0.5), -100);
        assert_eq!(ssip_volume(1.0), None);
        assert_eq!(ssip_volume(2.0), None);
        assert_eq!(ssip_volume(0.5), Some(0));
        assert_eq!(ssip_volume(0.1), Some(-80));
    }

    #[test]
    fn body_lines_are_dot_stuffed() {
        assert_eq!(ssip_body("a\n.\n..b\r\nc"), "a\r\n..\r\n...b\r\nc\r\n.\r\n");
        assert_eq!(ssip_body("\r.\r"), "..\r\n.\r\n");
    }

    #[test]
    fn voice_lines_are_parsed_and_variants_dropped() {
        assert_eq!(
            parse_voice_line("Japanese\tja\tnone"),
            Some(OsVoice {
                name: "Japanese".into(),
                language: "ja".into(),
                is_default: false,
                needs_network: false
            })
        );
        assert_eq!(parse_voice_line("x\tnone\tnone").unwrap().language, "");
        assert_eq!(parse_voice_line("English+Annie\ten\tAnnie"), None);
        assert_eq!(parse_voice_line(""), None);
    }

    #[tokio::test]
    async fn speaking_sends_the_commands_in_order_and_waits_for_end() {
        let server = Server::start(Mode::HoldEnd);
        let engine = server.engine();
        let task = tokio::spawn(async move {
            let (_keep, stop) = never();
            engine.speak("こんにちは", "", &P, no_report(), stop).await
        });
        server.wait_for(".").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!task.is_finished(), "END の前に戻っている");
        server.end.notify_one();
        task.await.unwrap().unwrap();
        server.wait_for("QUIT").await;
        assert_eq!(
            server.lines(),
            [
                "SET self CLIENT_NAME unknown:tsumugi:speech",
                "SET self PRIORITY text",
                "SET self LANGUAGE ja",
                "SET self RATE 0",
                "SET self NOTIFICATION ALL on",
                "SPEAK",
                "こんにちは",
                ".",
                "QUIT",
            ]
        );
    }

    #[tokio::test]
    async fn the_start_is_reported_only_once_speaking_begins() {
        let server = Server::start(Mode::HoldBegin);
        let engine = server.engine();
        let (begun, mut begun_rx) = oneshot::channel();
        let (_keep, stop) = never();
        let task = tokio::spawn(async move { engine.speak("a", "", &P, begun, stop).await });
        server.wait_for(".").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            begun_rx.try_recv(),
            Err(oneshot::error::TryRecvError::Empty),
            "順番待ちの間は知らせない"
        );
        server.end.notify_one();
        task.await.unwrap().unwrap();
        assert_eq!(begun_rx.try_recv(), Ok(()));
    }

    #[tokio::test]
    async fn the_start_is_reported_while_speaking_and_when_begin_comes_early() {
        for mode in [Mode::HoldEnd, Mode::EventsFirst] {
            let server = Server::start(mode);
            let engine = server.engine();
            let (begun, begun_rx) = oneshot::channel();
            let (_keep, stop) = never();
            let task = tokio::spawn(async move { engine.speak("a", "", &P, begun, stop).await });
            tokio::time::timeout(Duration::from_secs(2), begun_rx)
                .await
                .expect("知らせが無い")
                .unwrap();
            server.end.notify_one();
            task.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn a_failure_after_the_text_was_sent_cancels_it() {
        // 切断しても speech-dispatcher は読み続けるので、取り消してから失敗にする。
        let server = Server::start(Mode::NoReplyToBody);
        let (_keep, stop) = oneshot::channel();
        assert!(server
            .engine()
            .speak("a", "", &P, no_report(), stop)
            .await
            .is_err());
        server.wait_for("CANCEL self").await;
    }

    #[tokio::test]
    async fn speed_and_low_volume_are_sent() {
        let server = Server::start(Mode::Normal);
        let (_keep, stop) = never();
        let p = SynthParams {
            speed_scale: 2.0,
            volume: 0.5,
        };
        server
            .engine()
            .speak("a", "", &p, no_report(), stop)
            .await
            .unwrap();
        server.wait_for("SET self RATE 100").await;
        server.wait_for("SET self VOLUME 0").await;
    }

    #[tokio::test]
    async fn a_chosen_voice_with_spaces_is_sent_and_an_unknown_one_is_not() {
        let server = Server::start(Mode::Normal);
        speak(&server, "os:English (America)").await.unwrap();
        server
            .wait_for("SET self SYNTHESIS_VOICE English (America)")
            .await;
        let server = Server::start(Mode::Normal);
        speak(&server, "os:gone").await.unwrap();
        speak(&server, "os:English+Annie").await.unwrap();
        server.wait_for("SPEAK").await;
        assert!(!server
            .lines()
            .iter()
            .any(|l| l.starts_with("SET self SYNTHESIS_VOICE")));
    }

    #[tokio::test]
    async fn a_voice_name_with_a_newline_is_never_sent() {
        let server = Server::start(Mode::Normal);
        speak(&server, "os:Japanese\r\nQUIT").await.unwrap();
        server.wait_for("QUIT").await;
        let lines = server.lines();
        assert!(!lines
            .iter()
            .any(|l| l.starts_with("SET self SYNTHESIS_VOICE")));
        assert_eq!(lines.iter().filter(|l| *l == "QUIT").count(), 1);
        assert_eq!(lines.last().unwrap(), "QUIT");
    }

    #[tokio::test]
    async fn cancelled_by_another_client_is_success() {
        let server = Server::start(Mode::Canceled);
        speak(&server, "").await.unwrap();
    }

    #[tokio::test]
    async fn an_end_event_before_the_queued_reply_is_not_lost() {
        let server = Server::start(Mode::EventsFirst);
        tokio::time::timeout(Duration::from_secs(2), speak(&server, ""))
            .await
            .expect("END を取りこぼした")
            .unwrap();
    }

    #[tokio::test]
    async fn stop_sends_cancel_self() {
        let server = Server::start(Mode::HoldEnd);
        let engine = server.engine();
        let (tx, stop) = oneshot::channel();
        let task = tokio::spawn(async move { engine.speak("a", "", &P, no_report(), stop).await });
        server.wait_for(".").await;
        tx.send(()).unwrap();
        task.await.unwrap().unwrap();
        server.wait_for("CANCEL self").await;
    }

    #[tokio::test]
    async fn stop_before_speak_sends_nothing_to_speak() {
        let server = Server::start(Mode::Normal);
        let (tx, stop) = oneshot::channel();
        tx.send(()).unwrap();
        server
            .engine()
            .speak("a", "", &P, no_report(), stop)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!server.lines().iter().any(|l| l == "SPEAK"));
    }

    fn assert_failed(r: Result<()>) {
        assert!(
            matches!(r, Err(Error::Localized(UiMessage::SpeechOsFailed { .. }))),
            "{r:?}"
        );
    }

    #[tokio::test]
    async fn a_silent_or_closed_server_is_an_error_not_a_hang() {
        for mode in [Mode::Silent, Mode::Close] {
            let server = Server::start(mode);
            let r = tokio::time::timeout(Duration::from_secs(3), speak(&server, ""))
                .await
                .expect("固まった");
            assert_failed(r);
            let r = tokio::time::timeout(Duration::from_secs(3), server.engine().voices())
                .await
                .expect("固まった");
            assert_failed(r.map(|_| ()));
        }
    }

    #[tokio::test]
    async fn no_daemon_is_unavailable_and_the_detail_has_no_path() {
        let path = std::env::temp_dir().join(format!("none-{}.sock", uuid::Uuid::new_v4()));
        for program in ["/bin/false", "/nonexistent/speech-dispatcher"] {
            let engine = SsipEngine::new(
                Ok(path.clone()),
                program.into(),
                Arc::new(|| "ja"),
                Duration::from_millis(500),
            );
            let (_keep, stop) = never();
            let e = engine
                .speak("a", "", &P, no_report(), stop)
                .await
                .unwrap_err();
            let Error::Localized(UiMessage::SpeechOsUnavailable { detail }) = e else {
                panic!("{e}");
            };
            assert!(!detail.contains('/'), "{detail}");
        }
    }

    #[tokio::test]
    async fn a_voice_added_while_running_is_picked_up() {
        let server = Server::start(Mode::Normal);
        let mut engine = server.engine();
        engine.relist_after = Duration::ZERO;
        let (_keep, stop) = never();
        engine
            .speak("a", "os:New", &P, no_report(), stop)
            .await
            .unwrap();
        server.added.lock().unwrap().push("New\tja\tnone");
        let (_keep, stop) = never();
        engine
            .speak("a", "os:New", &P, no_report(), stop)
            .await
            .unwrap();
        server.wait_for("SET self SYNTHESIS_VOICE New").await;
    }

    #[test]
    fn characters_a_shell_could_interpret_become_spaces() {
        assert_eq!(shell_safe("a`b$c\\d\"e"), "a b c d e");
        assert_eq!(shell_safe("f 'g' &quot; (h)"), "f 'g' &quot; (h)");
    }

    #[test]
    fn variants_the_server_normalizes_back_become_spaces_too() {
        // speech-dispatcher は本文を NFKC で正規化するので、全角などの別表記は ASCII に戻る。
        assert_eq!(
            shell_safe("a｀b＄c＼d＂e\u{1FEF}f\u{FE68}g\u{FE69}h"),
            "a b c d e f g h"
        );
    }

    #[tokio::test]
    async fn the_text_is_sent_without_shell_characters() {
        let server = Server::start(Mode::Normal);
        let engine = server.engine();
        let (_keep, stop) = never();
        engine
            .speak("a `$(x)`", "", &P, no_report(), stop)
            .await
            .unwrap();
        server.wait_for("a   (x) ").await;
    }

    #[tokio::test]
    async fn listing_voices_returns_prefixed_ids() {
        let server = Server::start(Mode::Normal);
        let voices = server.engine().voices().await.unwrap();
        let ids: Vec<_> = voices.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["os:Japanese", "os:English (America)"]);
        server.wait_for("SET self LANGUAGE ja").await;
    }

    /// 実物の speech-dispatcher で確かめる: `cargo test real_speech_dispatcher -- --ignored --nocapture`。
    /// 音声の出力先が要る(無ければ、ALSA の既定を null にして `AudioOutputMethod "alsa"`)。
    #[tokio::test]
    #[ignore]
    async fn real_speech_dispatcher() {
        let engine = SsipEngine::from_env(Arc::new(|| "ja"));
        let voices = engine.voices().await.unwrap();
        println!("voices: {}", voices.len());
        assert!(voices.iter().all(|v| !v.id.contains('+')));
        let japanese = voices
            .iter()
            .find(|v| v.label.ends_with("(ja)"))
            .expect("日本語の声が無い");
        let spaced = voices
            .iter()
            .find(|v| v.id.contains(' '))
            .expect("空白を含む名前の声が無い");
        for voice in ["", japanese.id.as_str(), spaced.id.as_str()] {
            let (_keep, stop) = never();
            let (begun, mut begun_rx) = oneshot::channel();
            let started = std::time::Instant::now();
            tokio::time::timeout(
                Duration::from_secs(60),
                engine.speak("テストです。", voice, &P, begun, stop),
            )
            .await
            .expect("終わらない")
            .unwrap();
            println!("{voice:?}: {:?}", started.elapsed());
            assert_eq!(begun_rx.try_recv(), Ok(()), "BEGIN が来ていない");
        }
        let (tx, stop) = oneshot::channel();
        let long = "長い文章の読み上げです。".repeat(20);
        let speaking = engine.speak(&long, "", &P, no_report(), stop);
        tokio::pin!(speaking);
        tokio::select! {
            r = &mut speaking => panic!("停止の前に終わった: {r:?}"),
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
        tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), speaking)
            .await
            .expect("停止が効かない")
            .unwrap();
    }
}
