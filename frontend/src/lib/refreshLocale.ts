import { commands, unwrap } from "./ipc";
import { setCurrentLocale } from "./locale.svelte";

/// 起動を止めないための上限。超えたら今の言語のまま進む。
export const LOCALE_TIMEOUT_MS = 2000;

export async function refreshLocale(): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const timeout = new Promise<null>((resolve) => (timer = setTimeout(() => resolve(null), LOCALE_TIMEOUT_MS)));
    const locale = await Promise.race([unwrap(commands.getUiLocale()), timeout]);
    if (typeof locale === "string") setCurrentLocale(locale);
  } catch (e) {
    console.warn("failed to get the UI locale", e);
  } finally {
    clearTimeout(timer);
  }
}
