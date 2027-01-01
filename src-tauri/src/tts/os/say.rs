//! macOS の読み上げ。`/usr/bin/say` に WAV を一時ファイルへ書かせる(Issue #837)。

use super::types::{OsError, OsVoice};
use super::wav_engine::WavBackend;
use async_trait::async_trait;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Output, Stdio};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const LIST_TIMEOUT: Duration = Duration::from_secs(10);
const SYNTH_TIMEOUT: Duration = Duration::from_secs(30);
/// `say` の標準の話速(1 分あたりの語数)として扱う値。
const BASE_RATE: f32 = 180.0;

/// `say -v ?` の出力(`名前  言語  # 例文`)を読む。名前は空白を含むことがある。
pub fn parse_say_voices(output: &str) -> Vec<OsVoice> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.split_once('#').map_or(line, |(head, _)| head);
            let (name, language) = line.trim_end().rsplit_once(char::is_whitespace)?;
            let name = name.trim();
            (!name.is_empty()).then(|| OsVoice {
                name: name.into(),
                language: language.into(),
                is_default: false,
                needs_network: false,
            })
        })
        .collect()
}

/// `say` は本文の `[[…]]` を埋め込みコマンド(長い無音、話速など)として解釈する。本文は第三者が書くので、
/// 区切りの `[[` を崩す(区切りの変更も `[[` から始まる)。
fn neutralize_commands(text: &str) -> String {
    let mut text = text.to_string();
    while text.contains("[[") {
        text = text.replace("[[", "[ [");
    }
    text
}

fn spawn_error(e: std::io::Error) -> OsError {
    if e.kind() == std::io::ErrorKind::NotFound {
        OsError::Unavailable("say is not available".into())
    } else {
        OsError::Failed(format!("say: {}", e.kind()))
    }
}

fn exit_error(status: ExitStatus) -> OsError {
    OsError::Failed(match status.code() {
        Some(code) => format!("say exited with status {code}"),
        None => "say was killed".into(),
    })
}

/// drop で消す(成功・失敗・future の破棄のどれでも残さない)。
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// 自分だけが読める置き場を作る。
fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

pub struct SayBackend {
    program: PathBuf,
    dir: PathBuf,
}

impl SayBackend {
    /// `dir` は一時ファイルの置き場。前回の強制終了などで残ったファイルは、ここで消す。
    pub fn new(program: PathBuf, dir: PathBuf) -> Self {
        if ensure_dir(&dir).is_err() {
            log::warn!("読み上げ: 一時ファイルの置き場を作れませんでした");
        }
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
        Self { program, dir }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.stderr(Stdio::null()).kill_on_drop(true);
        // GUI から起動すると LANG が無いので、本文を UTF-8 として読ませる。
        command.env_remove("LC_ALL").env("LC_CTYPE", "UTF-8");
        command
    }
}

#[async_trait]
impl WavBackend for SayBackend {
    async fn list(&self) -> Result<Vec<OsVoice>, OsError> {
        let run = self
            .command()
            .args(["-v", "?"])
            .stdin(Stdio::null())
            .output();
        let Output { status, stdout, .. } = tokio::time::timeout(LIST_TIMEOUT, run)
            .await
            .map_err(|_| OsError::Failed("say timed out".into()))?
            .map_err(spawn_error)?;
        if !status.success() {
            return Err(exit_error(status));
        }
        Ok(parse_say_voices(&String::from_utf8_lossy(&stdout)))
    }

    async fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<u8>, OsError> {
        ensure_dir(&self.dir)
            .map_err(|e| OsError::Failed(format!("temporary directory: {}", e.kind())))?;
        // 子プロセスより先に宣言する(後に drop され、`say` を止めてから消す)。
        let file = TempFile(self.dir.join(format!("{}.wav", uuid::Uuid::new_v4())));
        let mut command = self.command();
        command.arg("-v").arg(voice);
        if speed != 1.0 {
            command
                .arg("-r")
                .arg(format!("{}", (BASE_RATE * speed).round()));
        }
        // 本文は標準入力で渡す(プロセスの一覧に本文を出さない)。
        command
            .arg("-o")
            .arg(&file.0)
            .args(["--file-format=WAVE", "--data-format=LEI16@22050", "-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        let mut child = command.spawn().map_err(spawn_error)?;
        let stdin = child.stdin.take();
        let text = neutralize_commands(text);
        let run = async {
            if let Some(mut stdin) = stdin {
                // 書けなくても、結果は終了コードで分かる。
                let _ = stdin.write_all(text.as_bytes()).await;
            }
            child.wait().await
        };
        let status = tokio::time::timeout(SYNTH_TIMEOUT, run)
            .await
            .map_err(|_| OsError::Failed("say timed out".into()))?
            .map_err(|e| OsError::Failed(format!("say: {}", e.kind())))?;
        if !status.success() {
            return Err(exit_error(status));
        }
        tokio::fs::read(&file.0)
            .await
            .map_err(|e| OsError::Failed(format!("say output: {}", e.kind())))
    }

    fn preferred(&self) -> &'static [&'static str] {
        &["Kyoko"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::Duration;

    /// テストごとの作業場所。偽の `say`(シェルスクリプト)と、その記録を置く。
    struct Fake {
        root: PathBuf,
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    impl Fake {
        /// `tail` は、引数と標準入力を記録して `-o` のファイルを書いた後に実行する。
        fn new(tail: &str) -> Self {
            let root = std::env::temp_dir().join(format!("say-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            let script = format!(
                r#"#!/bin/sh
printf '%s\n' "$@" > '{root}/args'
if [ "$2" = "?" ]; then
  echo 'Kyoko               ja_JP    # こんにちは'
  exit 0
fi
cat > '{root}/stdin'
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then printf 'RIFFfake' > "$2"; fi
  shift
done
{tail}
"#,
                root = root.display(),
            );
            // 書き込み用のファイル記述子をテストのプロセスに持たせない(実行時の ETXTBSY を避ける)。
            let mut writer = std::process::Command::new("sh")
                .args(["-c", "cat > \"$0\" && chmod 700 \"$0\""])
                .arg(root.join("say"))
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            std::io::Write::write_all(&mut writer.stdin.take().unwrap(), script.as_bytes())
                .unwrap();
            assert!(writer.wait().unwrap().success());
            Self { root }
        }
        fn dir(&self) -> PathBuf {
            self.root.join("out")
        }
        fn backend(&self) -> SayBackend {
            SayBackend::new(self.root.join("say"), self.dir())
        }
        fn args(&self) -> Vec<String> {
            std::fs::read_to_string(self.root.join("args"))
                .unwrap()
                .lines()
                .map(String::from)
                .collect()
        }
        fn stdin(&self) -> String {
            std::fs::read_to_string(self.root.join("stdin")).unwrap()
        }
        fn files(&self) -> usize {
            std::fs::read_dir(self.dir()).unwrap().count()
        }
    }

    #[test]
    fn say_reads_its_input_as_utf8_even_without_a_locale() {
        let backend = SayBackend::new("say".into(), std::env::temp_dir().join("say-env"));
        let command = backend.command();
        let envs: Vec<_> = command.as_std().get_envs().collect();
        assert!(
            envs.contains(&("LC_CTYPE".as_ref(), Some("UTF-8".as_ref()))),
            "{envs:?}"
        );
        // `LC_ALL` があると `LC_CTYPE` より優先されるので、外す。
        assert!(envs.contains(&("LC_ALL".as_ref(), None)), "{envs:?}");
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("say-env"));
    }

    #[test]
    fn say_voice_lines_are_parsed_including_names_with_spaces() {
        let v = parse_say_voices(concat!(
            "Kyoko               ja_JP    # こんにちは\n",
            "Eddy (Japanese (Japan)) ja_JP    # こんにちは\n",
            "Bad News            en_US    # Hello\n",
            "\n",
        ));
        let names: Vec<_> = v
            .iter()
            .map(|v| (v.name.as_str(), v.language.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Kyoko", "ja_JP"),
                ("Eddy (Japanese (Japan))", "ja_JP"),
                ("Bad News", "en_US")
            ]
        );
        assert!(v.iter().all(|v| !v.is_default && !v.needs_network));
    }

    #[tokio::test]
    async fn listing_asks_say_for_its_voices() {
        let fake = Fake::new("");
        let voices = fake.backend().list().await.unwrap();
        assert_eq!(voices[0].name, "Kyoko");
        assert_eq!(fake.args(), ["-v", "?"]);
    }

    #[tokio::test]
    async fn say_gets_the_text_on_stdin_and_no_rate_at_normal_speed() {
        let fake = Fake::new("");
        let out = fake
            .backend()
            .synthesize("秘密の本文", "Kyoko", 1.0)
            .await
            .unwrap();
        assert_eq!(out, b"RIFFfake");
        assert_eq!(fake.stdin(), "秘密の本文");
        let args = fake.args();
        assert!(!args.iter().any(|a| a.contains("秘密") || a == "-r"));
        assert_eq!(args[..2], ["-v", "Kyoko"]);
        assert_eq!(args[2], "-o");
        assert_eq!(
            args[4..],
            ["--file-format=WAVE", "--data-format=LEI16@22050", "-f", "-"]
        );
    }

    #[tokio::test]
    async fn say_gets_the_rate_for_other_speeds() {
        for (speed, rate) in [(2.0, "360"), (0.5, "90")] {
            let fake = Fake::new("");
            fake.backend()
                .synthesize("a", "Kyoko", speed)
                .await
                .unwrap();
            let args = fake.args();
            let at = args.iter().position(|a| a == "-r").unwrap();
            assert_eq!(args[at + 1], rate);
        }
    }

    #[tokio::test]
    async fn embedded_speech_commands_in_the_note_are_neutralized() {
        let fake = Fake::new("");
        fake.backend()
            .synthesize("a[[slnc 600000]]b[[[rate 1]]", "Kyoko", 1.0)
            .await
            .unwrap();
        assert_eq!(fake.stdin(), "a[ [slnc 600000]]b[ [ [rate 1]]");
    }

    #[tokio::test]
    async fn say_leaves_no_file_behind_after_success_or_failure() {
        let fake = Fake::new("");
        fake.backend().synthesize("a", "Kyoko", 1.0).await.unwrap();
        assert_eq!(fake.files(), 0);
        let fake = Fake::new("exit 1");
        let e = fake
            .backend()
            .synthesize("a", "Kyoko", 1.0)
            .await
            .unwrap_err();
        assert!(matches!(e, OsError::Failed(_)), "{e:?}");
        assert_eq!(fake.files(), 0);
    }

    #[tokio::test]
    async fn dropping_a_running_say_removes_its_file() {
        let fake = Fake::new("exec sleep 5");
        let backend = fake.backend();
        {
            let running = backend.synthesize("a", "Kyoko", 1.0);
            tokio::pin!(running);
            let written = async {
                while fake.files() == 0 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            tokio::select! {
                r = &mut running => panic!("終わった: {r:?}"),
                _ = written => {}
            }
        }
        assert_eq!(fake.files(), 0);
    }

    #[tokio::test]
    async fn leftover_files_are_removed_on_start() {
        let fake = Fake::new("");
        std::fs::create_dir_all(fake.dir()).unwrap();
        std::fs::write(fake.dir().join("x.wav"), b"old").unwrap();
        let _backend = fake.backend();
        assert_eq!(fake.files(), 0);
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(fake.dir()).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o700);
    }

    #[tokio::test]
    async fn a_missing_say_is_unavailable() {
        let fake = Fake::new("");
        let backend = SayBackend::new("/nonexistent/say".into(), fake.dir());
        for e in [
            backend.list().await.unwrap_err(),
            backend.synthesize("a", "Kyoko", 1.0).await.unwrap_err(),
        ] {
            let OsError::Unavailable(detail) = e else {
                panic!("{e:?}");
            };
            assert!(!detail.contains('/'), "{detail}");
        }
        assert_eq!(fake.files(), 0);
    }
}
