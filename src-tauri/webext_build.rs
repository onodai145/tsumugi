//! `webext/`(YouTube の埋め込み用の web extension)をビルドする。ターゲットが Linux のときだけ呼ぶ。

use std::{env, fs, path::PathBuf, process::Command, time::SystemTime};

const SOURCES: [&str; 2] = ["webext/extension.c", "webext/referer_match.c"];
const HEADER: &str = "webext/referer_match.h";

/// `webext/dist/libtsumugi_webext.so` を作る。失敗したらビルドを失敗させる(拡張の無い配布物を作らない)。
/// tauri-build がこのファイルを rerun-if-changed にするので、内容が変わらなければ書き換えない。
pub fn build() {
    let inputs: Vec<&str> = SOURCES.iter().copied().chain([HEADER]).collect();
    for file in &inputs {
        println!("cargo:rerun-if-changed={file}");
    }
    rerun_if_env_changed();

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
    // コンパイラと CFLAGS は cc クレートに決めさせる(CC_<target> や配布側の強化オプションを拾う)。
    // どのプロファイルでも同じ内容になるように、最適化とデバッグ情報は固定する(下の「書き換えない」判定のため)。
    let mut command = cc::Build::new()
        .cargo_metadata(false)
        .opt_level(2)
        .debug(false)
        .pic(true)
        .warnings(true)
        .extra_warnings(true)
        // 信頼できない内容を描画するプロセスに読み込むので、公開するのは入口だけにする。
        .flag("-fvisibility=hidden")
        .flag("-fstack-protector-strong")
        .get_compiler()
        .to_command();
    command.args(["-shared", "-Wl,--as-needed", "-Wl,-z,relro,-z,now"]);
    command.args(env::var("LDFLAGS").unwrap_or_default().split_whitespace());
    let status = command
        .arg("-o")
        .arg(&built)
        .args(SOURCES)
        .args(String::from_utf8_lossy(&flags.stdout).split_whitespace())
        .status()
        .unwrap_or_else(|e| panic!("C コンパイラを実行できません: {e}"));
    assert!(status.success(), "web extension のコンパイルに失敗しました");

    install(&built, &inputs);
}

/// cc クレートと pkg-config が読む変数。`rerun-if-*` を 1 つでも出すと、出したものしか見られなくなる。
fn rerun_if_env_changed() {
    let target = env::var("TARGET").unwrap_or_default();
    for var in ["PKG_CONFIG", "PKG_CONFIG_PATH", "LDFLAGS"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    for var in ["CC", "CFLAGS"] {
        println!("cargo:rerun-if-env-changed={var}");
        println!("cargo:rerun-if-env-changed=TARGET_{var}");
        println!("cargo:rerun-if-env-changed={var}_{target}");
        println!(
            "cargo:rerun-if-env-changed={var}_{}",
            target.replace('-', "_")
        );
    }
}

/// 内容が変わったときだけ、`webext/dist/` に置く。
fn install(built: &PathBuf, inputs: &[&str]) {
    let dest = PathBuf::from("webext/dist/libtsumugi_webext.so");
    let bytes = fs::read(built).expect("read built extension");
    if fs::read(&dest).ok().as_deref() == Some(bytes.as_slice()) {
        return;
    }
    fs::create_dir_all("webext/dist").expect("create webext/dist");
    // 別のターゲットディレクトリの並行ビルドが、書きかけを同梱しないように、rename で置き換える。
    let temp = dest.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&temp, bytes).expect("write extension");
    // 時刻を入力のものにそろえる。ビルド中の時刻のままだと、次のビルドが「変更された」と判断して、もう 1 回走る。
    let newest: SystemTime = inputs
        .iter()
        .map(|file| {
            fs::metadata(file)
                .and_then(|m| m.modified())
                .expect("source modification time")
        })
        .max()
        .expect("inputs");
    fs::File::options()
        .write(true)
        .open(&temp)
        .and_then(|file| file.set_modified(newest))
        .expect("set modification time");
    fs::rename(&temp, &dest).expect("install extension");
}
