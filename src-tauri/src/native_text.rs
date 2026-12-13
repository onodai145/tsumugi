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
}

const JA: NativeText = NativeText {
    paste_title: "ファイルの貼り付け",
    paste_question: "次のファイルを添付しますか?",
    paste_ok: "添付する",
    paste_cancel: "やめる",
    filter_image: "画像",
    filter_video: "動画",
    filter_audio: "音声",
};

/// 言語を足すと `match` が網羅でなくなり、コンパイルエラーになる。
pub fn native_text(locale: UiLocale) -> &'static NativeText {
    match locale {
        UiLocale::Ja => &JA,
    }
}
