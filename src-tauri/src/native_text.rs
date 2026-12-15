//! Rust が自分で表示する文言(Issue #782)。
//! 画面(WebView)からは受け取らない。貼り付けの確認は WebView を信用しないための仕組み(Issue #612)。

use crate::domain::UiLocale;

pub struct NativeText {
    // 貼り付けの確認は macOS だけが出す(`commands::note::confirm_paste`)。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub paste_title: &'static str,
    /// この後ろに、空行と、添付するファイルの場所が続く。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub paste_question: &'static str,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub paste_ok: &'static str,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub paste_cancel: &'static str,
    pub filter_image: &'static str,
    pub filter_video: &'static str,
    pub filter_audio: &'static str,
    // プラグインの承認と URL の確認(Issue #559)。画面が乗っ取られても偽れないように、Rust が出す。
    pub plugin_add_title: &'static str,
    pub plugin_replace_title: &'static str,
    pub plugin_more_title: &'static str,
    pub plugin_replace_note: &'static str,
    pub plugin_replaces: &'static str,
    pub plugin_version: &'static str,
    pub plugin_warning: &'static str,
    pub plugin_destructive: &'static str,
    pub plugin_write: &'static str,
    pub plugin_read: &'static str,
    pub plugin_permissions: &'static str,
    pub plugin_perm_clipboard: &'static str,
    pub plugin_perm_url: &'static str,
    pub plugin_none: &'static str,
    pub plugin_add_ok: &'static str,
    pub plugin_cancel: &'static str,
    pub plugin_url_title: &'static str,
    pub plugin_url_question: &'static str,
    pub plugin_url_ok: &'static str,
}

const JA: NativeText = NativeText {
    paste_title: "ファイルの貼り付け",
    paste_question: "次のファイルを添付しますか?",
    paste_ok: "添付する",
    paste_cancel: "やめる",
    filter_image: "画像",
    filter_video: "動画",
    filter_audio: "音声",
    plugin_add_title: "プラグインの追加",
    plugin_replace_title: "プラグインの置き換え",
    plugin_more_title: "プラグインの権限の追加",
    plugin_replace_note: "同じ ID のプラグインを置き換えます。保存領域は引き継ぎます。",
    plugin_replaces: "置き換えられるプラグイン",
    plugin_version: "バージョン",
    plugin_warning: "投稿できるプラグインは、フォロワー限定などの内容を公開で投稿できます。URL を開けるプラグインは、URL に内容を入れて外へ送れます。信頼できるものだけを追加してください。",
    plugin_destructive: "注意が必要な書き込み",
    plugin_write: "書き込み",
    plugin_read: "参照",
    plugin_permissions: "端末の操作",
    plugin_perm_clipboard: "クリップボードに書き込む",
    plugin_perm_url: "URL を開く",
    plugin_none: "なし",
    plugin_add_ok: "追加する",
    plugin_cancel: "やめる",
    plugin_url_title: "URL を開く",
    plugin_url_question: "プラグインが、次の URL を開こうとしています。",
    plugin_url_ok: "開く",
};

/// 言語を足すと `match` が網羅でなくなり、コンパイルエラーになる。
pub fn native_text(locale: UiLocale) -> &'static NativeText {
    match locale {
        UiLocale::Ja => &JA,
    }
}
