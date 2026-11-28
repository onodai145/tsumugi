//! Linux のメインウィンドウと、YouTube の埋め込み用の web extension(設計は
//! `docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md`)。

#[cfg(test)]
mod tests {
    use serde_json::Value;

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
        let status = std::process::Command::new(cc)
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
}
