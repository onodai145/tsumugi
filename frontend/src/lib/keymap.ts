// キーバインド定義。将来のカスタマイズに備え action ↔ キー(chord) を分離して持つ。
import { t } from "./i18n";

export type KeyAction =
  | "note.next"
  | "note.prev"
  | "note.reply"
  | "note.renote"
  | "note.quote"
  | "note.react"
  | "note.open"
  | "column.prev"
  | "column.next"
  | "compose.new";

/// アクションの表示ラベルと既定キー。設定画面のキー操作一覧もこれを使う。
export const ACTIONS: { action: KeyAction; label: () => string; default: string }[] = [
  { action: "note.next", label: () => t("keymap_note_next"), default: "j" },
  { action: "note.prev", label: () => t("keymap_note_prev"), default: "k" },
  { action: "note.reply", label: () => t("keymap_note_reply"), default: "r" },
  { action: "note.renote", label: () => t("keymap_note_renote"), default: "t" },
  { action: "note.quote", label: () => t("keymap_note_quote"), default: "q" },
  { action: "note.react", label: () => t("keymap_note_react"), default: "e" },
  { action: "note.open", label: () => t("keymap_note_open"), default: "o" },
  { action: "column.prev", label: () => t("keymap_column_prev"), default: "h" },
  { action: "column.next", label: () => t("keymap_column_next"), default: "l" },
  { action: "compose.new", label: () => t("keymap_compose_new"), default: "n" },
];

/// KeyboardEvent を正規化した chord 文字列へ（例 "j" / "shift+r" / "ctrl+enter"）。
export function eventToChord(e: KeyboardEvent): string {
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("ctrl");
  if (e.metaKey) parts.push("meta");
  if (e.altKey) parts.push("alt");
  if (e.shiftKey) parts.push("shift");
  let key = e.key;
  if (key === " ") key = "space";
  if (key.length === 1) key = key.toLowerCase();
  parts.push(key);
  return parts.join("+");
}

/// 既定キーマップ（chord → action）。
export function defaultKeymap(): Map<string, KeyAction> {
  const m = new Map<string, KeyAction>();
  for (const a of ACTIONS) m.set(a.default, a.action);
  return m;
}

/// action ごとの実効 chord（上書きがあればそれ、無ければ既定）。
export function effectiveChord(action: KeyAction, overrides: Record<string, string>): string {
  return overrides[action] ?? ACTIONS.find((a) => a.action === action)!.default;
}

/// 上書きを反映した実効キーマップ（chord → action）。
/// 同じ chord に複数 action が当たる場合は ACTIONS の後勝ち（UI 側で重複を防ぐ想定）。
export function buildKeymap(overrides: Record<string, string>): Map<string, KeyAction> {
  const m = new Map<string, KeyAction>();
  for (const a of ACTIONS) m.set(effectiveChord(a.action, overrides), a.action);
  return m;
}

/// chord を表示用に整形（例 "shift+r" → "Shift + R"）。
export function prettyChord(chord: string): string {
  return chord
    .split("+")
    .map((p) => {
      if (p === "ctrl") return "Ctrl";
      if (p === "meta") return "⌘";
      if (p === "alt") return "Alt";
      if (p === "shift") return "Shift";
      if (p === "space") return "Space";
      return p.length === 1 ? p.toUpperCase() : p;
    })
    .join(" + ");
}

/// 単体の修飾キー（Shift 等）だけ押された状態か。キャプチャ中は確定させない。
export function isModifierOnly(e: KeyboardEvent): boolean {
  return ["Shift", "Control", "Alt", "Meta"].includes(e.key);
}
