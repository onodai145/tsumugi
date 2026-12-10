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
/// - 同名で長さが等しいファイルがあれば、書き直さずに再利用する(更新時刻だけ現在にする)。更新時刻を更新できない
///   (読み取り専用など)ときは、再利用せず書き直す。古い更新時刻のまま使うと、直後の掃除で追い出されうるため。
/// - 書くときは、一時ファイルに書いて `sync_all` してから `rename` する。書きかけのファイルが再生されない。
/// - 新しく書いたときだけ、掃除する(`prune`)。失敗しても `store` は成功とする。
pub(crate) fn store(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = format!("{:x}.ogg", Sha256::digest(bytes));
    let target = dir.join(&name);

    let reusable = fs::metadata(&target)
        .map(|m| m.is_file() && m.len() == bytes.len() as u64)
        .unwrap_or(false);
    if reusable && touch(&target) {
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

/// 更新時刻を現在にする(掃除で「直近」と判定されるように)。できたら true。
fn touch(path: &Path) -> bool {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .is_ok()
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
        assert!(
            fresh.exists(),
            "書き込み中かもしれない新しい一時ファイルは残る"
        );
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

    #[cfg(unix)]
    #[test]
    fn rewrites_when_the_modified_time_cannot_be_refreshed() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new();
        let bytes = b"read-only-cache-file".to_vec();
        let path = store(&tmp.cache(), &bytes).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        set_mtime(&path, old);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        // root は権限を無視して更新時刻を変えられるので、前提が成り立つ環境だけで確かめる
        if fs::OpenOptions::new().write(true).open(&path).is_ok() {
            return;
        }
        let again = store(&tmp.cache(), &bytes).unwrap();
        assert_eq!(path, again);
        // 更新時刻を更新できないまま再利用すると、直後の掃除で追い出されうる。書き直して新しくする。
        assert!(mtime(&again) > old + Duration::from_secs(1800));
        assert_eq!(fs::read(&again).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn fails_when_the_directory_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        // パニックしても TempDir が消せるよう、権限を戻す(宣言の逆順で drop されるので、TempDir より先)
        struct Restore(PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
            }
        }
        let tmp = TempDir::new();
        let cache = tmp.cache();
        fs::create_dir_all(&cache).unwrap();
        fs::set_permissions(&cache, fs::Permissions::from_mode(0o555)).unwrap();
        let _restore = Restore(cache.clone());
        // root など、権限を無視する環境では確かめられない
        if fs::File::create(cache.join("probe")).is_ok() {
            return;
        }
        assert!(store(&cache, b"x").is_err());
        assert!(names(&cache).is_empty(), "一時ファイルが残った");
    }
}
