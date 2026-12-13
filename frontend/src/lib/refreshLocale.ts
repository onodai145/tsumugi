import { commands, unwrap } from "./ipc";
import { setCurrentLocale } from "./locale.svelte";

/// 起動を止めないための上限。超えたら今の言語のまま進み、後から返れば反映する。
export const LOCALE_TIMEOUT_MS = 2000;

/// 呼び出しの通し番号。古い呼び出しが後から返っても、新しい結果を上書きしない。
let latest = 0;

export async function refreshLocale(): Promise<void> {
  const call = ++latest;
  // 呼び出し時の同期の例外もここで受ける。起動(main.ts)はこの後に描画するので、投げてはいけない。
  const applied = (async () => {
    try {
      const locale = await unwrap(commands.getUiLocale());
      if (call === latest && typeof locale === "string") setCurrentLocale(locale);
    } catch (e) {
      console.warn("failed to get the UI locale", e);
    }
  })();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<void>((resolve) => (timer = setTimeout(resolve, LOCALE_TIMEOUT_MS)));
  await Promise.race([applied, timeout]);
  clearTimeout(timer);
}
