// キーバインド定義。将来のカスタマイズに備え action ↔ キー(chord) を分離して持つ。
import { t } from "./i18n";
import type { PluginTarget } from "./ipc";

export type BuiltinKeyAction =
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

/// プラグインの操作(Issue #559)。`plugin:<プラグインID>/<操作ID>`。ID は小文字・数字・ハイフンだけなので、`:` と `/` を含まない。
export type PluginKeyAction = `plugin:${string}/${string}`;
export type KeyAction = BuiltinKeyAction | PluginKeyAction;
export type PluginKind = PluginTarget["type"];

export function pluginAction(pluginId: string, actionId: string): PluginKeyAction {
  return `plugin:${pluginId}/${actionId}`;
}

export function parsePluginAction(action: string): { pluginId: string; actionId: string } | null {
  const m = /^plugin:([^/:]+)\/([^/:]+)$/.exec(action);
  return m ? { pluginId: m[1], actionId: m[2] } : null;
}

export function isPluginAction(action: string): action is PluginKeyAction {
  return parsePluginAction(action) !== null;
}

/// アクションの表示ラベルと既定キー。設定画面のキー操作一覧もこれを使う。
export const ACTIONS: { action: BuiltinKeyAction; label: () => string; default: string }[] = [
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

/// action ごとの実効 chord（上書きがあればそれ、無ければ既定）。組み込みの操作だけ(プラグインの操作に既定は無い)。
export function effectiveChord(action: BuiltinKeyAction, overrides: Record<string, string>): string {
  return overrides[action] ?? ACTIONS.find((a) => a.action === action)!.default;
}

/// 上書きを反映した実効キーマップ（chord → action）。
/// `livePlugins` は、今動かせるプラグインの操作名。ここに無い(無効・削除・問題ありの)操作は含めない。
/// 同じ chord に複数 action が当たる場合は後勝ち(組み込み → プラグインの順。UI 側で重複を防ぐ想定)。
export function buildKeymap(
  overrides: Record<string, string>,
  livePlugins: Iterable<string> = [],
): Map<string, KeyAction> {
  const m = new Map<string, KeyAction>();
  for (const a of ACTIONS) m.set(effectiveChord(a.action, overrides), a.action);
  for (const name of livePlugins) {
    const chord = overrides[name];
    // 予約済みのキーは、保存されていても(インポートなどで)動かさない。文字の編集を奪わないため。
    if (chord && isPluginAction(name) && !isReservedEditChord(chord)) m.set(chord, name);
  }
  return m;
}

const MODIFIERS = ["ctrl", "alt", "meta"];

/// ctrl / alt / meta のどれかが付いているか。shift だけは数えない(`shift+r` は大文字の入力と区別できない)。
export function hasModifier(chord: string): boolean {
  return chord
    .split("+")
    .slice(0, -1)
    .some((p) => MODIFIERS.includes(p));
}

/// 文字の編集(全選択・コピー・貼り付け・切り取り・元に戻す・やり直す)と、固定の投稿キー(Ctrl/⌘ + Enter)。
/// プラグインの操作には割り当てられない。
export function isReservedEditChord(chord: string): boolean {
  const parts = chord.split("+");
  const key = parts[parts.length - 1];
  const mods = parts.slice(0, -1);
  if (!mods.includes("ctrl") && !mods.includes("meta")) return false;
  return key === "Enter" || ["a", "c", "v", "x", "z", "y"].includes(key);
}

export type ChordProblem = "needs-modifier" | "edit-reserved";

/// プラグインの操作に、この chord を割り当てられない理由。割り当てられるなら null。
export function chordProblem(chord: string, on: PluginKind): ChordProblem | null {
  if (isReservedEditChord(chord)) return "edit-reserved";
  if (on === "compose" && !hasModifier(chord)) return "needs-modifier";
  return null;
}

/// 文字入力中か(入力要素にフォーカスがあるか)。
export function isTyping(el: Element | null): boolean {
  if (!el) return false;
  const h = el as HTMLElement;
  return (
    h.tagName === "INPUT" || h.tagName === "TEXTAREA" || h.tagName === "SELECT" || h.isContentEditable === true
  );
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
