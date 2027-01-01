import { platform } from "@tauri-apps/plugin-os";

const current = platform();

// スマホ(Android/iOS)実行時は投稿欄を常時表示せず、FABからモーダルで開く操作に切り替える。
export const isMobilePlatform = current === "android" || current === "ios";

// iOS 実行時だけ true。UIスケールなど、iOS では効かない設定を出さないために使う。
export const isIosPlatform = current === "ios";

// Android 実行時だけ true。UIスケールのメタビューポート反映など、Android の WebView 固有の処理に使う(Issue #425)。
export const isAndroidPlatform = current === "android";

// Linux 実行時だけ true。OS 標準の音声合成の、speech-dispatcher の説明に使う(Issue #837)。
export const isLinuxPlatform = current === "linux";
