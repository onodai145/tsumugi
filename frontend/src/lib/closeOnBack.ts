import { pushModalHistory } from "./modalHistory";
import { app } from "./store.svelte";

/// ポップアップの `{#if}` の中の要素に付ける(Issue #825)。要素がある間、モバイルの戻る操作で
/// `close` を呼ぶ。UI の種類は要素ができたときにだけ見る。
export function closeOnBack(_node: HTMLElement, close: () => void) {
  if (!app.useMobileUi()) return {};
  return { destroy: pushModalHistory(close) };
}
