# 触覚入り通知音のファイル渡し 実装計画(Issue #652)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 触覚入りの通知音(ogg)を、base64 の JSON ではなくキャッシュファイルのパスで Kotlin に渡し、5MB の音でも UI スレッドが止まらないようにする。

**Architecture:** プラグイン `tauri-plugin-haptics` の内側で、Rust がバイト列を `<app_cache_dir>/haptic-audio/<SHA-256>.ogg` に書き(同じ内容は再利用し、直近 4 件まで残す)、Kotlin にはパスだけを渡す。Kotlin は、パスが `cacheDir` 配下の `haptic-audio/*.ogg` であることを検証し、`MediaDataSource` の読み出し元を `RandomAccessFile` にする。公開 API `Haptics::play_haptic_audio(&[u8], bool)` と `commands/sound.rs` は変えない。

**Tech Stack:** Rust(`std::fs`、`sha2` 0.10、`log`)、Tauri v2 モバイルプラグイン、Kotlin(`MediaPlayer` / `MediaDataSource`)。

**Spec:** `docs/superpowers/specs/2026-12-10-issue-652-haptic-audio-file-handoff-design.md`(承認済み。Task 1 で 2 点の細部を追記する)

## Global Constraints

- ブランチ: main に直接コミットしない。実装は、現在のブランチ(`docs/issue-652-haptic-audio-file-handoff-spec`、spec と plan を含む)の上に `git switch -c fix/issue-652-haptic-audio-file-handoff` を切って行い、spec・plan・実装を 1 つの PR にする。PR 本文に `Closes #652`。マージは `gh pr merge --merge`(squash しない)。
- コミットメッセージ: 件名 1 行のみ、`type(scope): 件名` 形式(日本語)。本文・箇条書きは書かない。トレーラー `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` は別途付ける(`git commit -m "<件名>" -m "Co-Authored-By: ..."`)。`--no-verify` は使わない。`git commit` が失敗・タイムアウトしたら止めて報告する(リトライしない)。
- 公開 API を変えない: `Haptics::play_haptic_audio(&self, data: &[u8], haptics_enabled: bool) -> crate::Result<()>`。`src-tauri/src/commands/sound.rs` は変更しない。
- `Haptics::play_haptic_audio` の失敗は、既存の beep への代替(`commands/sound.rs`)に落ちる。
- `KEEP_FILES = 4`、キャッシュのディレクトリ名は `haptic-audio`、ファイル名は SHA-256 の 16 進(小文字)+ `.ogg`、一時ファイルは `.<名前>.<pid>.<連番>.tmp`。
- `setDataSource(パス / FileDescriptor)` は使わない。`MediaDataSource` を使い続ける。
- 再生の挙動は変えない: 後勝ち、結果を 1 回だけ返す、5 秒の準備タイムアウト、触覚のミュート指定、API 28 以下の扱い。
- エラー文とログに、フルパスを入れない(CLAUDE.md「file_grants」の方針)。
- プラグインは独自の `[workspace]` を持つ。テストは `cd src-tauri && cargo test -p tauri-plugin-haptics`(56 秒程度、ビルドは `src-tauri/target` を再利用)。**CI はプラグインのテストを実行しない**(`cargo test` は本体だけ)ので、手元で必ず実行する。
- Rust の整形: `cd src-tauri/plugins/tauri-plugin-haptics && cargo +stable fmt`(コミット前)。
- Android のビルドは、`ANDROID_NDK_ROOT`(r27c)・`ANDROID_PLATFORM=android-26`・`JAVA_HOME=/usr/lib/jvm/java-21-openjdk` が必須。`CARGO_BUILD_JOBS=4` と `systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G` を付ける(llama.cpp のビルドが OOM を起こす)。`/tmp`(tmpfs)にビルド出力を置かない。
- 実機は `adb-39181FDJG008KF-uIbOyY._adb-tls-connect._tcp`(**ワイヤレス adb。Wi-Fi を切らない**)。`adb devices -l` で確認してから使う。

## Review Focus

- キャッシュのファイルが OS やユーザーに消された後でも、次の再生で書き直して再生できる(Task 1 のテスト `rewrites_after_the_file_was_deleted`)。
- 同じ音の通知が同時に何度も呼ばれても、全部成功し、壊れたファイルや一時ファイルが残らない(`concurrent_stores_of_the_same_bytes_all_succeed`)。
- 5 種類以上の音が交互に鳴っても、キャッシュのファイルは 4 件以下で増え続けず、直近のものが残る(`prunes_to_keep_files_keeping_the_newest`)。
- キャッシュのディレクトリが作れない・書けないとき、パニックせず `Err` を返す(`fails_when_the_directory_cannot_be_created`)。beep への代替は既存の経路。
- Kotlin に渡るパスが `..` やシンボリックリンクでキャッシュの外を指しても、`canonicalFile` で解決したうえで拒否する(Task 3。Kotlin の単体テスト基盤がないので、コードレビューで確認する)。

## ファイル構成

| ファイル | 役割 |
|---|---|
| `src-tauri/plugins/tauri-plugin-haptics/src/haptic_cache.rs`(新規) | バイト列をキャッシュファイルに書く(`store`)。`std::fs` と SHA-256 だけで、デスクトップでもテストできる |
| `src-tauri/plugins/tauri-plugin-haptics/src/{mobile.rs,models.rs,error.rs,lib.rs}` | `Haptics` に `audio_dir` を持たせ、`store` → パスで `playHapticAudio`。要求の型を `data` → `path` |
| `src-tauri/plugins/tauri-plugin-haptics/Cargo.toml` | `base64` を外し、`sha2`・`log` を足す |
| `.../android/.../HapticsPlugin.kt` | `path` の受け取りと検証 |
| `.../android/.../HapticAudioPlayer.kt` | `BytesDataSource` → `FileDataSource` |
| `docs/superpowers/specs/2026-11-17-android-haptic-ogg-design.md` | 「base64 の受け渡しのコスト」の項を、今回の spec への参照に直す |

---

### Task 1: キャッシュ書き出し `haptic_cache::store`

**Files:**
- Create: `src-tauri/plugins/tauri-plugin-haptics/src/haptic_cache.rs`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/src/lib.rs`(`mod haptic_cache;` を足す)
- Modify: `src-tauri/plugins/tauri-plugin-haptics/Cargo.toml`(`sha2`・`log` を足す。`base64` は Task 2 まで残す)
- Modify: `docs/superpowers/specs/2026-12-10-issue-652-haptic-audio-file-handoff-design.md`(細部 2 点を追記)

**Interfaces:**
- Consumes: なし
- Produces:
  - `pub(crate) const KEEP_FILES: usize = 4;`
  - `pub(crate) fn store(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf>` — 成功したら、`bytes` が入ったファイルの絶対パス(`dir.join("<sha256>.ogg")`)を返す。

- [ ] **Step 1: ブランチを切る**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git switch -c fix/issue-652-haptic-audio-file-handoff
git branch --show-current
```
Expected: `fix/issue-652-haptic-audio-file-handoff`

- [ ] **Step 2: 依存を足し、モジュールを宣言する**

`src-tauri/plugins/tauri-plugin-haptics/Cargo.toml` の `[dependencies]` の `base64` の下に足す:

```toml
# 触覚入りの通知音のキャッシュファイル名(内容の SHA-256)。本体の src-tauri と同じメジャー。
sha2 = "0.10"
log = "0.4"
```

`src-tauri/plugins/tauri-plugin-haptics/src/lib.rs` の `mod error;` の下(`mod models;` の上)に足す:

```rust
// デスクトップでは使われない(Android だけが呼ぶ)が、テストは全環境で走らせたいので cfg で絞らない。
#[cfg_attr(not(mobile), allow(dead_code))]
mod haptic_cache;
```

- [ ] **Step 3: 失敗するテストを書く**

`src-tauri/plugins/tauri-plugin-haptics/src/haptic_cache.rs` を、まずテストだけで作る(`store` は空の `todo!` ではなく、コンパイルが通る最小の宣言にする):

```rust
//! 触覚入りの通知音を、Kotlin に渡すためのキャッシュファイルに書く(Issue #652)。
//!
//! 音のバイト列を JNI(JSON)の base64 で渡すと、メインスレッドで取り込みとデコードが走って UI が止まる
//! (5MB で約 435ms)。そのため、キャッシュディレクトリのファイルに書き、Kotlin にはパスだけを渡す。

use std::path::{Path, PathBuf};

/// キャッシュに残すファイルの数(目的のファイルを含む)。
pub(crate) const KEEP_FILES: usize = 4;

pub(crate) fn store(_dir: &Path, _bytes: &[u8]) -> std::io::Result<PathBuf> {
    Err(std::io::Error::other("not implemented"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, SystemTime};

    /// テストごとに一意なディレクトリを作り、終わったら消す(新しい dev-dependency を足さないため std だけ)。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static SEQ: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "haptic-cache-test-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        /// キャッシュ用のサブディレクトリ(まだ作られていない)
        fn cache(&self) -> PathBuf {
            self.0.join("haptic-audio")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set_mtime(path: &Path, time: SystemTime) {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    fn mtime(path: &Path) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn stores_bytes_under_the_sha256_name() {
        let tmp = TempDir::new();
        let bytes = b"OggS-haptic-audio".to_vec();
        let path = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(path.parent().unwrap(), tmp.cache());
        let name = path.file_name().unwrap().to_str().unwrap();
        // 小文字の 16 進 64 桁 + .ogg
        let stem = name.strip_suffix(".ogg").expect("名前は .ogg で終わる");
        assert_eq!(stem.len(), 64);
        assert!(stem
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn stores_a_5mib_payload() {
        let tmp = TempDir::new();
        let bytes: Vec<u8> = (0..5 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let path = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn reuses_the_existing_file_without_rewriting() {
        let tmp = TempDir::new();
        let bytes = b"same-bytes".to_vec();
        let first = store(&tmp.cache(), &bytes).unwrap();
        // 同じ長さの別の内容に書き換えておく。書き直されたなら、元の内容に戻る。
        fs::write(&first, b"XXXXXXXXXX").unwrap();
        let second = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(first, second);
        assert_eq!(fs::read(&second).unwrap(), b"XXXXXXXXXX");
    }

    #[test]
    fn reuse_refreshes_the_modified_time() {
        let tmp = TempDir::new();
        let bytes = b"refresh-me".to_vec();
        let path = store(&tmp.cache(), &bytes).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        set_mtime(&path, old);
        store(&tmp.cache(), &bytes).unwrap();
        assert!(mtime(&path) > old + Duration::from_secs(1800));
    }

    #[test]
    fn rewrites_when_the_length_differs() {
        let tmp = TempDir::new();
        let bytes = b"0123456789".to_vec();
        let path = store(&tmp.cache(), &bytes).unwrap();
        fs::write(&path, b"short").unwrap(); // 途中で切れたファイルを想定
        let again = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(path, again);
        assert_eq!(fs::read(&again).unwrap(), bytes);
    }

    #[test]
    fn rewrites_after_the_file_was_deleted() {
        let tmp = TempDir::new();
        let bytes = b"cleared-by-the-os".to_vec();
        let path = store(&tmp.cache(), &bytes).unwrap();
        fs::remove_file(&path).unwrap();
        let again = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(path, again);
        assert_eq!(fs::read(&again).unwrap(), bytes);
    }

    #[test]
    fn prunes_to_keep_files_keeping_the_newest() {
        let tmp = TempDir::new();
        let base = SystemTime::now() - Duration::from_secs(1000);
        let mut paths = Vec::new();
        for i in 0..5u8 {
            let path = store(&tmp.cache(), &[i; 16]).unwrap();
            // 更新時刻を明示して、順序をファイルシステムの粒度に依存させない
            set_mtime(&path, base + Duration::from_secs(i as u64));
            paths.push(path);
        }
        // 5 件目を書いた時点で、最も古い 1 件(i = 0)だけが消えている
        assert!(!paths[0].exists());
        for path in &paths[1..] {
            assert!(path.exists(), "{path:?} は残る");
        }
        assert_eq!(names(&tmp.cache()).len(), KEEP_FILES);
    }

    #[test]
    fn removes_stale_tmp_files_but_keeps_fresh_ones() {
        let tmp = TempDir::new();
        let cache = tmp.cache();
        fs::create_dir_all(&cache).unwrap();
        let stale = cache.join(".stale.1.0.tmp");
        let fresh = cache.join(".fresh.1.1.tmp");
        fs::write(&stale, b"x").unwrap();
        fs::write(&fresh, b"x").unwrap();
        set_mtime(&stale, SystemTime::now() - Duration::from_secs(600));
        store(&cache, b"new-sound").unwrap();
        assert!(!stale.exists(), "古い一時ファイルは消える");
        assert!(fresh.exists(), "書き込み中かもしれない新しい一時ファイルは残る");
    }

    #[test]
    fn leaves_unrelated_entries_alone() {
        let tmp = TempDir::new();
        let cache = tmp.cache();
        fs::create_dir_all(cache.join("subdir")).unwrap();
        fs::write(cache.join("notes.txt"), b"keep").unwrap();
        store(&cache, b"a-sound").unwrap();
        assert!(cache.join("subdir").is_dir());
        assert_eq!(fs::read(cache.join("notes.txt")).unwrap(), b"keep");
    }

    #[test]
    fn concurrent_stores_of_the_same_bytes_all_succeed() {
        let tmp = TempDir::new();
        let cache = tmp.cache();
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cache = cache.clone();
                let bytes = bytes.clone();
                std::thread::spawn(move || store(&cache, &bytes))
            })
            .collect();
        let mut paths = Vec::new();
        for h in handles {
            paths.push(h.join().unwrap().expect("store は成功する"));
        }
        assert!(paths.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(fs::read(&paths[0]).unwrap(), bytes);
        let leftovers: Vec<String> = names(&cache)
            .into_iter()
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "一時ファイルが残った: {leftovers:?}");
    }

    #[test]
    fn fails_when_the_directory_cannot_be_created() {
        let tmp = TempDir::new();
        // 「ディレクトリ」の場所に通常のファイルがある
        let blocker = tmp.0.join("blocker");
        fs::write(&blocker, b"i am a file").unwrap();
        let err = store(&blocker.join("haptic-audio"), b"x").unwrap_err();
        let _ = err; // 種類は OS 依存。Err であることだけを見る
    }
}
```

- [ ] **Step 4: テストが失敗することを確認する**

Run: `cd src-tauri && cargo test -p tauri-plugin-haptics haptic_cache 2>&1 | tail -25`
Expected: コンパイルは通り、`fails_when_the_directory_cannot_be_created` 以外の 10 件が FAIL(`not implemented`)。

- [ ] **Step 5: `store` を実装する**

`haptic_cache.rs` の先頭(`use std::path::...` から `store` の仮実装まで)を、次に置き換える:

```rust
//! 触覚入りの通知音を、Kotlin に渡すためのキャッシュファイルに書く(Issue #652)。
//!
//! 音のバイト列を JNI(JSON)の base64 で渡すと、メインスレッドで取り込みとデコードが走って UI が止まる
//! (5MB で約 435ms)。そのため、キャッシュディレクトリのファイルに書き、Kotlin にはパスだけを渡す。

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// キャッシュに残すファイルの数(目的のファイルを含む)。通知の種類ごとに別の音が選ばれていても、
/// 交互に鳴るたびに書き直さずに済み、別の呼び出しが再生直前のファイルを消す競合も避けられる。
pub(crate) const KEEP_FILES: usize = 4;

/// この時間より古い一時ファイルは、書き込みが途中で止まったものとして消す。
const STALE_TMP: Duration = Duration::from_secs(60);

static TMP_SEQ: AtomicU32 = AtomicU32::new(0);

/// `bytes` を `dir/<SHA-256>.ogg` に書き、そのパスを返す。
///
/// - 同名で長さが等しいファイルがあれば、書き直さずに再利用する(更新時刻だけ現在にする)。
/// - 書くときは、一時ファイルに書いて `sync_all` してから `rename` する。書きかけのファイルが再生されない。
/// - 新しく書いたときだけ、掃除する(`prune`)。失敗しても `store` は成功とする。
pub(crate) fn store(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = format!("{:x}.ogg", Sha256::digest(bytes));
    let target = dir.join(&name);

    let reusable = fs::metadata(&target)
        .map(|m| m.is_file() && m.len() == bytes.len() as u64)
        .unwrap_or(false);
    if reusable {
        touch(&target);
        return Ok(target);
    }

    let tmp = dir.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let written = write_synced(&tmp, bytes).and_then(|()| fs::rename(&tmp, &target));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    prune(dir, &target);
    Ok(target)
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// 更新時刻を現在にする(掃除で「直近」と判定されるように)。失敗しても再生には影響しないので無視する。
fn touch(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// `keep` と、更新時刻が新しい上位 `KEEP_FILES - 1` 件の `.ogg` を残し、ほかの `.ogg` と、古い `.tmp` を消す。
/// 通常のファイル以外(サブディレクトリなど)と、拡張子が `.ogg` / `.tmp` でないファイルには触らない。
fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut audio: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        match path.extension().and_then(|e| e.to_str()) {
            Some("ogg") => audio.push((modified, path)),
            Some("tmp") if now.duration_since(modified).unwrap_or_default() > STALE_TMP => {
                remove(&path)
            }
            _ => {}
        }
    }
    audio.sort_by(|a, b| b.0.cmp(&a.0)); // 新しい順
    for (_, path) in audio.into_iter().skip(KEEP_FILES - 1) {
        remove(&path);
    }
}

fn remove(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        // フルパスはログに入れない(ファイル名だけ)
        log::warn!(
            "haptic audio cache: failed to remove {:?}: {e}",
            path.file_name().unwrap_or_default()
        );
    }
}
```

`#[cfg(test)] mod tests { ... }` はそのまま残す(`use super::*;` が `fs` などを重複して import してもよいが、警告が出る場合はテスト側の `use std::fs;` を消す)。

- [ ] **Step 6: テストが通ることを確認する**

Run: `cd src-tauri && cargo test -p tauri-plugin-haptics 2>&1 | tail -25`
Expected: `test result: ok. 11 passed; 0 failed`(終了コード 0)。警告が出たら直す。

- [ ] **Step 7: spec に細部 2 点を追記する**

`docs/superpowers/specs/2026-12-10-issue-652-haptic-audio-file-handoff-design.md` を編集する:

(a) 「構成 → Rust → `haptic_cache.rs`」の手順 5 の「ほかのファイル(古い音、残った一時ファイル)を消す」を、次に置き換える:

```
ほかの `.ogg`(古い音)と、60 秒より古い `.tmp`(書き込みが途中で止まった一時ファイル)を消す。新しい `.tmp` は、別の呼び出しが書き込み中かもしれないので残す。`.ogg` / `.tmp` 以外のファイルとサブディレクトリには触らない。
```

(b) 「構成 → Rust → `Cargo.toml`」の行を、次に置き換える:

```
**`Cargo.toml`**: `base64` を外し(プラグインでは使わなくなる)、`sha2 = "0.10"` と `log = "0.4"`(掃除の失敗を警告ログに出す)を足す(どちらも本体の `src-tauri/Cargo.toml` と同じメジャーで、`Cargo.lock` に既にある)。テストは `std` だけで書き、一時ディレクトリには `std::env::temp_dir()` 配下に一意な名前のディレクトリを作る(新しい dev-dependency は足さない)。
```

(c) 「テスト → Rust」の「一時ファイル(`.tmp`)の残りが、掃除で消える。」を、次に置き換える:

```
- 古い一時ファイル(`.tmp`)は掃除で消え、新しいものは残る。`.ogg` / `.tmp` 以外のファイルとサブディレクトリは残る。
- 同じバイト列で同時に何度も呼んでも、全部成功し、一時ファイルが残らない。
```

- [ ] **Step 8: 整形してコミットする**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri/plugins/tauri-plugin-haptics && cargo +stable fmt && cargo +stable fmt --check && echo FMT_OK
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git add src-tauri/plugins/tauri-plugin-haptics/src/haptic_cache.rs src-tauri/plugins/tauri-plugin-haptics/src/lib.rs src-tauri/plugins/tauri-plugin-haptics/Cargo.toml docs/superpowers/specs/2026-12-10-issue-652-haptic-audio-file-handoff-design.md src-tauri/Cargo.lock
git commit -m "feat(haptics): 触覚入り通知音をキャッシュファイルに書く haptic_cache を追加 (#652)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```
Expected: `FMT_OK`、コミット成功。`src-tauri/Cargo.lock` が変わっていなければ(`git status` で確認)、`git add` から外す。

---

### Task 2: プラグインの Rust 側をパス渡しにする

**Files:**
- Modify: `src-tauri/plugins/tauri-plugin-haptics/src/mobile.rs`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/src/models.rs`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/src/error.rs`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/Cargo.toml`(`base64` を外す)

**Interfaces:**
- Consumes: `haptic_cache::store(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf>`(Task 1)
- Produces:
  - `PlayHapticAudioRequest { path: String, haptics_enabled: bool }`(camelCase で JSON に出る: `path` / `hapticsEnabled`)。Task 3 の Kotlin `PlayHapticAudioArgs` がこれを読む。
  - `Haptics::play_haptic_audio(&self, data: &[u8], haptics_enabled: bool) -> crate::Result<()>`(シグネチャは変えない)
  - `Error::Io(std::io::Error)` / `Error::Tauri(tauri::Error)` / `Error::NonUtf8Path`

- [ ] **Step 1: `error.rs` に variant を足す**

`error.rs` の `Error` を、次にする:

```rust
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    PluginInvoke(#[from] tauri::plugin::mobile::PluginInvokeError),
    /// 触覚入りの音のキャッシュファイルを書けなかった(フルパスは入れない)。
    #[error("haptic audio cache I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// `app_cache_dir()` が取れなかった。
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[error("haptic audio cache path is not valid UTF-8")]
    NonUtf8Path,
}
```

注: `std::io::Error` の `Display` は、パスを含まない(「No space left on device (os error 28)」など)。

- [ ] **Step 2: `models.rs` の要求の型を直す**

`PlayHapticAudioRequest` とそのコメントを、次に置き換える:

```rust
/// 触覚入りの通知音の再生要求(Issue #592、#652)。`path` は、プラグインがキャッシュに書いた音声ファイルの
/// 絶対パス(`<app_cache_dir>/haptic-audio/<SHA-256>.ogg`)。バイト列を JNI で渡すとメインスレッドが
/// 止まるので、パスだけを渡す。Kotlin 側がキャッシュ配下であることを検証する。
/// モバイルでしか使わないので、デスクトップでは dead_code にならないよう cfg で絞る。
#[cfg(mobile)]
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayHapticAudioRequest {
    pub path: String,
    pub haptics_enabled: bool,
}
```

- [ ] **Step 3: `mobile.rs` を書き換える**

`mobile.rs` 全体を、次にする:

```rust
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use tauri::{
    plugin::{PluginApi, PluginHandle},
    AppHandle, Manager, Runtime,
};

use crate::haptic_cache;
use crate::models::{HapticPattern, PlayHapticAudioRequest, VibrateRequest};

/// 触覚入りの音を書くキャッシュのサブディレクトリ名。Kotlin 側(`HapticsPlugin.kt` の `AUDIO_DIR_NAME`)と一致させること。
const AUDIO_CACHE_DIR: &str = "haptic-audio";

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Haptics<R>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin("com.onodai.tsumugi.haptics", "HapticsPlugin")?;
    let audio_dir = app.path().app_cache_dir()?.join(AUDIO_CACHE_DIR);
    Ok(Haptics { handle, audio_dir })
}

pub struct Haptics<R: Runtime> {
    handle: PluginHandle<R>,
    audio_dir: PathBuf,
}

impl<R: Runtime> Haptics<R> {
    pub fn vibrate(&self, pattern: HapticPattern) -> crate::Result<()> {
        self.handle
            .run_mobile_plugin("vibrate", VibrateRequest { pattern })
            .map_err(Into::into)
    }

    /// 触覚入りの音声(ogg)を、触覚つきで再生する(Issue #592)。
    /// `haptics_enabled` が false のときは触覚をミュートして音だけ鳴らす。
    ///
    /// 音声は、キャッシュのファイルに書いて(`haptic_cache::store`。同じ内容は再利用する)、パスだけを Kotlin に渡す
    /// (Issue #652: バイト列を base64 の JSON で渡すと、メインスレッドで取り込みとデコードが走って UI が止まる)。
    /// ファイルの書き込みと SHA-256 は呼び出したスレッドで行うので、async のワーカーでなく `spawn_blocking` から呼ぶこと。
    ///
    /// Kotlin 側が再生を始めたら `Ok`、失敗(書き込み・準備エラーや、Kotlin 側の 5 秒の準備タイムアウト)なら `Err`。
    /// 呼び出しは同期でブロックする。Rust 側にタイムアウトはなく、Kotlin が必ず結果を返すことに依存する
    /// (`HapticAudioPlayer` が、どの経路でも 1 回だけ返す)。
    pub fn play_haptic_audio(&self, data: &[u8], haptics_enabled: bool) -> crate::Result<()> {
        let file = haptic_cache::store(&self.audio_dir, data)?;
        let path = file
            .to_str()
            .ok_or(crate::Error::NonUtf8Path)?
            .to_owned();
        self.handle
            .run_mobile_plugin(
                "playHapticAudio",
                PlayHapticAudioRequest {
                    path,
                    haptics_enabled,
                },
            )
            .map_err(Into::into)
    }
}
```

- [ ] **Step 4: `base64` を外す**

`Cargo.toml` から、次の 2 行を削除する:

```toml
# 触覚入りの通知音のバイト列を Kotlin へ JSON で渡すための base64(本体の src-tauri と同じメジャー)。
base64 = "0.23"
```

`grep -rn "base64" src-tauri/plugins/tauri-plugin-haptics/src` が空であることを確認する(`mobile.rs` の旧 import は Step 3 で消えている)。

- [ ] **Step 5: デスクトップのビルドとテストを確認する**

Run: `cd src-tauri && cargo test -p tauri-plugin-haptics 2>&1 | tail -8; echo EXIT=$?`
Expected: 11 passed、警告なし。

Run: `cd src-tauri && cargo check 2>&1 | tail -3`
Expected: `Finished`(本体がプラグインを使っているので、`Cargo.lock` の更新も反映される)。

- [ ] **Step 6: Android 向けにコンパイルを確認する**

`mobile.rs` は `cfg(mobile)` なのでデスクトップでは検査されない。Android のターゲットで確認する(ネイティブの C コンパイラが要る依存があれば NDK の環境変数が要る):

```bash
export ANDROID_HOME=$HOME/Android/Sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018 NDK_HOME=$ANDROID_NDK_ROOT ANDROID_NDK_HOME=$ANDROID_NDK_ROOT
export ANDROID_PLATFORM=android-26
export PATH=$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH
export CC_aarch64_linux_android=aarch64-linux-android26-clang CXX_aarch64_linux_android=aarch64-linux-android26-clang++ AR_aarch64_linux_android=llvm-ar
cd /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri
CARGO_BUILD_JOBS=4 cargo check -p tauri-plugin-haptics --target aarch64-linux-android 2>&1 | tail -15
```
Expected: `Finished`、警告なし。コンパイルエラー(型の食い違いなど)があればここで直す。ツールチェーンの問題でプラグインの依存がビルドできない場合は、Task 4 の APK ビルドで代わりに確認する(その場合はその旨を報告する)。

- [ ] **Step 7: 整形してコミットする**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri/plugins/tauri-plugin-haptics && cargo +stable fmt && cargo +stable fmt --check && echo FMT_OK
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git add src-tauri/plugins/tauri-plugin-haptics src-tauri/Cargo.lock
git status --short | grep -v "packaging\|pnpm-lock"
git commit -m "feat(haptics): 触覚入りの音をキャッシュファイルのパスで Kotlin に渡す (#652)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```
Expected: `FMT_OK`。`git status` に、意図しないファイル(`target/` や `packaging/`)が無い。

---

### Task 3: Kotlin 側をファイル読みにする

**Files:**
- Modify: `src-tauri/plugins/tauri-plugin-haptics/android/src/main/java/com/onodai/tsumugi/haptics/HapticsPlugin.kt`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/android/src/main/java/com/onodai/tsumugi/haptics/HapticAudioPlayer.kt`

**Interfaces:**
- Consumes: JSON 引数 `{ "path": String, "hapticsEnabled": Boolean }`(Task 2 の `PlayHapticAudioRequest`)。キャッシュのサブディレクトリ名 `haptic-audio`(Task 2 の `AUDIO_CACHE_DIR`)。
- Produces: `HapticAudioPlayer.play(file: File, hapticsEnabled: Boolean, onResult: (Throwable?) -> Unit)`(`data: ByteArray` から変更)。

Kotlin の単体テストの基盤はないので、この Task の確認は Task 4 のビルドと実機で行う。

- [ ] **Step 1: `HapticsPlugin.kt` を書き換える**

import から `android.util.Base64` を削除し、`java.io.File` と `java.io.IOException` を足す:

```kotlin
import java.io.File
import java.io.IOException
```

`PlayHapticAudioArgs` を、次にする:

```kotlin
@InvokeArg
class PlayHapticAudioArgs {
    var path: String? = null
    var hapticsEnabled: Boolean = true
}
```

`playHapticAudio` と、その下に検証関数を足す。既存の `playHapticAudio` 全体(`/// 触覚入りの音声を MediaPlayer で再生する…` のコメントから閉じ括弧まで)を、次に置き換える:

```kotlin
    /// 触覚入りの音声を MediaPlayer で再生する(Issue #592)。再生が始まったら resolve、失敗したら reject。
    /// 音声は Rust がキャッシュに書いたファイルで、パスだけが届く(Issue #652。バイト列を JSON で渡すと、
    /// メインスレッドで取り込みとデコードが走って UI が止まる)。
    @Command
    fun playHapticAudio(invoke: Invoke) {
        val args = invoke.parseArgs(PlayHapticAudioArgs::class.java)
        val file = validatedAudioFile(args.path)
        if (file == null) {
            invoke.reject("invalid audio path")
            return
        }
        hapticAudio.play(file, args.hapticsEnabled) { error ->
            if (error == null) invoke.resolve() else invoke.reject(error.message ?: "haptic audio playback failed")
        }
    }

    /// Rust がキャッシュに書いた音声ファイル(`<cacheDir>/…/haptic-audio/*.ogg`)だけを受け付ける。
    /// パスは Rust の内部からしか届かない(プラグインの invoke_handler に playHapticAudio は無い)が、最後の防御として
    /// `canonicalFile` で `..` とシンボリックリンクを解決したうえで、キャッシュの外を指すものを拒否する。
    /// `app_cache_dir()` が `cacheDir` そのものか、識別子のサブディレクトリが付くかに依らないよう、
    /// 「`cacheDir` の配下」かつ「親ディレクトリの名前が haptic-audio」で見る。
    private fun validatedAudioFile(path: String?): File? {
        if (path.isNullOrEmpty()) return null
        val file: File
        val root: File
        try {
            file = File(path).canonicalFile
            root = activity.cacheDir.canonicalFile
        } catch (_: IOException) {
            return null
        }
        val underCache = file.path.startsWith(root.path + File.separator)
        if (!underCache || file.parentFile?.name != AUDIO_DIR_NAME || file.extension != "ogg" || !file.isFile) {
            return null
        }
        return file
    }

    private companion object {
        /// Rust 側(`mobile.rs` の `AUDIO_CACHE_DIR`)と一致させること。
        const val AUDIO_DIR_NAME = "haptic-audio"
    }
```

(`HapticsPlugin` は `Plugin` のサブクラスで、`activity` はコンストラクタの `private val activity: Activity` を使う。)

- [ ] **Step 2: `HapticAudioPlayer.kt` を書き換える**

import に足す:

```kotlin
import java.io.File
import java.io.RandomAccessFile
```

クラスのコメントの 1 つ目の項目の前に、1 行足す(任意)。次に、メソッドを置き換える。

`play` と `start` を、次にする:

```kotlin
    fun play(file: File, hapticsEnabled: Boolean, onResult: (Throwable?) -> Unit) {
        main.post { start(file, hapticsEnabled, onResult) }
    }

    private fun start(file: File, hapticsEnabled: Boolean, onResult: (Throwable?) -> Unit) {
        current?.release() // 後勝ち。置き換えられた要求は成功として終える
        current = null
        // MediaPlayer() の生成は Session の初期化で行われる。ここで投げると、メインスレッドで捕まらずにアプリが
        // 落ちて、onResult も返らない。ここで捕まえて失敗として返す。
        val session = try {
            Session(file, hapticsEnabled, onResult)
        } catch (e: Exception) {
            onResult(e)
            return
        }
        current = session
        session.begin()
    }
```

`Session` のコンストラクタと状態を、次にする(`data: ByteArray` を `file: File` に、`source` を足す):

```kotlin
    private inner class Session(
        private val file: File,
        private val hapticsEnabled: Boolean,
        private val onResult: (Throwable?) -> Unit,
    ) {
        private val player = MediaPlayer()
        private var source: FileDataSource? = null // setDataSource の前に失敗したときに、自分で閉じるため
        private var settled = false
        private var released = false
```

`begin()` の中の `player.setDataSource(BytesDataSource(data))` を、次に置き換える:

```kotlin
                // ファイルを開く(メインスレッドでの open は軽い)。失敗(IOException)は、下の catch で失敗として返す
                val dataSource = FileDataSource(file)
                source = dataSource
                player.setDataSource(dataSource)
```

`release()` の `player.release()` の直後(`if (current === this) current = null` の前)に、足す:

```kotlin
            // MediaPlayer.release() が close() を呼ぶが、setDataSource の前に失敗した場合はここで閉じる(二重に閉じても害はない)
            try {
                source?.close()
            } catch (_: Exception) {
            }
```

`BytesDataSource` クラス全体(コメントごと)を、次に置き換える:

```kotlin
    /// キャッシュのファイルを MediaPlayer に渡す(Issue #652)。Context が要らない。
    /// ファイルは `begin()` で開いたままにするので、Rust 側の掃除でファイルが消えても、再生は最後まで読める。
    /// `readAt` は MediaPlayer の別スレッドから呼ばれうるので、seek と read をひとまとめにして排他する。
    private class FileDataSource(file: File) : MediaDataSource() {
        private val raf = RandomAccessFile(file, "r")
        private val length = raf.length()

        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= length) return -1
            synchronized(raf) {
                raf.seek(position)
                return raf.read(buffer, offset, size)
            }
        }

        override fun getSize(): Long = length

        override fun close() {
            raf.close()
        }
    }
```

- [ ] **Step 3: 取りこぼしを確認する**

Run: `cd /home/onodai145/repos/github.com/onodai145/tsumugi && grep -n "BytesDataSource\|Base64\|ByteArray\|args.data" src-tauri/plugins/tauri-plugin-haptics/android/src/main/java/com/onodai/tsumugi/haptics/*.kt`
Expected: 出力なし(`readAt` の `buffer: ByteArray` は `FileDataSource` の引数なので、`ByteArray` は 1 件だけ残ってよい。それ以外が残っていたら直す)。

- [ ] **Step 4: コミットする(ビルドは Task 4 で)**

Kotlin のコンパイルは Task 4 の APK ビルドで確認する。コンパイルエラーが出たら、この Task の修正として同じコミットに含める。

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git add src-tauri/plugins/tauri-plugin-haptics/android
git commit -m "feat(haptics): Kotlin 側でキャッシュのファイルを読んで触覚入りの音を再生する (#652)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: ビルドと実機での確認、ドキュメントの更新

**Files:**
- Modify: `docs/superpowers/specs/2026-11-17-android-haptic-ogg-design.md`(「リスクと未確認事項」の base64 の項)
- 作業ファイル(コミットしない): `$CLAUDE_JOB_DIR/tmp/`(なければ `~/.cache/tsumugi-652/`)に、計測用の ogg と `measure.mjs`(付録 A)

**Interfaces:**
- Consumes: Task 1〜3 のコード。付録 A の `measure.mjs`。
- Produces: 実機での確認結果(PR 本文と #652 のコメントに使う)。

**実機に関する注意**: ユーザーの実機(Pixel 8 Pro)のデバッグ版を `adb install -r` で更新する(データは残る)。前回の計測で、実機の通知ストリームがミュートで、画面は点灯中だった。操作の前に `adb devices -l` で接続の経路を確認し、**Wi-Fi・回線の設定は変えない**。確認の後、アプリを `force-stop` して `KEYCODE_HOME` に戻し、`adb forward --remove` で後始末する。ユーザーが使っている最中かもしれないので、インストールの前にユーザーに一言伝える。

- [ ] **Step 1: メモリを確認してから、APK をビルドする**

```bash
free -m; grep -E "MemAvailable|SwapFree|Zswap" /proc/meminfo; cat /proc/pressure/memory
```
スワップの空きがほぼ 0、または PSI の `some avg10` が高ければ、ビルドせずユーザーに報告して判断を仰ぐ。`ss -ltn | grep 5173` で、ユーザーの `cargo tauri dev` が動いていないことも確認する(動いていれば、ビルドロックを取り合う)。

```bash
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk
export ANDROID_HOME=$HOME/Android/Sdk
export ANDROID_NDK_ROOT=$ANDROID_HOME/ndk/27.2.12479018 NDK_HOME=$ANDROID_NDK_ROOT ANDROID_NDK_HOME=$ANDROID_NDK_ROOT
export ANDROID_PLATFORM=android-26 CARGO_BUILD_JOBS=4
cd /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri
systemd-run --user --scope -p MemoryMax=10G -p MemoryHigh=8G cargo tauri android build --debug --target aarch64 --apk 2>&1 | tail -30
```
Expected: ビルド成功。APK は `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`(古い日付のものは使わない。`ls -l --time-style=long-iso` で更新時刻を確認する)。Kotlin のコンパイルエラーが出たら、Task 3 のコードを直して同じ手順で再ビルドする。

ビルド後、`git status --short | grep -v "packaging\|pnpm-lock"` に、意図しない変更(`gen/android` の生成物など)が無いこと。あれば `git diff` で内容を見て、生成物なら戻す。Gradle のデーモンが残っていれば、`cd src-tauri/gen/android && ./gradlew --stop`。

- [ ] **Step 2: 計測用のファイルを用意する**

作業ディレクトリ(`$CLAUDE_JOB_DIR/tmp` があればそこ、なければ `mkdir -p ~/.cache/tsumugi-652 && cd ~/.cache/tsumugi-652`。`/tmp` は使わない)に、付録 A の `measure.mjs` を保存し、ogg を作る:

```bash
for spec in "s230k 4.3" "s1m 19" "s2m 47" "s5m 97"; do
  set -- ${=spec}; name=$1; dur=$2
  ffmpeg -v error -y -f lavfi -i "anoisesrc=d=${dur}:c=white:r=44100:a=0.3" -f lavfi -i "sine=f=150:d=${dur}:r=44100" \
    -filter_complex "[0:a][1:a]amerge=inputs=2[a]" -map "[a]" -c:a libvorbis -q:a 10 -metadata ANDROID_HAPTIC=1 h_${name}.ogg
done
ffmpeg -v error -y -f lavfi -i "sine=f=200:d=0.3" -f lavfi -i "sine=f=100:d=0.3" \
  -filter_complex "[0:a][1:a]amerge=inputs=2[a]" -map "[a]" -c:a libvorbis -metadata ANDROID_HAPTIC=1 h_tiny.ogg
ls -l h_*.ogg
```
Expected: `h_s5m.ogg` が 5,242,880 バイト未満(約 5,148,062)。(zsh では `d=$2:c=white` の `:c` が修飾子になるので、`${dur}` と書く。)

- [ ] **Step 3: 実機にインストールして起動する**

```bash
S=adb-39181FDJG008KF-uIbOyY._adb-tls-connect._tcp
adb devices -l
adb -s $S install -r /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
sleep 5
adb -s $S shell monkey -p com.onodai.tsumugi.debug -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
sleep 15
adb -s $S shell pidof com.onodai.tsumugi.debug
```
インストール直後の起動で、アプリが終了することがある(既知)。pid が空なら、もう一度起動する。起動したら CDP につなぐ:

```bash
PID=$(adb -s $S shell pidof com.onodai.tsumugi.debug)
adb -s $S forward tcp:9334 localabstract:webview_devtools_remote_$PID
timeout 10 curl -s http://127.0.0.1:9334/json/list | head -5
```

- [ ] **Step 4: 修正後の計測(主要な合格基準)**

```bash
timeout 580 node measure.mjs $S 9334 5 h_s230k.ogg h_s1m.ogg h_s2m.ogg h_s5m.ogg > results_after.jsonl 2>&1
python3 - <<'EOF'
import json
for l in open('results_after.jsonl'):
    if l.startswith('{'):
        r=json.loads(l)
        print(r['file'],r['bytes'],'run',r['run'],'invoke',r['invokeMs'],'ms maxDur',round(r['maxDurMs'],1),'top',r['top'],'janky',r['janky'],'slowUi',r['slowUi'],'skipLog',len(r['log']))
    else: print(l[:300])
EOF
```
**合格基準**: 4 サイズ × 5 回のすべてで、`maxDur` が 50ms 未満(修正前は 5.1MB で 427〜449ms、2.5MB で 210〜218ms、1MB で 100〜115ms)。`skipLog`(Choreographer の `Skipped frames`)が 0 件。`invoke` の呼び出しが reject されず、スクリプトが最後まで終わる(後勝ち: 毎回の準備で、前の再生を短い音に置き換えている)。5MB の初回の `invokeMs` は、ファイルの書き込みの分だけ長くてよい(UI は止まらない)。基準を満たさなければ、原因(ファイルの書き込みが UI スレッドで走っていないか、`FileDataSource` の `open`、`MediaPlayer` の準備など)を調べて Task 2・3 に戻る。止まりの内訳が分からなければ、Kotlin に `System.nanoTime()` の計時を一時的に入れて切り分け、確認後に外す。

- [ ] **Step 5: キャッシュファイルの確認**

```bash
adb -s $S shell run-as com.onodai.tsumugi.debug find . -type d -name haptic-audio
```
出たパスを `<DIR>` として:
```bash
adb -s $S shell run-as com.onodai.tsumugi.debug ls -la <DIR>
```
Expected: 5 種類の音(`s230k`・`s1m`・`s2m`・`s5m`・`tiny`)を鳴らした後なので、`.ogg` が **4 件**(最も古い 1 件が消えている)。`.tmp` が残っていない。実際の `app_cache_dir()` のパス(`cacheDir` 直下か、識別子の下か)を、PR 本文に書く。同じ音をもう一度鳴らしても、ファイルの更新が増えない(件数が変わらない)。

- [ ] **Step 6: 音と触覚の確認**

```bash
# 前回の外部振動の記録を控える
adb -s $S shell dumpsys vibrator_manager | grep -ci external
```
ハプティクスが ON の状態で、`h_s230k.ogg`(約 4 秒)を鳴らし、直後に再び `dumpsys vibrator_manager | grep -i external` を見て、`external` の振動の記録が増えていることを確認する(2026-11-17 の spec に、`external 振動が 1693ms 記録された` という前例がある)。
次に、設定画面の「ハプティクス」をオフにする(**開始値を控え、確認後に必ず戻す**。外側のタップが下の設定に当たる事故が過去にある)。同じ音を鳴らして、`external` の記録が増えないこと(触覚がミュートで、音だけ鳴る)を確認する。操作は CDP の `invoke('play_notify_sound', { choice: <data URL> })` で鳴らす(`measure.mjs` と同様に、ogg を base64 の data URL にして渡す)。

- [ ] **Step 7: 後始末**

```bash
adb -s $S shell am force-stop com.onodai.tsumugi.debug
adb -s $S shell input keyevent KEYCODE_HOME
adb -s $S forward --remove tcp:9334
adb forward --list
```
ハプティクスの設定を、開始値に戻したことを確認する。

- [ ] **Step 8: 古い spec を直す**

`docs/superpowers/specs/2026-11-17-android-haptic-ogg-design.md` の「リスクと未確認事項」の先頭の項を、次に置き換える:

```
- **base64 の受け渡しのコスト(解決済み、Issue #652):** バイト列を base64 の JSON で渡すと、メインスレッドで取り込みとデコードが走り、5MB で約 435ms 止まった(約 85ms/MB。実機 Pixel 8 Pro で計測)。Rust がキャッシュのファイルに書き、パスだけを Kotlin に渡す方式に変えた。設計は `2026-12-10-issue-652-haptic-audio-file-handoff-design.md`。
```

あわせて、同じファイルの「`MediaDataSource` は動いた。この設計はバイト列で渡す。」の記述(Context の無い環境の記録)は、実験の記録なのでそのまま残す。冒頭の「構成」の図(`play_haptic_audio(bytes, haptics_enabled)`)も、公開 API は変わらないので直さない。

- [ ] **Step 9: コミットして、結果を報告する**

```bash
cd /home/onodai145/repos/github.com/onodai145/tsumugi
git add docs/superpowers/specs/2026-11-17-android-haptic-ogg-design.md
git commit -m "docs: 触覚入り ogg の base64 受け渡しの項を #652 の設計への参照に直す" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
git log --oneline -6
```
報告する内容: 修正後の計測の表(修正前との比較)、キャッシュの実際のパスと件数、音と触覚の確認結果、`cargo test -p tauri-plugin-haptics` の件数と終了コード。push と PR(`Closes #652`)は、ユーザーの指示を待つ。

---

## 付録 A: 計測スクリプト `measure.mjs`

実機の UI スレッドの停止を測る(Issue #652 のコメントと同じ方法)。使い方: `node measure.mjs <adb のシリアル> <CDP のポート> <回数> <ogg>...`。`h_tiny.ogg` が同じディレクトリに要る(前の再生を短い音で置き換えるのに使う)。

```js
// Issue #652: 触覚入り ogg の base64 受け渡しが UI スレッドを止める時間を、実機で計測する。
// 使い方: node measure.mjs <serial> <port> <runs> <file>...
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

const [serial, port, runsArg, ...files] = process.argv.slice(2);
const runs = Number(runsArg);
const PKG = "com.onodai.tsumugi.debug";

const adb = (...args) =>
  execFileSync("adb", ["-s", serial, ...args], { encoding: "utf8", timeout: 30000, maxBuffer: 64 * 1024 * 1024 });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const ws = new WebSocket(list[0].webSocketDebuggerUrl);
await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
let nextId = 1;
const pending = new Map();
ws.onmessage = (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
};
const cdp = (method, params) =>
  new Promise((res) => { const id = nextId++; pending.set(id, res); ws.send(JSON.stringify({ id, method, params })); });
const evalJs = async (expression, awaitPromise = false) => {
  const r = await cdp("Runtime.evaluate", { expression, awaitPromise, returnByValue: true });
  if (r.result.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails).slice(0, 400));
  return r.result.result.value;
};

// UI スレッドに毎フレーム描画させる(非コンポジットのアニメーション)
await evalJs(`(() => {
  if (document.getElementById('__probe')) return;
  const s = document.createElement('style');
  s.textContent = '@keyframes __p { from { margin-left: 0px } to { margin-left: 200px } }';
  document.head.appendChild(s);
  const d = document.createElement('div');
  d.id = '__probe';
  d.style.cssText = 'position:fixed;top:300px;left:10px;width:40px;height:40px;background:#e33;z-index:99999;animation:__p 0.5s linear infinite alternate';
  document.body.appendChild(d);
})()`);

function frameStats(text) {
  const i = text.indexOf("---PROFILEDATA---");
  const j = text.indexOf("---PROFILEDATA---", i + 10);
  const lines = text.slice(i, j).split("\n").slice(1).filter((l) => /^\d/.test(l));
  const col = { flags: 0, intended: 2, completed: 17 };
  const rows = lines.map((l) => l.split(",").map(Number)).filter((r) => r[col.flags] === 0);
  const durs = rows.map((r) => (r[col.completed] - r[col.intended]) / 1e6);
  const gaps = rows.slice(1).map((r, k) => (r[col.intended] - rows[k][col.intended]) / 1e6);
  return { frames: rows.length, maxDurMs: Math.max(0, ...durs), maxGapMs: Math.max(0, ...gaps), top: [...durs].sort((a, b) => b - a).slice(0, 4).map((x) => +x.toFixed(1)) };
}
function summary(text) {
  const g = (re) => (text.match(re) || [])[1];
  return {
    total: +g(/Total frames rendered: (\d+)/),
    janky: g(/Janky frames: (\d+ \([\d.]+%\))/),
    p50: g(/50th percentile: (\d+)ms/), p90: g(/90th percentile: (\d+)ms/),
    p99: g(/99th percentile: (\d+)ms/),
    slowUi: g(/Number Slow UI thread: (\d+)/), missed: g(/Number Missed Vsync: (\d+)/),
  };
}

const results = [];
for (const file of files) {
  const buf = readFileSync(file);
  const dataUrl = "data:audio/ogg;base64," + buf.toString("base64");
  await evalJs(`window.__snd = ${JSON.stringify(dataUrl)}; 1`);
  const tiny = "data:audio/ogg;base64," + readFileSync(new URL("./h_tiny.ogg", import.meta.url)).toString("base64");
  await evalJs(`window.__tiny = ${JSON.stringify(tiny)}; 1`);
  for (let n = 1; n <= runs; n++) {
    // 前の再生を置き換えて止め、落ち着かせる
    await evalJs(`window.__TAURI_INTERNALS__.invoke('play_notify_sound', {choice: window.__tiny}).then(()=>1)`, true);
    await sleep(2500);
    adb("shell", "dumpsys", "gfxinfo", PKG, "reset");
    await sleep(1500); // 基準(アニメーションだけの区間)
    const t = await evalJs(`(async () => { const a = performance.now(); await window.__TAURI_INTERNALS__.invoke('play_notify_sound', {choice: window.__snd}); return performance.now() - a; })()`, true);
    const fs = adb("shell", "dumpsys", "gfxinfo", PKG, "framestats");
    const log = adb("logcat", "-d", "-t", "400").split("\n").filter((l) => /Skipped \d+ frames|did not become ready|HapticsPlugin|HapticAudioPlayer/i.test(l)).slice(0, 4);
    results.push({ file: file.split("/").pop(), bytes: buf.length, run: n, invokeMs: +t.toFixed(0), ...frameStats(fs), ...summary(fs), log });
    console.log(JSON.stringify(results.at(-1)));
  }
}
// 後始末: 最後に鳴らしたものを短い音に置き換える
await evalJs(`window.__TAURI_INTERNALS__.invoke('play_notify_sound', {choice: window.__tiny}).then(()=>1)`, true);
await evalJs(`(() => { document.getElementById('__probe')?.remove(); delete window.__snd; delete window.__tiny; return 1 })()`);
ws.close();
```

読み方: `maxDurMs` が、直近 120 フレームの最大フレーム時間(ms)。`top` は上位 4 件。`log` は `Skipped N frames`(Choreographer)の行。基準(5KB)は 22ms 前後。

---

## Self-Review(計画の作成者による確認)

- **spec の網羅**: キャッシュの書き出し(Task 1)、`path` への引数の変更・`Haptics` の構造・エラー・`Cargo.toml`(Task 2)、Kotlin の検証と `FileDataSource`(Task 3)、テストと実機の確認と古い spec の更新(Task 4)。「公開 API を変えない」「`commands/sound.rs` は無変更」は、Global Constraints と Task 2 のインターフェースに明記した。
- **spec との差分(承認済みの spec を Task 1 Step 7 で更新)**: 古い `.tmp` だけを消す(60 秒)、`log` の依存、同時実行のテストの追加。
- **型の一貫性**: `store(&Path, &[u8]) -> io::Result<PathBuf>`、`KEEP_FILES`、`PlayHapticAudioRequest { path, haptics_enabled }` と Kotlin の `path` / `hapticsEnabled`、ディレクトリ名 `haptic-audio`(Rust の `AUDIO_CACHE_DIR` と Kotlin の `AUDIO_DIR_NAME`)が、Task 間で一致している。
- **範囲外(spec の非目標のまま)**: JS から Rust への data URL の受け渡し、`resolve_audio_bytes`、デスクトップ、OS 通知。
- **CI の穴(spec 外)**: プラグインのテストは CI で実行されない(`cargo test` は本体だけ)。`.github/workflows/test.yml` の `rust-test` に `cargo test -p tauri-plugin-haptics` を足すかは、実装後に別途判断する。
