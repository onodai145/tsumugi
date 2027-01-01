import type { SectionId } from "./sections";
import { t } from "../../lib/i18n";

// 設定画面の検索インデックス(Issue #211)。手書きの静的な一覧で、DOM は走査しない。
//
// 設定項目を足す・消す・名前を変えるときの手順:
//  1. 項目の外側の要素に id="field-<セクション>-<名前>" を付ける(行は増やさず、既存の開始タグに属性を足す)。
//  2. このファイルに { section, fieldLabel, anchorId } を、画面上の並びの位置に足す。fieldLabel は画面と同じメッセージを呼ぶ
//     (画面の文言に単位などが付く項目は、短い名前の settings_search_* を使う)。
//  3. 条件付きで表示される項目(別の項目の値によって出る、読み込み後に出る、など)は、常に描画される
//     親の項目と同じ anchorId にする。検索結果には出し、移動先は必ず DOM にある要素にする。
//  4. デスクトップでしか描画されない項目は desktopOnly: true、iOS では描画されない項目は notIos: true を付ける。
//  5. `cd frontend && npx vitest run src/ui/Settings.search.test.ts` で整合を確認する。
// 検出できない漏れ: 項目にアンカーもインデックスも足さなかった場合(DOM に目印が無い)。手順 1・2 を必ず両方行う。
export interface SearchEntry {
  section: SectionId;
  fieldLabel: () => string;
  anchorId: string;
  desktopOnly?: true;
  /// iOS では描画されない項目(UIスケールなど)。iOS の検索結果に出さない。
  notIos?: true;
}

export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [
  { section: "accounts", fieldLabel: () => t("settings_search_accounts_list"), anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: () => t("settings_accounts_set_default"), anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: () => t("common_reauth"), anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: () => t("settings_search_account_delete"), anchorId: "field-accounts-list" },
  { section: "accounts", fieldLabel: () => t("common_account_add"), anchorId: "field-accounts-add" },
  { section: "layout", fieldLabel: () => t("settings_layout_ui_mode"), anchorId: "field-layout-ui-mode" },
  { section: "layout", fieldLabel: () => t("settings_layout_compose_position"), anchorId: "field-layout-compose-position" },
  { section: "layout", fieldLabel: () => t("settings_layout_tabbar_position"), anchorId: "field-layout-tabbar-position" },
  { section: "layout", fieldLabel: () => t("settings_layout_column_width"), anchorId: "field-layout-column-width" },
  { section: "layout", fieldLabel: () => t("settings_layout_media_height"), anchorId: "field-layout-media-thumb-height" },
  { section: "mobile", fieldLabel: () => t("settings_mobile_haptics"), anchorId: "field-mobile-haptics" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_ui_language"), anchorId: "field-appearance-ui-language" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_theme"), anchorId: "field-appearance-theme" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_instance_ticker"), anchorId: "field-appearance-instance-ticker" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_nyaize"), anchorId: "field-appearance-nyaize" },
  { section: "appearance", fieldLabel: () => t("settings_search_avatar_radius"), anchorId: "field-appearance-avatar-radius" },
  { section: "appearance", fieldLabel: () => t("settings_search_ui_scale"), anchorId: "field-appearance-ui-scale", notIos: true },
  { section: "appearance", fieldLabel: () => t("settings_appearance_presets"), anchorId: "field-appearance-presets" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_custom_themes"), anchorId: "field-appearance-custom-themes" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_code_theme"), anchorId: "field-appearance-code-theme" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_syntax_themes"), anchorId: "field-appearance-syntax-themes" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_emoji_style"), anchorId: "field-appearance-emoji-style" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_low_bandwidth"), anchorId: "field-appearance-low-bandwidth" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_mfm_animation"), anchorId: "field-appearance-mfm-animation" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_font"), anchorId: "field-appearance-font" },
  { section: "appearance", fieldLabel: () => t("settings_appearance_custom_css"), anchorId: "field-appearance-custom-css" },
  { section: "background", fieldLabel: () => t("settings_background_media"), anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => t("settings_background_fit"), anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => t("settings_background_anchor"), anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => t("settings_search_background_dim"), anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => t("settings_search_background_blur"), anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => t("settings_search_column_opacity"), anchorId: "field-background-media" },
  { section: "reaction", fieldLabel: () => t("settings_search_pinned_emojis"), anchorId: "field-reaction-pinned" },
  { section: "externalIntegration", fieldLabel: () => t("settings_external_search_engine"), anchorId: "field-external-search-engine" },
  { section: "externalIntegration", fieldLabel: () => t("settings_external_url_preview"), anchorId: "field-external-url-preview" },
  { section: "externalIntegration", fieldLabel: () => t("settings_external_summaly_proxy"), anchorId: "field-external-url-preview" },
  { section: "externalIntegration", fieldLabel: () => t("settings_external_translate_engine"), anchorId: "field-external-translate-engine" },
  { section: "externalIntegration", fieldLabel: () => t("settings_search_local_model"), anchorId: "field-external-translate-engine" },
  { section: "externalIntegration", fieldLabel: () => t("settings_external_translate_lang"), anchorId: "field-external-translate-lang" },
  { section: "mcp", fieldLabel: () => t("settings_mcp_enable"), anchorId: "field-mcp-enabled" },
  { section: "mcp", fieldLabel: () => t("settings_search_mcp_accounts"), anchorId: "field-mcp-accounts" },
  { section: "mcp", fieldLabel: () => t("settings_mcp_port"), anchorId: "field-mcp-port" },
  { section: "mcp", fieldLabel: () => t("settings_mcp_endpoint"), anchorId: "field-mcp-endpoint" },
  { section: "mcp", fieldLabel: () => t("settings_search_mcp_token"), anchorId: "field-mcp-token" },
  { section: "mcp", fieldLabel: () => t("settings_mcp_snippet"), anchorId: "field-mcp-snippet" },
  { section: "plugins", fieldLabel: () => t("settings_plugins_enable"), anchorId: "field-plugins-enabled" },
  { section: "plugins", fieldLabel: () => t("settings_plugins_add_file"), anchorId: "field-plugins-add" },
  { section: "plugins", fieldLabel: () => t("settings_plugins_add_code"), anchorId: "field-plugins-add" },
  { section: "plugins", fieldLabel: () => t("settings_section_plugins"), anchorId: "field-plugins-list" },
  { section: "data", fieldLabel: () => t("settings_search_cache_max_notes"), anchorId: "field-data-cache-max-notes" },
  { section: "data", fieldLabel: () => t("settings_search_cache_max_days"), anchorId: "field-data-cache-max-days" },
  { section: "data", fieldLabel: () => t("settings_search_cache_max_size"), anchorId: "field-data-cache-max-size" },
  { section: "data", fieldLabel: () => t("settings_search_gap_fill"), anchorId: "field-data-startup-gap-fill" },
  { section: "data", fieldLabel: () => t("settings_cache_backend"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => "SQLite", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => "PostgreSQL", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => "MySQL / MariaDB", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_host"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_port"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_database"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_user"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_password"), anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => "TLS", anchorId: "field-data-cache-backend" },
  { section: "data", fieldLabel: () => t("settings_cache_ca"), anchorId: "field-data-cache-backend" },
  { section: "notify", fieldLabel: () => t("settings_search_desktop_notification"), anchorId: "field-notify-desktop" },
  { section: "notify", fieldLabel: () => t("settings_search_notify_sound"), anchorId: "field-notify-sound" },
  { section: "notify", fieldLabel: () => t("settings_search_notify_sound_kind"), anchorId: "field-notify-sound" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_enabled"), anchorId: "field-speech-enabled" },
  { section: "speech", fieldLabel: () => t("settings_speech_engine"), anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_url"), anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: () => t("settings_speech_connect_test"), anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_core"), anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_os"), anchorId: "field-speech-engine" },
  { section: "speech", fieldLabel: () => t("settings_search_default_voice"), anchorId: "field-speech-voice" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_speed"), anchorId: "field-speech-speed" },
  { section: "speech", fieldLabel: () => t("settings_search_speech_volume"), anchorId: "field-speech-volume" },
  { section: "speech", fieldLabel: () => t("settings_speech_try"), anchorId: "field-speech-try" },
  { section: "mute", fieldLabel: () => t("settings_search_mute_words"), anchorId: "field-mute-words" },
  { section: "mute", fieldLabel: () => t("settings_search_mute_users"), anchorId: "field-mute-users" },
  { section: "mute", fieldLabel: () => t("settings_search_mute_instances"), anchorId: "field-mute-instances" },
  { section: "keys", fieldLabel: () => t("settings_search_key_bindings"), anchorId: "field-keys-bindings" },
  { section: "keys", fieldLabel: () => t("settings_keys_reset_all"), anchorId: "field-keys-bindings" },
  { section: "about", fieldLabel: () => t("settings_about_version"), anchorId: "field-about-version" },
  { section: "about", fieldLabel: () => t("settings_about_commit"), anchorId: "field-about-commit" },
  { section: "about", fieldLabel: () => t("settings_about_license"), anchorId: "field-about-license" },
  { section: "about", fieldLabel: () => t("settings_about_repository"), anchorId: "field-about-repository" },
  { section: "developer", fieldLabel: () => t("settings_developer_file_logging"), anchorId: "field-developer-file-logging" },
];
