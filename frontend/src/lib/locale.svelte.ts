/// 現在の表示言語。`t()` は呼ぶたびにこれを読むので、書き換えると再描画される。
export const localeState = $state<{ current: string }>({ current: "ja" });

export function setCurrentLocale(locale: string): void {
  localeState.current = locale;
  document.documentElement.lang = locale;
}

/// 表示言語の設定で選べる値。`auto` は OS に合わせる。
export const UI_LANGUAGES = ["auto", "ja"] as const;
export type UiLanguage = (typeof UI_LANGUAGES)[number];

/// 未知の値(新しい版の設定を取り込んだときなど)は `auto` として扱う。
export function normalizeUiLanguage(value: string | null | undefined): UiLanguage {
  return UI_LANGUAGES.find((language) => language === value) ?? "auto";
}
