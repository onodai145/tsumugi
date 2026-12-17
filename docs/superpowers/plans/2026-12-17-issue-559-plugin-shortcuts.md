# プラグインの操作へのショートカット割り当て Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** プラグインの操作(ノート、ユーザー、投稿欄)を、設定画面で割り当てたキーで実行できるようにする。

**Architecture:** 割り当ては既存の `UiPrefs.keymap`(Rust から見て不透明な `HashMap<String, String>`)に `plugin:<プラグインID>/<操作ID>` という名前で入れる。**Rust は変更しない。** キーの判定は純粋関数(`lib/keymap.ts`、`lib/plugins.svelte.ts`)に置き、ノートとユーザーは `store.runKeyAction`、投稿欄は `ComposeBar`、プロフィールは `ProfileModal` が、それぞれ自分の状態を持つ画面で受ける。

**Tech Stack:** Svelte 5(runes)、TypeScript、Vitest + @testing-library/svelte

**Spec:** `docs/superpowers/specs/2026-12-17-issue-559-plugin-shortcuts-design.md`

## Global Constraints

- 作業場所は worktree `/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts`(ブランチ `feat/issue-559-plugin-shortcuts`)。以降のコマンドは、この絶対パスを `WT` として使う。コミットは `git -C "$WT"` で 1 コマンドずつ
- コミットメッセージは件名 1 行のみ + トレーラー `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`(`-m` を 2 つ)。件名は `type(scope): 内容 (#559)` 形式
- 画面の文言は `frontend/messages/ja.json` に置き、`t("…")` で使う。日本語の直書きをしない(`noHardcodedJapanese.test.ts`)。キーは複数形の接尾辞(`_one`、`_other`)で終えない
- Rust は変更しない。`UiPrefs.keymap` の型も変えない
- 修飾キーは `ctrl` / `alt` / `meta` の 3 つ。`shift` は数えない
- モーダルが開いている間はキーバインド無効(Issue #570)。例外は、プロフィールを開いている間のユーザーの操作だけ
- 組み込みの操作は、これまでどおり文字入力中は動かさない
- 完了の判定は、テストコマンドの**終了コード**で行う(件数の行だけを見て成功としない)
- 手動で `cargo tauri dev` などを起動した場合は、終わる前に自分で止める(自分が起動した PID だけ)

## Review Focus

- 文字入力中に、修飾キーなしのプラグインのキーを押しても、入力が奪われない(`App`、`ProfileModal` の両方)
- 同じキーが、`ComposeBar` と `onGlobalKey` の両方で動かない(二重実行しない)
- 無効、削除、問題ありのプラグインのキーが、`preventDefault` でキーを飲み込まない
- 文字編集のキー(`ctrl+c` など)と、固定の `Ctrl/⌘+Enter`(投稿)を、プラグインに割り当てられない
- 選択中のノートが無い、通知タブにフォーカスがあるときに、例外ではなく通知になる
- インポートなどで、同じキーが 2 つの操作に入っていても、画面が壊れない(後勝ち)

## 事前の修正(spec との差)

spec は割り当て不可のキーを `ctrl/meta + a/c/v/x/z/y` の 6 つとしたが、`ComposeBar` の固定の投稿キー `Ctrl/⌘ + Enter`(`settings_keys_fixed_post`)も、プラグインに割り当てると**投稿と衝突する**。これも割り当て不可に含める(Task 1 で実装し、Task 8 で spec に書き足す)。また、`eventToChord` は `Escape` を `"Escape"`(大文字始まり)で返すため、`KeysSection` の既存の `chord === "escape"` は届かない(キャプチャ側が先に `Escape` を取り消しとして処理するので害はない)。この計画では触らない。

## File Structure

| ファイル | 責務 |
|---|---|
| `frontend/src/lib/keymap.ts` | 操作名の組み立てと分解、修飾キーと割り当て不可の判定、`isTyping`、`buildKeymap` にプラグインの操作を含める |
| `frontend/src/lib/plugins.svelte.ts` | `livePluginItems`、`livePluginActions`、`pluginKeyItem`、`findPluginAction` |
| `frontend/src/lib/store.svelte.ts` | `runKeyAction` がプラグインの操作を実行する(ノート、ユーザー、通知) |
| `frontend/src/App.svelte` | キーマップにプラグインの操作を含める。修飾キー付きは入力中でも通す |
| `frontend/src/ui/ComposeBar.svelte` | 投稿欄の操作のキーを受ける |
| `frontend/src/ui/ProfileModal.svelte` | ユーザーの操作のキーを受ける |
| `frontend/src/ui/settings/KeysSection.svelte` | プラグインの操作の行と、検証 |
| `frontend/messages/ja.json` | 文言 |
| `CLAUDE.md`、`docs/guide/user-guide.md`、spec | 説明の追記 |

---

### Task 0: 準備

- [ ] **Step 1: 依存パッケージを入れる**

この worktree には `frontend/node_modules` が無い。

Run: `cd /home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts/frontend && pnpm install --frozen-lockfile; echo "exit=$?"`
Expected: `exit=0`。`pnpm-lock.yaml` が変わったら(`git -C "$WT" status --short`)、コミットせず元に戻して報告する。

- [ ] **Step 2: 土台のテストが通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/keymap.test.ts src/lib/plugins.test.ts; echo "exit=$?"`
Expected: `exit=0`

---

### Task 1: キーの判定(keymap.ts)

**Files:**
- Modify: `frontend/src/lib/keymap.ts`
- Test: `frontend/src/lib/keymap.test.ts`

**Interfaces:**
- Consumes: なし
- Produces(後続のタスクが使う):
  - 型 `BuiltinKeyAction`(今の `KeyAction` の中身)、`PluginKeyAction = \`plugin:${string}/${string}\``、`KeyAction = BuiltinKeyAction | PluginKeyAction`、`PluginKind = PluginTarget["type"]`
  - `pluginAction(pluginId: string, actionId: string): PluginKeyAction`
  - `parsePluginAction(action: string): { pluginId: string; actionId: string } | null`
  - `isPluginAction(action: string): action is PluginKeyAction`
  - `hasModifier(chord: string): boolean`
  - `isReservedEditChord(chord: string): boolean`
  - `chordProblem(chord: string, on: PluginKind): "needs-modifier" | "edit-reserved" | null`
  - `isTyping(el: Element | null): boolean`
  - `effectiveChord(action: BuiltinKeyAction, overrides)`(引数の型を `BuiltinKeyAction` に狭める)
  - `buildKeymap(overrides, livePlugins: ReadonlySet<string> = new Set())`

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/lib/keymap.test.ts` の import を次に置き換える。

```ts
import { describe, expect, it } from "vitest";
import {
  ACTIONS,
  buildKeymap,
  chordProblem,
  defaultKeymap,
  effectiveChord,
  eventToChord,
  hasModifier,
  isModifierOnly,
  isPluginAction,
  isReservedEditChord,
  isTyping,
  parsePluginAction,
  pluginAction,
  prettyChord,
} from "./keymap";
```

ファイルの末尾に足す。

```ts
describe("プラグインの操作名", () => {
  it("組み立てと分解が往復する", () => {
    const a = pluginAction("read-later", "save");
    expect(a).toBe("plugin:read-later/save");
    expect(parsePluginAction(a)).toEqual({ pluginId: "read-later", actionId: "save" });
    expect(isPluginAction(a)).toBe(true);
  });

  it("プラグインの操作名でないものは null / false", () => {
    expect(parsePluginAction("note.next")).toBeNull();
    expect(parsePluginAction("plugin:a")).toBeNull();
    expect(parsePluginAction("plugin:a/b/c")).toBeNull();
    expect(parsePluginAction("plugin:/b")).toBeNull();
    expect(isPluginAction("note.next")).toBe(false);
  });
});

describe("hasModifier", () => {
  it("ctrl・alt・meta だけを修飾キーとして数える", () => {
    expect(hasModifier("ctrl+k")).toBe(true);
    expect(hasModifier("alt+k")).toBe(true);
    expect(hasModifier("meta+k")).toBe(true);
    expect(hasModifier("ctrl+shift+k")).toBe(true);
    expect(hasModifier("ctrl++")).toBe(true);
  });

  it("shift だけ、または修飾なしは false", () => {
    expect(hasModifier("shift+k")).toBe(false);
    expect(hasModifier("k")).toBe(false);
    expect(hasModifier("+")).toBe(false);
  });
});

describe("isReservedEditChord", () => {
  it("文字編集と投稿のキーは予約済み(shift が付いても同じ)", () => {
    for (const c of ["ctrl+a", "ctrl+c", "ctrl+v", "ctrl+x", "ctrl+z", "ctrl+y", "meta+c", "meta+v", "ctrl+shift+z"]) {
      expect(isReservedEditChord(c), c).toBe(true);
    }
    expect(isReservedEditChord("ctrl+Enter")).toBe(true);
    expect(isReservedEditChord("meta+Enter")).toBe(true);
    expect(isReservedEditChord("ctrl+shift+Enter")).toBe(true);
  });

  it("それ以外は予約されない", () => {
    expect(isReservedEditChord("ctrl+k")).toBe(false);
    expect(isReservedEditChord("alt+c")).toBe(false);
    expect(isReservedEditChord("c")).toBe(false);
    expect(isReservedEditChord("Enter")).toBe(false);
  });
});

describe("chordProblem", () => {
  it("投稿欄の操作は修飾キーなしを拒否する", () => {
    expect(chordProblem("g", "compose")).toBe("needs-modifier");
    expect(chordProblem("shift+g", "compose")).toBe("needs-modifier");
    expect(chordProblem("ctrl+g", "compose")).toBeNull();
  });

  it("ノートとユーザーの操作は、修飾キーなしでもよい", () => {
    expect(chordProblem("g", "note")).toBeNull();
    expect(chordProblem("g", "user")).toBeNull();
  });

  it("予約済みのキーは、どの種類でも拒否する", () => {
    expect(chordProblem("ctrl+c", "note")).toBe("edit-reserved");
    expect(chordProblem("ctrl+c", "compose")).toBe("edit-reserved");
    expect(chordProblem("ctrl+Enter", "user")).toBe("edit-reserved");
  });
});

describe("isTyping", () => {
  it("入力要素は true、それ以外と null は false", () => {
    expect(isTyping(document.createElement("input"))).toBe(true);
    expect(isTyping(document.createElement("textarea"))).toBe(true);
    expect(isTyping(document.createElement("select"))).toBe(true);
    expect(isTyping(document.createElement("div"))).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});

describe("buildKeymap のプラグインの操作", () => {
  const overrides = { "plugin:p/a": "ctrl+k", "plugin:q/b": "ctrl+l" };

  it("生きているプラグインの操作だけを含める", () => {
    const m = buildKeymap(overrides, new Set(["plugin:p/a"]));
    expect(m.get("ctrl+k")).toBe("plugin:p/a");
    expect(m.has("ctrl+l")).toBe(false);
  });

  it("生きている集合を渡さなければ、プラグインの操作は含まれない", () => {
    expect(buildKeymap(overrides).has("ctrl+k")).toBe(false);
  });

  it("組み込みの操作はそのまま残る", () => {
    expect(buildKeymap(overrides, new Set(["plugin:p/a"])).get("j")).toBe("note.next");
  });

  it("同じキーが衝突したら、プラグインの操作が後勝ち", () => {
    const m = buildKeymap({ "plugin:p/a": "j" }, new Set(["plugin:p/a"]));
    expect(m.get("j")).toBe("plugin:p/a");
  });
});
```

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/keymap.test.ts`
Expected: FAIL(`pluginAction` などが export されていない、という趣旨のエラー。終了コードが 0 以外)

- [ ] **Step 3: 実装する**

`frontend/src/lib/keymap.ts` の先頭の `import` と型定義を次に置き換える(`ACTIONS` の型だけ `BuiltinKeyAction` に変える)。

```ts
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
```

`ACTIONS` の中身(各行)は変えない。`effectiveChord` と `buildKeymap` を次に置き換える。

```ts
/// action ごとの実効 chord（上書きがあればそれ、無ければ既定）。組み込みの操作だけ(プラグインの操作に既定は無い)。
export function effectiveChord(action: BuiltinKeyAction, overrides: Record<string, string>): string {
  return overrides[action] ?? ACTIONS.find((a) => a.action === action)!.default;
}

/// 上書きを反映した実効キーマップ（chord → action）。
/// `livePlugins` は、今動かせるプラグインの操作名。ここに無い(無効・削除・問題ありの)操作は含めない。
/// 同じ chord に複数 action が当たる場合は後勝ち(組み込み → プラグインの順。UI 側で重複を防ぐ想定)。
export function buildKeymap(
  overrides: Record<string, string>,
  livePlugins: ReadonlySet<string> = new Set(),
): Map<string, KeyAction> {
  const m = new Map<string, KeyAction>();
  for (const a of ACTIONS) m.set(effectiveChord(a.action, overrides), a.action);
  for (const name of livePlugins) {
    const chord = overrides[name];
    if (chord && isPluginAction(name)) m.set(chord, name);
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
  return h.tagName === "INPUT" || h.tagName === "TEXTAREA" || h.tagName === "SELECT" || h.isContentEditable;
}
```

- [ ] **Step 4: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/keymap.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 5: 型を確かめる(`KeyAction` を狭めた影響)**

Run: `cd "$WT/frontend" && pnpm check 2>&1 | tail -15; echo "exit=$?"`
Expected: `KeysSection.svelte` で `effectiveChord` の引数の型エラーが出る場合がある。それは Task 7 で直すので、**このタスクでは `KeysSection.svelte` 以外にエラーが無いこと**を確かめる。`KeysSection.svelte` のエラーが出たら、ここでは直さず、次のコミットに含めずに進める(Task 7 で解消する)。

- [ ] **Step 6: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/lib/keymap.ts frontend/src/lib/keymap.test.ts
git -C "$WT" commit -m "feat(plugin): ショートカットのキーの判定を足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: プラグインの操作の引き当て(plugins.svelte.ts)

**Files:**
- Modify: `frontend/src/lib/plugins.svelte.ts`
- Test: `frontend/src/lib/plugins.test.ts`

**Interfaces:**
- Consumes: Task 1 の `pluginAction`、`PluginKeyAction`、`PluginKind`
- Produces:
  - `type LivePluginItem = PluginMenuItem & { on: PluginKind }`
  - `livePluginItems(): LivePluginItem[]`(ノート、ユーザー、投稿欄の順)
  - `livePluginActions(): Set<PluginKeyAction>`
  - `pluginKeyItem(chord: string, overrides: Record<string, string>, on: PluginKind): PluginMenuItem | null`
  - `findPluginAction(pluginId: string, actionId: string): LivePluginItem | null`

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/lib/plugins.test.ts` の動的 import を次に置き換える。

```ts
const { plugins, actionsFor, runPlugin, livePluginItems, livePluginActions, pluginKeyItem, findPluginAction } =
  await import("./plugins.svelte");
```

ファイルの末尾に足す(`info` はファイル先頭の既存の関数)。

```ts
describe("キーからの引き当て", () => {
  const two = () => [
    info({
      actions: [
        { id: "a", on: "note", label: "A" },
        { id: "u", on: "user", label: "U" },
        { id: "c", on: "compose", label: "C" },
      ],
    }),
    info({ id: "off", enabled: false, actions: [{ id: "x", on: "note", label: "X" }] }),
    info({ id: "bad", problem: "壊れている", actions: [{ id: "y", on: "note", label: "Y" }] }),
  ];

  it("livePluginItems: 有効で問題の無いプラグインの操作を、対象の種類つきで返す", () => {
    plugins.list = two();
    expect(livePluginItems().map((i) => `${i.pluginId}/${i.actionId}:${i.on}`)).toEqual([
      "p/a:note",
      "p/u:user",
      "p/c:compose",
    ]);
  });

  it("livePluginActions: 操作名の集合。全体スイッチがオフなら空", () => {
    plugins.list = two();
    expect([...livePluginActions()].sort()).toEqual(["plugin:p/a", "plugin:p/c", "plugin:p/u"]);
    plugins.enabled = false;
    expect(livePluginActions().size).toBe(0);
  });

  it("pluginKeyItem: 割り当てたキーと種類が合う操作を返す", () => {
    plugins.list = two();
    const overrides = { "plugin:p/a": "g", "plugin:p/c": "ctrl+k" };
    expect(pluginKeyItem("g", overrides, "note")?.actionId).toBe("a");
    expect(pluginKeyItem("ctrl+k", overrides, "compose")?.actionId).toBe("c");
  });

  it("pluginKeyItem: 種類が違う、未割り当て、無効なプラグインは null", () => {
    plugins.list = two();
    const overrides = { "plugin:p/a": "g", "plugin:off/x": "h" };
    expect(pluginKeyItem("g", overrides, "user")).toBeNull();
    expect(pluginKeyItem("z", overrides, "note")).toBeNull();
    expect(pluginKeyItem("h", overrides, "note")).toBeNull();
  });

  it("findPluginAction: ID から見つける。無効なものは null", () => {
    plugins.list = two();
    expect(findPluginAction("p", "u")?.on).toBe("user");
    expect(findPluginAction("off", "x")).toBeNull();
    expect(findPluginAction("p", "nope")).toBeNull();
  });
});
```

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/plugins.test.ts; echo "exit=$?"`
Expected: `exit=1`(`livePluginItems is not a function` の趣旨)

- [ ] **Step 3: 実装する**

`frontend/src/lib/plugins.svelte.ts` の import に足す。

```ts
import { pluginAction, type PluginKeyAction, type PluginKind } from "./keymap";
```

`actionsFor` の直後に足す。

```ts
export type LivePluginItem = PluginMenuItem & { on: PluginKind };

const KINDS: PluginKind[] = ["note", "user", "compose"];

/// 今動かせるプラグインの操作(全体スイッチがオン、プラグインが有効で問題なし)。キーの割り当ての行とキーマップの元。
export function livePluginItems(): LivePluginItem[] {
  return KINDS.flatMap((on) => actionsFor(on).map((i) => ({ ...i, on })));
}

export function livePluginActions(): Set<PluginKeyAction> {
  return new Set(livePluginItems().map((i) => pluginAction(i.pluginId, i.actionId)));
}

/// このキーが割り当てられている、`on` 種類の操作。
export function pluginKeyItem(
  chord: string,
  overrides: Record<string, string>,
  on: PluginKind,
): PluginMenuItem | null {
  return actionsFor(on).find((i) => overrides[pluginAction(i.pluginId, i.actionId)] === chord) ?? null;
}

export function findPluginAction(pluginId: string, actionId: string): LivePluginItem | null {
  return livePluginItems().find((i) => i.pluginId === pluginId && i.actionId === actionId) ?? null;
}
```

- [ ] **Step 4: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/plugins.test.ts src/lib/keymap.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 5: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/lib/plugins.svelte.ts frontend/src/lib/plugins.test.ts
git -C "$WT" commit -m "feat(plugin): キーからプラグインの操作を引く (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: ノートとユーザーの操作の実行(store)

**Files:**
- Modify: `frontend/src/lib/store.svelte.ts`、`frontend/messages/ja.json`
- Test: `frontend/src/lib/store.svelte.test.ts`

**Interfaces:**
- Consumes: Task 1 の `isPluginAction`、`parsePluginAction`、`PluginKeyAction`。Task 2 の `findPluginAction`
- Produces: `app.runKeyAction(action: KeyAction)` が `plugin:…` を受け付ける。文言 `plugin_key_no_note`、`plugin_key_no_compose`

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/lib/store.svelte.test.ts` の末尾に足す(`makeNote`、`makeUser`、`makeNoteTab`、`makeGroup`、`ACCOUNT_ID`、`invokeMock` は既存)。

```ts
describe("プラグインの操作のキー(Issue #559)", () => {
  let plugins: typeof import("./plugins.svelte").plugins;

  beforeEach(async () => {
    ({ plugins } = await import("./plugins.svelte"));
    plugins.enabled = true;
    plugins.running = [];
    plugins.notice = null;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [
          { id: "n", on: "note", label: "N" },
          { id: "u", on: "user", label: "U" },
          { id: "c", on: "compose", label: "C" },
        ],
      },
    ];
    app.groups = [];
    app.focusedGroupId = "";
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "run_plugin_action" ? Promise.resolve({ message: null, compose: null }) : Promise.resolve(null),
    );
  });

  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
    plugins.notice = null;
  });

  function focus(notes: Note[], selectedNoteId: string | null) {
    app.groups = [makeGroup([makeNoteTab(notes, { selectedNoteId })])];
    app.focusedGroupId = "group1";
  }

  it("ノートの操作は、選択中のノートの ID で実行される", async () => {
    focus([makeNote({ id: "n1" }), makeNote({ id: "n2" })], "n2");
    app.runKeyAction("plugin:p/n");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("run_plugin_action", {
        accountId: ACCOUNT_ID,
        pluginId: "p",
        actionId: "n",
        target: { type: "note", noteId: "n2" },
      }),
    );
  });

  it("純粋なリノートでは、中身のノートの ID で実行される", async () => {
    const inner = makeNote({ id: "inner", user: makeUser({ id: "orig" }) });
    focus([makeNote({ id: "wrap", text: null, renote: inner })], "wrap");
    app.runKeyAction("plugin:p/n");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ target: { type: "note", noteId: "inner" } }),
      ),
    );
  });

  it("ユーザーの操作は、選択中のノートの投稿者の ID で実行される", async () => {
    focus([makeNote({ id: "n1", user: makeUser({ id: "author" }) })], "n1");
    app.runKeyAction("plugin:p/u");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ actionId: "u", target: { type: "user", userId: "author" } }),
      ),
    );
  });

  it("純粋なリノートでは、中身のノートの投稿者の ID で実行される", async () => {
    const inner = makeNote({ id: "inner", user: makeUser({ id: "orig" }) });
    focus([makeNote({ id: "wrap", text: null, renote: inner, user: makeUser({ id: "booster" }) })], "wrap");
    app.runKeyAction("plugin:p/u");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ target: { type: "user", userId: "orig" } }),
      ),
    );
  });

  it("選択できるノートが無ければ、実行せずに通知する", () => {
    focus([], null);
    app.runKeyAction("plugin:p/n");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice?.error).toBe(true);
    expect(plugins.notice?.text).toBe(t("plugin_key_no_note"));
  });

  it("投稿欄の操作は、ここでは実行せず、フォーカスが投稿欄の外だと通知する", () => {
    focus([makeNote({ id: "n1" })], "n1");
    app.runKeyAction("plugin:p/c");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice?.text).toBe(t("plugin_key_no_compose"));
  });

  it("無効なプラグインの操作は、何もしない(通知もしない)", () => {
    plugins.list = [{ ...plugins.list[0], enabled: false }];
    focus([makeNote({ id: "n1" })], "n1");
    app.runKeyAction("plugin:p/n");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice).toBeNull();
  });
});
```

`store.svelte.test.ts` の既存の import に `t` と `afterEach` / `Note` の型が無ければ足す(ファイル先頭の import を見て、無いものだけ足す)。`t` は `import { t } from "./i18n";`。

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/store.svelte.test.ts -t "プラグインの操作のキー"; echo "exit=$?"`
Expected: `exit=1`(`run_plugin_action` が呼ばれない、または `plugin_key_no_note` のキーが無い)

- [ ] **Step 3: 文言を足す**

`frontend/messages/ja.json` の `"settings_keys_conflict"` の行の直後に足す。

```json
  "plugin_key_no_note": "操作の対象にできるノートがありません",
  "plugin_key_no_compose": "投稿欄にフォーカスがないため、この操作は実行できません",
```

- [ ] **Step 4: 実装する**

`frontend/src/lib/store.svelte.ts`:

1. `import type { KeyAction } from "./keymap";`(58 行目付近)を次に置き換える。

```ts
import { isPluginAction, parsePluginAction, type KeyAction, type PluginKeyAction } from "./keymap";
import { findPluginAction, notify, runPlugin } from "./plugins.svelte";
```

(`./plugins.svelte` を既に import していれば、その import に `findPluginAction`、`notify`、`runPlugin` を足す。)

2. `runKeyAction` の先頭(`switch (action) {` の前)に足す。

```ts
    if (isPluginAction(action)) {
      this.#runPluginKey(action);
      return;
    }
```

3. `runKeyAction` の直前に、メソッドを足す。

```ts
  /// プラグインの操作のキー(Issue #559)。ノートとユーザーは選択中のノートが対象。
  /// 投稿欄の操作は `ComposeBar` が受けるので、ここに届いたら投稿欄にフォーカスが無い。
  #runPluginKey(action: PluginKeyAction) {
    const p = parsePluginAction(action);
    const item = p && findPluginAction(p.pluginId, p.actionId);
    if (!item) return; // 無効・削除・問題ありは、何もしない
    if (item.on === "compose") {
      notify(t("plugin_key_no_compose"), true);
      return;
    }
    const sel = this.#selectedNote();
    if (!sel) {
      notify(t("plugin_key_no_note"), true);
      return;
    }
    const target = !sel.note.text && sel.note.renote ? sel.note.renote : sel.note; // 純粋Renoteは中身
    void runPlugin(
      sel.tab.accountId,
      item,
      item.on === "note" ? { type: "note", noteId: target.id } : { type: "user", userId: target.user.id },
    );
  }
```

- [ ] **Step 5: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/lib/store.svelte.test.ts src/lib/plugins.test.ts src/lib/keymap.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 6: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/lib/store.svelte.ts frontend/src/lib/store.svelte.test.ts frontend/messages/ja.json
git -C "$WT" commit -m "feat(plugin): ノートとユーザーの操作をキーで実行する (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: グローバルのキー処理(App.svelte)

**Files:**
- Modify: `frontend/src/App.svelte`
- Test: `frontend/src/App.test.ts`

**Interfaces:**
- Consumes: Task 1 の `hasModifier`、`isPluginAction`、`isTyping`、`buildKeymap(…, live)`。Task 2 の `livePluginActions`
- Produces: プラグインの操作の修飾キー付きのキーが、文字入力中でも `app.runKeyAction` に届く

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/App.test.ts` の `describe("App グローバルショートカットとモーダル(Issue #570)", …)` の**直後**に足す。ファイル先頭の import に `plugins` が無ければ、`const { plugins } = await import("./lib/plugins.svelte");` を既存の動的 import の並びに足す(`app` を import している箇所を見て合わせる)。

```ts
describe("App のプラグインの操作のキー(Issue #559)", () => {
  function press(target: EventTarget, key: string, init: KeyboardEventInit = {}) {
    const ev = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
    target.dispatchEvent(ev);
    return ev;
  }

  beforeEach(() => {
    plugins.enabled = true;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "note", label: "A" }],
      },
    ];
    app.ui = { ...app.ui, keymap: { "plugin:p/a": "ctrl+k", "plugin:p/b": "g" } };
  });

  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
    app.ui = { ...app.ui, keymap: {} };
    document.querySelectorAll("input.test-input").forEach((e) => e.remove());
  });

  function focusedInput(): HTMLInputElement {
    const input = document.createElement("input");
    input.className = "test-input";
    document.body.appendChild(input);
    input.focus();
    return input;
  }

  it("入力中でない: 割り当てたキーで実行される", () => {
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    press(document.body, "k", { ctrlKey: true });
    expect(run).toHaveBeenCalledWith("plugin:p/a");
  });

  it("入力中: 修飾キー付きなら実行される", () => {
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    press(focusedInput(), "k", { ctrlKey: true });
    expect(run).toHaveBeenCalledWith("plugin:p/a");
  });

  it("入力中: 修飾キーなしなら、入力を奪わず実行もしない", () => {
    plugins.list = [
      { ...plugins.list[0], actions: [{ id: "b", on: "note", label: "B" }] },
    ];
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    const ev = press(focusedInput(), "g");
    expect(run).not.toHaveBeenCalled();
    expect(ev.defaultPrevented).toBe(false);
  });

  it("入力中: 組み込みの操作は、修飾キー付きでも実行しない", () => {
    app.ui = { ...app.ui, keymap: { "note.next": "ctrl+j" } };
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    press(focusedInput(), "j", { ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
  });

  it("無効なプラグインのキーは、実行せず、キーも飲み込まない", () => {
    plugins.list = [{ ...plugins.list[0], enabled: false }];
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    const ev = press(document.body, "k", { ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
    expect(ev.defaultPrevented).toBe(false);
  });

  it("すでに処理された(defaultPrevented の)キーは実行しない", () => {
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    const input = focusedInput();
    input.addEventListener("keydown", (e) => e.preventDefault());
    press(input, "k", { ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
  });

  it("aria-modal のダイアログが表示されている間は、修飾キー付きでも実行しない", () => {
    const run = vi.spyOn(app, "runKeyAction").mockImplementation(() => {});
    render(App);
    const dialog = document.createElement("div");
    dialog.setAttribute("aria-modal", "true");
    document.body.appendChild(dialog);
    try {
      press(document.body, "k", { ctrlKey: true });
      expect(run).not.toHaveBeenCalled();
    } finally {
      dialog.remove();
    }
  });
});
```

ファイル先頭の vitest の import に `beforeEach` / `afterEach` が無ければ足す。

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/App.test.ts -t "プラグインの操作のキー"; echo "exit=$?"`
Expected: `exit=1`(「入力中でない」と「入力中」の 2 つが、`run` が呼ばれず失敗する)

- [ ] **Step 3: 実装する**

`frontend/src/App.svelte`:

1. import を置き換える。

```ts
  import { buildKeymap, eventToChord, hasModifier, isPluginAction, isTyping } from "./lib/keymap";
```
```ts
  import { livePluginActions, loadPlugins } from "./lib/plugins.svelte";
```
(`loadPlugins` の既存の import 行を、この 1 行に置き換える。)

2. `keymap` の定義を置き換える。

```ts
  // ユーザのキー上書きを反映した実効キーマップ（設定変更で即反映）。プラグインの操作は、今動かせるものだけ含める。
  const keymap = $derived(buildKeymap(app.ui.keymap ?? {}, livePluginActions()));
```

3. `onGlobalKey` の先頭から、`const action = keymap.get(…)` の直前までを置き換える。**`Escape` のブロックと、モーダルのガード(`aria-modal`、`showAdd…`)の中身は、元のまま残す。**

```ts
  function onGlobalKey(e: KeyboardEvent) {
    // 投稿欄などが先に処理したキーは、ここでは動かさない(二重実行しない)。
    if (e.defaultPrevented) return;
    const chord = eventToChord(e);
    // 入力中はキーバインドを無効化（タイプを妨げない）。ただし、修飾キー付きのプラグインの操作だけは通す(Issue #559)。
    const typing = isTyping(document.activeElement);
    if (typing && (!hasModifier(chord) || e.key === "Escape")) return;
```

(元の `const el = document.activeElement …` から `return; }` までの入力中のガードは、上の 3 行に置き換わる。その後ろの `Escape` のブロック以降は元のまま。)

4. `const action = keymap.get(eventToChord(e));` を次に置き換える。

```ts
    const action = keymap.get(chord);
    if (!action) return;
    // 入力中に動かせるのは、プラグインの操作だけ。組み込みの操作は、これまでどおり動かさない。
    if (typing && !isPluginAction(action)) return;
```

(直後の元の `if (!action) return;` は削除する。重複するため。)

- [ ] **Step 4: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/App.test.ts; echo "exit=$?"`
Expected: `exit=0`(既存のテストも通ること)

- [ ] **Step 5: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/App.svelte frontend/src/App.test.ts
git -C "$WT" commit -m "feat(plugin): 修飾キー付きのプラグインのキーを入力中でも通す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: 投稿欄の操作のキー(ComposeBar)

**Files:**
- Modify: `frontend/src/ui/ComposeBar.svelte`
- Test: `frontend/src/ui/ComposeBar.test.ts`

**Interfaces:**
- Consumes: Task 1 の `eventToChord`、`hasModifier`。Task 2 の `pluginKeyItem`
- Produces: フォーカスのある投稿欄で、割り当てたキーが `runComposePlugin` を呼ぶ。処理したキーは `preventDefault` と `stopPropagation` する

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/ui/ComposeBar.test.ts` の `describe("プラグインの操作(Issue #559)", …)` の**中**(`it("操作が無ければボタンを出さない", …)` の直前)に足す。

```ts
  describe("キーでの実行", () => {
    beforeEach(() => {
      app.ui = { ...app.ui, keymap: { "plugin:p/a": "ctrl+k" } };
    });
    afterEach(() => {
      app.ui = { ...app.ui, keymap: {} };
    });

    it("入力中に、割り当てたキーで本文と CW を渡して実行する", async () => {
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.input(area, { target: { value: "before" } });
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
      await waitFor(() =>
        expect(invokeMock).toHaveBeenCalledWith("run_plugin_action", {
          accountId: "acc1",
          pluginId: "p",
          actionId: "a",
          target: { type: "compose", text: "before", cw: "" },
        }),
      );
    });

    it("結果の本文で置き換える", async () => {
      mockRun(Promise.resolve({ message: null, compose: { text: "after", cw: null } }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.input(area, { target: { value: "before" } });
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
      await waitFor(() => expect(area.value).toBe("after"));
    });

    it("処理したキーは、ウィンドウ側へ伝えない", async () => {
      mockRun(Promise.resolve({ message: null, compose: null }));
      const onWindow = vi.fn();
      window.addEventListener("keydown", onWindow);
      try {
        const { getByTestId } = render(ComposeBar);
        const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
        await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
        expect(onWindow).not.toHaveBeenCalled();
      } finally {
        window.removeEventListener("keydown", onWindow);
      }
    });

    it("割り当てていないキーや、修飾キーなしのキーでは実行しない", async () => {
      app.ui = { ...app.ui, keymap: { "plugin:p/a": "k" } }; // 修飾キーなしの割り当て(保存済みの不正な値)
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.keyDown(area, { key: "k" });
      await fireEvent.keyDown(area, { key: "j", ctrlKey: true });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });

    it("無効なプラグインのキーでは実行しない", async () => {
      plugins.list = [{ ...plugins.list[0], enabled: false }];
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      await fireEvent.keyDown(getByTestId("compose-textarea"), { key: "k", ctrlKey: true });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });
  });
```

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/ComposeBar.test.ts -t "キーでの実行"; echo "exit=$?"`
Expected: `exit=1`(`run_plugin_action` が呼ばれない)

- [ ] **Step 3: 実装する**

`frontend/src/ui/ComposeBar.svelte`:

1. `plugins.svelte` の import(30 行目付近)に `pluginKeyItem` を足し、keymap の import を足す。

```ts
  import { actionsFor, isRunning, notify, pluginKeyItem, pluginNotice, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";
  import { eventToChord, hasModifier } from "../lib/keymap";
```

2. `runComposePlugin` の直後に足す。

```ts
  /// 割り当てたキー(修飾キー付き)で投稿欄の操作を動かす(Issue #559)。
  /// 投稿欄の本文はこの画面の中だけにあるので、ここで受ける。処理したキーは、ウィンドウ側へ伝えない。
  function onPluginKey(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    const chord = eventToChord(e);
    if (!hasModifier(chord)) return;
    const item = pluginKeyItem(chord, app.ui.keymap ?? {}, "compose");
    if (!item) return;
    e.preventDefault();
    e.stopPropagation();
    void runComposePlugin(item);
  }
```

3. ルートの `<div class="flex flex-1 min-w-0 items-start gap-1.5">`(`<svelte:window …/>` の直後)を次に置き換える。

```svelte
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="flex flex-1 min-w-0 items-start gap-1.5" onkeydown={onPluginKey}>
```

- [ ] **Step 4: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/ComposeBar.test.ts src/ui/ComposeBar.haptics.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 5: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/ui/ComposeBar.svelte frontend/src/ui/ComposeBar.test.ts
git -C "$WT" commit -m "feat(plugin): 投稿欄の操作をキーで実行する (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: ユーザーの操作のキー(ProfileModal)

**Files:**
- Modify: `frontend/src/ui/ProfileModal.svelte`
- Test: `frontend/src/ui/ProfileModal.test.ts`

**Interfaces:**
- Consumes: Task 1 の `eventToChord`、`hasModifier`、`isTyping`。Task 2 の `pluginKeyItem`
- Produces: プロフィールを開いている間、ユーザーの操作のキーが、表示中のユーザーで `runPlugin` を呼ぶ

プロフィールは `aria-modal` のモーダルなので、`App.svelte` のキー処理は何もしない。ここで `window` の**キャプチャ**で受ける(他の `window` のリスナーより先に処理し、処理したキーは伝えない)。

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/ui/ProfileModal.test.ts` の `describe("ProfileModal のプラグインの操作(Issue #559)", …)` の**中**、既存の `it` の後に足す。

```ts
  describe("キーでの実行", () => {
    const withPlugin = () => {
      plugins.enabled = true;
      plugins.list = [
        {
          id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
          permissions: [], apiRead: [], apiWrite: [], problem: null,
          actions: [
            { id: "a", on: "user", label: "Do it" },
            { id: "n", on: "note", label: "Note one" },
          ],
        },
      ];
      app.ui = { ...app.ui, keymap: { "plugin:p/a": "g", "plugin:p/n": "h" } };
      invokeMock.mockImplementation((cmd: string) => {
        if (cmd === "get_user_profile") return Promise.resolve(profileResponse());
        if (cmd === "get_user_notes") return Promise.resolve([]);
        if (cmd === "run_plugin_action") return Promise.resolve({ message: null, compose: null });
        return Promise.resolve(null);
      });
    };
    afterEach(() => {
      app.ui = { ...app.ui, keymap: {} };
    });

    async function open() {
      const r = render(ProfileModal, {
        props: { target: { userId: "u1" }, accountId: "acc1", onclose: () => {} },
      });
      await waitFor(() => r.getByRole("button", { name: "ユーザーメニュー" })); // プロフィールの読み込み完了
      return r;
    }

    it("開いている間、割り当てたキーで、表示中のユーザーの ID を渡して実行する", async () => {
      withPlugin();
      await open();
      await fireEvent.keyDown(window, { key: "g" });
      await waitFor(() =>
        expect(invokeMock).toHaveBeenCalledWith("run_plugin_action", {
          accountId: "acc1",
          pluginId: "p",
          actionId: "a",
          target: { type: "user", userId: "u1" },
        }),
      );
    });

    it("ノートの操作のキーでは実行しない", async () => {
      withPlugin();
      await open();
      await fireEvent.keyDown(window, { key: "h" });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });

    it("文字入力中の、修飾キーなしのキーは奪わない", async () => {
      withPlugin();
      await open();
      const input = document.createElement("input");
      document.body.appendChild(input);
      input.focus();
      try {
        const ev = new KeyboardEvent("keydown", { key: "g", bubbles: true, cancelable: true });
        input.dispatchEvent(ev);
        expect(ev.defaultPrevented).toBe(false);
        expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
      } finally {
        input.remove();
      }
    });

    it("閉じたあとは、キーで実行しない", async () => {
      withPlugin();
      const { unmount } = await open();
      unmount();
      await fireEvent.keyDown(window, { key: "g" });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });
  });
```

- [ ] **Step 2: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/ProfileModal.test.ts -t "キーでの実行"; echo "exit=$?"`
Expected: `exit=1`(最初のテストで `run_plugin_action` が呼ばれない)

- [ ] **Step 3: 実装する**

`frontend/src/ui/ProfileModal.svelte`:

1. import を足す。

```ts
  import { actionsFor, pluginKeyItem, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";
  import { eventToChord, hasModifier, isTyping } from "../lib/keymap";
```
(`plugins.svelte` の既存の import 行を、1 行目に置き換える。)

2. `runUserPlugin` の直後に足す。

```ts
  // 割り当てたキーで、表示中のユーザーに対するプラグインの操作を動かす(Issue #559)。
  // プロフィールは aria-modal なので、App のキー処理は動かない。ここで window のキャプチャで受け、処理したキーは伝えない。
  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || profileState.status !== "ready") return;
      const chord = eventToChord(e);
      if (isTyping(document.activeElement) && !hasModifier(chord)) return; // 入力を奪わない
      const item = pluginKeyItem(chord, app.ui.keymap ?? {}, "user");
      if (!item) return;
      e.preventDefault();
      e.stopPropagation();
      runUserPlugin(item);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });
```

- [ ] **Step 4: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/ProfileModal.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 5: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/ui/ProfileModal.svelte frontend/src/ui/ProfileModal.test.ts
git -C "$WT" commit -m "feat(plugin): プロフィールでユーザーの操作をキーで実行する (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 7: 設定画面の「キー操作」(KeysSection)

**Files:**
- Modify: `frontend/src/ui/settings/KeysSection.svelte`、`frontend/messages/ja.json`
- Create: `frontend/src/ui/settings/KeysSection.test.ts`

**Interfaces:**
- Consumes: Task 1 の `chordProblem`、`pluginAction`、`effectiveChord`(組み込み専用)、`KeyAction`、`PluginKind`。Task 2 の `livePluginItems`
- Produces: プラグインの操作の行(割り当て、解除)。検証(重複、修飾キー、予約)

- [ ] **Step 1: 文言を足す**

`frontend/messages/ja.json` の `"settings_keys_conflict"` の行の直後に足す(Task 3 の 2 行の後ろでよい)。

```json
  "settings_keys_plugins": "プラグインの操作",
  "settings_keys_plugin_label": "{{plugin}}: {{action}}",
  "settings_keys_unassigned": "未割り当て",
  "settings_keys_unassign": "解除",
  "settings_keys_need_modifier": "この操作は、Ctrl・Alt・⌘ のいずれかを組み合わせたキーだけ割り当てできます",
  "settings_keys_edit_reserved": "文字の編集や投稿に使うキーのため、割り当てできません",
```

- [ ] **Step 2: 失敗するテストを書く**

`frontend/src/ui/settings/KeysSection.test.ts` を作る。

```ts
import { cleanup, fireEvent, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { t } from "../../lib/i18n";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: KeysSection } = await import("./KeysSection.svelte");
const { app } = await import("../../lib/store.svelte");
const { plugins } = await import("../../lib/plugins.svelte");

const base = {
  version: "1", author: "", description: "", enabled: true,
  permissions: [], apiRead: [], apiWrite: [], problem: null,
};

beforeEach(() => {
  plugins.enabled = true;
  plugins.list = [
    {
      ...base, id: "p", name: "P",
      actions: [
        { id: "n", on: "note", label: "Note one" },
        { id: "c", on: "compose", label: "Compose one" },
      ],
    },
    { ...base, id: "off", name: "Off", enabled: false, actions: [{ id: "x", on: "note", label: "Hidden" }] },
  ];
  app.ui = { ...app.ui, keymap: {} };
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  plugins.enabled = false;
  plugins.list = [];
  app.ui = { ...app.ui, keymap: {} };
});

function rowOf(r: ReturnType<typeof render>, label: string): HTMLElement {
  return r.getByText(label).closest("tr") as HTMLElement;
}

async function assign(row: HTMLElement, key: string, mods: KeyboardEventInit = {}) {
  await fireEvent.click(within(row).getByRole("button", { name: t("settings_keys_change") }));
  await fireEvent.keyDown(window, { key, ...mods });
}

describe("KeysSection のプラグインの操作(Issue #559)", () => {
  it("有効なプラグインの操作だけが、未割り当てで並ぶ", () => {
    const r = render(KeysSection);
    expect(within(rowOf(r, "P: Note one")).getByText(t("settings_keys_unassigned"))).toBeTruthy();
    expect(r.getByText("P: Compose one")).toBeTruthy();
    expect(r.queryByText("Off: Hidden")).toBeNull();
  });

  it("プラグインが無ければ、見出しも出さない", () => {
    plugins.list = [];
    const r = render(KeysSection);
    expect(r.queryByText(t("settings_keys_plugins"))).toBeNull();
  });

  it("割り当てると、操作名をキーにして保存する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "g");
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "plugin:p/n": "g" }));
  });

  it("解除すると、その操作の割り当てだけを消す", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:p/n": "g", "note.next": "x" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await fireEvent.click(within(rowOf(r, "P: Note one")).getByRole("button", { name: t("settings_keys_unassign") }));
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "note.next": "x" }));
  });

  it("組み込みの操作と同じキーは、保存せずに拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "j"); // note.next の既定
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: t("keymap_note_next") }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("別のプラグインの操作と同じキーも拒否する", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:p/n": "ctrl+k" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "k", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: "P: Note one" }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("投稿欄の操作は、修飾キーなしを拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "g");
    await waitFor(() => expect(r.getByText(t("settings_keys_need_modifier"))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("投稿欄の操作は、修飾キー付きなら割り当てられる", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "g", { ctrlKey: true });
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "plugin:p/c": "ctrl+g" }));
  });

  it("文字編集のキーと、投稿のキーは拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "c", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_edit_reserved"))).toBeTruthy());
    await assign(rowOf(r, "P: Note one"), "Enter", { ctrlKey: true });
    expect(save).not.toHaveBeenCalled();
  });

  it("組み込みの操作の割り当ては、今までどおり動く", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, t("keymap_note_next")), "w");
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "note.next": "w" }));
  });
});
```

- [ ] **Step 3: 失敗を確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/settings/KeysSection.test.ts; echo "exit=$?"`
Expected: `exit=1`(`P: Note one` が見つからない)。最後の「組み込みの操作」のテストは、実装前でも通りうる(既存の動作の確認なので、それでよい)。

- [ ] **Step 4: 実装する**

`frontend/src/ui/settings/KeysSection.svelte` の `<script>` を、次に置き換える(`<script>` から `</script>` まで)。

```svelte
<script lang="ts">
  import { t } from "../../lib/i18n";
  import { app } from "../../lib/store.svelte";
  import {
    ACTIONS,
    chordProblem,
    effectiveChord,
    eventToChord,
    isModifierOnly,
    pluginAction,
    prettyChord,
    type KeyAction,
    type PluginKind,
  } from "../../lib/keymap";
  import { livePluginItems } from "../../lib/plugins.svelte";
  import { Button } from "$lib/components/ui/button";

  /// 一覧の 1 行。`on` はプラグインの操作の対象の種類(組み込みの操作は null)。
  type Row = { action: KeyAction; label: string; chord: string | null; custom: boolean; on: PluginKind | null };

  let capturing = $state<KeyAction | null>(null);
  let err = $state<string | null>(null);
  let busy = $state(false);

  const overrides = $derived(app.ui.keymap ?? {});

  const builtinRows = $derived<Row[]>(
    ACTIONS.map((a) => ({
      action: a.action,
      label: a.label(),
      chord: effectiveChord(a.action, overrides),
      custom: overrides[a.action] !== undefined,
      on: null,
    })),
  );
  // プラグインの操作(Issue #559)。今動かせるものだけ。無効・削除したプラグインの割り当ては、残すが出さない。
  const pluginRows = $derived<Row[]>(
    livePluginItems().map((i) => {
      const action = pluginAction(i.pluginId, i.actionId);
      return {
        action,
        label: t("settings_keys_plugin_label", { plugin: i.pluginName, action: i.label }),
        chord: overrides[action] ?? null,
        custom: overrides[action] !== undefined,
        on: i.on,
      };
    }),
  );

  // 追加で固定の操作（キーマップ外・変更不可）
  const fixed = $derived<{ combo: string; desc: string }[]>([
    { combo: "Ctrl / ⌘ + Enter", desc: t("settings_keys_fixed_post") },
    { combo: "Esc", desc: t("settings_keys_fixed_close") },
  ]);

  function startCapture(action: KeyAction) {
    err = null;
    capturing = action;
  }
  function cancel() {
    capturing = null;
  }

  // キャプチャ中は capture フェーズでキーを横取りして chord を確定する
  $effect(() => {
    if (!capturing) return;
    const action = capturing;
    const handler = (e: KeyboardEvent) => {
      if (isModifierOnly(e)) return; // 修飾キー単体は待つ
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        cancel();
        return;
      }
      const row = [...builtinRows, ...pluginRows].find((r) => r.action === action);
      if (row) void assign(row, eventToChord(e));
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  });

  async function assign(row: Row, chord: string) {
    // Esc は予約（モーダル/ピッカーを閉じる）
    if (chord === "escape") {
      err = t("settings_keys_esc_reserved");
      return;
    }
    // プラグインの操作: 投稿欄は修飾キー必須、文字編集と投稿のキーは不可
    if (row.on) {
      const problem = chordProblem(chord, row.on);
      if (problem) {
        err = t(problem === "needs-modifier" ? "settings_keys_need_modifier" : "settings_keys_edit_reserved");
        return;
      }
    }
    // 重複チェック（他アクションの実効キーと衝突しないか）
    const conflict = [...builtinRows, ...pluginRows].find((r) => r.action !== row.action && r.chord === chord);
    if (conflict) {
      err = t("settings_keys_conflict", { label: conflict.label });
      return;
    }
    const next = { ...overrides };
    const def = row.on ? null : ACTIONS.find((a) => a.action === row.action)!.default;
    if (chord === def) delete next[row.action];
    else next[row.action] = chord;
    await save(next);
    capturing = null;
  }

  async function resetOne(action: KeyAction) {
    const next = { ...overrides };
    delete next[action];
    await save(next);
  }
  async function resetAll() {
    await save({});
  }

  async function save(next: Record<string, string>) {
    err = null;
    busy = true;
    try {
      await app.setKeymap(next);
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>
```

同じファイルの、`<table class="my-1.5 w-full border-collapse text-sm">` から、最初の `</table>`(組み込みの操作の表の終わり)までを、次に置き換える。**その後ろの `{#if err}` 以降は、元のまま残す。**

```svelte
{#snippet keyRow(r: Row)}
  <tr>
    <td class="w-[34%] whitespace-nowrap border-b border-border px-1.5 py-[5px] align-middle">
      {#if capturing === r.action}
        <span class="text-sm text-primary">{t("settings_keys_waiting")}</span>
      {:else if r.chord}
        <kbd class="inline-block rounded-md border border-b-2 border-border bg-muted px-[7px] py-0.5 font-[ui-monospace,monospace] text-sm">{prettyChord(r.chord)}</kbd>
        <!-- text-[0.68rem]はスタイルガイド(docs/design/style-guide.md §5)の対象外。極小バッジのため例外的に即値を維持。 -->
        {#if r.custom && !r.on}<span class="ml-1.5 text-[0.68rem] text-primary">{t("settings_keys_changed")}</span>{/if}
      {:else}
        <span class="text-sm text-muted-foreground">{t("settings_keys_unassigned")}</span>
      {/if}
    </td>
    <td class="border-b border-border px-1.5 py-[5px] align-middle text-foreground">{r.label}</td>
    <td class="w-[22%] whitespace-nowrap border-b border-border px-1.5 py-[5px] text-right align-middle">
      {#if capturing === r.action}
        <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground" onclick={cancel}>{t("common_cancel")}</button>
      {:else}
        <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => startCapture(r.action)}>{t("settings_keys_change")}</button>
        {#if r.custom}
          <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => resetOne(r.action)}>{r.on ? t("settings_keys_unassign") : t("settings_keys_default")}</button>
        {/if}
      {/if}
    </td>
  </tr>
{/snippet}

<table class="my-1.5 w-full border-collapse text-sm">
  <tbody>
    {#each builtinRows as r (r.action)}
      {@render keyRow(r)}
    {/each}
  </tbody>
</table>

{#if pluginRows.length > 0}
  <h4 class="mb-1 mt-3.5 text-sm font-semibold">{t("settings_keys_plugins")}</h4>
  <table class="my-1.5 w-full border-collapse text-sm">
    <tbody>
      {#each pluginRows as r (r.action)}
        {@render keyRow(r)}
      {/each}
    </tbody>
  </table>
{/if}
```

さらに、同じファイルのヘッダー部の「すべて既定に戻す」ボタンの `disabled` 条件(`Object.keys(overrides).length === 0`)は、そのまま残す。

- [ ] **Step 5: 通ることを確かめる**

Run: `cd "$WT/frontend" && npx vitest run src/ui/settings/KeysSection.test.ts src/ui/Settings.test.ts src/ui/Settings.search.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 6: 型と lint を確かめる**

Run: `cd "$WT/frontend" && pnpm check 2>&1 | tail -8; echo "check=$?"; pnpm lint 2>&1 | tail -8; echo "lint=$?"`
Expected: どちらも終了コード 0(Task 1 で保留にした `KeysSection` の型エラーも、ここで解消している)。出力の `tail` の後の `$?` は `tail` の終了コードなので、**コマンド単体の終了コード**を確かめたいときは `pnpm check; echo $?` のように分けて実行する。

- [ ] **Step 7: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add frontend/src/ui/settings/KeysSection.svelte frontend/src/ui/settings/KeysSection.test.ts frontend/messages/ja.json
git -C "$WT" commit -m "feat(plugin): 設定でプラグインの操作にキーを割り当てる (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 8: 説明の追記と全体の確認

**Files:**
- Modify: `CLAUDE.md`、`docs/guide/user-guide.md`、`docs/superpowers/specs/2026-12-17-issue-559-plugin-shortcuts-design.md`

- [ ] **Step 1: spec に補足を書く**

spec の「## キーの受け付け方」の、`文字編集と衝突する …` の箇条書きを次に置き換える。

```
- 文字編集と衝突する `ctrl+a` / `c` / `v` / `x` / `z` / `y`(`meta` も同様。`shift` が付いても同じ)と、固定の投稿キー `Ctrl/⌘ + Enter` は、割り当てを拒否する
```

「## 二重実行の防止」の 1 つ目の箇条書きを次に置き換える。

```
- `ComposeBar` は、投稿欄のルートの `keydown` で受け、処理したら `preventDefault` と `stopPropagation` をする。`ProfileModal` は、`window` のキャプチャで受けて同じ処理をする(`aria-modal` のため `App` のキー処理は動かない)
```

- [ ] **Step 2: CLAUDE.md に書き足す**

`CLAUDE.md` の `plugin/` の項目(`- \`plugin/\` — プラグイン…`)の末尾の `コマンドは \`commands/plugin.rs\`。` の直後に足す。

```
操作へのキーの割り当て(設計は `docs/superpowers/specs/2026-12-17-issue-559-plugin-shortcuts-design.md`)は Rust を通らない: `UiPrefs.keymap` に `plugin:<プラグインID>/<操作ID>` で入れる(Rust は不透明に保存する)。キーの判定は `lib/keymap.ts`(`chordProblem`、`buildKeymap`)と `lib/plugins.svelte.ts`(`pluginKeyItem`)にあり、ノートとユーザーは `store.runKeyAction`、投稿欄は `ComposeBar`、プロフィールは `ProfileModal` が受ける(投稿欄の本文とプロフィールのユーザーは、その画面の中にしか無い)。文字入力中に動くのは、修飾キー(ctrl/alt/meta)付きのプラグインの操作だけで、組み込みの操作は動かさない。
```

- [ ] **Step 3: ユーザーガイドに書き足す**

Run: `grep -n "プラグイン\|キー操作\|ショートカット" "$WT/docs/guide/user-guide.md" | head -12`

出力から、プラグインの説明の節(無ければ、キー操作の節)の末尾を見つけ、その直後に次の節を足す。節の見出しの階層は、周囲に合わせる。

```markdown
#### プラグインの操作にキーを割り当てる

設定の「キー操作」の下に、有効なプラグインの操作が並びます。「変更」を押して、割り当てたいキーを押してください。「解除」で外せます。

- ノートの操作は、選択中のノートに対して動きます。ユーザーの操作は、プロフィールを開いていればそのユーザー、開いていなければ選択中のノートの投稿者に対して動きます。投稿欄の操作は、フォーカスのある投稿欄の本文に対して動きます。
- 投稿欄の操作は、Ctrl・Alt・⌘ のいずれかを組み合わせたキーだけ割り当てできます。本文を書きながら使えます。
- 文字を入力している間は、修飾キーなしのキーは動きません。Ctrl・Alt・⌘ を組み合わせたキーだけが、入力中でも動きます。
- Ctrl/⌘ + A・C・V・X・Z・Y と、Ctrl/⌘ + Enter(投稿)は割り当てできません。
```

- [ ] **Step 4: 全体を確かめる**

Run(終了コードで判定する。出力の件数の行だけを見て成功としない):

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
LOG=/tmp/claude-1000/s/404791526496/scratchpad/plugin-shortcuts-test.log
cd "$WT/frontend" && pnpm check; echo "check=$?"
cd "$WT/frontend" && pnpm lint; echo "lint=$?"
cd "$WT/frontend" && pnpm build; echo "build=$?"
cd "$WT/frontend" && pnpm test > "$LOG" 2>&1; echo "test=$?"; tail -8 "$LOG"
```
Expected: `check=0`、`lint=0`、`build=0`、`test=0`。i18n の検査(`noHardcodedJapanese.test.ts`、`messageRules.test.ts`)は `pnpm test` に含まれる。`test` が 0 以外なら、`$LOG` の失敗したテスト名を報告して止まる。

Rust は変更していないので、`cargo test` は走らせない。ただし、`generates_frontend_bindings` などが影響を受けないことを確かめるため、**`git -C "$WT" diff main --stat -- src-tauri` が空**であることを確かめる。

- [ ] **Step 5: 実画面で確かめる(手動)**

Xvfb 越しで、`WAYLAND_DISPLAY` を unset して `cargo tauri dev` を起動し(メモリは `systemd-run` で制限、`CARGO_BUILD_JOBS=4`、`target` は `/tmp` に置かない)、次を確かめる。起動したプロセスは、確認が終わったら自分の PID だけで止める。
1. プラグインを 1 つ入れ、設定のキー操作に行が出る
2. ノートの操作に `g` を割り当て、タイムラインで `j` で選んだノートに `g` で動く
3. 投稿欄の操作に `ctrl+g` を割り当て、本文を書いている最中に動く
4. ユーザーの操作に `u` を割り当て、プロフィールを開いて `u` で動く。閉じたあとは動かない
5. 入力中に、修飾キーなしの `g` を押しても、文字が入力される

確かめられない項目(Windows、macOS、Android の物理キーボード)は、確かめていないと報告する。

- [ ] **Step 6: コミット**

```bash
WT=/home/onodai145/repos/github.com/onodai145/tsumugi/.worktrees/plugin-shortcuts
git -C "$WT" add CLAUDE.md docs/guide/user-guide.md docs/superpowers/specs/2026-12-17-issue-559-plugin-shortcuts-design.md
git -C "$WT" commit -m "docs(plugin): ショートカットの割り当ての説明を足す (#559)" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```
