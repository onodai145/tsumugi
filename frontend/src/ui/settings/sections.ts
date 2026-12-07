// 設定画面のセクション定義。Settings.svelte のナビと、検索インデックス(searchIndex.ts)が共有する。
// ラベルを二重管理しないため、ナビの表示名もここから引く。
export const SECTION_LABELS = {
  accounts: "アカウント",
  layout: "レイアウト",
  mobile: "モバイル",
  appearance: "外観",
  background: "背景",
  reaction: "リアクション",
  externalIntegration: "外部連携",
  mcp: "MCPサーバー",
  data: "データ",
  notify: "通知",
  speech: "読み上げ",
  mute: "NG（ミュート）",
  keys: "キー操作",
  about: "Tsumugiについて",
  developer: "開発者オプション",
} as const;

export type SectionId = keyof typeof SECTION_LABELS;
