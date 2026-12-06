# Issue #612 (2/2) ファイル許可 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** WebView(画面側)にパスを一切渡さず、ファイルの読み書きを Rust 側のダイアログと識別子(`FileGrants`)だけで行う。

**Architecture:** Rust が保持する許可の表 `FileGrants` に、利用者が選んだファイルだけを登録し、画面には識別子と表示名を返す。ダイアログは Rust 側で開き、書き込みはコマンドの中で保存ダイアログから書くところまで行う。ファイル参照の貼り付けは、クリップボードの持ち主がこのアプリなら拒否する(Linux は GDK、Windows は `GetClipboardOwner`、macOS は確認ダイアログ)。

**Tech Stack:** Rust(tauri 2、`tauri-plugin-dialog` の Rust API、`gtk` 0.18、`windows-sys` 0.59、`clipboard-rs`)、Svelte 5 + Vitest、WebdriverIO(E2E)。

**Spec:** `docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md`(読んでから始めること)

## Global Constraints

- ブランチ `feat/issue-612-file-grants` で作業する(作成済み)。`main` には直接コミットしない。
- コミットメッセージは**件名 1 行だけ**(`type(scope): 件名` 形式)。続けて `-m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"` を付ける。`--no-verify` は使わない。コミットが失敗または時間切れになったら、再試行せず利用者に報告する。
- 識別子は UUID v4。許可の表の上限は **256 件**(超えたら古いものから消す)。
- 貼り付けで登録するのは **1 回に 16 件まで**。提案するファイル名は **128 文字まで**(文字数)、空なら `download`。
- 画面に返すエラーのコードは `FILE_NOT_GRANTED`(`Error::Invalid`)。エラー文にフルパスを入れない。ログにもパスを書かない。
- 添付のダイアログにはフィルターを付けない(Android で写真ピッカーに飛ばされ、元のファイル名を失うため)。通知音と背景は今のフィルターのまま。
- macOS は貼り付けで確認ダイアログを出す(未確認のため)。Windows と Linux は確認を出さない。
- 持ち主の確認に失敗したときは**拒否する側**に倒す(fail-closed)。
- テストと lint の成否は**終了コード**で判定する。出力をファイルに落として `echo "exit=$?"` を確かめてから `grep` する。件数の行だけを見て成功としない。
- 重いコマンドは、メモリ不足で落ちないよう次の形で実行する(今日、メモリ不足でセッションが落ちた)。
  `cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo <サブコマンド>`
- コミットの前に `cd src-tauri && cargo +stable fmt --all` を実行する。push の前に clippy(`cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings`、同じ systemd-run の形)と `cd frontend && pnpm lint` を通す。
- `frontend/src/bindings/tauri.gen.ts` は生成物。手で編集せず、`cargo test generates_frontend_bindings` で再生成する。
- 作業ディレクトリには、利用者の未コミットの変更(`packaging/aur/tsumugi-git/PKGBUILD`、未追跡のファイル)がある。**コミットに含めない**。`git add` はファイルを名指しする。
- 検証でアプリを動かすときは、隔離した仮想ディスプレイで行い、`WAYLAND_DISPLAY` と `DISPLAY` を外す。利用者のクリップボードや画面に触れない。起動したプロセスは自分で終わらせる(`pkill` は使わない)。

## Review Focus

- **`/proc` などの擬似ファイルの貼り付け**(`/proc/self/environ` は `is_file()` が真になる): 貼り付けから除外される。→ Task 3 のテスト。
- **17 件以上のファイルの貼り付け**: 16 件までに切られ、残りは登録されない。→ Task 3 のテスト。
- **提案するファイル名に、区切り文字、制御文字、右から左への上書き文字(U+202E)、300 文字の長さ**が入る: ファイル名だけが、128 文字までで残る。→ Task 1 のテスト。
- **許可の上限(256 件)を超えたあとの添付**: `FILE_NOT_GRANTED` になり、画面が「ファイルを選び直してください」と表示する。→ Task 1(上限)、Task 3(画面)のテスト。
- **画面が書いたファイル参照を、読み取り中に差し替える**(確認と読み取りの間の書き込み): 2 回目の確認で拒否される。→ Task 2 のテスト(`judge` の `after`)と Task 7 の E2E。

---

## File Structure

| ファイル | 役割 | 区分 |
|---|---|---|
| `src-tauri/src/file_grants.rs` | 許可の表、`GrantedFile`、名前の整形 | 新規 |
| `src-tauri/src/clipboard_owner.rs` | クリップボードの持ち主の観測と判定 | 新規 |
| `src-tauri/src/file_dialogs.rs` | Rust 側のダイアログと、登録の補助 | 新規 |
| `src-tauri/src/capability_config.rs` | 権限の設定の検査(テストだけ) | 新規 |
| `src-tauri/src/state.rs` | `file_grants` フィールド | 変更 |
| `src-tauri/src/lib.rs` | モジュールとコマンドの登録、バインディングの検査 | 変更 |
| `src-tauri/src/commands/note.rs` | 添付、貼り付け、保存のコマンド | 変更 |
| `src-tauri/src/commands/mute.rs` | 通知音、背景のコマンド、読み書きの補助 | 変更 |
| `src-tauri/src/commands/settings_transfer.rs` | 設定の入出力のコマンド | 変更 |
| `src-tauri/src/commands/app.rs`、`domain/share.rs`、`domain/mod.rs` | 共有の受け取り | 変更 |
| `src-tauri/Cargo.toml` | `gtk`(Linux)、`windows-sys`(Windows) | 変更 |
| `src-tauri/capabilities/default.json` | ダイアログの権限を外す | 変更 |
| `frontend/src/ui/ComposeBar.svelte` ほか | 識別子と表示名で扱う | 変更 |
| `e2e/specs/clipboard-files.e2e.ts` | 画面が書いた参照が拒否される E2E | 新規 |
| `CLAUDE.md`、仕様書 | 規則の追記 | 変更 |

---

### Task 1: 許可の表(`FileGrants`)

**Files:**
- Create: `src-tauri/src/file_grants.rs`
- Modify: `src-tauri/src/lib.rs`(`mod file_grants;`)、`src-tauri/src/state.rs`(フィールド)
- Modify: `docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md`(要素から「出どころ」を外す)

**Interfaces:**
- Produces:
  - `pub struct GrantedFile { pub id: String, pub name: String }`(`Serialize`, `Type`、`camelCase`)
  - `pub struct FileGrants`、`FileGrants::grant(&self, location: String, name: String) -> GrantedFile`、`resolve(&self, id: &str) -> Result<String>`、`name_of(&self, id: &str) -> Result<String>`
  - `pub const MAX_GRANTS: usize = 256;`、`pub const FILE_NOT_GRANTED: &str = "FILE_NOT_GRANTED";`
  - `pub fn name_from_location(location: &str) -> String`、`pub fn sanitize_suggested_name(name: &str) -> String`
  - `AppState.file_grants: crate::file_grants::FileGrants`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/file_grants.rs` を、テストだけで作る。

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_then_resolve_returns_the_location_and_name() {
        let g = FileGrants::default();
        let f = g.grant("/home/u/a.png".into(), "a.png".into());
        assert_eq!(f.name, "a.png");
        assert_eq!(g.resolve(&f.id).unwrap(), "/home/u/a.png");
        assert_eq!(g.name_of(&f.id).unwrap(), "a.png");
    }

    #[test]
    fn the_same_id_can_be_used_repeatedly() {
        let g = FileGrants::default();
        let f = g.grant("/x".into(), "x".into());
        assert!(g.resolve(&f.id).is_ok());
        assert!(g.resolve(&f.id).is_ok());
    }

    #[test]
    fn unknown_id_is_file_not_granted() {
        let g = FileGrants::default();
        let err = g.resolve("no-such-id").unwrap_err();
        assert!(matches!(err, Error::Invalid(ref m) if m == FILE_NOT_GRANTED), "{err:?}");
        assert!(g.name_of("no-such-id").is_err());
    }

    #[test]
    fn ids_are_unique_and_do_not_contain_the_path() {
        let g = FileGrants::default();
        let a = g.grant("/secret/dir/a.txt".into(), "a.txt".into());
        let b = g.grant("/secret/dir/a.txt".into(), "a.txt".into());
        assert_ne!(a.id, b.id);
        assert!(!a.id.contains("secret"));
        assert_eq!(a.id.len(), 36); // UUID v4 の文字列
    }

    #[test]
    fn the_oldest_grant_is_evicted_beyond_the_cap() {
        let g = FileGrants::default();
        let first = g.grant("/0".into(), "0".into());
        let mut last = None;
        for i in 1..=MAX_GRANTS {
            last = Some(g.grant(format!("/{i}"), format!("{i}")));
        }
        assert!(g.resolve(&first.id).is_err(), "最初の1件は消えているはず");
        assert!(g.resolve(&last.unwrap().id).is_ok());
    }

    #[test]
    fn name_from_location_takes_the_last_segment() {
        assert_eq!(name_from_location("/home/u/a b.png"), "a b.png");
        assert_eq!(name_from_location("C:\\Users\\me\\x.txt"), "x.txt");
        assert_eq!(name_from_location("content://media/external/file/42"), "42");
        assert_eq!(name_from_location(""), "file");
        assert_eq!(name_from_location("/dir/"), "file");
    }

    #[test]
    fn sanitize_keeps_only_the_file_name() {
        assert_eq!(sanitize_suggested_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_suggested_name("C:\\Users\\me\\a.png"), "a.png");
        assert_eq!(sanitize_suggested_name("dir/"), "download");
        assert_eq!(sanitize_suggested_name(".."), "download");
        assert_eq!(sanitize_suggested_name(""), "download");
        assert_eq!(sanitize_suggested_name("   "), "download");
        assert_eq!(sanitize_suggested_name(".hidden"), "hidden");
        assert_eq!(sanitize_suggested_name("report.pdf"), "report.pdf");
    }

    #[test]
    fn sanitize_removes_control_and_bidi_override_characters() {
        assert_eq!(sanitize_suggested_name("名前\u{0}.png"), "名前.png");
        assert_eq!(sanitize_suggested_name("a\nb\tc.txt"), "abc.txt");
        assert_eq!(sanitize_suggested_name("fake\u{202E}gnp.exe"), "fakegnp.exe");
        assert_eq!(sanitize_suggested_name("\u{FEFF}x.txt"), "x.txt");
    }

    #[test]
    fn sanitize_limits_the_length_in_characters() {
        let long = format!("{}.png", "あ".repeat(300));
        let out = sanitize_suggested_name(&long);
        assert_eq!(out.chars().count(), 128);
        assert!(out.starts_with("ああ"));
    }
}
```

`src-tauri/src/lib.rs` の `mod fence;` の次の行に `mod file_grants;` を足す(アルファベット順)。

- [ ] **Step 2: テストが失敗することを確かめる**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib file_grants > ../.cache-t1.log 2>&1; echo "exit=$?"; grep -E "error\[|cannot find" ../.cache-t1.log | head -5; rm -f ../.cache-t1.log
```
期待: `exit=101`(`FileGrants` などが未定義でコンパイルできない)。

- [ ] **Step 3: 実装を書く**

テストモジュールの前(ファイルの先頭)に、次を書く。

```rust
//! 画面(WebView)に渡さないファイルの置き場(Issue #612 2本目)。
//!
//! 読み込みを許すファイルは、Rust 側がここに登録し、画面には識別子と表示名だけを返す。
//! 画面は識別子でしかファイルを指せないので、パスを自分で作って読ませることができない。
//! 登録されるのは、利用者が Rust 側のダイアログで選んだもの、Android の共有で受け取ったもの、
//! クリップボードの持ち主の確認を通ったものだけ。起動中だけ持ち、上限を超えたら古いものから消す。

use crate::error::{Error, Result};
use serde::Serialize;
use specta::Type;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// 登録できる件数。超えたら古いものから消す。
pub const MAX_GRANTS: usize = 256;
/// 識別子が見つからないときのエラーのコード(`Error::Invalid` の文言)。画面が見て、選び直しを促す。
pub const FILE_NOT_GRANTED: &str = "FILE_NOT_GRANTED";
/// 提案するファイル名の最大の長さ(文字数)。
const MAX_SUGGESTED_NAME_CHARS: usize = 128;
/// 提案する名前が空になったときの名前。
const FALLBACK_SUGGESTED_NAME: &str = "download";

/// 画面に返す、許可済みファイルの識別子と表示名。パスは含まない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GrantedFile {
    pub id: String,
    pub name: String,
}

struct Entry {
    /// パス、または Android の `content://` URI。画面には渡さない。
    location: String,
    name: String,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    /// 登録の順。上限を超えたら先頭(最も古いもの)から消す。
    order: VecDeque<String>,
}

#[derive(Default)]
pub struct FileGrants {
    inner: Mutex<Inner>,
}

fn not_granted() -> Error {
    Error::Invalid(FILE_NOT_GRANTED.into())
}

impl FileGrants {
    /// 場所と表示名を登録して、画面に返す形にする。
    pub fn grant(&self, location: String, name: String) -> GrantedFile {
        let id = uuid::Uuid::new_v4().to_string();
        let mut inner = self.inner.lock().unwrap();
        while inner.order.len() >= MAX_GRANTS {
            if let Some(oldest) = inner.order.pop_front() {
                inner.entries.remove(&oldest);
            }
        }
        inner.order.push_back(id.clone());
        inner.entries.insert(
            id.clone(),
            Entry {
                location,
                name: name.clone(),
            },
        );
        GrantedFile { id, name }
    }

    /// 識別子から、読むべき場所を取り出す。何度でも呼べる。
    pub fn resolve(&self, id: &str) -> Result<String> {
        let inner = self.inner.lock().unwrap();
        inner
            .entries
            .get(id)
            .map(|e| e.location.clone())
            .ok_or_else(not_granted)
    }

    /// 識別子から、登録時の表示名を取り出す。
    pub fn name_of(&self, id: &str) -> Result<String> {
        let inner = self.inner.lock().unwrap();
        inner
            .entries
            .get(id)
            .map(|e| e.name.clone())
            .ok_or_else(not_granted)
    }
}

fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

/// 場所(パスまたは URI)の最後の区切り以降を、表示名にする。空なら `file`。
pub fn name_from_location(location: &str) -> String {
    let last = location.rsplit(is_separator).next().unwrap_or("");
    if last.is_empty() {
        "file".to_string()
    } else {
        last.to_string()
    }
}

/// 制御文字と、見た目を偽装できる文字(右から左への上書きなど)。
fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
        )
}

/// 画面が提案する保存名を、ファイル名だけに整える。区切り文字より前を捨て、制御文字などを除き、
/// 先頭と末尾の `.` と空白を取り、128 文字までにする。空になったら `download`。
pub fn sanitize_suggested_name(name: &str) -> String {
    let base = name.rsplit(is_separator).next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !is_unsafe_char(*c)).collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let limited: String = trimmed.chars().take(MAX_SUGGESTED_NAME_CHARS).collect();
    if limited.is_empty() {
        FALLBACK_SUGGESTED_NAME.to_string()
    } else {
        limited
    }
}
```

`src-tauri/src/state.rs` の `AppState` に、`pub speech_core: ...` のフィールドの近く(`pub speech_core` の次の行)へ追加する。

```rust
    /// 画面に渡さないファイルの許可の表(Issue #612 2本目)。画面はここの識別子でしかファイルを指せない。
    pub file_grants: crate::file_grants::FileGrants,
```

`new_with_sound` の `Self { ... }` の中、`speech_core: ...unconfigured()),` の次の行に追加する。

```rust
            file_grants: Default::default(),
```

仕様書の「許可の表」の要素の行を、次のように直す(出どころは使い道がないので持たない)。

`- 要素: \`識別子\`(UUID v4)、\`場所\`(パスまたは Android の \`content://\`)、\`表示名\`、\`出どころ\`(ダイアログ、共有、クリップボード)。`
→
`- 要素: \`識別子\`(UUID v4)、\`場所\`(パスまたは Android の \`content://\`)、\`表示名\`。`

- [ ] **Step 4: テストが通ることを確かめる**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib file_grants > ../.cache-t1.log 2>&1; echo "exit=$?"; grep -E "test result|FAILED|panicked" ../.cache-t1.log; rm -f ../.cache-t1.log
```
期待: `exit=0`、`9 passed`。

- [ ] **Step 5: 整形してコミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/file_grants.rs src-tauri/src/lib.rs src-tauri/src/state.rs docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md
git commit -m "feat(files): 画面に渡さないファイルの許可の表を追加する(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: クリップボードの持ち主の判定

**Files:**
- Create: `src-tauri/src/clipboard_owner.rs`
- Modify: `src-tauri/src/lib.rs`(`#[cfg(desktop)] mod clipboard_owner;`)、`src-tauri/Cargo.toml`

**Interfaces:**
- Produces(デスクトップだけ):
  - `pub enum Owner { This, Other, Unknown }`
  - `pub struct Observation { pub owner: Owner, pub webkit_marked: bool }`、`Observation::is_own(&self) -> bool`
  - `pub enum Verdict { Accept, Reject, Confirm }`
  - `pub fn judge(before: &Observation, after: &Observation) -> Verdict`
  - `pub fn observe<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Observation`

- [ ] **Step 1: 失敗するテストを書く**

`src-tauri/src/clipboard_owner.rs` を、テストだけで作る。

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn obs(owner: Owner, webkit_marked: bool) -> Observation {
        Observation {
            owner,
            webkit_marked,
        }
    }

    #[test]
    fn an_external_owner_is_accepted() {
        let o = obs(Owner::Other, false);
        assert_eq!(judge(&o, &o), Verdict::Accept);
    }

    #[test]
    fn this_app_as_the_owner_is_rejected() {
        let own = obs(Owner::This, false);
        let ext = obs(Owner::Other, false);
        assert_eq!(judge(&own, &ext), Verdict::Reject);
    }

    #[test]
    fn a_write_during_the_read_is_rejected() {
        // 1回目は外部、読んでいる間に画面が書き込んで、2回目は自分。
        let before = obs(Owner::Other, false);
        let after = obs(Owner::This, false);
        assert_eq!(judge(&before, &after), Verdict::Reject);
    }

    #[test]
    fn the_webkit_mark_is_rejected_even_if_the_owner_looks_external() {
        // クリップボードの管理ツールが持ち主を引き継いでも、印が残っていれば拒否する。
        let marked = obs(Owner::Other, true);
        assert_eq!(judge(&marked, &marked), Verdict::Reject);
    }

    #[test]
    fn an_unknown_owner_needs_confirmation() {
        let u = obs(Owner::Unknown, false);
        assert_eq!(judge(&u, &u), Verdict::Confirm);
    }

    #[test]
    fn reject_wins_over_confirm() {
        let own = obs(Owner::This, false);
        let unknown = obs(Owner::Unknown, false);
        assert_eq!(judge(&own, &unknown), Verdict::Reject);
        assert_eq!(judge(&unknown, &own), Verdict::Reject);
    }
}
```

`src-tauri/src/lib.rs` の `mod api;` の次に(`#[cfg(desktop)]` つきで)追加する。

```rust
#[cfg(desktop)]
mod clipboard_owner;
```

- [ ] **Step 2: 失敗を確かめる**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib clipboard_owner > ../.cache-t2.log 2>&1; echo "exit=$?"; rm -f ../.cache-t2.log
```
期待: `exit=101`(未定義)。

- [ ] **Step 3: 依存を足す**

`src-tauri/Cargo.toml` の `[target.'cfg(target_os = "windows")'.dependencies]` の `windows-native-keyring-store = "1.1.0"` の次の行に追加する。

```toml
# クリップボードの持ち主のプロセスを調べる(clipboard_owner.rs、Issue #612)。
windows-sys = { version = "0.59", features = ["Win32_Foundation", "Win32_System_DataExchange", "Win32_System_Diagnostics_ToolHelp", "Win32_UI_WindowsAndMessaging"] }
```

`[target.'cfg(target_os = "linux")'.dependencies]` の `webkit2gtk = ...` の次の行に追加する。

```toml
# クリップボードの持ち主の窓を調べる(clipboard_owner.rs、Issue #612)。webkit2gtk が使う gtk と同じ 0.18 系(Cargo.lock に既にある)。
gtk = "0.18"
```

- [ ] **Step 4: 実装を書く**

テストモジュールの前に書く。

```rust
//! クリップボードの持ち主の判定(Issue #612 2本目)。
//!
//! このアプリは、ファイル参照をクリップボードに書かない。だから、**このアプリ自身が書いた
//! ファイル参照**は、利用者に確認せず拒否してよい(画面の JavaScript が書いたものがこれに当たる)。
//! ファイルマネージャなど外部のアプリがコピーしたものだけを、貼り付けとして受け付ける。
//! 判定の根拠は仕様書の「貼り付けの抜け道(spike の結果)」を参照。

/// クリップボードの現在の持ち主。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// このアプリ(のプロセス、または WebView2 を含む子孫)。
    This,
    /// 外部のアプリ、または持ち主なし。
    Other,
    /// 判定する手段がない(macOS)。
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Observation {
    pub owner: Owner,
    /// WebKit が自分で書いたデータに付ける印(`org.webkitgtk.WebKit.custom-pasteboard-data`)があるか。
    /// Linux だけ。管理ツールが持ち主を引き継いでも、印が残っていれば画面が書いたものと分かる。
    pub webkit_marked: bool,
}

impl Observation {
    /// このアプリが書いたものと見なすか。
    pub fn is_own(&self) -> bool {
        self.owner == Owner::This || self.webkit_marked
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// そのまま受け付ける。
    Accept,
    /// 捨てる(「ファイルがない」として扱う)。
    Reject,
    /// 利用者に確認してから受け付ける。
    Confirm,
}

/// 読む前と読んだあとの観測から、結果を受け付けるかを決める。**読んでいる間に画面が書き込んだ**
/// 場合は、あとの観測が「自分」になるので、拒否される。
pub fn judge(before: &Observation, after: &Observation) -> Verdict {
    if before.is_own() || after.is_own() {
        return Verdict::Reject;
    }
    if before.owner == Owner::Unknown || after.owner == Owner::Unknown {
        return Verdict::Confirm;
    }
    Verdict::Accept
}

/// Linux: GDK で現在の持ち主の窓を取り、種類が `foreign` でなければ自分のものとみなす。
/// X11 では、外部の窓にも値が返るので、「値がある」では足りない。Wayland では、外部なら値が返らない。
/// GTK の操作はメインスレッドで行う。取れなかったときは、拒否する側に倒す。
#[cfg(target_os = "linux")]
pub fn observe<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Observation {
    const WEBKIT_MARK: &str = "org.webkitgtk.WebKit.custom-pasteboard-data";
    let fail_closed = Observation {
        owner: Owner::This,
        webkit_marked: true,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let scheduled = app.run_on_main_thread(move || {
        use gtk::gdk;
        let owner = match gdk::selection_owner_get(&gdk::SELECTION_CLIPBOARD) {
            Some(w) if w.window_type() != gdk::WindowType::Foreign => Owner::This,
            _ => Owner::Other,
        };
        let webkit_marked = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
            .wait_for_targets()
            .is_some_and(|targets| targets.iter().any(|a| a.name().as_str() == WEBKIT_MARK));
        let _ = tx.send(Observation {
            owner,
            webkit_marked,
        });
    });
    if scheduled.is_err() {
        return fail_closed;
    }
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .unwrap_or(fail_closed)
}

/// Windows: `GetClipboardOwner` のプロセスが、このアプリ自身かその子孫(WebView2)なら自分のもの。
/// 画面が `CF_HDROP` を書けないことは Edge で確認済みなので、これは念のため。
#[cfg(target_os = "windows")]
pub fn observe<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) -> Observation {
    let owner = match owner_pid() {
        Some(pid) if is_this_or_descendant(pid) => Owner::This,
        _ => Owner::Other,
    };
    Observation {
        owner,
        webkit_marked: false,
    }
}

#[cfg(target_os = "windows")]
fn owner_pid() -> Option<u32> {
    use windows_sys::Win32::System::DataExchange::GetClipboardOwner;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    // SAFETY: どちらも引数に有効なポインタを渡すだけの Win32 の呼び出し。
    unsafe {
        let hwnd = GetClipboardOwner();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid != 0).then_some(pid)
    }
}

#[cfg(target_os = "windows")]
fn is_this_or_descendant(pid: u32) -> bool {
    let me = std::process::id();
    if pid == me {
        return true;
    }
    let parents = parent_map();
    // プロセスの一覧が取れなかったときは、拒否する側に倒す。
    if parents.is_empty() {
        return true;
    }
    let mut current = pid;
    for _ in 0..16 {
        match parents.get(&current) {
            Some(&parent) if parent == me => return true,
            Some(&parent) => current = parent,
            None => return false,
        }
    }
    false
}

#[cfg(target_os = "windows")]
fn parent_map() -> std::collections::HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut map = std::collections::HashMap::new();
    // SAFETY: スナップショットのハンドルを作り、同じ構造体を渡して列挙し、最後に閉じる。
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return map;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snapshot, &mut entry);
        while ok != 0 {
            map.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            ok = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    map
}

/// macOS など: 持ち主を調べる手段がない(未確認)ので、確認ダイアログに回す。
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn observe<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) -> Observation {
    Observation {
        owner: Owner::Unknown,
        webkit_marked: false,
    }
}
```

- [ ] **Step 5: テストが通り、コンパイルできることを確かめる**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib clipboard_owner > ../.cache-t2.log 2>&1; echo "exit=$?"; grep -E "test result|warning: unused|error" ../.cache-t2.log | head; rm -f ../.cache-t2.log
```
期待: `exit=0`、`6 passed`。未使用の警告が出たら(`observe` はまだ呼ばれていない)、Task 3 で使うまでの間、モジュールの先頭に `#![allow(dead_code)] // Task 3 で使う` を付けず、`lib.rs` の `mod clipboard_owner;` の行に `#[allow(dead_code)]` を一時的に足し、Task 3 の Step で外す。

Windows 用のコードは、ここでは手元でコンパイルしない(CI の `local-translate-build` が、`Cargo.toml` の変更で Windows と macOS のビルドを走らせる)。Task 8 の PR で確認する。

- [ ] **Step 6: 整形してコミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/clipboard_owner.rs src-tauri/src/lib.rs src-tauri/Cargo.toml src-tauri/Cargo.lock
git commit -m "feat(clipboard): クリップボードの持ち主の判定を追加する(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: 添付をファイルの識別子で扱う(ダイアログ、貼り付け、共有)

**Files:**
- Create: `src-tauri/src/file_dialogs.rs`
- Modify: `src-tauri/src/lib.rs`(`mod file_dialogs;`、コマンド登録)、`src-tauri/src/commands/note.rs`、`src-tauri/src/commands/app.rs`、`src-tauri/src/commands/mute.rs`(エラー文)、`src-tauri/src/domain/share.rs`、`src-tauri/src/domain/mod.rs`
- Modify: `frontend/src/ui/ComposeBar.svelte`、`frontend/src/lib/store.svelte.ts`、`frontend/src/lib/pendingShare.ts`
- Test: `frontend/src/ui/ComposeBar.test.ts`、`frontend/src/lib/pendingShare.test.ts`、`src-tauri/src/commands/note.rs`(tests)、`src-tauri/src/commands/app.rs`(tests)

**Interfaces:**
- Consumes: `FileGrants`、`GrantedFile`、`name_from_location`(Task 1)、`observe`、`judge`、`Verdict`(Task 2)
- Produces:
  - `file_dialogs::Filter { name: &'static str, extensions: &'static [&'static str] }`
  - `file_dialogs::pick_one<R>(window: &Window<R>, filters: &[Filter]) -> Option<FilePath>`
  - `file_dialogs::pick_many<R>(window, filters) -> Vec<FilePath>`
  - `file_dialogs::pick_save<R>(window, default_name: &str, filters: &[Filter]) -> Option<FilePath>`
  - `file_dialogs::grant_location(grants: &FileGrants, location: String, name_of: impl Fn(&str) -> Option<String>) -> GrantedFile`
  - `file_dialogs::grant_picked<R>(app: &AppHandle<R>, grants: &FileGrants, picked: &FilePath) -> GrantedFile`
  - `file_dialogs::grant_path<R>(app: &AppHandle<R>, grants: &FileGrants, location: String) -> GrantedFile`
  - コマンド: `pick_attachments(window, state) -> Vec<GrantedFile>`、`upload_file(app, state, account_id, file_id) -> DriveFile`、`read_attachment_preview(app, state, file_id) -> String`、`read_clipboard_files(app, state) -> Vec<GrantedFile>`、`get_pending_share(app, state) -> Option<SharedContent>`
  - `domain::SharedContent { text: Option<String>, files: Vec<GrantedFile> }`
  - TypeScript: `GrantedFile { id: string, name: string }`、`commands.pickAttachments()`、`commands.uploadFile(accountId, fileId)`、`commands.readAttachmentPreview(fileId)`

- [ ] **Step 1: 登録の補助とダイアログの補助を書く(テストつき)**

`src-tauri/src/file_dialogs.rs` を作る。

```rust
//! Rust 側で開くファイルのダイアログと、許可の表への登録の補助(Issue #612 2本目)。
//! 画面側のダイアログは使わない。画面は、ここが返す識別子と表示名だけを受け取る。

use crate::file_grants::{name_from_location, FileGrants, GrantedFile};
use tauri::{AppHandle, Manager, Runtime, Window};
use tauri_plugin_dialog::{DialogExt, FilePath};

/// ダイアログの絞り込み。
pub struct Filter {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

fn builder<R: Runtime>(
    window: &Window<R>,
    filters: &[Filter],
) -> tauri_plugin_dialog::FileDialogBuilder<R> {
    #[allow(unused_mut)]
    let mut b = window.dialog().file();
    #[cfg(desktop)]
    {
        b = b.set_parent(window);
    }
    for f in filters {
        b = b.add_filter(f.name, f.extensions);
    }
    b
}

/// ファイルを 1 つ選ばせる。キャンセルなら `None`。
pub fn pick_one<R: Runtime>(window: &Window<R>, filters: &[Filter]) -> Option<FilePath> {
    builder(window, filters).blocking_pick_file()
}

/// ファイルを複数選ばせる。キャンセルなら空。
pub fn pick_many<R: Runtime>(window: &Window<R>, filters: &[Filter]) -> Vec<FilePath> {
    builder(window, filters)
        .blocking_pick_files()
        .unwrap_or_default()
}

/// 保存先を選ばせる。キャンセルなら `None`。
pub fn pick_save<R: Runtime>(
    window: &Window<R>,
    default_name: &str,
    filters: &[Filter],
) -> Option<FilePath> {
    builder(window, filters)
        .set_file_name(default_name)
        .blocking_save_file()
}

/// 場所(パスまたは `content://`)を許可の表に登録して、画面に返す形にする。
/// 表示名は `name_of` で求め、求められなければ場所の末尾にする。
pub fn grant_location(
    grants: &FileGrants,
    location: String,
    name_of: impl Fn(&str) -> Option<String>,
) -> GrantedFile {
    let name = name_of(&location).unwrap_or_else(|| name_from_location(&location));
    grants.grant(location, name)
}

/// ダイアログで選ばれたファイルを登録する。Android の `content://` の表示名は ContentResolver が返す。
pub fn grant_picked<R: Runtime>(
    app: &AppHandle<R>,
    grants: &FileGrants,
    picked: &FilePath,
) -> GrantedFile {
    grant_path(app, grants, picked.to_string())
}

/// 場所の文字列から登録する(共有、クリップボード)。
pub fn grant_path<R: Runtime>(
    app: &AppHandle<R>,
    grants: &FileGrants,
    location: String,
) -> GrantedFile {
    grant_location(grants, location, |l| app.path().file_name(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_location_uses_the_resolved_name() {
        let g = FileGrants::default();
        let f = grant_location(&g, "content://media/42".into(), |_| Some("photo.png".into()));
        assert_eq!(f.name, "photo.png");
        assert_eq!(g.resolve(&f.id).unwrap(), "content://media/42");
    }

    #[test]
    fn grant_location_falls_back_to_the_last_segment() {
        let g = FileGrants::default();
        let f = grant_location(&g, "/home/u/a b.mp4".into(), |_| None);
        assert_eq!(f.name, "a b.mp4");
    }
}
```

`src-tauri/src/lib.rs` の `mod filter;` の次に `mod file_dialogs;` を足す。`#[allow(dead_code)]` は付けない(この Task の後半で使う)。

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib file_dialogs > ../.cache-t3.log 2>&1; echo "exit=$?"; grep -E "test result|error" ../.cache-t3.log | head; rm -f ../.cache-t3.log
```
期待: `exit=0`、`2 passed`(未使用の警告は、このあと使うので無視してよい)。

- [ ] **Step 2: 貼り付けの補助の、失敗するテストを書く**

`src-tauri/src/commands/note.rs` の `mod tests` の末尾(`file_uris_to_paths_empty_input_returns_empty` の次)に追加する。

```rust
    #[test]
    fn limit_pasted_keeps_at_most_sixteen() {
        let paths: Vec<String> = (0..20).map(|i| format!("/tmp/{i}")).collect();
        let limited = limit_pasted(paths);
        assert_eq!(limited.len(), MAX_PASTED_FILES);
        assert_eq!(limited.last().unwrap(), "/tmp/15");
        assert!(limit_pasted(Vec::new()).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn file_uris_to_paths_skips_pseudo_filesystems() {
        // /proc/self/environ は通常のファイルとして存在する(is_file が真)が、貼り付けの対象にしない。
        let entries = vec![
            "file:///proc/self/environ".to_string(),
            "/proc/self/status".to_string(),
        ];
        assert!(file_uris_to_paths(&entries).is_empty());
    }
```

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib commands::note::tests > ../.cache-t3.log 2>&1; echo "exit=$?"; grep -E "error\[|cannot find" ../.cache-t3.log | head -3; rm -f ../.cache-t3.log
```
期待: `exit=101`(`limit_pasted`、`MAX_PASTED_FILES` が未定義)。

- [ ] **Step 3: `note.rs` のコマンドを書き換える**

`src-tauri/src/commands/note.rs` の先頭の `use` 群の末尾に追加する。

```rust
use crate::file_grants::GrantedFile;
```

`file_uris_to_paths` の関数の前に追加する。

```rust
/// 1 回の貼り付けで登録するファイルの数の上限。
const MAX_PASTED_FILES: usize = 16;

fn limit_pasted(mut paths: Vec<String>) -> Vec<String> {
    paths.truncate(MAX_PASTED_FILES);
    paths
}

/// `/proc`、`/sys`、`/dev` の下か(通常のファイルとして存在しても、貼り付けの対象にしない)。
/// シンボリックリンクをたどった先で判定する。Linux 以外では常に偽。
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
fn is_pseudo_fs_path(path: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        ["/proc", "/sys", "/dev"]
            .iter()
            .any(|root| resolved.starts_with(root))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}
```

`file_uris_to_paths` の `if !path.is_file() {` を次に置き換える。

```rust
            if !path.is_file() || is_pseudo_fs_path(&path) {
```

`upload_file` を次に置き換える(関数全体。前の doc コメントのうち、Android の説明は残してよい)。

```rust
#[tauri::command]
#[specta::specta]
pub async fn upload_file(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    file_id: String,
) -> Result<DriveFile> {
    let (host, token) = state.host_token(&account_id)?;
    let path = state.file_grants.resolve(&file_id)?;
    let filename = state.file_grants.name_of(&file_id)?;
    let bytes = crate::commands::mute::read_file_bytes(&app, &path).await?;
    let filename = ensure_extension(filename, &bytes);
    api_upload_bytes(&state.http, &host, &token, bytes, filename).await
}

/// 添付するファイルを、Rust 側のダイアログで選ばせる(Issue #612)。画面はパスを持たず、識別子と表示名だけを受け取る。
/// フィルターは付けない: Misskey のドライブは任意のファイル種別を添付できる。加えて Android では、画像/動画の
/// MIME タイプに絞ると OS が自動的にフォトピッカーへリダイレクトし、選択後の content:// URI から
/// 本来のファイル名を復元できなくなる(Google Issue Tracker #268079113, #330118234)。
#[tauri::command]
#[specta::specta]
pub async fn pick_attachments(
    window: tauri::Window,
    state: State<'_, AppState>,
) -> Result<Vec<GrantedFile>> {
    let picked = crate::file_dialogs::pick_many(&window, &[]);
    Ok(picked
        .iter()
        .map(|fp| {
            crate::file_dialogs::grant_picked(window.app_handle(), &state.file_grants, fp)
        })
        .collect())
}
```

`read_attachment_preview` を次に置き換える。

```rust
#[tauri::command]
#[specta::specta]
pub async fn read_attachment_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    file_id: String,
) -> Result<String> {
    let path = state.file_grants.resolve(&file_id)?;
    crate::commands::mute::read_file_as_data_url(
        &app,
        &path,
        MAX_ATTACHMENT_PREVIEW_BYTES,
        guess_attachment_image_mime,
    )
    .await
}
```

`read_clipboard_files` を、doc コメントごと次に置き換える。

```rust
/// ファイルマネージャでコピーしたファイルを、許可の表に登録して返す(アップロードはしない。Issue #117)。
/// 画面にはパスを返さず、識別子と表示名だけを返す(Issue #612)。
///
/// このアプリ自身が書いたファイル参照(画面の JavaScript が書いたものなど)は、拒否して空を返す。
/// 持ち主を、読む前と読んだあとの 2 回確認する(`clipboard_owner::judge`)。macOS は持ち主を調べられない
/// ので、確認ダイアログを出す。ファイル参照が無い・読み取りに失敗した・モバイルの場合も空を返す
/// (「ファイルが無い」は通常の分岐であり、エラーシグナルにはしない)。
#[tauri::command]
#[specta::specta]
pub async fn read_clipboard_files(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<GrantedFile>> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::clipboard_owner::{judge, observe, Verdict};
        let before = observe(&app);
        if before.is_own() {
            log::info!("クリップボードのファイル参照を拒否しました(持ち主がこのアプリです)");
            return Ok(Vec::new());
        }
        let read =
            tauri::async_runtime::spawn_blocking(|| -> std::result::Result<Vec<String>, String> {
                use clipboard_rs::Clipboard;
                let ctx = clipboard_rs::ClipboardContext::new().map_err(|e| e.to_string())?;
                ctx.get_files().map_err(|e| e.to_string())
            })
            .await;
        let paths = match read {
            Ok(Ok(uris)) => file_uris_to_paths(&uris),
            // 「クリップボードにファイル参照が無い」だけでも Err になりうる(画像貼り付けのたびに
            // 起きる日常的な状況)ため warn にはしない。
            Ok(Err(e)) => {
                log::debug!("クリップボードのファイル参照を読めませんでした: {e}");
                Vec::new()
            }
            Err(e) => {
                log::debug!("クリップボード読み取りタスクが失敗しました: {e}");
                Vec::new()
            }
        };
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let after = observe(&app);
        match judge(&before, &after) {
            Verdict::Reject => {
                log::info!("クリップボードのファイル参照を拒否しました(読み取り中に書き換えられました)");
                return Ok(Vec::new());
            }
            Verdict::Confirm => {
                if !confirm_paste(&app, &paths) {
                    return Ok(Vec::new());
                }
            }
            Verdict::Accept => {}
        }
        Ok(limit_pasted(paths)
            .into_iter()
            .map(|p| crate::file_dialogs::grant_path(&app, &state.file_grants, p))
            .collect())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (&app, &state);
        Ok(Vec::new())
    }
}

/// macOS: 持ち主を調べられないので、貼り付けるファイルの場所を見せて確認する。
#[cfg(target_os = "macos")]
fn confirm_paste(app: &AppHandle, paths: &[String]) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    app.dialog()
        .message(format!("次のファイルを添付しますか?\n\n{}", paths.join("\n")))
        .title("ファイルの貼り付け")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "添付する".into(),
            "やめる".into(),
        ))
        .blocking_show()
}

/// macOS 以外では `Verdict::Confirm` は返らない。返ったときは、安全側に倒して拒否する。
#[cfg(not(target_os = "macos"))]
fn confirm_paste(_app: &AppHandle, _paths: &[String]) -> bool {
    false
}
```

- [ ] **Step 4: 共有の受け取りを書き換える**

`src-tauri/src/domain/share.rs` の末尾に追加する。

```rust

/// 共有で受け取った内容を、画面に返す形にしたもの。パスは含まず、許可の表の識別子と表示名だけを持つ。
#[derive(Debug, Clone, Serialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedContent {
    pub text: Option<String>,
    pub files: Vec<crate::file_grants::GrantedFile>,
}
```

`src-tauri/src/domain/mod.rs` の `pub use share::ShareReceived;` を次に置き換える。

```rust
pub use share::{ShareReceived, SharedContent};
```

`src-tauri/src/commands/app.rs` の `get_pending_share` を、doc コメントごと次に置き換える。

```rust
/// 他アプリの共有シート(Android の ACTION_SEND/ACTION_SEND_MULTIPLE)から受け取ったテキストと添付ファイルを
/// 取り出す。フロントは起動時と `visibilitychange` のたびにこれを呼びポーリングする(Issue #116)。
/// 添付ファイルは、パスではなく許可の表の識別子と表示名で返す(Issue #612)。無ければ `None`。
/// 一度取り出すと消費され、同じ内容が2回返ることはない。非Androidでは常に `None`。
#[tauri::command]
#[specta::specta]
pub fn get_pending_share(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Option<SharedContent> {
    let share = crate::mobile_intent::take_pending_share()?;
    Some(shared_content(share, &state.file_grants, |l| {
        use tauri::Manager;
        app.path().file_name(l)
    }))
}

/// 共有の内容を、画面に返す形にする(ファイルを許可の表に登録して、パスを識別子に変える)。
pub(crate) fn shared_content(
    share: ShareReceived,
    grants: &crate::file_grants::FileGrants,
    name_of: impl Fn(&str) -> Option<String>,
) -> SharedContent {
    let files = share
        .file_paths
        .into_iter()
        .map(|p| crate::file_dialogs::grant_location(grants, p, &name_of))
        .collect();
    SharedContent {
        text: share.text,
        files,
    }
}
```

`src-tauri/src/commands/app.rs` の 3 行目の `use crate::domain::ShareReceived;` を、次に置き換える(`AppState` と `State` は、すでに import されている)。

```rust
use crate::domain::{ShareReceived, SharedContent};
```

`app.rs` の `mod tests` の `get_pending_share_is_none_by_default` を、次の 2 つに置き換える。

```rust
    #[test]
    fn take_pending_share_is_none_by_default() {
        assert_eq!(crate::mobile_intent::take_pending_share(), None);
    }

    #[test]
    fn shared_content_turns_paths_into_grants() {
        let grants = crate::file_grants::FileGrants::default();
        let share = ShareReceived {
            text: Some("本文".into()),
            file_paths: vec![
                "/data/cache/shared-intents/1/0/photo.png".into(),
                "/data/cache/shared-intents/1/1/clip.mp4".into(),
            ],
        };
        let content = shared_content(share, &grants, |_| None);
        assert_eq!(content.text.as_deref(), Some("本文"));
        let names: Vec<_> = content.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["photo.png", "clip.mp4"]);
        assert_eq!(
            grants.resolve(&content.files[0].id).unwrap(),
            "/data/cache/shared-intents/1/0/photo.png"
        );
    }
```

- [ ] **Step 5: 読み書きの補助のエラー文からパスを外し、登録する**

`src-tauri/src/commands/mute.rs` の次のエラー文を、パスを含まない形に直す(`path`、`src`、`path_owned` を文言から外す)。

| 行 | 今 | 変更後 |
|---|---|---|
| 172 | `format!("cannot open file {path}: {e}")` | `format!("cannot open file: {e}")` |
| 195 | `format!("cannot copy file {src}: {e}")` | `format!("cannot copy file: {e}")` |
| 324, 325 | `format!("cannot read file {path_owned}: {e}")` | `format!("cannot read file: {e}")` |
| 331 | `format!("cannot read file {path}: {e}")` | `format!("cannot read file: {e}")` |
| 360, 361 | `format!("cannot write file {path_owned}: {e}")` | `format!("cannot write file: {e}")` |
| 367 | `format!("cannot write file {path}: {e}")` | `format!("cannot write file: {e}")` |

`path_owned` が未使用になった行(`let path_owned = path.to_string();`)は削除する。コンパイラの警告に従う。

`src-tauri/src/lib.rs` の `commands::note::upload_file,` の次の行に追加する。

```rust
            commands::note::pick_attachments,
```

- [ ] **Step 6: Rust のテストを通す**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib > ../.cache-t3.log 2>&1; echo "exit=$?"; grep -E "^test result|FAILED|panicked|error(\[|:)" ../.cache-t3.log | head -10; rm -f ../.cache-t3.log
```
期待: `exit=0`。`generates_frontend_bindings` が `frontend/src/bindings/tauri.gen.ts` を再生成する(`git diff --stat` で確認)。`#[ignore]` のテストは走らない。Task 2 で足した `#[allow(dead_code)]` があれば、ここで外す。

- [ ] **Step 7: フロントの失敗するテストを書く**

`frontend/src/lib/pendingShare.test.ts` の `describe("pollPendingShare", ...)` の 3 つのテストを次に置き換える。

```ts
describe("pollPendingShare", () => {
  it("保留中の共有があればopenComposeに渡す", async () => {
    getPendingShare.mockResolvedValue({ text: "共有テキスト", files: [{ id: "g1", name: "a.png" }] });
    await pollPendingShare();
    expect(openCompose).toHaveBeenCalledWith("acc1", {
      text: "共有テキスト",
      files: [{ id: "g1", name: "a.png" }],
    });
  });

  it("nullならopenComposeを呼ばない", async () => {
    getPendingShare.mockResolvedValue(null);
    await pollPendingShare();
    expect(openCompose).not.toHaveBeenCalled();
  });

  it("textもfilesも空ならopenComposeを呼ばない", async () => {
    getPendingShare.mockResolvedValue({ text: null, files: [] });
    await pollPendingShare();
    expect(openCompose).not.toHaveBeenCalled();
  });
});
```

`frontend/src/ui/ComposeBar.test.ts` を次のとおり直す。

1. 184 行付近: `filePaths: ["/tmp/doc.txt"]` → `files: [{ id: "g-doc", name: "doc.txt" }]`
2. 286〜301 行のテストを次に置き換える。

```ts
  it("app.composeのtextとfilesをコンポーズ欄に反映する(Issue #116)", async () => {
    setupAccount();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "read_attachment_preview") return Promise.resolve("data:image/png;base64,xx");
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { text: "共有されたテキスト", files: [{ id: "g-photo", name: "photo.png" }] });
    await waitFor(() => {
      expect(screen.getByDisplayValue("共有されたテキスト")).toBeTruthy();
    });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g-photo" }));
    });
  });
```

3. 333 行付近: `filePaths: ["/tmp/shared-intents/shared.txt"]` → `files: [{ id: "g-shared", name: "shared.txt" }]`
4. 402 行付近: `filePaths: ["/tmp/shared-intents/photo.png"]` → `files: [{ id: "g-photo", name: "photo.png" }]`
5. 貼り付けのテスト(`describe("ComposeBar 貼り付け(Issue #117)"`)の `mockClipboard` の型と、最初のテストを次に置き換える。

```ts
  function mockClipboard(opts: {
    files?: { id: string; name: string }[] | { kind: string; message: string };
    text?: string;
  }) {
```
(関数の本体は変えない。)

```ts
  it("ファイル参照を貼り付けると、複数ファイルが順序どおり添付される", async () => {
    mockClipboard({
      files: [
        { id: "g1", name: "a b.mp4" },
        { id: "g2", name: "日本語.png" },
      ],
    });
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), ["text/uri-list"]);
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(2));
    // 画像拡張子のファイルだけプレビューが読まれ、動画は拡張子バッジになる
    expect(invokeMock).toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g2" }));
    expect(invokeMock).not.toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g1" }));
    expect(screen.getByText("MP4")).toBeTruthy();
    // ファイルが取れた場合は画像・テキストの読み取りに進まない
    expect(clipboardCalls()).toEqual(["read_clipboard_files"]);
  });
```

6. `describe("ComposeBar 添付(Issue #612)", ...)` を、ファイルの末尾(`setDateTime` の前)に追加する。

```ts
describe("ComposeBar 添付(Issue #612)", () => {
  it("添付ボタンはRust側のダイアログを開き、識別子と表示名だけを受け取る", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "pick_attachments") return Promise.resolve([{ id: "g1", name: "report.pdf" }]);
      return Promise.resolve(null);
    });
    render(ComposeBar);
    await fireEvent.click(screen.getByTitle("画像を添付"));
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    expect(invokeMock).toHaveBeenCalledWith("pick_attachments");
    expect(screen.getByText("PDF")).toBeTruthy();
  });

  it("投稿時は識別子でアップロードする(パスを渡さない)", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "upload_file") return Promise.reject({ kind: "invalid", message: "stop here" });
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { files: [{ id: "g9", name: "doc.txt" }] });
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    await fireEvent.click(screen.getByTestId("compose-submit"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("upload_file", { accountId: "acc1", fileId: "g9" });
    });
  });

  it("識別子が見つからないときは、ファイルを選び直すよう案内する", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "upload_file") return Promise.reject({ kind: "invalid", message: "FILE_NOT_GRANTED" });
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { files: [{ id: "gone", name: "doc.txt" }] });
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    await fireEvent.click(screen.getByTestId("compose-submit"));
    await waitFor(() => expect(screen.getByText(/ファイルを選び直してください/)).toBeTruthy());
    expect(screen.queryByText(/FILE_NOT_GRANTED/)).toBeNull();
  });
});
```

```
cd frontend && npx vitest run src/lib/pendingShare.test.ts src/ui/ComposeBar.test.ts > ../.cache-t3.log 2>&1; echo "exit=$?"; grep -E "FAIL|Tests |Test Files" ../.cache-t3.log | head -12; rm -f ../.cache-t3.log
```
期待: `exit=1`(フロントがまだ古い)。

- [ ] **Step 8: フロントを書き換える**

`frontend/src/lib/pendingShare.ts` の `pollPendingShare` を次に置き換える。

```ts
export async function pollPendingShare(): Promise<void> {
  const share = await commands.getPendingShare();
  if (!share) return;
  if (!share.text && share.files.length === 0) return;
  app.openCompose(app.defaultAccountId(), {
    text: share.text ?? undefined,
    files: share.files,
  });
}
```

`frontend/src/lib/store.svelte.ts` を直す。

- 3 行目の `import { commands, events, ... } from "./ipc";` の次の行に `import type { GrantedFile } from "./ipc";` を足す。
- `ComposeState` の `/// 共有インテント等から受け取った添付ファイルのローカルパス(Issue #116)。` と `filePaths?: string[];` を次に置き換える。

```ts
  /// 共有インテントや貼り付けで受け取った添付ファイル(Issue #116)。パスではなく、Rust が持つ識別子と表示名(Issue #612)。
  files?: GrantedFile[];
```

- `openCompose` の `opts: { replyTo?: Note; quoteOf?: Note; text?: string; filePaths?: string[] } = {},` を `opts: { replyTo?: Note; quoteOf?: Note; text?: string; files?: GrantedFile[] } = {},` に直す。

`frontend/src/ui/ComposeBar.svelte` を直す。

- `import { open } from "@tauri-apps/plugin-dialog";` の行を、`import type { GrantedFile } from "../bindings/tauri.gen";` に置き換える。
- `AttachmentItem` の local の定義を、次に置き換える。

```ts
    | { kind: "local"; id: string; fileId: string; name: string; previewUrl: string | null }
```

- `c.filePaths` を使うループ(403 行付近)を次に置き換える。

```ts
    for (const f of c.files ?? []) {
      void addLocalAttachment(f);
    }
```

- `addLocalAttachment` を次に置き換える。

```ts
  async function addLocalAttachment(file: GrantedFile) {
    let previewUrl: string | null = null;
    if (IMAGE_EXTENSIONS.has(extLower(file.name))) {
      try {
        previewUrl = await unwrap(commands.readAttachmentPreview(file.id));
      } catch {
        previewUrl = null;
      }
    }
    attachments = [
      ...attachments,
      { kind: "local", id: crypto.randomUUID(), fileId: file.id, name: file.name, previewUrl },
    ];
  }
```

- `pickFiles` の `const picked = await open({ multiple: true });` から `for` ループの終わりまでを、次に置き換える(`err = null;` とその上のコメントは残す)。

```ts
    // ダイアログは Rust 側で開く。画面はパスを持たず、識別子と表示名だけを受け取る(Issue #612)。
    try {
      const picked = await unwrap(commands.pickAttachments());
      for (const f of picked) {
        await addLocalAttachment(f);
      }
    } catch (e) {
      err = String(e);
    }
```

- 貼り付けの `for (const p of files.data) await addLocalAttachment(p);` を `for (const f of files.data) await addLocalAttachment(f);` に直す。
- アップロードの `: await unwrap(commands.uploadFile(accountId, a.path));` を `: await unwrap(commands.uploadFile(accountId, a.fileId));` に直す。
- アップロードの `catch (e) { failedAttachmentId = a.id; err = String(e); return; }` の `err = String(e);` を次に置き換える。

```ts
          err = String(e).includes("FILE_NOT_GRANTED") ? "ファイルを選び直してください" : String(e);
```

- [ ] **Step 9: フロントのテストと型を通す**

```
cd frontend && pnpm check > ../.cache-t3.log 2>&1; echo "check exit=$?"; tail -3 ../.cache-t3.log; npx vitest run src/lib/pendingShare.test.ts src/ui/ComposeBar.test.ts > ../.cache-t3.log 2>&1; echo "vitest exit=$?"; grep -E "FAIL|Tests |Test Files" ../.cache-t3.log | head; rm -f ../.cache-t3.log
```
期待: 両方 `exit=0`。

- [ ] **Step 10: 整形してコミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/file_dialogs.rs src-tauri/src/lib.rs src-tauri/src/commands/note.rs src-tauri/src/commands/app.rs src-tauri/src/commands/mute.rs src-tauri/src/domain/share.rs src-tauri/src/domain/mod.rs frontend/src/bindings/tauri.gen.ts frontend/src/ui/ComposeBar.svelte frontend/src/ui/ComposeBar.test.ts frontend/src/lib/store.svelte.ts frontend/src/lib/pendingShare.ts frontend/src/lib/pendingShare.test.ts
git commit -m "feat(attachments): 添付をファイルの識別子で扱い、画面にパスを渡さない(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 通知音と背景の選択を Rust 側のダイアログにする

**Files:**
- Modify: `src-tauri/src/commands/mute.rs`、`src-tauri/src/lib.rs`
- Modify: `frontend/src/lib/store.svelte.ts`
- Create: `frontend/src/lib/store.svelte.pickFiles.test.ts`

**Interfaces:**
- Consumes: `file_dialogs::{pick_one, Filter}`(Task 3)
- Produces: コマンド `pick_notify_sound(window, app) -> Option<String>`(data URL)、`pick_background_media(window, app) -> Option<BackgroundMedia>`。`read_audio_data_url`、`import_background_media` は削除。TypeScript: `commands.pickNotifySound()`、`commands.pickBackgroundMedia()`

- [ ] **Step 1: フロントの失敗するテストを書く**

`frontend/src/lib/store.svelte.pickFiles.test.ts` を作る。

```ts
import { beforeEach, describe, expect, it, vi } from "vitest";

// store.svelte.ts が起動時に plugin-os を呼ぶため、Tauri ランタイム外で import が失敗しないようスタブする。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { app } = await import("./store.svelte");

beforeEach(() => {
  invokeMock.mockReset();
});

describe("通知音と背景の選択(Issue #612)", () => {
  it("通知音はRust側のダイアログで選び、data URLを受け取る", async () => {
    invokeMock.mockResolvedValue("data:audio/wav;base64,AAAA");
    const url = await app.pickNotifySoundFile();
    expect(url).toBe("data:audio/wav;base64,AAAA");
    expect(invokeMock).toHaveBeenCalledWith("pick_notify_sound");
  });

  it("通知音のダイアログをキャンセルするとnullになる", async () => {
    invokeMock.mockResolvedValue(null);
    expect(await app.pickNotifySoundFile()).toBeNull();
  });

  it("背景はRust側のダイアログで選び、種類とコピー後のパスを受け取る", async () => {
    invokeMock.mockResolvedValue({ kind: "video", absolutePath: "/data/backgrounds/x.mp4" });
    const media = await app.pickBackgroundMedia();
    expect(media).toEqual({ kind: "video", absolutePath: "/data/backgrounds/x.mp4" });
    expect(invokeMock).toHaveBeenCalledWith("pick_background_media");
  });

  it("背景のダイアログをキャンセルするとnullになる", async () => {
    invokeMock.mockResolvedValue(null);
    expect(await app.pickBackgroundMedia()).toBeNull();
  });
});
```

```
cd frontend && npx vitest run src/lib/store.svelte.pickFiles.test.ts > ../.cache-t4.log 2>&1; echo "exit=$?"; rm -f ../.cache-t4.log
```
期待: `exit=1`。

- [ ] **Step 2: Rust を書き換える**

`src-tauri/src/commands/mute.rs` の `read_audio_data_url`(`#[tauri::command]` から関数の終わりまで)を、次に置き換える。

```rust
/// 音声ファイルを Rust 側のダイアログで選ばせ、data URL にして返す(Issue #612)。キャンセルなら `None`。
#[tauri::command]
#[specta::specta]
pub async fn pick_notify_sound(window: tauri::Window, app: AppHandle) -> Result<Option<String>> {
    use crate::file_dialogs::{pick_one, Filter};
    let filters = [Filter {
        name: "音声",
        extensions: &["mp3", "wav", "ogg", "m4a", "aac", "flac", "webm"],
    }];
    let Some(picked) = pick_one(&window, &filters) else {
        return Ok(None);
    };
    read_file_as_data_url(
        &app,
        &picked.to_string(),
        MAX_NOTIFY_SOUND_BYTES,
        guess_audio_mime,
    )
    .await
    .map(Some)
}
```

`import_background_media` を、次の 2 つに置き換える(関数の本体は、`path` を受け取る内部関数に移し、エラー文からパスを外す)。

```rust
/// 背景画像/動画を Rust 側のダイアログで選ばせ、`backgrounds/` へコピーする(Issue #612)。キャンセルなら `None`。
/// 保存は `updateUiPrefs` で行う。旧ファイルの削除は行わない(起動時の GC がまとめて掃除する)。
#[tauri::command]
#[specta::specta]
pub async fn pick_background_media(
    window: tauri::Window,
    app: AppHandle,
) -> Result<Option<BackgroundMedia>> {
    use crate::file_dialogs::{pick_one, Filter};
    let filters = [
        Filter {
            name: "画像",
            extensions: &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"],
        },
        Filter {
            name: "動画",
            extensions: &["mp4", "webm", "mov", "m4v", "mkv", "avi", "ogv"],
        },
    ];
    let Some(picked) = pick_one(&window, &filters) else {
        return Ok(None);
    };
    import_background_media_from(&app, &picked.to_string())
        .await
        .map(Some)
}

/// 選んだファイルを `app_data_dir()/backgrounds/` にコピーし、種類判定した上でコピー後の絶対パスを返す。
/// サイズ上限は設けない(コピーは非同期なので UI をブロックしない)。
async fn import_background_media_from(app: &AppHandle, path: &str) -> Result<BackgroundMedia> {
    let (kind, ext) = match classify_by_extension(path) {
        Some(v) => v,
        None => {
            let header = peek_file_header(app, path).await?;
            classify_by_magic_bytes(&header)
                .ok_or_else(|| Error::Invalid("対応していないファイル形式です".into()))?
        }
    };

    let backgrounds_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| Error::Invalid(format!("no app data dir: {e}")))?
        .join("backgrounds");
    tokio::fs::create_dir_all(&backgrounds_dir).await?;

    let file_name = format!("{}.{ext}", uuid::Uuid::new_v4());
    let dest_path = backgrounds_dir.join(&file_name);

    copy_media_file(app, path, &dest_path).await?;

    Ok(BackgroundMedia {
        kind,
        absolute_path: dest_path.to_string_lossy().into_owned(),
    })
}
```

`src-tauri/src/lib.rs` の登録を直す。

- `commands::mute::read_audio_data_url,` → `commands::mute::pick_notify_sound,`
- `commands::mute::import_background_media,` → `commands::mute::pick_background_media,`

- [ ] **Step 3: フロントを書き換える**

`frontend/src/lib/store.svelte.ts` を直す。

- `import { open as openDialog } from "@tauri-apps/plugin-dialog";` の行を削除する。
- `pickNotifySoundFile` を次に置き換える。

```ts
  /// 音声ファイルを選んで通知音として読み込む（data URL化のみ。保存は setColumnNotify/setNotify で）。
  /// ダイアログは Rust 側で開く(Issue #612)。キャンセルなら null。
  async pickNotifySoundFile(): Promise<string | null> {
    return unwrap(commands.pickNotifySound());
  }
```

- `pickBackgroundMedia` を次に置き換える(doc コメントは残す)。

```ts
  async pickBackgroundMedia(): Promise<{ kind: "image" | "video"; absolutePath: string } | null> {
    const media = await unwrap(commands.pickBackgroundMedia());
    return media ? { kind: media.kind, absolutePath: media.absolutePath } : null;
  }
```

- [ ] **Step 4: 通す**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib > ../.cache-t4.log 2>&1; echo "cargo exit=$?"; grep -E "^test result|FAILED|error(\[|:)" ../.cache-t4.log | head -5; cd ../frontend && pnpm check > ../.cache-t4.log 2>&1; echo "check exit=$?"; npx vitest run src/lib/store.svelte.pickFiles.test.ts src/ui/settings > ../.cache-t4.log 2>&1; echo "vitest exit=$?"; grep -E "FAIL|Tests |Test Files" ../.cache-t4.log | head -5; rm -f ../.cache-t4.log
```
期待: すべて `exit=0`。

- [ ] **Step 5: コミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/commands/mute.rs src-tauri/src/lib.rs frontend/src/bindings/tauri.gen.ts frontend/src/lib/store.svelte.ts frontend/src/lib/store.svelte.pickFiles.test.ts
git commit -m "feat(files): 通知音と背景の選択をRust側のダイアログにする(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: 設定の書き出しと読み込みを Rust 側のダイアログにする

**Files:**
- Modify: `src-tauri/src/commands/settings_transfer.rs`、`src-tauri/src/lib.rs`
- Modify: `frontend/src/ui/settings/SettingsTransfer.svelte`、`frontend/src/ui/settings/SettingsImport.svelte`
- Test: `frontend/src/ui/settings/SettingsTransfer.test.ts`、`frontend/src/ui/settings/SettingsImport.test.ts`、`frontend/src/ui/AddAccount.test.ts`
- Modify: `docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md`(`export_settings` の引数)

**Interfaces:**
- Consumes: `file_dialogs::{pick_one, pick_save, grant_picked, Filter}`、`FileGrants`(Task 1、3)
- Produces: `export_settings(window, app, state, suggested_name: String) -> bool`、`pick_settings_import(window, app, state) -> Option<SettingsImportPick>`、`import_settings(app, state, file_id: String) -> ImportResult`、`SettingsImportPick { file: GrantedFile, preview: ImportPreview }`。`inspect_settings_file` は削除。TypeScript: `commands.exportSettings(suggestedName)`、`commands.pickSettingsImport()`、`commands.importSettings(fileId)`

仕様書は `export_settings() -> bool` と書いているが、日付入りの既定の名前を作るには、ローカル時刻が要る(`chrono` に `clock` 機能が無い)。既存の画面側の名前の作り方を残し、`suggested_name` を渡す形にする。仕様書の表を直す。

- [ ] **Step 1: フロントの失敗するテストを書く**

`frontend/src/ui/settings/SettingsTransfer.test.ts` を、次の内容で置き換える(`dialog` のモックをやめ、`commands` を差し替える)。

```ts
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ImportPreview } from "../../bindings/tauri.gen";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { commands } = await import("../../lib/ipc");
const { default: SettingsTransfer } = await import("./SettingsTransfer.svelte");

const preview: ImportPreview = {
  columnCount: 3,
  accountCount: 2,
  accountsNeedingLogin: 1,
  hasCustomCss: true,
  hasCustomThemes: false,
  hasCustomEndpoints: false,
};

const picked = (p: ImportPreview = preview) =>
  ({ status: "ok", data: { file: { id: "g1", name: "in.json" }, preview: p } }) as never;

let reload: Mock<() => void>;

beforeEach(() => {
  reload = vi.fn<() => void>();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("SettingsTransfer: エクスポート", () => {
  it("書き出すと、日付入りの名前を提案して完了を表示する", async () => {
    const spy = vi.spyOn(commands, "exportSettings").mockResolvedValue({ status: "ok", data: true } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(screen.getByText("書き出しました")).toBeTruthy());
    expect(spy.mock.calls[0][0]).toMatch(/^tsumugi-settings-\d{8}\.json$/);
  });

  it("保存先を選ばずに閉じたら、完了を表示しない", async () => {
    const spy = vi.spyOn(commands, "exportSettings").mockResolvedValue({ status: "ok", data: false } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    expect(screen.queryByText("書き出しました")).toBeNull();
  });

  it("書き出しに失敗したらエラーを表示する", async () => {
    vi.spyOn(commands, "exportSettings").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "cannot write file" },
    } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(screen.getByText(/cannot write file/)).toBeTruthy());
  });
});

describe("SettingsTransfer: インポート", () => {
  it("検証の概要を確認ダイアログに出し、承認すると識別子で取り込んでリロードする", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    const importSpy = vi
      .spyOn(commands, "importSettings")
      .mockResolvedValue({ status: "ok", data: { columnCount: 3, accountsNeedingLogin: ["a2"] } } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/カラム3件・アカウント2件/)).toBeTruthy());
    expect(screen.getByText(/1件のアカウントは、取り込み後に再認証が必要/)).toBeTruthy();
    expect(screen.getByText(/カスタムCSSを含みます/)).toBeTruthy();
    expect(screen.getByText(/現在の設定とカラムは置き換えられます/)).toBeTruthy();
    expect(importSpy).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(importSpy).toHaveBeenCalledWith("g1");
  });

  it("送信先URLが初期値から変えられているときは、確認ダイアログで知らせる", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked({ ...preview, hasCustomEndpoints: true }));
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() =>
      expect(screen.getByText(/検索エンジンまたはURLプレビューの送信先URLが、初期値から変更されています/)).toBeTruthy(),
    );
  });

  it("送信先URLが初期値のままなら、その注意書きは出さない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());
    expect(screen.queryByText(/送信先URL/)).toBeNull();
  });

  it("確認でキャンセルしたら、取り込まない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    const importSpy = vi.spyOn(commands, "importSettings");
    render(SettingsTransfer, { props: { reload } });
    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());

    await fireEvent.click(screen.getByText("キャンセル"));

    expect(importSpy).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
    expect(screen.queryByText(/カラム3件/)).toBeNull();
  });

  it("ファイルを選ばずに閉じたら、確認ダイアログを出さない", async () => {
    const pick = vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({ status: "ok", data: null } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(pick).toHaveBeenCalled());
    expect(screen.queryByText(/現在の設定とカラムは置き換えられます/)).toBeNull();
  });

  it("検証に落ちたらエラーを表示し、確認ダイアログは出さない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "tsumugiの設定ファイルではありません" },
    } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/tsumugiの設定ファイルではありません/)).toBeTruthy());
    expect(screen.queryByText(/現在の設定とカラムは置き換えられます/)).toBeNull();
  });

  it("取り込みに失敗したらリロードせず、エラーを表示する", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    vi.spyOn(commands, "importSettings").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "disk full" },
    } as never);
    render(SettingsTransfer, { props: { reload } });
    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(screen.getByText(/disk full/)).toBeTruthy());
    expect(reload).not.toHaveBeenCalled();
  });
});
```

`frontend/src/ui/settings/SettingsImport.test.ts` を、次の内容で置き換える。

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

// ConfirmDialog が store(→ platform)を読むようになったため(Issue #573)
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { commands } = await import("../../lib/ipc");
const { default: SettingsImport } = await import("./SettingsImport.svelte");

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("SettingsImport", () => {
  it("失敗時はメッセージ、新しい試行の開始時はnullをonerrorに渡す", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "bad file" },
    } as never);
    const onerror = vi.fn();
    render(SettingsImport, { props: { onerror } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(onerror).toHaveBeenCalledTimes(2));
    expect(onerror.mock.calls[0][0]).toBeNull();
    expect(String(onerror.mock.calls[1][0])).toContain("bad file");
  });

  it("disabled のときはボタンを押せない", () => {
    render(SettingsImport, { props: { disabled: true } });
    expect((screen.getByText("インポート…") as HTMLButtonElement).disabled).toBe(true);
  });
});
```

`frontend/src/ui/AddAccount.test.ts` を直す。

- 8 行目の `vi.mock("@tauri-apps/plugin-dialog", ...)` の行を削除する。
- 19 行目の `const dialog = await import("@tauri-apps/plugin-dialog");` を削除する。
- `afterEach` の `vi.mocked(dialog.open).mockReset();` を削除する。
- 「検証に失敗したらエラーを表示し、取り込まない」と「確認して取り込むと、importSettingsを呼んでリロードする」の 2 つを次に置き換える。

```ts
  it("検証に失敗したらエラーを表示し、取り込まない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "tsumugiの設定ファイルではありません" },
    } as never);
    const importSpy = vi.spyOn(commands, "importSettings");
    render(AddAccount, { props: { reloadAfterImport: reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() =>
      expect(screen.getByTestId("add-account-import-error").textContent).toContain(
        "tsumugiの設定ファイルではありません",
      ),
    );
    expect(importSpy).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
  });

  it("確認して取り込むと、importSettingsを識別子で呼んでリロードする", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({
      status: "ok",
      data: { file: { id: "g1", name: "in.json" }, preview },
    } as never);
    const importSpy = vi
      .spyOn(commands, "importSettings")
      .mockResolvedValue({ status: "ok", data: { columnCount: 3, accountsNeedingLogin: ["a1", "a2"] } } as never);
    render(AddAccount, { props: { reloadAfterImport: reload } });

    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件・アカウント2件/)).toBeTruthy());
    expect(importSpy).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(importSpy).toHaveBeenCalledWith("g1");
  });
```

```
cd frontend && npx vitest run src/ui/settings/SettingsTransfer.test.ts src/ui/settings/SettingsImport.test.ts src/ui/AddAccount.test.ts > ../.cache-t5.log 2>&1; echo "exit=$?"; rm -f ../.cache-t5.log
```
期待: `exit=1`。

- [ ] **Step 2: Rust を書き換える**

`src-tauri/src/commands/settings_transfer.rs` の 3 つのコマンド(`export_settings`、`inspect_settings_file`、`import_settings`。`/// 設定を \`path\` に書き出す` から `import_settings` の終わりまで)を、次に置き換える。先頭の `use` も直す。

`use` の `use tauri::{AppHandle, State};` の次に追加する。

```rust
use crate::file_grants::GrantedFile;
use serde::Serialize;
use specta::Type;
```

コマンド:

```rust
/// 設定を、Rust 側の保存ダイアログで選ばれた場所に書き出す(Issue #612)。`suggested_name` は日付入りの提案で、
/// ファイル名だけに整える。保存したら `true`、キャンセルなら `false`。Android では保存先は `content://` でもよい。
#[tauri::command]
#[specta::specta]
pub async fn export_settings(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    suggested_name: String,
) -> Result<bool> {
    use crate::file_dialogs::{pick_save, Filter};
    let name = crate::file_grants::sanitize_suggested_name(&suggested_name);
    let filters = [Filter {
        name: "JSON",
        extensions: &["json"],
    }];
    let Some(dest) = pick_save(&window, &name, &filters) else {
        return Ok(false);
    };
    let bytes = export_settings_bytes(&state)?;
    write_file_bytes(&app, &dest.to_string(), &bytes).await?;
    Ok(true)
}

/// `pick_settings_import` の戻り値。許可の表の識別子と、検証した概要。
#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImportPick {
    pub file: GrantedFile,
    pub preview: ImportPreview,
}

/// 設定ファイルを Rust 側のダイアログで選ばせ、検証して概要を返す。何も書き込まない(Issue #612)。
/// キャンセルなら `None`。検証に通ったときだけ、許可の表に登録する。
#[tauri::command]
#[specta::specta]
pub async fn pick_settings_import(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<SettingsImportPick>> {
    use crate::file_dialogs::{grant_picked, pick_one, Filter};
    let filters = [Filter {
        name: "JSON",
        extensions: &["json"],
    }];
    let Some(picked) = pick_one(&window, &filters) else {
        return Ok(None);
    };
    let bytes = read_file_bytes(&app, &picked.to_string()).await?;
    let preview = inspect_settings_bytes(&state, &bytes)?;
    let file = grant_picked(&app, &state.file_grants, &picked);
    Ok(Some(SettingsImportPick { file, preview }))
}

/// 選んだ設定ファイルを読み込み、現在の設定を置き換える。呼び出し元はこのあとWebViewをリロードする。
/// 確認から読み込みの間にファイルが変わっても、ここで読み直して検証してから取り込む。
#[tauri::command]
#[specta::specta]
pub async fn import_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    file_id: String,
) -> Result<ImportResult> {
    let path = state.file_grants.resolve(&file_id)?;
    let bytes = read_file_bytes(&app, &path).await?;
    import_settings_bytes(&state, &bytes).await
}
```

`src-tauri/src/lib.rs` の登録を直す。

```
            commands::settings_transfer::export_settings,
            commands::settings_transfer::pick_settings_import,
            commands::settings_transfer::import_settings,
```
(`inspect_settings_file` の行は削除する。)

仕様書の `export_settings` の行を、次に直す。

`| 画面のダイアログ + \`export_settings(path)\` | \`export_settings() -> bool\`(保存したら \`true\`、キャンセルなら \`false\`) |`
→
`| 画面のダイアログ + \`export_settings(path)\` | \`export_settings(suggested_name) -> bool\`(保存したら \`true\`、キャンセルなら \`false\`。名前は日付入りの提案で、Rust 側でファイル名だけに整える) |`

- [ ] **Step 3: フロントを書き換える**

`frontend/src/ui/settings/SettingsTransfer.svelte` の `<script>` を直す。

- `import { save as saveDialog } from "@tauri-apps/plugin-dialog";` を削除する。
- `const filters = [{ name: "JSON", extensions: ["json"] }];` を削除する。
- `exportSettings` を次に置き換える。

```ts
  async function exportSettings() {
    err = null;
    message = null;
    busy = true;
    try {
      // 保存ダイアログは Rust 側で開く(Issue #612)。キャンセルなら false。
      const saved = await unwrap(commands.exportSettings(defaultFileName()));
      if (saved) message = "書き出しました";
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
```

`frontend/src/ui/settings/SettingsImport.svelte` の `<script>` を直す。

- `import { open as openDialog } from "@tauri-apps/plugin-dialog";` を削除する。
- `const filters = [{ name: "JSON", extensions: ["json"] }];` を削除する。
- `let pendingPath = $state<string | null>(null);` を `let pendingFileId = $state<string | null>(null);` に直す。
- `pickImportFile`、`cancelImport`、`confirmImport` を次に置き換える。

```ts
  async function pickImportFile() {
    onerror?.(null);
    busy = true;
    try {
      // ダイアログと検証は Rust 側で行う(Issue #612)。キャンセルなら null。
      const picked = await unwrap(commands.pickSettingsImport());
      if (!picked) return;
      preview = picked.preview;
      pendingFileId = picked.file.id;
    } catch (e) {
      onerror?.(String(e));
    } finally {
      busy = false;
    }
  }

  function cancelImport() {
    pendingFileId = null;
    preview = null;
  }

  async function confirmImport() {
    // 二重確定を避けるため、importSettingsを呼ぶ前に同期的に保留中の識別子を消す。
    const fileId = pendingFileId;
    cancelImport();
    if (!fileId) return;
    onerror?.(null);
    busy = true;
    try {
      await unwrap(commands.importSettings(fileId));
      reload();
    } catch (e) {
      onerror?.(String(e));
    } finally {
      busy = false;
    }
  }
```

- テンプレートの `{#if preview && pendingPath}` を `{#if preview && pendingFileId}` に直す。

- [ ] **Step 4: 通す**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib > ../.cache-t5.log 2>&1; echo "cargo exit=$?"; grep -E "^test result|FAILED|error(\[|:)" ../.cache-t5.log | head -5; cd ../frontend && pnpm check > ../.cache-t5.log 2>&1; echo "check exit=$?"; npx vitest run src/ui/settings src/ui/AddAccount.test.ts > ../.cache-t5.log 2>&1; echo "vitest exit=$?"; grep -E "FAIL|Tests |Test Files" ../.cache-t5.log | head -5; rm -f ../.cache-t5.log
```
期待: すべて `exit=0`。

- [ ] **Step 5: コミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/commands/settings_transfer.rs src-tauri/src/lib.rs frontend/src/bindings/tauri.gen.ts frontend/src/ui/settings/SettingsTransfer.svelte frontend/src/ui/settings/SettingsTransfer.test.ts frontend/src/ui/settings/SettingsImport.svelte frontend/src/ui/settings/SettingsImport.test.ts frontend/src/ui/AddAccount.test.ts docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md
git commit -m "feat(settings): 設定の書き出しと読み込みをRust側のダイアログにする(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: メディアの保存を Rust 側のダイアログにする

**Files:**
- Modify: `src-tauri/src/commands/note.rs`、`frontend/src/lib/mediaDownload.ts`
- Create: `frontend/src/lib/mediaDownload.test.ts`

**Interfaces:**
- Consumes: `file_dialogs::pick_save`、`sanitize_suggested_name`(Task 1、3)
- Produces: `save_url_to_file(window, app, state, url: String, suggested_name: String) -> bool`。TypeScript: `commands.saveUrlToFile(url, suggestedName)`

- [ ] **Step 1: フロントの失敗するテストを書く**

`frontend/src/lib/mediaDownload.test.ts` を作る。

```ts
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const { saveMediaToDisk } = await import("./mediaDownload");

beforeEach(() => {
  invokeMock.mockReset();
});

describe("saveMediaToDisk(Issue #612)", () => {
  it("URLと提案する名前だけをRustに渡す(保存先はRust側のダイアログで選ぶ)", async () => {
    invokeMock.mockResolvedValue(true);
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(invokeMock).toHaveBeenCalledWith("save_url_to_file", { url: "https://example.com/a.png", suggestedName: "a.png" });
    expect(onError).not.toHaveBeenCalled();
  });

  it("キャンセル(false)はエラーにしない", async () => {
    invokeMock.mockResolvedValue(false);
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(onError).not.toHaveBeenCalled();
  });

  it("失敗したらonErrorに渡す", async () => {
    invokeMock.mockRejectedValue({ kind: "invalid", message: "too large" });
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(onError).toHaveBeenCalledTimes(1);
  });
});
```

```
cd frontend && npx vitest run src/lib/mediaDownload.test.ts > ../.cache-t6.log 2>&1; echo "exit=$?"; rm -f ../.cache-t6.log
```
期待: `exit=1`。

- [ ] **Step 2: Rust を書き換える**

`src-tauri/src/commands/note.rs` の `save_url_to_file` を次に置き換える。

```rust
/// 添付ファイルのURLを取得し、Rust 側の保存ダイアログで選ばれた場所へ書く(Issue #612)。
/// 順番は「保存先を選ぶ → 取得する → 書く」。キャンセルなら通信しない。取得に失敗したらファイルを作らない。
/// `suggested_name` は画面が提案する名前で、ファイル名だけに整える。保存したら `true`、キャンセルなら `false`。
/// Android の保存ダイアログは `content://` URI を返すため、`tokio::fs` ではなく共通処理で書く(Issue #551)。
#[tauri::command]
#[specta::specta]
pub async fn save_url_to_file(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    suggested_name: String,
) -> Result<bool> {
    let name = crate::file_grants::sanitize_suggested_name(&suggested_name);
    let Some(dest) = crate::file_dialogs::pick_save(&window, &name, &[]) else {
        return Ok(false);
    };
    let bytes = fetch_guarded_bytes(&state.fetch_http, &state.fetch_allowlist, &url).await?;
    crate::commands::mute::write_file_bytes(&app, &dest.to_string(), &bytes).await?;
    Ok(true)
}
```

- [ ] **Step 3: フロントを書き換える**

`frontend/src/lib/mediaDownload.ts` を、次の内容で置き換える。

```ts
import { commands, unwrap } from "./ipc";

/// メディアURLを、Rust側の保存ダイアログで選んだ保存先に書き出す(Issue #612)。画面は保存先のパスを持たない。
/// MediaGrid（グリッド内の💾ボタン）とMediaViewer（拡大ビューワーのダウンロードボタン）の両方から使う。
/// 保存先を選ばずに閉じたときは何もしない。
export async function saveMediaToDisk(
  url: string,
  suggestedName: string,
  onError: (e: unknown) => void,
): Promise<void> {
  try {
    await unwrap(commands.saveUrlToFile(url, suggestedName));
  } catch (e) {
    onError(e);
  }
}
```

- [ ] **Step 4: 通す**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib > ../.cache-t6.log 2>&1; echo "cargo exit=$?"; grep -E "^test result|FAILED|error(\[|:)" ../.cache-t6.log | head -5; cd ../frontend && pnpm check > ../.cache-t6.log 2>&1; echo "check exit=$?"; npx vitest run src/lib/mediaDownload.test.ts src/render > ../.cache-t6.log 2>&1; echo "vitest exit=$?"; grep -E "FAIL|Tests |Test Files" ../.cache-t6.log | head -5; rm -f ../.cache-t6.log
```
期待: すべて `exit=0`。

- [ ] **Step 5: コミットする**

```
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/commands/note.rs frontend/src/bindings/tauri.gen.ts frontend/src/lib/mediaDownload.ts frontend/src/lib/mediaDownload.test.ts
git commit -m "feat(media): メディアの保存をRust側のダイアログにする(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 7: 権限を外し、抜けの再発防止と E2E、文書を足す

**Files:**
- Modify: `src-tauri/capabilities/default.json`、`src-tauri/src/lib.rs`
- Create: `src-tauri/src/capability_config.rs`、`e2e/specs/clipboard-files.e2e.ts`
- Modify: `frontend/package.json`、`frontend/pnpm-lock.yaml`、`frontend/src` の各テスト(`vi.mock` の削除)
- Modify: `CLAUDE.md`

**Interfaces:**
- Consumes: Task 3〜6 で、画面側のダイアログの利用がなくなっていること。

- [ ] **Step 1: 画面側のダイアログが残っていないことを確かめる**

```
grep -rn "plugin-dialog" frontend/src --include='*.ts' --include='*.svelte' | grep -v "vi.mock(" | grep -v '\.test\.ts'
```
期待: 出力なし。残っていたら、その呼び出しを Rust 側のコマンドに置き換えてから進む。

- [ ] **Step 2: 権限の検査の、失敗するテストを書く**

`src-tauri/src/capability_config.rs` を作る。

```rust
//! 権限の設定の検査(Issue #612 2本目)。画面側にファイルのダイアログと fs の権限を与えない。
//! ダイアログは Rust 側で開く。画面側に権限があると、画面が選ばせたパスを自分で扱えてしまう。

use serde_json::Value;

fn identifiers() -> Vec<String> {
    let v: Value = serde_json::from_str(include_str!("../capabilities/default.json"))
        .expect("capabilities/default.json");
    v["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| match p {
            Value::String(s) => s.clone(),
            other => other["identifier"]
                .as_str()
                .expect("identifier")
                .to_string(),
        })
        .collect()
}

#[test]
fn the_webview_has_no_dialog_permissions() {
    let ids = identifiers();
    assert!(!ids.is_empty(), "権限を読めていない");
    let found: Vec<_> = ids.iter().filter(|s| s.starts_with("dialog:")).collect();
    assert!(found.is_empty(), "画面側にダイアログの権限がある: {found:?}");
}

#[test]
fn the_webview_has_no_fs_permissions() {
    let found: Vec<_> = identifiers()
        .into_iter()
        .filter(|s| s.starts_with("fs:"))
        .collect();
    assert!(found.is_empty(), "画面側に fs の権限がある: {found:?}");
}
```

`src-tauri/src/lib.rs` の `#[cfg(test)] mod csp_config;` の次に追加する。

```rust
#[cfg(test)]
mod capability_config;
```

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib capability_config > ../.cache-t7.log 2>&1; echo "exit=$?"; grep -E "dialog:|FAILED" ../.cache-t7.log | head -4; rm -f ../.cache-t7.log
```
期待: `exit=101`(`the_webview_has_no_dialog_permissions` が失敗し、`dialog:allow-open` と `dialog:allow-save` が表示される)。

- [ ] **Step 3: 権限を外す**

`src-tauri/capabilities/default.json` から、次の 2 行を削除する。

```json
    "dialog:allow-open",
    "dialog:allow-save",
```

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib capability_config > ../.cache-t7.log 2>&1; echo "exit=$?"; grep -E "test result" ../.cache-t7.log; rm -f ../.cache-t7.log
```
期待: `exit=0`、`2 passed`。

- [ ] **Step 4: 生成された TypeScript の検査を足す**

`src-tauri/src/lib.rs` の `generates_frontend_bindings` の中、`// token を戻り値に含めていないこと` の直前に追加する。

```rust
        // Issue #612: コマンドは画面からパスを受け取らない。ファイルは FileGrants の識別子で扱う。
        // 正規表現が空振りして素通りしないよう、見つかったコマンドの数も確かめる。
        let command_re = regex::Regex::new(r"(?m)^\t(\w+): \(([^)]*)\) =>").unwrap();
        let mut checked = 0;
        for cap in command_re.captures_iter(&ts) {
            checked += 1;
            for param in cap[2].split(',') {
                let name = param.trim().split(':').next().unwrap_or("").trim();
                assert!(
                    !matches!(name, "path" | "paths" | "filePath" | "filePaths"),
                    "command `{}` takes a path argument `{name}`: use a FileGrants id instead",
                    &cap[1]
                );
            }
        }
        assert!(checked > 100, "コマンドの検査が空振りしている({checked} 件)");
        assert!(
            !ts.contains("filePaths"),
            "共有の型にパスが残っている(SharedContent は files を持つ)"
        );
```

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test --lib specta_export > ../.cache-t7.log 2>&1; echo "exit=$?"; grep -E "takes a path|空振り|test result" ../.cache-t7.log | head -4; rm -f ../.cache-t7.log
```
期待: `exit=0`。もし「takes a path argument」で失敗したら、見つかったコマンドは仕様に反するので、そのコマンドを直す(テストを緩めない)。

- [ ] **Step 5: JavaScript のダイアログのパッケージを外す**

```
cd frontend && pnpm remove @tauri-apps/plugin-dialog > ../.cache-t7.log 2>&1; echo "exit=$?"; tail -3 ../.cache-t7.log; rm -f ../.cache-t7.log
grep -rln 'vi.mock("@tauri-apps/plugin-dialog"' src | xargs sed -i '/vi.mock("@tauri-apps\/plugin-dialog"/d'
grep -rn "plugin-dialog" src | head
```
期待: `pnpm remove` は `exit=0`、最後の `grep` は出力なし。残っていたら、その箇所を手で直す。

```
cd frontend && pnpm check > ../.cache-t7.log 2>&1; echo "check exit=$?"; pnpm lint >> ../.cache-t7.log 2>&1; echo "lint exit=$?"; pnpm test > ../.cache-t7.log 2>&1; echo "test exit=$?"; grep -E "FAIL|Tests |Test Files|Errors" ../.cache-t7.log | head -6; rm -f ../.cache-t7.log
```
期待: すべて `exit=0`(件数の行ではなく、終了コードで判断する)。`pnpm build` で第三者のライセンスの生成が通ることも確かめる(`pnpm build` の `exit=0`)。

- [ ] **Step 6: E2E を書く**

`e2e/specs/clipboard-files.e2e.ts` を作る。

```ts
// 画面の JavaScript が書いたファイル参照を、貼り付けとして読まないことを確かめる(Issue #612)。
// 画面が `file:` の参照をクリップボードに書き、`read_clipboard_files` に読ませる抜け道を、持ち主の確認で塞いでいる。
// Linux(X11)だけ: 他の OS は、持ち主の確認の仕組みが違う(受け入れ確認で見る)。
type ClipProbeWindow = { __clipWrite?: string };

describe("クリップボードのファイル参照", () => {
  before(function (this: Mocha.Context) {
    if (process.platform !== "linux") this.skip();
  });

  it("画面が書いたファイル参照は、貼り付けとして読まれない", async () => {
    await browser.execute(() => {
      const b = document.createElement("button");
      b.id = "clip-probe";
      b.textContent = "probe";
      b.style.cssText = "position:fixed;left:0;top:0;width:200px;height:60px;z-index:99999";
      b.addEventListener("click", () => {
        navigator.clipboard
          .write([new ClipboardItem({ "text/uri-list": new Blob(["file:///etc/hostname"], { type: "text/uri-list" }) })])
          .then(
            () => ((window as unknown as ClipProbeWindow).__clipWrite = "ok"),
            (e: unknown) => ((window as unknown as ClipProbeWindow).__clipWrite = `failed: ${String(e)}`),
          );
      });
      document.body.appendChild(b);
    });
    // WebDriver のクリックは、利用者の操作として扱われる(クリップボードへの書き込みに必要)。
    await (await $("#clip-probe")).click();
    await browser.waitUntil(async () => browser.execute(() => !!(window as unknown as ClipProbeWindow).__clipWrite), {
      timeout: 5000,
      timeoutMsg: "クリップボードへの書き込みが終わらない",
    });
    const written = await browser.execute(() => (window as unknown as ClipProbeWindow).__clipWrite);
    // 書き込みに成功していないと、このテストは何も確かめていないことになる。
    if (written !== "ok") throw new Error(`クリップボードへ書けていない: ${String(written)}`);

    const files = await browser.executeAsync((done: (v: unknown) => void) => {
      (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<unknown> } }).__TAURI_INTERNALS__
        .invoke("read_clipboard_files")
        .then(done, (e: unknown) => done({ error: String(e) }));
    });
    if (JSON.stringify(files) !== "[]") {
      throw new Error(`画面が書いたファイル参照が読まれた: ${JSON.stringify(files)}`);
    }
    await browser.execute(() => document.getElementById("clip-probe")?.remove());
  });
});
```

E2E の実行(`e2e/README.md` の手順。Docker で Misskey を起動する構成のため、この Step では **型検査だけ** 行い、実行は Task 8 で行う)。

```
cd e2e && npx tsc --noEmit -p tsconfig.json > ../.cache-t7.log 2>&1; echo "exit=$?"; tail -5 ../.cache-t7.log; rm -f ../.cache-t7.log
```
期待: `exit=0`。

- [ ] **Step 7: `CLAUDE.md` に規則を足す**

`CLAUDE.md` の `- \`nav_guard.rs\` — **Android only**` で始まる項目の**直前**に、次の項目を足す。

```markdown
- `file_grants.rs` / `file_dialogs.rs` / `clipboard_owner.rs` — **コマンドは、画面(WebView)からパスを受け取らない**(Issue #612 2本目、設計は `docs/superpowers/specs/2026-12-06-issue-612-file-grants-design.md`)。ファイルの読み込みは、`FileGrants`(`AppState.file_grants`)の識別子で行う。許可の表に登録するのは、Rust 側のダイアログ(`file_dialogs`)で利用者が選んだもの、Android の共有(`get_pending_share`)、クリップボードの持ち主の確認(`clipboard_owner::judge`)を通ったものだけで、画面には識別子と表示名(`GrantedFile`)だけを返す。書き込みは許可を作らず、コマンドの中で保存ダイアログを開いてそのまま書く(`save_url_to_file`、`export_settings`)。**新しいコマンドで、`path` などの名前でパスを受け取らない**(`generates_frontend_bindings` が、生成された TypeScript の引数名を検査する)。画面側のダイアログ(`@tauri-apps/plugin-dialog` の JavaScript)と権限(`dialog:*`、`fs:*`)は使わない(`capability_config.rs` が検査する)。エラー文とログに、フルパスを入れない。ファイル参照の貼り付け(`read_clipboard_files`)は、このアプリ自身が書いたもの(画面の JavaScript が書いたもの)を、持ち主の確認で拒否する。Linux は GDK で持ち主の窓の種類が `foreign` かを見る(X11 は外部の窓にも値が返るので、「値がある」では判定できない)。Windows は `GetClipboardOwner` のプロセスが自分の子孫か。macOS は持ち主を調べられず、未確認のため確認ダイアログを出す。確認と読み取りの間の書き換えを防ぐため、読む前と読んだあとの 2 回確認する。WebKit の印(`org.webkitgtk.WebKit.custom-pasteboard-data`)は、画面の JavaScript の書き込みには付くが、右クリックの「リンクをコピー」には付かないので、単独では判定に使えない。
```

- [ ] **Step 8: 整形・lint を通してコミットする**

```
cd src-tauri && cargo +stable fmt --all && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings > ../.cache-t7.log 2>&1; echo "clippy exit=$?"; tail -3 ../.cache-t7.log; rm -f ../.cache-t7.log
cd .. && git add src-tauri/capabilities/default.json src-tauri/src/capability_config.rs src-tauri/src/lib.rs e2e/specs/clipboard-files.e2e.ts frontend/package.json frontend/pnpm-lock.yaml CLAUDE.md
git add -u frontend/src
git commit -m "chore(security): 画面側のダイアログ権限を外し、抜けの再発防止を足す(Issue #612)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```
期待: clippy は `exit=0`。`git add -u frontend/src` は、`vi.mock` を削除したテストの変更を取り込む(利用者の未追跡のファイルは含まれない)。`git status` で、意図しないファイルが入っていないことを確かめてからコミットする。

---

### Task 8: 検証、受け入れ確認、PR

**Files:** (変更なし。確認と PR)

- [ ] **Step 1: 全体のテストと lint を通す**

```
cd src-tauri && CARGO_BUILD_JOBS=4 systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo test > ../.cache-t8.log 2>&1; echo "cargo test exit=$?"; grep -E "^test result|FAILED" ../.cache-t8.log | head -5
cd ../frontend && pnpm check > ../.cache-t8.log 2>&1; echo "check exit=$?"; pnpm lint > ../.cache-t8.log 2>&1; echo "lint exit=$?"; pnpm test > ../.cache-t8.log 2>&1; echo "test exit=$?"; rm -f ../.cache-t8.log
```
期待: すべて `exit=0`。

- [ ] **Step 2: Linux の E2E を実行する**

`e2e/README.md` の手順で Misskey を起動し、`xvfb-run -a pnpm e2e` を実行する(`WAYLAND_DISPLAY` と `DISPLAY` を外す)。`clipboard-files.e2e.ts` が成功することを確かめる。**この修正を入れる前の `main` のバイナリでは、このテストが失敗する**ことも確かめる(失敗しないなら、テストが何も見ていない)。実行後は、Docker のコンテナと、起動したプロセスを終わらせる(`docker rm -fv`、PID を指定した `kill`)。

- [ ] **Step 3: 実機または仮想環境で、受け入れ確認を行う**

仕様書の「受け入れ確認」の表を、次の観点で行う。**確認できなかった項目は、PR の本文に「未確認」と書く**。

| OS | 手順 |
|---|---|
| Linux(隔離した仮想ディスプレイ) | 添付ボタン、Thunar でコピーしたファイルの貼り付け(弾かれないこと)、画面が書いた参照の拒否、メディアの保存(キャンセルで通信しないこと、保存先に作られること)、設定の書き出しと読み込み、背景、通知音 |
| Windows(仮想マシン `win11`) | 添付、エクスプローラーでコピーしたファイルの貼り付け(弾かれないこと)、画面が `CF_HDROP` を書けないこと(WebView2 のリモートデバッグ: 環境変数 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` で起動し、`http://127.0.0.1:9222/json` から JavaScript を実行する)。起動前に `free -h` でメモリを確かめる |
| Android(エミュレーター) | 添付(SAF)、共有(`adb shell am start -a android.intent.action.SEND ...`)、保存、設定の書き出しと読み込み。`~/.claude` のメモ「Android emulator environment」の手順に従い、起動前に `free` とスワップを確かめ、`systemd-run` で上限を付ける |
| macOS | 確認できない。CI のビルドが通ることまで |

- [ ] **Step 4: push して PR を作る**

利用者に、push と PR の作成の許可を得てから行う。

```
git push -u origin feat/issue-612-file-grants
```
PR の本文は `.github/pull_request_template.md` の構成に従い、`--body-file` で渡す。`Fixes #612` を入れる。「検証」に、実行したコマンドと結果、確認できなかった項目(macOS の確認ダイアログ、Windows の WebView2 本体、など)を書く。末尾に `🤖 Generated with [Claude Code](https://claude.com/claude-code)` を付ける。CI の結果は、利用者が見る(待ち続けない)。`local-translate-build` が `Cargo.toml` の変更で走り、Windows と macOS のコンパイルを確かめる。失敗したら、ログを読んで直す。

---

## Self-Review(計画の点検)

**仕様の対応:**
- 現状の 8 コマンド → Task 3(`upload_file`、`read_attachment_preview`)、Task 4(`read_audio_data_url`、`import_background_media`)、Task 5(`export_settings`、`inspect_settings_file`、`import_settings`)、Task 6(`save_url_to_file`)。
- 許可の表、名前の整形 → Task 1。
- 貼り付けの持ち主の確認(Linux、Windows、macOS)、2 回の確認、登録の条件(通常ファイル、16 件、擬似ファイル) → Task 2、3。
- Android の共有 → Task 3(`get_pending_share`)。選択は Task 3〜6 のダイアログ(`content://` は文字列のまま保持)。
- エラー(`FILE_NOT_GRANTED`、パスを含めない文言) → Task 1、3。
- 画面側(識別子と表示名) → Task 3〜6。ダイアログの権限の削除、パッケージの削除 → Task 7。
- テスト(許可の表、判定、登録の条件、名前の整形、バインディングの検査、権限の検査、Vitest、E2E) → Task 1〜7。
- 受け入れ確認、PR → Task 8。`CLAUDE.md` → Task 7。

**型の一貫性:** `GrantedFile { id, name }`、`FileGrants::{grant, resolve, name_of}`、`grant_location` / `grant_picked` / `grant_path`、`Verdict` / `Observation` / `judge` / `observe`、コマンド名と引数(`file_id`、`suggested_name`)は、定義した Task と使う Task で一致している。

**仕様からの変更点(2 件):** (1) 許可の表の要素から「出どころ」を外した(使い道がなく、`-D warnings` で未使用の警告になるため)。(2) `export_settings` は `suggested_name` を受け取る(`chrono` に `clock` が無く、ローカルの日付を Rust で作れないため)。どちらも、仕様書を同じコミットで直す。

**未確認で残るもの(PR に書く):** macOS の確認ダイアログ、Windows の WebView2 本体での `CF_HDROP` の確認(Task 8 の受け入れ確認で行う)、Hyprland とファイルマネージャでの貼り付け、クリップボードの管理ツールが WebKit の印を保つか。
