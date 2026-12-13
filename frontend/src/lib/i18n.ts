import { createInstance } from "i18next";
import ja from "../../messages/ja.json";
import { localeState } from "./locale.svelte";

export type MessageKey = keyof typeof ja;
export type MessageValues = Record<string, string | number>;

export const i18n = createInstance();
void i18n.init({
  lng: "ja",
  fallbackLng: "ja",
  initAsync: false,
  // キーは平らな snake_case だけ。`.` や `:` が紛れても、入れ子の参照にしない。
  keySeparator: false,
  nsSeparator: false,
  resources: { ja: { translation: ja } },
  // 表示するときに Svelte がエスケープするので、ここでは変換しない(結果を HTML として差し込まないこと)。
  interpolation: { escapeValue: false },
});

export function t(key: MessageKey, values?: MessageValues): string {
  return i18n.t(key, { ...values, lng: localeState.current }) as string;
}
