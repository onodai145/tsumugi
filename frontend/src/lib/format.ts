// 日付と数値は、OS や WebView の設定ではなく UI の言語で整形する(Issue #782)。
import { localeState } from "./locale.svelte";

export const formatDate = (d: Date): string => d.toLocaleDateString(localeState.current);
export const formatDateTime = (d: Date): string => d.toLocaleString(localeState.current);
export const formatNumber = (n: number): string => n.toLocaleString(localeState.current);
