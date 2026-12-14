import { t } from "../../lib/i18n";

// 設定画面のセクション定義。Settings.svelte のナビと、検索インデックス(searchIndex.ts)が共有する。
// ラベルを二重管理しないため、ナビの表示名もここから引く。
export const SECTION_LABELS = {
  accounts: () => t("settings_section_accounts"),
  layout: () => t("settings_section_layout"),
  mobile: () => t("settings_section_mobile"),
  appearance: () => t("settings_section_appearance"),
  background: () => t("settings_section_background"),
  reaction: () => t("settings_section_reaction"),
  externalIntegration: () => t("settings_section_external_integration"),
  mcp: () => t("settings_section_mcp"),
  plugins: () => t("settings_section_plugins"),
  data: () => t("settings_section_data"),
  notify: () => t("common_notifications"),
  speech: () => t("settings_section_speech"),
  mute: () => t("settings_section_mute"),
  keys: () => t("settings_section_keys"),
  about: () => t("settings_section_about"),
  developer: () => t("settings_section_developer"),
} as const;

export type SectionId = keyof typeof SECTION_LABELS;
