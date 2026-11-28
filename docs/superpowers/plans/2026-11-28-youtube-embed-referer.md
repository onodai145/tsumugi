# Linux の YouTube 埋め込みに Referer を足す Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Linux のビルド版で、URL プレビューの埋め込みプレイヤーから YouTube を再生できるようにする。

**Architecture:** WebKitGTK の web extension(C)が、YouTube の埋め込みページへのリクエストに Referer を足す。`build.rs` がビルドし、`tauri.linux.conf.json` がリソースとして同梱する。Linux だけメインウィンドウをコードで作り、拡張の置き場所を指定する。

**Tech Stack:** C(`webkit2gtk-web-extension-4.1`、`libsoup-3.0`)、Rust(Tauri 2.12.7)、WebdriverIO

**Spec:** `docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md`

## Global Constraints

- 対象は Linux だけ。Android・macOS・Windows のビルドと挙動を変えない。
- Referer の値は `https://com.onodai.tsumugi`(`tauri.conf.json` の `identifier`)。**すでに Referer があるリクエストは変えない。**
- 対象の URL は、接頭辞が `https://www.youtube.com/embed/` か `https://www.youtube-nocookie.com/embed/` のものだけ。拡張はログを出さない。
- 拡張の置き場所は `resource_dir()/webext` だけ。環境変数などで差し替えられるようにしない。
- **AppImage か、展開した配置(AUR と同じ)で拡張が読み込めず、拡張や設定の小さな変更で直らない場合は、止めて相談する**(代替は「外部ブラウザで開く」)。
- 説明・コメント・文書は日本語(`CLAUDE.md` は周囲に合わせて英語)。
- コミットは `type(scope): 件名` の 1 行 + `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`。`--no-verify` は使わない。コミットが失敗・タイムアウトしたら、再試行せずに報告する。
- `git add` はパスを明示する。push と PR 作成は、指示があるまで行わない。
- プロセスの終了は正確な PID だけ(`pkill` / `killall` は使わない)。ユーザーの実データと開発サーバー(5173)に触れない。
- 重いビルドは `systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G env CARGO_BUILD_JOBS=4 …` で実行する。

## Review Focus

1. **拡張が無い配布物**(壊れたインストール、手で消した)。アプリは起動し、警告ログだけを出すこと → Task 2 の `extension_dir` のテストと Task 4 Step 3
2. **YouTube を装う URL**(`www.youtube.com.example`、パスに URL を含む、`http:`)。Referer を足さないこと → Task 1
3. **すでに Referer があるリクエスト**(`cargo tauri dev`)。変えないこと → Task 1
4. **`build.rs` が毎回 `dist/` を書き換えて、ビルドが毎回走り直す**。変更が無ければ再ビルドされないこと → Task 4 Step 2 と Step 7
5. **コードで作るウィンドウが、設定のウィンドウとずれる**(タイトル、大きさ、後から本体の設定だけを変える) → Task 2 のテスト

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/webext/referer_match.c` / `.h`(新規) | どのリクエストに何を足すかの判定 |
| `src-tauri/webext/extension.c`(新規) | web extension 本体 |
| `src-tauri/webext_build.rs`(新規) | 拡張をビルドする(`build.rs` から呼ぶ) |
| `src-tauri/tauri.linux.conf.json`(新規) | 同梱と、ウィンドウを自動で作らない指定 |
| `src-tauri/src/main_window.rs`(新規) | ウィンドウの作成、拡張の置き場所、テスト |
| `src-tauri/build.rs` / `src/lib.rs` / `.gitignore` | 呼び出しと除外 |
| `e2e/scripts/run-app.sh` | 起動するバイナリを差し替えられるようにする |

---

### Task 0: 依存を用意する

- [ ] **Step 1: worktree で依存を入れる**

作業場所は `/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/youtube-referer`(`fix/youtube-embed-referer`)。以降のパスはここからの相対。

```bash
(cd frontend && pnpm install --frozen-lockfile && pnpm build)
(cd e2e && pnpm install --frozen-lockfile)
git status --short   # 何も出ないこと
pkg-config --modversion webkit2gtk-web-extension-4.1 libsoup-3.0
df -h /home; free -m
```

---

### Task 1: 判定と拡張の本体

**Files:**
- Create: `src-tauri/webext/referer_match.h`、`src-tauri/webext/referer_match.c`、`src-tauri/webext/extension.c`、`src-tauri/src/main_window.rs`
- Modify: `src-tauri/src/lib.rs`(`mod filter;` の直後)

**Interfaces:**
- Produces: `const char *tsumugi_referer_for(const char *url, bool has_referer)`(足す値か `NULL`)、`TSUMUGI_REFERER`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/lib.rs` の `mod filter;` の直後に `mod main_window;` を足す。`src-tauri/src/main_window.rs`:

```rust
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
            ("https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?autoplay=1", false, true),
            ("https://www.youtube.com/embed/aqz-KE-bpKQ", true, false),
            ("http://www.youtube.com/embed/aqz-KE-bpKQ", false, false),
            ("https://www.youtube.com/watch?v=aqz-KE-bpKQ", false, false),
            ("https://youtube.com/embed/aqz-KE-bpKQ", false, false),
            ("https://www.youtube.com.example/embed/x", false, false),
            ("https://example.com/https://www.youtube.com/embed/x", false, false),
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
```

- [ ] **Step 2: 失敗することを確かめる**

```bash
cd src-tauri && systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G \
  env CARGO_BUILD_JOBS=4 cargo test --no-default-features --features custom-protocol main_window
```

期待: `webext/referer_match.h` が無いのでコンパイルエラー。

- [ ] **Step 3: 実装する**

`src-tauri/webext/referer_match.h`:

```c
/* YouTube の埋め込みへのリクエストに足す Referer の判定(設計は
 * docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md)。 */
#pragma once
#include <stdbool.h>

/* アプリの ID(tauri.conf.json の identifier)をホストにした URL。YouTube が指定する形。 */
#define TSUMUGI_REFERER "https://com.onodai.tsumugi"

/* url へのリクエストに足す Referer。足さない場合は NULL。 */
const char *tsumugi_referer_for(const char *url, bool has_referer);
```

`src-tauri/webext/referer_match.c`:

```c
#include "referer_match.h"
#include <stddef.h>
#include <string.h>

const char *tsumugi_referer_for(const char *url, bool has_referer) {
    static const char *const prefixes[] = {
        "https://www.youtube.com/embed/",
        "https://www.youtube-nocookie.com/embed/",
    };
    if (url == NULL || has_referer)
        return NULL;
    for (size_t i = 0; i < sizeof prefixes / sizeof *prefixes; i++) {
        if (strncmp(url, prefixes[i], strlen(prefixes[i])) == 0)
            return TSUMUGI_REFERER;
    }
    return NULL;
}
```

`src-tauri/webext/extension.c`:

```c
/* Linux の WebKitGTK に読み込む web extension。tauri://localhost の画面からは Referer が送られず、
 * YouTube の埋め込みがエラー 153 になるので、埋め込みページへのリクエストにだけ足す。
 * 利用者が開いた URL を残さないよう、ログは出さない。 */
#include <libsoup/soup.h>
#include <webkit2/webkit-web-extension.h>

#include "referer_match.h"

static gboolean on_send_request(WebKitWebPage *page, WebKitURIRequest *request,
                                WebKitURIResponse *redirected_response, gpointer user_data) {
    (void)page;
    (void)redirected_response;
    (void)user_data;
    SoupMessageHeaders *headers = webkit_uri_request_get_http_headers(request);
    if (headers == NULL)
        return FALSE;
    const char *referer = tsumugi_referer_for(webkit_uri_request_get_uri(request),
                                              soup_message_headers_get_one(headers, "Referer") != NULL);
    if (referer != NULL)
        soup_message_headers_replace(headers, "Referer", referer);
    return FALSE; /* リクエストは止めない */
}

static void on_page_created(WebKitWebExtension *extension, WebKitWebPage *page, gpointer user_data) {
    (void)extension;
    (void)user_data;
    g_signal_connect(page, "send-request", G_CALLBACK(on_send_request), NULL);
}

G_MODULE_EXPORT void webkit_web_extension_initialize(WebKitWebExtension *extension) {
    g_signal_connect(extension, "page-created", G_CALLBACK(on_page_created), NULL);
}
```

- [ ] **Step 4: 通ることと、拡張がコンパイルできることを確かめる**

Step 2 のコマンドで 2 件 PASS。続けて:

```bash
cd src-tauri && cc -shared -fPIC -O2 -Wall -Wextra -o /dev/null webext/extension.c webext/referer_match.c \
  $(pkg-config --cflags --libs webkit2gtk-web-extension-4.1 libsoup-3.0)
```

期待: エラーも警告も出ない。

- [ ] **Step 5: 整形してコミット**

```bash
cd src-tauri && cargo +stable fmt --all && cargo +stable fmt --all -- --check && cd ..
git add src-tauri/webext/referer_match.h src-tauri/webext/referer_match.c src-tauri/webext/extension.c src-tauri/src/main_window.rs src-tauri/src/lib.rs
git commit -m "feat(webext): YouTubeの埋め込みにRefererを足す拡張を追加" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: ビルド、同梱、ウィンドウの作成

**Files:**
- Create: `src-tauri/webext_build.rs`、`src-tauri/tauri.linux.conf.json`
- Modify: `src-tauri/build.rs`、`src-tauri/.gitignore`、`src-tauri/src/main_window.rs`、`src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 の C ファイル
- Produces: `main_window::create(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>>`、`target/<profile>/webext/libtsumugi_webext.so`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/main_window.rs` の `tests` に足す(`use serde_json::Value;` を `use serde_json::{json, Value};` に、`use super::*;` を追加):

```rust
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
    }
```

- [ ] **Step 2: 失敗することを確かめる**

Task 1 Step 2 のコマンド。期待: `tauri.linux.conf.json`、`extension_dir` が無いのでコンパイルエラー。

- [ ] **Step 3: 実装する**

`src-tauri/src/main_window.rs` の `tests` より前に足す:

```rust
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
        None => log::warn!("web extension not found; YouTube embeds will not play"),
    }
    builder.build()?;
    Ok(())
}
```

`src-tauri/src/lib.rs` の `.setup(move |app| {` の `builder.mount_events(app);` の直後:

```rust
            // Linux はメインウィンドウをここで作る。以降の処理はウィンドウがある前提なので、最初に作る。
            #[cfg(target_os = "linux")]
            main_window::create(app)?;
```

`src-tauri/tauri.linux.conf.json`:

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "app": {
    "windows": [
      {
        "title": "tsumugi",
        "width": 800,
        "height": 600,
        "resizable": true,
        "fullscreen": false,
        "create": false
      }
    ]
  },
  "bundle": {
    "resources": {
      "webext/dist/libtsumugi_webext.so": "webext/libtsumugi_webext.so"
    }
  }
}
```

`src-tauri/webext_build.rs`:

```rust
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
```

`src-tauri/build.rs`: `mod llama_target;` の下に `mod webext_build;` を足し、`tauri_build::build()` の直前に:

```rust
    // Linux の web extension は、tauri-build がリソースとして確かめる前に作る。
    // `cfg!(target_os)` はビルドする側の OS なので使わない(Linux 上の Android のビルドで失敗する)。
    println!("cargo:rerun-if-changed=webext_build.rs");
    if os == "linux" {
        webext_build::build();
    }
```

`src-tauri/.gitignore` の末尾:

```
# build.rs が作る web extension
/webext/dist/
```

- [ ] **Step 4: テストが通ることを確かめる**

Task 1 Step 2 のコマンド。期待: 5 件すべて PASS。`git status --short` に `webext/dist` が出ないこと。

- [ ] **Step 5: ビルドして、拡張が WebProcess に読み込まれることを確かめる**

`e2e/scripts/run-app.sh` の `BINARY=` の行を次にする:

```bash
# TSUMUGI_E2E_BINARY で、配布物(AppImage など)を同じ隔離環境で起動できる。
BINARY="${TSUMUGI_E2E_BINARY:-$REPO_ROOT/src-tauri/target/debug/tsumugi}"
```

```bash
cd src-tauri && systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G \
  env CARGO_BUILD_JOBS=4 cargo build --no-default-features --features custom-protocol
ls target/debug/webext/
cd ../e2e && ./scripts/gen-ca.sh && mkdir -p specs-tmp
```

コミットしない使い捨ての `e2e/specs-tmp/loaded.e2e.ts`:

```ts
import { execSync } from "node:child_process";

describe("web extension", () => {
  it("WebProcess に読み込まれる", async () => {
    await browser.waitUntil(
      async () => browser.execute(() => (document.getElementById("app")?.children.length ?? 0) > 0),
      { timeout: 30000 },
    );
    // 開発用のビルド(Vite を読む)を起動していないことを確かめる。違うバイナリでは結果が当てにならない。
    const origin = await browser.execute(() => location.origin);
    console.log(`[webext] origin=${origin}`);
    if (origin !== "tauri://localhost") throw new Error(`埋め込みビルドではない: ${origin}`);
    const mapped = execSync("grep -h libtsumugi_webext /proc/[0-9]*/maps 2>/dev/null | awk '{print $6}' | sort -u || true", {
      encoding: "utf-8",
    }).trim();
    console.log(`[webext] mapped=${mapped}`);
    if (!mapped) throw new Error("拡張が読み込まれていない");
  });
});
```

```bash
NODE_EXTRA_CA_CERTS=./certs/ca.pem xvfb-run -a pnpm exec wdio run wdio.conf.ts --spec ./specs-tmp/loaded.e2e.ts
```

期待: 成功し、`mapped=` が `src-tauri/target/debug/webext/libtsumugi_webext.so`。実行前に、ほかの tsumugi が同じ拡張を読み込んでいないことを `grep -l libtsumugi_webext /proc/[0-9]*/maps` で確かめる(出力が無いこと)。

- [ ] **Step 6: 整形、clippy、コミット**

```bash
cd src-tauri && cargo +stable fmt --all && cargo +stable fmt --all -- --check
systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G env CARGO_BUILD_JOBS=4 \
  cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings
cd .. && git status --short
git add src-tauri/webext_build.rs src-tauri/build.rs src-tauri/tauri.linux.conf.json src-tauri/.gitignore src-tauri/src/main_window.rs src-tauri/src/lib.rs e2e/scripts/run-app.sh
git commit -m "fix(preview): LinuxでYouTubeの埋め込みを再生できるようにする" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

`Cargo.lock` やバインディングに差分が出た場合は、内容を確認してから扱う。

---

### Task 3: AppImage と AUR の配置(関門)

**Files:** コミットするコードは無い(直す必要があった場合は、その変更をコミットする)。

- [ ] **Step 1: AppImage と deb を作る**

`free -m` と `df -h /home` を確認してから、バックグラウンドで実行する(バンドラは 40 分以上止まることがある)。

```bash
cd src-tauri && systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G env CARGO_BUILD_JOBS=4 \
  timeout 3600 cargo tauri build --debug --bundles appimage,deb,rpm -- --no-default-features --features custom-protocol
ls target/debug/bundle/appimage/*.AppImage target/debug/bundle/deb/*.deb target/debug/bundle/rpm/*.rpm
```

- [ ] **Step 2: 中身を確かめる**

```bash
D=<scratch>/pkg && mkdir -p $D/app $D/deb
APPIMAGE=$(ls "$PWD"/target/debug/bundle/appimage/*.AppImage)
(cd $D/app && "$APPIMAGE" --appimage-extract >/dev/null && find squashfs-root -name 'libtsumugi_webext.so')
(cd $D/deb && ar x $(ls "$OLDPWD"/target/debug/bundle/deb/*.deb) && tar -tf data.tar.* | grep libtsumugi_webext)
```

期待: AppImage は `squashfs-root/usr/lib/tsumugi/webext/libtsumugi_webext.so`、deb は `usr/lib/tsumugi/webext/libtsumugi_webext.so`。rpm は、`rpm` コマンドがあれば `rpm -qlp <rpm> | grep libtsumugi_webext` で確かめる(無ければ、確認していないと記録する)。

- [ ] **Step 3: AppImage で読み込まれることを確かめる**

```bash
cd e2e && TSUMUGI_E2E_BINARY="$APPIMAGE" NODE_EXTRA_CA_CERTS=./certs/ca.pem \
  xvfb-run -a pnpm exec wdio run wdio.conf.ts --spec ./specs-tmp/loaded.e2e.ts
```

期待: 成功し、`mapped=` が AppImage のマウント先(`/tmp/.mount_…/usr/lib/tsumugi/webext/…`)。FUSE が使えずに起動できない場合は、その旨を記録して Step 4 の結果で判断する。

- [ ] **Step 4: AUR と同じ配置で確かめる**

AUR は AppImage を展開して `/opt` に置き、中の `AppRun` を起動する。

```bash
TSUMUGI_E2E_BINARY="<scratch>/pkg/app/squashfs-root/AppRun" NODE_EXTRA_CA_CERTS=./certs/ca.pem \
  xvfb-run -a pnpm exec wdio run wdio.conf.ts --spec ./specs-tmp/loaded.e2e.ts
```

期待: 成功し、`mapped=` が展開先の `usr/lib/tsumugi/webext/…`。

失敗した場合は、まず「拡張が読み込まれない」のか「WebDriver が配布物を操作できない」のかを分ける。

- WebDriver が接続できない場合は、同じ隔離環境で直接起動し(`E2E_REUSE_HOME_FILE=<scratch>/home.txt TSUMUGI_E2E_BINARY=… ./scripts/run-app.sh` をバックグラウンドで)、画面が出てから `grep -h libtsumugi_webext /proc/[0-9]*/maps` を見る。`--debug` の配布物なので、デバッグブリッジで `return location.origin` も確かめられる。
- 展開した `AppRun` では読み込めて AppImage では読み込めない場合は、WebProcess から FUSE のマウント先が見えない(サンドボックスなど)可能性がある。仮説として確かめてから判断する。

**読み込めないことが原因で Step 3 か 4 が失敗し、拡張や設定の小さな変更で直らない場合は、ここで止めて報告する。**

---

### Task 4: 再生と、ほかに影響が無いことの確認

**Files:** コミットするコードは無い。

Task 3 の後は、バイナリを `cargo build --no-default-features --features custom-protocol` で作り直してから始める。

- [ ] **Step 1: 既存の起動が壊れていないことを確かめる**

使い捨ての Misskey を起動し(`cd e2e && docker compose up -d --wait && pnpm seed`)、`xvfb-run -a pnpm e2e` を実行する。期待: すべて成功。

- [ ] **Step 2: 変更が無ければ再ビルドされないことを確かめる**

```bash
cd src-tauri && for i in 1 2 3; do env CARGO_BUILD_JOBS=4 cargo build --no-default-features --features custom-protocol -v 2>&1 | grep -E "(Fresh|Compiling|Dirty) tsumugi"; done
```

期待: 3 回目が `Fresh tsumugi`。

- [ ] **Step 3: 拡張が無くても起動することを確かめる**

```bash
mv src-tauri/target/debug/webext/libtsumugi_webext.so <scratch>/webext.so.bak
(cd e2e && NODE_EXTRA_CA_CERTS=./certs/ca.pem xvfb-run -a pnpm exec wdio run wdio.conf.ts --spec ./specs-tmp/loaded.e2e.ts)
mv <scratch>/webext.so.bak src-tauri/target/debug/webext/libtsumugi_webext.so
```

期待: 画面は出て(`waitUntil` と `origin` の確認は通り)、「拡張が読み込まれていない」で失敗する。アプリのログに `web extension not found` が出る。

- [ ] **Step 4: Android のビルドが、拡張を要求しないことを確かめる**

手元に残った `webext/dist/` があると、CI だけで起きる失敗(Android のターゲットで Linux のリソースを要求する)が隠れる。消してから確かめる。

```bash
rm -rf src-tauri/webext/dist
N=$HOME/Android/Sdk/ndk/27.2.12479018; B=$N/toolchains/llvm/prebuilt/linux-x86_64/bin
(cd src-tauri && systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G env CARGO_BUILD_JOBS=4 \
  PATH="$B:$PATH" ANDROID_NDK_ROOT=$N ANDROID_NDK_HOME=$N NDK_HOME=$N ANDROID_PLATFORM=android-26 \
  CC_x86_64_linux_android=$B/x86_64-linux-android26-clang CXX_x86_64_linux_android=$B/x86_64-linux-android26-clang++ \
  AR_x86_64_linux_android=$B/llvm-ar CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$B/x86_64-linux-android26-clang \
  cargo check --lib --target x86_64-linux-android --no-default-features --features custom-protocol)
test ! -e src-tauri/webext/dist && echo "dist は作られていない"
```

期待: 成功し、`webext/dist` が作られない。確認後、Linux 向けに作り直す(`cargo build --no-default-features --features custom-protocol`)。

- [ ] **Step 5: 実際のカードから再生する**

コミットしない使い捨ての `e2e/specs-tmp/play.e2e.ts`(`<scratch>` は実際の値にする):

```ts
import { startMiauthBridge, type MiauthBridge } from "../helpers/miauthBridge";
import { addAccountViaUi, setWindow } from "../helpers/appInspect";
import { signInAsSeededUser, createNote } from "../helpers/misskeyApi";

const SHOTS = "<scratch>/yt";
const TAG = process.env.SHOT_TAG ?? "cargo";

describe("youtube card", () => {
  let bridge: MiauthBridge;
  before(async function () {
    this.timeout(200000);
    const token = await signInAsSeededUser();
    bridge = await startMiauthBridge();
    await addAccountViaUi(bridge, "e2etestadmin");
    await setWindow();
    await (await $('[data-testid="app-menu-trigger"]')).click();
    await (await $('[data-testid="app-menu-add-column"]')).click();
    await browser.pause(1500);
    await (await $('[data-testid="add-column-submit"]')).click();
    await browser.pause(2000);
    await createNote(token, `yt ${TAG} https://www.youtube.com/watch?v=aqz-KE-bpKQ`);
  });
  after(async () => {
    await bridge?.teardown();
  });

  it("カードの再生ボタンから再生できる", async function () {
    this.timeout(120000);
    const play = await $('.url-preview-card [aria-label="再生"]');
    await play.waitForExist({ timeout: 40000 });
    await play.click();
    await browser.pause(9000);
    const frame = await $(".url-preview-card iframe");
    await frame.click();
    await browser.pause(5000);
    await browser.saveScreenshot(`${SHOTS}/${TAG}-1.png`);
    await browser.pause(6000);
    await browser.saveScreenshot(`${SHOTS}/${TAG}-2.png`);
  });
});
```

cargo のバイナリ、AppImage(`SHOT_TAG=appimage`)、展開した `AppRun`(`SHOT_TAG=aur`)の 3 通りで実行し、画像を Read で見る。期待: エラー 153 ではなく、2 枚の間で映像が進んでいる。カードが出ない場合は、`fetch_url_preview` の結果を調べて報告する。

- [ ] **Step 6: ほかの埋め込みが変わらないことを確かめる**

同じ方法で、ノートの URL を `https://www.nicovideo.jp/watch/sm9` にして、cargo のバイナリで再生を確かめる。

- [ ] **Step 7: `cargo tauri dev` が起動し、ビルドを繰り返さないことを確かめる**

`ss -ltn | grep 5173` が空でなければ、実行せずに報告する。

```bash
H=$(mktemp -d /tmp/ts-dev-XXXXXX)
env -u WAYLAND_DISPLAY GDK_BACKEND=x11 TSUMUGI_E2E_RUN_TOKEN=dev-check \
  XDG_CONFIG_HOME=$H/config XDG_CACHE_HOME=$H/cache XDG_DATA_HOME=$H/data \
  timeout 300 dbus-run-session -- xvfb-run -a cargo tauri dev -- --no-default-features > <scratch>/dev.log 2>&1
grep -cE "Compiling tsumugi|Rebuilding|File .* changed" <scratch>/dev.log
grep -E "Running|web extension" <scratch>/dev.log | head
```

期待: アプリが起動し、ビルドは 1 回だけ(`timeout` で終わる)。終了後、`grep -az TSUMUGI_E2E_RUN_TOKEN=dev-check /proc/[0-9]*/environ` で残ったプロセスを調べ、あれば正確な PID で終了し、`$H` を消す。

- [ ] **Step 8: 残りの E2E を流し、後片付けする**

`xvfb-run -a pnpm e2e:mobile`、`e2e:scheduled`、`e2e:scheduled-restart`、`e2e:persistence`。期待: すべて成功。終わったら `docker compose down -v`、`rm -rf e2e/specs-tmp`、`<scratch>/pkg` を消し、`git status --short` が空であることを確かめる。

---

### Task 5: 文書

**Files:** Modify: `CLAUDE.md`、`docs/guide/user-guide.md`、`docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md`

- [ ] **Step 1: `CLAUDE.md`** の `### frontend/src layout` の末尾(`### progenitor …` の直前)に足す:

```markdown
YouTube embeds fail with error 153 from `tauri://localhost` because no `Referer` is sent, so on Linux a WebKitGTK web extension (`src-tauri/webext/`, built by `webext_build.rs` into `webext/dist/`, bundled through `tauri.linux.conf.json`) adds `Referer: https://com.onodai.tsumugi` to `https://www.youtube[-nocookie].com/embed/` requests that have none. Because wry only sets the extensions directory before creating the webview, the Linux main window is created in code (`main_window.rs`, `"create": false`); keep the window entry in `tauri.linux.conf.json` identical to the base one (a test checks it). WebKit loads every library in `webext/`, so only our `.so` goes there.
```

- [ ] **Step 2: ユーザーガイド**の「外部連携」の項目の末尾に足す:

```markdown
Linux 版では、YouTube の埋め込みプレイヤーを再生できるように、アプリの ID(`https://com.onodai.tsumugi`)を Referer として YouTube に送ります。
```

- [ ] **Step 3: spec の末尾に「## 検証結果」を足す**

Task 2〜4 の結果(読み込まれた場所、3 通りの再生、ほかの埋め込み、`cargo tauri dev`、E2E、Android の `cargo check`)と、確認していないもの(音、全画面表示、IME の変換中の表示、二重起動、rpm(確かめられなかった場合)、macOS、Windows と Android の実行)を、実測どおりに書く。

- [ ] **Step 4: コミットして報告する**

```bash
git add CLAUDE.md docs/guide/user-guide.md docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md
git commit -m "docs: YouTube埋め込みのReferer対応を追記" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

報告には、**利用者の端末で確かめてほしいこと**を書く: 音が出ること、全画面表示、IME の変換中の表示(Issue #10)、二重起動で既存のウィンドウが前面に出ること。push と PR は指示を待つ。
