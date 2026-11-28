//! `webext/`(YouTube の埋め込み用の web extension)をビルドする。ターゲットが Linux のときだけ呼ぶ。

use std::{env, fs, path::PathBuf, process::Command};

const SOURCES: [&str; 2] = ["webext/extension.c", "webext/referer_match.c"];

/// `webext/dist/libtsumugi_webext.so` を作る。失敗したらビルドを失敗させる(拡張の無い配布物を作らない)。
/// tauri-build がこのファイルを rerun-if-changed にするので、内容が変わらなければ書き換えない。
pub fn build() {
    for file in SOURCES.iter().chain(&["webext/referer_match.h"]) {
        println!("cargo:rerun-if-changed={file}");
    }
    for var in ["CC", "PKG_CONFIG", "PKG_CONFIG_PATH"] {
        println!("cargo:rerun-if-env-changed={var}");
    }

    let pkg_config = env::var("PKG_CONFIG").unwrap_or_else(|_| "pkg-config".into());
    let flags = Command::new(&pkg_config)
        .args([
            "--cflags",
            "--libs",
            "webkit2gtk-web-extension-4.1",
            "libsoup-3.0",
        ])
        .output()
        .unwrap_or_else(|e| panic!("{pkg_config} を実行できません: {e}"));
    assert!(
        flags.status.success(),
        "web extension の依存が見つかりません(libwebkit2gtk-4.1-dev が必要): {}",
        String::from_utf8_lossy(&flags.stderr)
    );

    let built = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("libtsumugi_webext.so");
    let cc = env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut cc_words = cc.split_whitespace();
    let status = Command::new(cc_words.next().expect("CC が空です"))
        .args(cc_words)
        .args(["-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-o"])
        .arg(&built)
        .args(SOURCES)
        .args(String::from_utf8_lossy(&flags.stdout).split_whitespace())
        .status()
        .unwrap_or_else(|e| panic!("{cc} を実行できません: {e}"));
    assert!(status.success(), "web extension のコンパイルに失敗しました");

    let dest = PathBuf::from("webext/dist/libtsumugi_webext.so");
    let bytes = fs::read(&built).expect("read built extension");
    if fs::read(&dest).ok().as_deref() != Some(bytes.as_slice()) {
        fs::create_dir_all("webext/dist").expect("create webext/dist");
        fs::write(&dest, bytes).expect("write extension");
    }
}
