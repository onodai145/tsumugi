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
/// 提案するファイル名の最大の長さ(バイト数)。多くのファイルシステムの `NAME_MAX`(255)に合わせる。
const MAX_SUGGESTED_NAME_BYTES: usize = 255;
/// 末尾の拡張子として残す、`.` を含む最大のバイト数。
const MAX_KEPT_EXTENSION_BYTES: usize = 17;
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
    /// 場所 → 識別子。同じ場所を登録し直したときに、新しい識別子を作らず同じものを返す。
    by_location: HashMap<String, String>,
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
    /// すでに登録済みの場所なら、新しい識別子を作らず、同じ識別子を返して一番新しい扱いにする。
    /// 画面がクリップボードの読み取りを繰り返しても、許可が増えて、利用者が選んだ添付が追い出されないようにする。
    pub fn grant(&self, location: String, name: String) -> GrantedFile {
        let mut inner = self.inner.lock().unwrap();
        if let Some(id) = inner.by_location.get(&location).cloned() {
            if let Some(entry) = inner.entries.get(&id) {
                let name = entry.name.clone();
                inner.order.retain(|x| x != &id);
                inner.order.push_back(id.clone());
                return GrantedFile { id, name };
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        while inner.order.len() >= MAX_GRANTS {
            if let Some(oldest) = inner.order.pop_front() {
                if let Some(evicted) = inner.entries.remove(&oldest) {
                    inner.by_location.remove(&evicted.location);
                }
            }
        }
        inner.order.push_back(id.clone());
        inner.by_location.insert(location.clone(), id.clone());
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
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{061C}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{FEFF}'
        )
}

/// 文字数とバイト数の上限に収まるか。
fn fits_name_limits(name: &str) -> bool {
    name.chars().count() <= MAX_SUGGESTED_NAME_CHARS && name.len() <= MAX_SUGGESTED_NAME_BYTES
}

/// 上限(文字数とバイト数)に収まるよう、名前を切る。短い拡張子があれば残し、文字の途中では切らない。
fn truncate_name(name: &str) -> String {
    if fits_name_limits(name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= MAX_KEPT_EXTENSION_BYTES => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut out = String::new();
    for c in stem.chars() {
        let chars = out.chars().count() + 1 + ext.chars().count();
        let bytes = out.len() + c.len_utf8() + ext.len();
        if chars > MAX_SUGGESTED_NAME_CHARS || bytes > MAX_SUGGESTED_NAME_BYTES {
            break;
        }
        out.push(c);
    }
    // 切った末尾に `.` や空白が残ると、Windows などで黙って削られる。
    let stem = out.trim_end_matches(['.', ' ']);
    format!("{stem}{ext}")
}

/// 画面が提案する保存名を、ファイル名だけに整える。区切り文字より前を捨て、制御文字などを除き、
/// 先頭と末尾の `.` と空白を取り、128 文字かつ 255 バイトまでにする(短い拡張子は残す)。
/// 空になったら `download`。
pub fn sanitize_suggested_name(name: &str) -> String {
    let base = name.rsplit(is_separator).next().unwrap_or("");
    let cleaned: String = base.chars().filter(|c| !is_unsafe_char(*c)).collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let limited = truncate_name(trimmed);
    if limited.is_empty() {
        FALLBACK_SUGGESTED_NAME.to_string()
    } else {
        limited
    }
}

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
        assert!(
            matches!(err, Error::Invalid(ref m) if m == FILE_NOT_GRANTED),
            "{err:?}"
        );
        assert!(g.name_of("no-such-id").is_err());
    }

    #[test]
    fn ids_are_unique_and_do_not_contain_the_path() {
        let g = FileGrants::default();
        let a = g.grant("/secret/dir/a.txt".into(), "a.txt".into());
        let b = g.grant("/secret/dir/b.txt".into(), "b.txt".into());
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
    fn granting_the_same_location_again_returns_the_same_id() {
        let g = FileGrants::default();
        let a = g.grant("/x/a.png".into(), "a.png".into());
        let b = g.grant("/x/a.png".into(), "a.png".into());
        assert_eq!(a, b);
        assert_eq!(g.resolve(&a.id).unwrap(), "/x/a.png");
    }

    #[test]
    fn repeated_grants_of_one_location_do_not_evict_other_grants() {
        // 画面がクリップボードの読み取りを繰り返しても、利用者が選んだ添付が追い出されない(Issue #612 のレビュー指摘)。
        let g = FileGrants::default();
        let keep = g.grant("/keep".into(), "keep".into());
        for _ in 0..(MAX_GRANTS * 2) {
            g.grant("/same".into(), "same".into());
        }
        assert!(g.resolve(&keep.id).is_ok());
    }

    #[test]
    fn a_regranted_location_becomes_the_newest() {
        let g = FileGrants::default();
        let oldest = g.grant("/0".into(), "0".into());
        let second = g.grant("/1".into(), "1".into());
        for i in 2..MAX_GRANTS {
            g.grant(format!("/{i}"), format!("{i}"));
        }
        // 上限ちょうどの状態で、一番古い場所を登録し直す: 古い順が入れ替わる。
        let again = g.grant("/0".into(), "0".into());
        assert_eq!(again.id, oldest.id);
        g.grant("/new".into(), "new".into());
        assert!(g.resolve(&oldest.id).is_ok(), "登録し直したので残るはず");
        assert!(
            g.resolve(&second.id).is_err(),
            "代わりに2番目に古いものが消える"
        );
    }

    #[test]
    fn an_evicted_location_can_be_granted_again() {
        let g = FileGrants::default();
        let first = g.grant("/0".into(), "0".into());
        for i in 1..=MAX_GRANTS {
            g.grant(format!("/{i}"), format!("{i}"));
        }
        assert!(g.resolve(&first.id).is_err());
        let again = g.grant("/0".into(), "0".into());
        assert_ne!(again.id, first.id);
        assert!(g.resolve(&again.id).is_ok());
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
        assert_eq!(
            sanitize_suggested_name("fake\u{202E}gnp.exe"),
            "fakegnp.exe"
        );
        assert_eq!(sanitize_suggested_name("\u{FEFF}x.txt"), "x.txt");
    }

    #[test]
    fn sanitize_limits_the_length_in_characters() {
        let long = format!("{}.png", "a".repeat(300));
        let out = sanitize_suggested_name(&long);
        assert_eq!(out.chars().count(), 128);
        assert!(out.ends_with(".png"), "拡張子は残る: {out}");
    }

    #[test]
    fn sanitize_limits_the_length_in_bytes_and_keeps_the_extension() {
        // 日本語は 1 文字 3 バイト。128 文字に収まっても 255 バイト(NAME_MAX)を超えるので、バイトでも切る。
        let long = format!("{}.png", "あ".repeat(300));
        let out = sanitize_suggested_name(&long);
        assert!(out.len() <= 255, "{} bytes", out.len());
        assert!(out.ends_with(".png"), "{out}");
        assert!(out.starts_with("ああ"));
        // 4 バイトの文字(絵文字)でも、文字の途中で切れない(切れていれば String にならず、ここまで来ない)。
        let emoji = format!("{}.mp4", "😀".repeat(200));
        let out = sanitize_suggested_name(&emoji);
        assert!(out.len() <= 255, "{} bytes", out.len());
        assert!(out.ends_with(".mp4"), "{out}");
    }

    #[test]
    fn sanitize_trims_the_end_again_after_cutting() {
        let name = format!("{} {}", "x".repeat(127), "y".repeat(10));
        let out = sanitize_suggested_name(&name);
        assert_eq!(out, "x".repeat(127));
    }

    #[test]
    fn sanitize_removes_more_invisible_separators() {
        assert_eq!(
            sanitize_suggested_name("a\u{061C}b\u{2028}c\u{2029}d.txt"),
            "abcd.txt"
        );
    }
}
