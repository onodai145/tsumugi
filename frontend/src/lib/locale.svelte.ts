/// 現在の表示言語。`t()` は呼ぶたびにこれを読むので、書き換えると再描画される。
export const localeState = $state<{ current: string }>({ current: "ja" });

export function setCurrentLocale(locale: string): void {
  localeState.current = locale;
  document.documentElement.lang = locale;
}
