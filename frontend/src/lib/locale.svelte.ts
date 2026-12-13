/// 現在の表示言語。`t()` は呼ぶたびにこれを読むので、書き換えると再描画される。
export const localeState = $state<{ current: string }>({ current: "ja" });

let listeners: (() => void)[] = [];

/// 再描画の仕組みの外で作った DOM(flatpickr など)が、言語の切り替えを受け取る。戻り値で解除する。
export function onLocaleChange(listener: () => void): () => void {
  listeners = [...listeners, listener];
  return () => void (listeners = listeners.filter((l) => l !== listener));
}

export function setCurrentLocale(locale: string): void {
  localeState.current = locale;
  document.documentElement.lang = locale;
  for (const listener of listeners) listener();
}

/// 表示言語の設定で選べる値。`auto` は OS に合わせる。
export const UI_LANGUAGES = ["auto", "ja"] as const;
export type UiLanguage = (typeof UI_LANGUAGES)[number];

/// 未知の値(新しい版の設定を取り込んだときなど)は `auto` として扱う。
export function normalizeUiLanguage(value: string | null | undefined): UiLanguage {
  return UI_LANGUAGES.find((language) => language === value) ?? "auto";
}
