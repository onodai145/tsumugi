// `llama_target`(cfg `llama_target` を立てる条件)。単体テストのために別ファイルにしてある。
// `include!` ではなく `mod` で読む: `cargo fmt` は `mod` をたどって対象を集める(Issue #672)。
mod llama_target;
mod webext_build;

/// `git` を実行して、標準出力の前後の空白を除いたものを返す。失敗したら `None`。
fn git(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
}

/// コミットが進んだら、ハッシュを埋め込み直す。
///
/// `rerun-if-changed` を 1 つでも出すと、cargo は列挙したファイルが変わったときしかこの
/// スクリプトを再実行しない。HEAD と、HEAD が指すブランチの ref を見ないと、最初のビルドの
/// ハッシュが残り続ける(AUR の `tsumugi-git` が古いハッシュを表示した)。
/// 存在しないパスは cargo が「常に変わった」とみなして毎回再実行するので、あるものだけを出す
/// (ref が `packed-refs` にだけある場合は、`packed-refs` が変わるのを見る)。
fn watch_git_head() {
    let mut names = vec!["HEAD".to_string(), "packed-refs".to_string()];
    if let Some(branch_ref) = git(&["symbolic-ref", "-q", "HEAD"]) {
        names.push(branch_ref);
    }
    for name in names {
        if let Some(path) = git(&["rev-parse", "--git-path", &name]) {
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
}

/// プラグインのゲスト(wasm、Issue #559)が無いと、`include_bytes!` が分かりにくい失敗になる。作り方を言って止める。
fn check_plugin_guest() {
    let path = "plugin-guest/dist/guest.wasm";
    if !std::path::Path::new(path).exists() {
        panic!(
            "{path} がありません。`scripts/build-plugin-guest.sh` で作るか、CI の成果物 `plugin-guest` を置いてください \
             (docs/superpowers/specs/2026-12-26-issue-559-plugin-wasm-isolation-design.md)"
        );
    }
    println!("cargo:rerun-if-changed={path}");
}

fn main() {
    check_plugin_guest();
    println!("cargo:rerun-if-changed=llama_target.rs");
    println!("cargo:rustc-check-cfg=cfg(llama_target)");
    let feature = std::env::var_os("CARGO_FEATURE_LOCAL_TRANSLATE").is_some();
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if llama_target::llama_target(feature, &os, &arch) {
        println!("cargo:rustc-cfg=llama_target");
    }

    let git_hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=TSUMUGI_GIT_HASH={git_hash}");
    watch_git_head();

    // Linux の web extension は、tauri-build がリソースとして確かめる前に作る。
    // `cfg!(target_os)` はビルドする側の OS なので使わない(Linux 上の Android のビルドで失敗する)。
    println!("cargo:rerun-if-changed=webext_build.rs");
    if os == "linux" {
        webext_build::build();
    }

    tauri_build::build()
}
