//! Linux のメインウィンドウと、YouTube の埋め込み用の web extension(設計は
//! `docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md`)。

#[cfg(any(target_os = "linux", test))]
use std::path::{Path, PathBuf};

/// web extension のファイル名。`webext_build.rs`(ビルド)と `tauri.linux.conf.json`(同梱)と同じ名前にする。
#[cfg(any(target_os = "linux", test))]
const EXTENSION_FILE: &str = "libtsumugi_webext.so";

/// 拡張を置いたディレクトリ(`<resource_dir>/webext`)。拡張が無ければ `None`。
/// WebKit はディレクトリ内の拡張をすべて読み込むので、ここには自分の拡張だけを置く。
#[cfg(any(target_os = "linux", test))]
fn extension_dir(resource_dir: &Path) -> Option<PathBuf> {
    let dir = resource_dir.join("webext");
    dir.join(EXTENSION_FILE).is_file().then_some(dir)
}

/// Linux はメインウィンドウをコードで作る(`tauri.linux.conf.json` の `create: false`)。web extension の
/// 置き場所は、WebView を作る前にしか指定できないため。拡張が無くても、ウィンドウは作る。
#[cfg(target_os = "linux")]
pub(crate) fn create(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;

    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or("設定にメインウィンドウがありません")?;
    let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
    match app
        .path()
        .resource_dir()
        .ok()
        .and_then(|dir| extension_dir(&dir))
    {
        Some(dir) => builder = builder.extensions_path(dir),
        None => {
            const MESSAGE: &str = "web extension not found; YouTube embeds will not play";
            // リリースビルドは、ファイルログを有効にしないとロガーが無く、log::warn! は捨てられる。
            if log::log_enabled!(log::Level::Warn) {
                log::warn!("{MESSAGE}");
            } else {
                eprintln!("{MESSAGE}");
            }
        }
    }
    builder.build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn config(text: &str) -> Value {
        serde_json::from_str(text).expect("config")
    }

    #[test]
    fn referer_is_the_app_identifier() {
        let base = config(include_str!("../tauri.conf.json"));
        let header = include_str!("../webext/referer_match.h");
        let expected = format!(
            "#define TSUMUGI_REFERER \"https://{}\"",
            base["identifier"].as_str().expect("identifier")
        );
        assert!(header.contains(&expected), "{expected}");
    }

    /// 拡張の判定(C)を、このマシンの C コンパイラでビルドして呼ぶ。
    #[cfg(target_os = "linux")]
    #[test]
    fn referer_is_added_only_to_youtube_embed_pages_without_one() {
        // (URL, すでに Referer があるか, 足すか)
        let cases = [
            ("https://www.youtube.com/embed/aqz-KE-bpKQ", false, true),
            (
                "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?autoplay=1",
                false,
                true,
            ),
            ("https://www.youtube.com/embed/aqz-KE-bpKQ", true, false),
            ("http://www.youtube.com/embed/aqz-KE-bpKQ", false, false),
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", false, false),
            ("https://youtube.com/embed/aqz-KE-bpKQ", false, false),
            ("https://www.youtube.com.example/embed/x", false, false),
            (
                "https://example.com/https://www.youtube.com/embed/x",
                false,
                false,
            ),
            ("", false, false),
        ];

        let webext = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("webext");
        let dir = std::env::temp_dir().join(format!("tsumugi-referer-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // 引数は「0 か 1(Referer の有無), URL」の組。足すときだけ 1 を出す。
        std::fs::write(
            dir.join("main.c"),
            r#"#include <stdio.h>
#include <string.h>
#include "referer_match.h"
int main(int argc, char **argv) {
    for (int i = 1; i + 1 < argc; i += 2) {
        const char *value = tsumugi_referer_for(argv[i + 1], strcmp(argv[i], "1") == 0);
        putchar(value == NULL ? '0' : strcmp(value, TSUMUGI_REFERER) == 0 ? '1' : 'x');
    }
    return 0;
}
"#,
        )
        .unwrap();
        let bin = dir.join("match");
        let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
        let mut words = cc.split_whitespace();
        let status = std::process::Command::new(words.next().expect("CC が空です"))
            .args(words)
            .arg("-I")
            .arg(&webext)
            .arg(dir.join("main.c"))
            .arg(webext.join("referer_match.c"))
            .arg("-o")
            .arg(&bin)
            .status()
            .expect("run cc");
        assert!(status.success(), "referer_match.c をコンパイルできません");

        let mut command = std::process::Command::new(&bin);
        for (url, has_referer, _) in cases {
            command.arg(if has_referer { "1" } else { "0" }).arg(url);
        }
        let output = command.output().expect("run matcher");
        std::fs::remove_dir_all(&dir).unwrap();
        let got = String::from_utf8(output.stdout).unwrap();
        let want: String = cases.iter().map(|c| if c.2 { '1' } else { '0' }).collect();
        assert_eq!(got, want, "cases: {cases:?}");
    }

    /// 信頼できない内容を描画するプロセスに読み込むので、公開するのは入口だけにして、遅延解決もしない。
    #[cfg(target_os = "linux")]
    #[test]
    fn built_extension_is_hardened() {
        let library = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("webext/dist")
            .join(EXTENSION_FILE);
        let run = |program: &str, args: &[&str]| {
            let output = std::process::Command::new(program)
                .args(args)
                .arg(&library)
                .output()
                .unwrap_or_else(|e| panic!("{program}: {e}"));
            assert!(output.status.success(), "{program} が失敗しました");
            String::from_utf8(output.stdout).unwrap()
        };
        let symbols = run("nm", &["-D", "--defined-only"]);
        let exported: Vec<&str> = symbols
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .collect();
        assert_eq!(exported, ["webkit_web_extension_initialize"]);
        let dynamic = run("readelf", &["-dW"]);
        assert!(dynamic.contains("BIND_NOW"), "{dynamic}");
    }

    #[test]
    fn extension_dir_requires_the_built_library() {
        let root = std::env::temp_dir().join(format!("tsumugi-webext-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("webext")).unwrap();
        assert_eq!(extension_dir(&root), None);
        std::fs::write(root.join("webext").join(EXTENSION_FILE), b"x").unwrap();
        assert_eq!(extension_dir(&root), Some(root.join("webext")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `tauri.linux.conf.json` の windows は本体の配列を置き換えるので、`create: false` 以外はずらさない。
    #[test]
    fn linux_window_config_is_the_base_config_without_auto_creation() {
        let base = config(include_str!("../tauri.conf.json"));
        let linux = config(include_str!("../tauri.linux.conf.json"));
        assert_eq!(base["app"]["windows"].as_array().map(Vec::len), Some(1));
        let mut expected = base["app"]["windows"][0].clone();
        expected["create"] = Value::Bool(false);
        assert_eq!(linux["app"]["windows"], json!([expected]));
        assert!(linux["app"]["security"].is_null());
    }

    #[test]
    fn linux_bundle_contains_only_the_extension() {
        let linux = config(include_str!("../tauri.linux.conf.json"));
        let source = format!("webext/dist/{EXTENSION_FILE}");
        let target = format!("webext/{EXTENSION_FILE}");
        assert_eq!(linux["bundle"]["resources"], json!({ (source): target }));
        // Linux の設定は本体の resources と合わせて解決される。本体に足すときは、Linux の配布物に
        // 入ることを確かめて、このテストを直す。
        let base = config(include_str!("../tauri.conf.json"));
        assert!(base["bundle"]["resources"].is_null());
    }
}
