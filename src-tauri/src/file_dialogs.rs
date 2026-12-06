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
        let f = grant_location(&g, "content://media/42".into(), |_| {
            Some("photo.png".into())
        });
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
