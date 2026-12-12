import type { SectionId } from "./sections";

// 設定画面の検索インデックス(Issue #211)。手書きの静的な一覧で、DOM は走査しない。
//
// 設定項目を足す・消す・名前を変えるときの手順:
//  1. 項目の外側の要素に id="field-<セクション>-<名前>" を付ける(行は増やさず、既存の開始タグに属性を足す)。
//  2. このファイルに { section, fieldLabel, anchorId } を、画面上の並びの位置に足す。fieldLabel は画面の文言のまま。
//  3. 条件付きで表示される項目(別の項目の値によって出る、読み込み後に出る、など)は、常に描画される
//     親の項目と同じ anchorId にする。検索結果には出し、移動先は必ず DOM にある要素にする。
//  4. デスクトップでしか描画されない項目は desktopOnly: true、iOS では描画されない項目は notIos: true を付ける。
//  5. `cd frontend && npx vitest run src/ui/Settings.search.test.ts` で整合を確認する。
// 検出できない漏れ: 項目にアンカーもインデックスも足さなかった場合(DOM に目印が無い)。手順 1・2 を必ず両方行う。
export interface SearchEntry {
  section: SectionId;
  fieldLabel: string;
  anchorId: string;
  desktopOnly?: true;
  /// iOS では描画されない項目(UIスケールなど)。iOS の検索結果に出さない。
  notIos?: true;
}

export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [
  { section: "accounts", fieldLabel: "アカウント一覧", anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: "既定に設定", anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: "再認証", anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: "アカウントの削除", anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: "アカウントを追加", anchorId: "field-accounts-add" },
  { section: "layout", fieldLabel: "UIモード", anchorId: "field-layout-ui-mode" },
  { section: "layout", fieldLabel: "投稿欄の位置", anchorId: "field-layout-compose-position" },
  { section: "layout", fieldLabel: "タブバーの位置", anchorId: "field-layout-tabbar-position" },
  { section: "layout", fieldLabel: "新規カラムの既定幅(px, 220〜720)", anchorId: "field-layout-column-width" },
  { section: "layout", fieldLabel: "メディアサムネイルの高さ上限(px, 80〜600)", anchorId: "field-layout-media-thumb-height" },
  { section: "mobile", fieldLabel: "ハプティクス(振動)を有効にする", anchorId: "field-mobile-haptics" },
  { section: "appearance", fieldLabel: "表示言語", anchorId: "field-appearance-ui-language" },
  { section: "appearance", fieldLabel: "テーマ", anchorId: "field-appearance-theme" },
  { section: "appearance", fieldLabel: "Instance Ticker（投稿元インスタンス表示）", anchorId: "field-appearance-instance-ticker" },
  { section: "appearance", fieldLabel: "猫化", anchorId: "field-appearance-nyaize" },
  { section: "appearance", fieldLabel: "アイコンの丸み", anchorId: "field-appearance-avatar-radius" },
  { section: "appearance", fieldLabel: "UIスケール", anchorId: "field-appearance-ui-scale", notIos: true },
  { section: "appearance", fieldLabel: "プリセットテーマ", anchorId: "field-appearance-presets" },
  { section: "appearance", fieldLabel: "カスタムテーマ", anchorId: "field-appearance-custom-themes" },
  { section: "appearance", fieldLabel: "コードハイライトテーマ", anchorId: "field-appearance-code-theme" },
  { section: "appearance", fieldLabel: "カスタムシンタックステーマ", anchorId: "field-appearance-syntax-themes" },
  { section: "appearance", fieldLabel: "絵文字のスタイル", anchorId: "field-appearance-emoji-style" },
  { section: "appearance", fieldLabel: "低帯域幅モードを有効にする", anchorId: "field-appearance-low-bandwidth" },
  { section: "appearance", fieldLabel: "MFMアニメーション($[shake]等)を有効にする", anchorId: "field-appearance-mfm-animation" },
  { section: "appearance", fieldLabel: "フォント", anchorId: "field-appearance-font" },
  { section: "appearance", fieldLabel: "カスタムCSS", anchorId: "field-appearance-custom-css" },
  { section: "background", fieldLabel: "背景メディア（画像/動画）", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "背景画像の配置方法", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "基準点", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "背景の暗さ", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "背景のぼかし", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "カラムの不透明度", anchorId: "field-background-media" },
  { section: "reaction", fieldLabel: "ピン留めする絵文字(絵文字ピッカーのピン留めタブ)", anchorId: "field-reaction-pinned" },
  { section: "externalIntegration", fieldLabel: "MFM検索構文($[search]相当)で使う検索エンジン", anchorId: "field-external-search-engine" },
  { section: "externalIntegration", fieldLabel: "投稿本文中のURLにリンクプレビューを表示する", anchorId: "field-external-url-preview" },
  { section: "externalIntegration", fieldLabel: "カスタムsummalyプロキシURL（任意）", anchorId: "field-external-url-preview" },
  { section: "externalIntegration", fieldLabel: "翻訳エンジン", anchorId: "field-external-translate-engine" },
  { section: "externalIntegration", fieldLabel: "ローカル翻訳モデル", anchorId: "field-external-translate-engine" },
  { section: "externalIntegration", fieldLabel: "翻訳先言語", anchorId: "field-external-translate-lang" },
  { section: "mcp", fieldLabel: "MCPサーバーを有効にする", anchorId: "field-mcp-enabled" },
  { section: "mcp", fieldLabel: "公開するアカウント", anchorId: "field-mcp-accounts" },
  { section: "mcp", fieldLabel: "ポート(1024〜65535)", anchorId: "field-mcp-port" },
  { section: "mcp", fieldLabel: "エンドポイント", anchorId: "field-mcp-endpoint" },
  { section: "mcp", fieldLabel: "トークン", anchorId: "field-mcp-token" },
  { section: "mcp", fieldLabel: "Claude Code に登録するコマンド", anchorId: "field-mcp-snippet" },
  { section: "data", fieldLabel: "ノートキャッシュの保持件数上限", anchorId: "field-data-cache-max-notes" },
  { section: "data", fieldLabel: "ノートキャッシュの保持日数上限", anchorId: "field-data-cache-max-days" },
  { section: "data", fieldLabel: "ノートキャッシュのサイズ上限", anchorId: "field-data-cache-max-size" },
  { section: "data", fieldLabel: "起動時のギャップ埋め", anchorId: "field-data-startup-gap-fill" },
  { section: "data", fieldLabel: "ノートキャッシュのバックエンド", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "SQLite", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "PostgreSQL", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "MySQL / MariaDB", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "ホスト", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "ポート", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "データベース名", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "ユーザー名", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "パスワード", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "TLS", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: "CA 証明書(PEM)", anchorId: "field-data-cache-backend" },
  { section: "notify", fieldLabel: "デスクトップ通知を出す", anchorId: "field-notify-desktop" },
  { section: "notify", fieldLabel: "通知音を鳴らす", anchorId: "field-notify-sound" },
  { section: "notify", fieldLabel: "通知音の種類", anchorId: "field-notify-sound" },
  { section: "speech", fieldLabel: "読み上げを使う", anchorId: "field-speech-enabled" },
  { section: "speech", fieldLabel: "音声合成エンジン", anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: "音声合成エンジンの URL", anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: "接続テスト", anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: "内蔵の音声合成エンジン(VOICEVOX CORE)", anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: "既定の声", anchorId: "field-speech-voice" },
  { section: "speech", fieldLabel: "話速", anchorId: "field-speech-speed" },
  { section: "speech", fieldLabel: "音量", anchorId: "field-speech-volume" },
  { section: "speech", fieldLabel: "試し聞き", anchorId: "field-speech-try" },
  { section: "mute", fieldLabel: "NGワード", anchorId: "field-mute-words" },
  { section: "mute", fieldLabel: "NGユーザ", anchorId: "field-mute-users" },
  { section: "mute", fieldLabel: "NGインスタンス", anchorId: "field-mute-instances" },
  { section: "keys", fieldLabel: "キー割り当て", anchorId: "field-keys-bindings" },
  { section: "keys", fieldLabel: "すべて既定に戻す", anchorId: "field-keys-bindings" },
  { section: "about", fieldLabel: "バージョン", anchorId: "field-about-version" },
  { section: "about", fieldLabel: "コミット", anchorId: "field-about-commit" },
  { section: "about", fieldLabel: "ライセンス", anchorId: "field-about-license" },
  { section: "about", fieldLabel: "リポジトリ", anchorId: "field-about-repository" },
  { section: "developer", fieldLabel: "動作ログをファイルに残す(デバッグ用)", anchorId: "field-developer-file-logging" },
];
