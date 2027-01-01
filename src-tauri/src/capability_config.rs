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
    assert!(
        found.is_empty(),
        "画面側にダイアログの権限がある: {found:?}"
    );
}

#[test]
fn the_webview_has_no_fs_permissions() {
    let found: Vec<_> = identifiers()
        .into_iter()
        .filter(|s| s.starts_with("fs:"))
        .collect();
    assert!(found.is_empty(), "画面側に fs の権限がある: {found:?}");
}

#[test]
fn no_capability_grants_the_os_tts_plugin() {
    // 画面から呼べると、本文とファイルの合成を画面の JavaScript が直接指示できる(Issue #837)。
    let found: Vec<_> = identifiers()
        .into_iter()
        .filter(|s| s.starts_with("os-tts:"))
        .collect();
    assert!(found.is_empty(), "画面側に os-tts の権限がある: {found:?}");
}
