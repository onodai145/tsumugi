//! アプリ情報系コマンド。

use crate::domain::{ShareReceived, SharedContent, UiLocale};
use crate::error::Result;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

/// 開発用にDevToolsを開く。Issue #7 で右クリックの「検証」メニューを隠したため、代わりの
/// 開き口としてフロント側でF12キー押下時にこのコマンドを呼ぶ(F12はTsumugi独自のキー操作
/// 一覧 frontend/src/lib/keymap.ts には無く、ユーザーが再割り当てできる対象にも含めない)。
/// `WebviewWindow::open_devtools` 自体が Tauri 側で
/// `#[cfg(any(debug_assertions, feature = "devtools"))]` 限定のため、
/// リリースビルド(devtools featureも未使用)ではこの分岐がコンパイルされず何もしない。
#[tauri::command]
#[specta::specta]
pub fn open_devtools(window: tauri::WebviewWindow) {
    #[cfg(debug_assertions)]
    window.open_devtools();
    #[cfg(not(debug_assertions))]
    let _ = window;
}

/// フロント側の出来事(通知/通知音の発火など)をRust側ログ経路に流し込む(Issue #12: 「謎の
/// タイミングで通知が来る」の調査用)。ロガー未登録(設定で動作ログがOFF)なら `log` クレートが
/// 何もしない実装にフォールバックするだけなので、常時呼んでも安全。
/// level は "error" | "warn" | "info" | "debug"（未知の値は info 扱い）。
#[tauri::command]
#[specta::specta]
pub fn log_frontend_event(level: String, message: String) {
    let level = match level.as_str() {
        "error" => log::Level::Error,
        "warn" => log::Level::Warn,
        "debug" => log::Level::Debug,
        _ => log::Level::Info,
    };
    log::log!(target: "frontend", level, "{message}");
}

/// ビルド時の短縮gitコミットハッシュ（`build.rs` が `TSUMUGI_GIT_HASH` として埋め込む）。
/// `.git` が無い環境(tarball等)からのビルドでは "unknown" になる。
#[tauri::command]
#[specta::specta]
pub fn git_commit_hash() -> String {
    env!("TSUMUGI_GIT_HASH").to_string()
}

/// 実際に使う表示言語。設定が読めなければ OS の言語で決める。
pub(crate) fn current_ui_locale(state: &AppState) -> UiLocale {
    let setting = state.settings.load_ui().map(|ui| ui.ui_language);
    UiLocale::resolve(
        setting.as_deref().unwrap_or("auto"),
        tauri_plugin_os::locale().as_deref(),
    )
}

/// 画面が表示に使う言語(Issue #782)。画面側は `navigator.languages` で決めない。
#[tauri::command]
#[specta::specta]
pub async fn get_ui_locale(state: State<'_, AppState>) -> Result<UiLocale> {
    Ok(current_ui_locale(&state))
}

const RELEASES_REPO: &str = "onodai145/tsumugi";

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LatestRelease {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// GitHub Releases から最新版を確認する（Issue #4）。新しいバージョンがあれば返し、
/// 最新か取得に失敗した場合は None（呼び出し側を静かに無視させ、オフライン時等に
/// エラー扱いでBackstageを騒がせないようにする）。
#[tauri::command]
#[specta::specta]
pub async fn check_latest_release(state: State<'_, AppState>) -> Result<Option<LatestRelease>> {
    match fetch_latest_release(&state.http).await {
        Ok(v) => Ok(v),
        Err(e) => {
            log::warn!("update check failed: {e}");
            Ok(None)
        }
    }
}

async fn fetch_latest_release(http: &reqwest::Client) -> Result<Option<LatestRelease>> {
    let resp = http
        .get(format!(
            "https://api.github.com/repos/{RELEASES_REPO}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let rel: GhRelease = resp.json().await?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    let latest_version = rel.tag_name.trim_start_matches('v');
    if !is_newer(latest_version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    Ok(Some(LatestRelease {
        version: latest_version.to_string(),
        url: rel.html_url,
    }))
}

/// "x.y.z" 形式のバージョン文字列を数値ごとに比較する（semverクレートを追加するほどでもない
/// 単純な用途のため自前実装）。パース不能な区切りは 0 として扱う。
fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    }
    parts(latest) > parts(current)
}

/// 他アプリの共有シート(Android の ACTION_SEND/ACTION_SEND_MULTIPLE)から受け取ったテキストと添付ファイルを
/// 取り出す。フロントは起動時と `visibilitychange` のたびにこれを呼びポーリングする(Issue #116)。
/// 添付ファイルは、パスではなく許可の表の識別子と表示名で返す(Issue #612)。無ければ `None`。
/// 一度取り出すと消費され、同じ内容が2回返ることはない。非Androidでは常に `None`。
#[tauri::command]
#[specta::specta]
pub fn get_pending_share(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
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

/// Android の回線の種類と従量制（Issue #603 段階3）。Kotlin から届いた最新の値で、まだ届いていなければ、
/// および Android 以外では `Unknown / Unknown`。
#[tauri::command]
#[specta::specta]
pub fn get_network_status() -> crate::network_status::NetworkStatus {
    crate::network_status::current()
}

/// 環境変数 `TSUMUGI_SAFE_MODE` の値からセーフモードかを判定する。未設定・空・"0" 以外なら true。
/// 環境変数の読み取りと切り離してあるのは、プロセス共有の環境変数を並列テストから触らないため。
fn safe_mode_from_env(value: Option<&str>) -> bool {
    matches!(value, Some(v) if !v.is_empty() && v != "0")
}

/// セーフモード（カスタムCSSを適用しない）で起動しているか（Issue #93）。
/// CSSで設定画面を操作不能にした場合の復旧手段で、`TSUMUGI_SAFE_MODE=1` を付けて起動する。
/// Androidは環境変数を渡せないため常に false。
#[tauri::command]
#[specta::specta]
pub fn is_safe_mode() -> bool {
    safe_mode_from_env(std::env::var("TSUMUGI_SAFE_MODE").ok().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_newer_compares_numerically() {
        assert!(is_newer("0.3.10", "0.3.9"));
        assert!(!is_newer("0.3.9", "0.3.10"));
        assert!(!is_newer("0.3.3", "0.3.3"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.9.9", "1.0.0"));
    }

    #[test]
    fn get_network_status_returns_the_value_kotlin_pushed() {
        use crate::network_status::{serialize_tests, set, NetworkStatus, Transport};
        let _serial = serialize_tests();
        for _ in 0..200 {
            set(NetworkStatus::from_raw(3, 1));
            std::thread::yield_now();
            assert_eq!(get_network_status().transport, Transport::Cellular);
        }
    }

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

    #[test]
    fn safe_mode_from_env_is_false_when_unset_empty_or_zero() {
        assert!(!safe_mode_from_env(None));
        assert!(!safe_mode_from_env(Some("")));
        assert!(!safe_mode_from_env(Some("0")));
    }

    #[test]
    fn safe_mode_from_env_is_true_for_any_other_value() {
        assert!(safe_mode_from_env(Some("1")));
        assert!(safe_mode_from_env(Some("true")));
        assert!(safe_mode_from_env(Some("yes")));
    }
}
