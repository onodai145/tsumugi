# 設定画面の検索機能 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 設定画面(デスクトップの左ナビ・モバイルのタブ帯)に項目名の検索を足し、候補を選ぶと該当セクションの項目へスクロールして強調する(Issue #211)。

**Architecture:** 手書きの静的インデックス(`SETTINGS_SEARCH_INDEX`)と、各 `*Section.svelte` の項目に付ける `id="field-…"` のアンカーで対応づける。検索の判定(`search.ts`)・移動と強調(`jumpToField.ts`)は Svelte に依存しない関数にしてテストし、UI は入力(`SettingsSearchBox`)と結果一覧(`SettingsSearchResults`)の2コンポーネントを `Settings.svelte` でつなぐ。インデックスとアンカーのずれはテストで検出する。

**Tech Stack:** Svelte 5(runes)、TypeScript、Tailwind v4、Vitest + @testing-library/svelte(jsdom)

**Spec:** `docs/superpowers/specs/2026-12-07-issue-211-settings-search-design.md`(承認済み)

## Global Constraints

- ブランチは `feat/issue-211-settings-search`(作成済み)。`main` へ直接コミットしない。
- コミットメッセージは**件名1行のみ**、`type(scope): 件名` 形式、日本語可(例: `feat(settings): 設定検索の純粋関数を追加 (#211)`)。本文・箇条書きは書かない。Co-Authored-By の行は別途付く。`--no-verify` / `--no-gpg-sign` は使わない。`git commit` が失敗・タイムアウトしたら**止めて報告**(再試行しない)。
- 作業ツリーには、このタスクと無関係な未コミットの変更(`packaging/aur/**`、`pnpm-lock.yaml`、`src-tauri/pnpm-lock.yaml`)がある。**`git add -A` / `git add .` は使わない。** 各タスクのコミットは、そのタスクで触ったファイルのパスだけを `git add` する。
- 実行は `frontend/` で行う。単一ファイルのテストは `cd frontend && npx vitest run <path>`(`pnpm test -- <path>` はパスを無視して全件走る)。
- テストの成否は**終了コード**で判断する(件数の行だけ見て成功と報告しない)。
- 角丸・文字サイズ・フォーカス表示は `docs/design/style-guide.md` の目盛りだけを使う(`rounded-md` / `rounded-lg`、`text-xs` / `text-sm`、フォーカスは `focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50`)。`rounded-[Npx]` を新設しない。
- 選択式の入力に OS ネイティブの `<select>` を使わない(今回は使わない)。検索入力は `type="text"`(`type="search"` は WebKitGTK の独自装飾が出うる)。
- 画面側にパスを渡さない・新しい Tauri コマンドは足さない(今回の変更は frontend のみ)。
- 設定セクションの既存の挙動・文言・`data-testid` を変えない。
- 検索の対象は項目名とセクション名のみ。あいまい検索・読み仮名・ひらがな/カタカナの同一視はしない(NFKC 正規化と大文字小文字の無視だけ)。
- `DataSection` の分類ズレ(動作ログ・ギャップ埋め)は #212。今回は現状の位置のまま登録する。

## Review Focus

spec が暗に求めているが、どのタスクのテストにも自然には出てこず、使う人が踏みやすい入力・状態(上ほど起きやすい):

1. **あとから描画される項目への移動**(MCP の項目は `getMcpStatus` の応答後に出る): セクション切替の直後には要素がまだ無い。→ `jumpToField` は最大 1 秒、要素の出現を待つ。出なければセクション切替だけで終え、例外を出さない。(Task 3 でテスト)
2. **日本語入力の変換中の Enter / Escape**: 変換確定の Enter が候補の選択として扱われると、意図しないセクションへ飛ぶ。→ `isComposing`(と `keyCode === 229`)のときは Enter・矢印・Escape を無視する。(Task 5 でテスト)
3. **空白だけ・正規表現の記号・全角英数の入力**: `   ` は「未入力」として通常のナビのまま、`(` `[` `\` `.*` で例外を出さず(正規表現を使わない)、`ＮＧ` と `NG` を同一視する。(Task 2 でテスト)
4. **見えないタブへの結果**: デスクトップに出ない `mobile`、モバイルに出ない `mcp`、未解除の `developer`、モバイルに無い UI スケールの結果を出さない。出すと選んでも何も起きない。(Task 2・5・6 でテスト)
5. **連続して選んだときの強調の取り残し**: 1.5 秒の強調が終わる前に別の項目を選ぶと、前の強調クラスが残る。モーダルを閉じたときもタイマーが残る。→ 新しい移動で前の強調を外し、`onDestroy` で取り消す。(Task 3 でテスト)

**spec との差分(この計画で決めたこと。実装後にユーザーへ報告する):**
- spec §6.3「`anchorId` の重複がない」は、§2「条件付き項目は親と同じ `anchorId` に寄せる」と矛盾する。重複の禁止は **`(section, fieldLabel)` の組** に対して行い、`anchorId` は複数の項目で共有してよい。
- spec §5 の「要素が見つからなければセクション切替だけ」を、Review Focus 1 のために「最大 1 秒待ってから、見つからなければ切替だけ」に強める。
- モバイルのタブ帯の包み方: 検索入力とタブ帯を、1つの sticky な枠に入れる(spec §5 の「同じ sticky ヘッダー」)。
- `SearchEntry` に任意の `desktopOnly?: true` を足す(UI スケールは `!isMobilePlatform` のときだけ描画されるため。条件付き項目の「親に寄せる」ができる親が無い)。

---

## File Structure

| ファイル | 役割 |
|---|---|
| `frontend/src/ui/settings/sections.ts`(新規) | `SectionId` と `SECTION_LABELS`。`Settings.svelte` のナビと検索インデックスの共有元 |
| `frontend/src/ui/settings/searchIndex.ts`(新規) | `SearchEntry` 型と `SETTINGS_SEARCH_INDEX`(手書き)。先頭に項目追加の手順のコメント |
| `frontend/src/ui/settings/search.ts`(新規) | `normalizeQuery` と `searchSettings`(純粋関数) |
| `frontend/src/ui/settings/jumpToField.ts`(新規) | 要素の出現待ち・`scrollIntoView`・強調の付け外し |
| `frontend/src/ui/settings/SettingsSearchBox.svelte`(新規) | 検索入力。キー操作(↑↓ Enter Esc、変換中は無視) |
| `frontend/src/ui/settings/SettingsSearchResults.svelte`(新規) | 結果一覧(2行の候補)と「見つかりませんでした」 |
| `frontend/src/ui/Settings.svelte`(変更) | 型の移動、検索状態、レイアウトの包み直し、選択時の動作 |
| `frontend/src/ui/settings/*Section.svelte`、`CacheBackendSettings.svelte`(変更) | 各項目に `id="field-…"` を追加(行は増やさない) |
| `frontend/src/app.css`(変更) | `.settings-field-highlight` |
| `frontend/src/ui/settings/search.test.ts`(新規) | `search.ts` の単体テスト |
| `frontend/src/ui/settings/jumpToField.test.ts`(新規) | `jumpToField.ts` の単体テスト |
| `frontend/src/ui/Settings.search.test.ts`(新規) | インデックスとアンカーの整合 + デスクトップの UI |
| `frontend/src/ui/Settings.search.mobile.test.ts`(新規) | android 固定のモックでの整合(`desktopOnly`)とモバイルの UI |
| `docs/guide/user-guide.md`、`CLAUDE.md`(変更) | 利用者向けの説明、項目追加の手順の1行 |

---

### Task 1: セクション定義を `sections.ts` に切り出す

挙動は変えない。既存の Settings のテストが通ることで確認する。

**Files:**
- Create: `frontend/src/ui/settings/sections.ts`
- Modify: `frontend/src/ui/Settings.svelte:23-38`(`type Section`)、`:56-72`(`nav`)、`:40-50`(`initial` の型)
- Test: 既存の `frontend/src/ui/Settings.test.ts`、`frontend/src/ui/Settings.mobile.test.ts`

**Interfaces:**
- Produces: `export const SECTION_LABELS`(15 個の `SectionId` → ラベル。値は現行のナビと**完全に同じ文字列**)、`export type SectionId = keyof typeof SECTION_LABELS`

- [ ] **Step 1: ベースラインを確認する**

Run: `cd frontend && npx vitest run src/ui/Settings.test.ts src/ui/Settings.mobile.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 2: `sections.ts` を作る**

```ts
// 設定画面のセクション定義。Settings.svelte のナビと、検索インデックス(searchIndex.ts)が共有する。
// ラベルを二重管理しないため、ナビの表示名もここから引く。
export const SECTION_LABELS = {
  accounts: "アカウント",
  layout: "レイアウト",
  mobile: "モバイル",
  appearance: "外観",
  background: "背景",
  reaction: "リアクション",
  externalIntegration: "外部連携",
  mcp: "MCPサーバー",
  data: "データ",
  notify: "通知",
  speech: "読み上げ",
  mute: "NG（ミュート）",
  keys: "キー操作",
  about: "Tsumugiについて",
  developer: "開発者オプション",
} as const;

export type SectionId = keyof typeof SECTION_LABELS;
```

- [ ] **Step 3: `Settings.svelte` を `sections.ts` に切り替える**

`import type { Account } …` の下に追加:

```ts
  import { SECTION_LABELS, type SectionId } from "./settings/sections";
```

`type Section = | "accounts" … | "developer";`(23〜38行)を**削除**し、ファイル内の `Section` を `SectionId` に置き換える(`initial?: Section` → `initial?: SectionId`、`$state<Section>` → `$state<SectionId>`)。

`nav` を次に置き換える(表示条件は現行のまま、ラベルだけ `SECTION_LABELS` から引く):

```ts
  const nav = $derived(
    (
      [
        "accounts",
        "layout",
        ...(isMobilePlatform ? (["mobile"] as const) : []),
        "appearance",
        "background",
        "reaction",
        "externalIntegration",
        ...(isMobilePlatform ? [] : (["mcp"] as const)),
        "data",
        "notify",
        "speech",
        "mute",
        "keys",
        "about",
        ...(app.ui.developerOptionsEnabled ? (["developer"] as const) : []),
      ] satisfies SectionId[]
    ).map((id) => ({ id, label: SECTION_LABELS[id] })),
  );
```

(コメント「モバイル(振動等)は…」はそのまま `nav` の上に残す。)

- [ ] **Step 4: 型とテストを確認する**

Run: `cd frontend && pnpm check; echo "exit=$?"; npx vitest run src/ui/Settings.test.ts src/ui/Settings.mobile.test.ts; echo "exit=$?"`
Expected: どちらも `exit=0`

- [ ] **Step 5: Commit**

```bash
git add frontend/src/ui/settings/sections.ts frontend/src/ui/Settings.svelte
git commit -m "refactor(settings): セクション定義をsections.tsに切り出す (#211)"
```

---

### Task 2: 検索の純粋関数(`searchIndex.ts` の型と `search.ts`)

**Files:**
- Create: `frontend/src/ui/settings/searchIndex.ts`(この時点では型と空の配列だけ。中身は Task 4)
- Create: `frontend/src/ui/settings/search.ts`
- Test: `frontend/src/ui/settings/search.test.ts`

**Interfaces:**
- Consumes: `SECTION_LABELS`, `SectionId`(Task 1)
- Produces:
  - `interface SearchEntry { section: SectionId; fieldLabel: string; anchorId: string; desktopOnly?: true }`
  - `const SETTINGS_SEARCH_INDEX: readonly SearchEntry[]`
  - `function normalizeQuery(s: string): string`(NFKC + 小文字化 + 前後の空白除去)
  - `function searchSettings(index: readonly SearchEntry[], query: string, isVisible: (e: SearchEntry) => boolean): SearchEntry[]`(空・空白だけの `query` は `[]`。複数語は AND。並びはインデックス順)

- [ ] **Step 1: `searchIndex.ts`(型と空配列)を作る**

```ts
import type { SectionId } from "./sections";

// 設定画面の検索インデックス(Issue #211)。手書きの静的な一覧で、DOM は走査しない。
//
// 設定項目を足す・消す・名前を変えるときの手順:
//  1. 項目の外側の要素に id="field-<セクション>-<名前>" を付ける(行は増やさず、既存の開始タグに属性を足す)。
//  2. このファイルに { section, fieldLabel, anchorId } を、画面上の並びの位置に足す。fieldLabel は画面の文言のまま。
//  3. 条件付きで表示される項目(別の項目の値によって出る、読み込み後に出る、など)は、常に描画される
//     親の項目と同じ anchorId にする。検索結果には出し、移動先は必ず DOM にある要素にする。
//  4. デスクトップでしか描画されない項目は desktopOnly: true を付ける。
//  5. `cd frontend && npx vitest run src/ui/Settings.search.test.ts` で整合を確認する。
// 検出できない漏れ: 項目にアンカーもインデックスも足さなかった場合(DOM に目印が無い)。手順 1・2 を必ず両方行う。
export interface SearchEntry {
  section: SectionId;
  fieldLabel: string;
  anchorId: string;
  desktopOnly?: true;
}

export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [];
```

- [ ] **Step 2: 失敗するテストを書く(`search.test.ts`)**

```ts
import { describe, expect, it } from "vitest";
import type { SearchEntry } from "./searchIndex";
import { normalizeQuery, searchSettings } from "./search";

const INDEX: readonly SearchEntry[] = [
  { section: "layout", fieldLabel: "UIモード", anchorId: "field-layout-ui-mode" },
  { section: "appearance", fieldLabel: "UIスケール(%)", anchorId: "field-appearance-ui-scale", desktopOnly: true },
  { section: "appearance", fieldLabel: "プリセットテーマ", anchorId: "field-appearance-presets" },
  { section: "background", fieldLabel: "背景メディア（画像/動画）", anchorId: "field-background-media" },
  { section: "background", fieldLabel: "基準点", anchorId: "field-background-media" },
  { section: "mute", fieldLabel: "NGワード", anchorId: "field-mute-words" },
  { section: "mcp", fieldLabel: "ポート(1024〜65535)", anchorId: "field-mcp-port" },
];
const all = () => true;

describe("normalizeQuery", () => {
  it("全角英数を半角にし、大文字小文字と前後の空白を無視する", () => {
    expect(normalizeQuery("  ＮＧ ")).toBe("ng");
    expect(normalizeQuery("UI")).toBe("ui");
  });
});

describe("searchSettings", () => {
  it("空・空白だけの入力は結果なし(通常のナビのまま)", () => {
    expect(searchSettings(INDEX, "", all)).toEqual([]);
    expect(searchSettings(INDEX, "   　 ", all)).toEqual([]);
  });

  it("項目名の部分一致で、インデックス順に返す", () => {
    expect(searchSettings(INDEX, "テーマ", all).map((e) => e.fieldLabel)).toEqual(["プリセットテーマ"]);
  });

  it("セクション名にも一致する(背景 → 背景セクションの全項目)", () => {
    expect(searchSettings(INDEX, "背景", all).map((e) => e.fieldLabel)).toEqual(["背景メディア（画像/動画）", "基準点"]);
  });

  it("大文字小文字・全角半角を区別しない", () => {
    expect(searchSettings(INDEX, "ui", all).map((e) => e.fieldLabel)).toEqual(["UIモード", "UIスケール(%)"]);
    expect(searchSettings(INDEX, "ＮＧ", all).map((e) => e.fieldLabel)).toEqual(["NGワード"]);
  });

  it("空白で区切った複数語は AND(セクション名 + 項目名)", () => {
    expect(searchSettings(INDEX, "外観 UI", all).map((e) => e.fieldLabel)).toEqual(["UIスケール(%)"]);
    expect(searchSettings(INDEX, "レイアウト 基準点", all)).toEqual([]);
  });

  it("正規表現の記号を含む入力でも例外を出さず、文字どおりに一致する", () => {
    expect(searchSettings(INDEX, "(", all).map((e) => e.fieldLabel)).toEqual(["UIスケール(%)", "ポート(1024〜65535)"]);
    for (const q of ["[", "\\", ".*", "(?", "+"]) {
      expect(() => searchSettings(INDEX, q, all)).not.toThrow();
    }
    expect(searchSettings(INDEX, ".*", all)).toEqual([]);
  });

  it("isVisible が false の項目は結果に出さない", () => {
    const visible = (e: SearchEntry) => e.section !== "mcp" && !e.desktopOnly;
    expect(searchSettings(INDEX, "ポート", visible)).toEqual([]);
    expect(searchSettings(INDEX, "スケール", visible)).toEqual([]);
  });

  it("一致しなければ空配列", () => {
    expect(searchSettings(INDEX, "存在しない項目", all)).toEqual([]);
  });
});
```

- [ ] **Step 3: 失敗を確認する**

Run: `cd frontend && npx vitest run src/ui/settings/search.test.ts; echo "exit=$?"`
Expected: FAIL(`./search` が解決できない)、`exit` が 0 でない

- [ ] **Step 4: `search.ts` を実装する**

```ts
import { SECTION_LABELS } from "./sections";
import type { SearchEntry } from "./searchIndex";

/** 全角英数を半角にし(NFKC)、小文字にして、前後の空白を除く。ひらがな/カタカナは同一視しない。 */
export function normalizeQuery(s: string): string {
  return s.normalize("NFKC").toLowerCase().trim();
}

/**
 * 設定の項目を検索する。`セクション名 + 項目名` に対する部分一致で、空白(全角含む)で区切った語は AND。
 * 正規表現は使わない(入力の記号を文字どおりに扱う)。空・空白だけの入力は [] を返す。
 * 並びはインデックスの順(= ナビの順、セクション内は画面上の順)。
 */
export function searchSettings(
  index: readonly SearchEntry[],
  query: string,
  isVisible: (entry: SearchEntry) => boolean,
): SearchEntry[] {
  const terms = normalizeQuery(query).split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];
  return index.filter((entry) => {
    if (!isVisible(entry)) return false;
    const haystack = normalizeQuery(`${SECTION_LABELS[entry.section]} ${entry.fieldLabel}`);
    return terms.every((t) => haystack.includes(t));
  });
}
```

(`\s` は全角空白 U+3000 にも一致する。`normalizeQuery` の NFKC でも全角空白は半角になる。)

- [ ] **Step 5: 通ることを確認する**

Run: `cd frontend && npx vitest run src/ui/settings/search.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 6: Commit**

```bash
git add frontend/src/ui/settings/searchIndex.ts frontend/src/ui/settings/search.ts frontend/src/ui/settings/search.test.ts
git commit -m "feat(settings): 設定検索の純粋関数を追加 (#211)"
```

---

### Task 3: 移動と強調(`jumpToField.ts` と CSS)

**Files:**
- Create: `frontend/src/ui/settings/jumpToField.ts`
- Modify: `frontend/src/app.css`(末尾に追加)
- Test: `frontend/src/ui/settings/jumpToField.test.ts`

**Interfaces:**
- Produces:
  - `const HIGHLIGHT_CLASS = "settings-field-highlight"`
  - `function jumpToField(anchorId: string, opts?: { timeoutMs?: number; highlightMs?: number }): Promise<boolean>`(既定 `timeoutMs = 1000`、`highlightMs = 1500`。要素が見つかってスクロールしたら `true`、時間内に出なければ `false`。例外を出さない)
  - `function cancelHighlight(): void`(強調を外してタイマーを止める)

- [ ] **Step 1: 失敗するテストを書く(`jumpToField.test.ts`)**

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { HIGHLIGHT_CLASS, cancelHighlight, jumpToField } from "./jumpToField";

function addEl(id: string): HTMLElement {
  const el = document.createElement("div");
  el.id = id;
  el.scrollIntoView = vi.fn();
  document.body.appendChild(el);
  return el;
}

function mockReducedMotion(reduce: boolean) {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: reduce && q.includes("reduce"), media: q }));
}

beforeEach(() => {
  vi.useFakeTimers();
  mockReducedMotion(false);
});
afterEach(() => {
  cancelHighlight();
  document.body.innerHTML = "";
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("jumpToField", () => {
  it("要素があれば中央へスムーズにスクロールし、強調して、1.5秒後に外す", async () => {
    const el = addEl("a");
    await expect(jumpToField("a")).resolves.toBe(true);
    expect(el.scrollIntoView).toHaveBeenCalledWith({ behavior: "smooth", block: "center" });
    expect(el.classList.contains(HIGHLIGHT_CLASS)).toBe(true);
    vi.advanceTimersByTime(1499);
    expect(el.classList.contains(HIGHLIGHT_CLASS)).toBe(true);
    vi.advanceTimersByTime(1);
    expect(el.classList.contains(HIGHLIGHT_CLASS)).toBe(false);
  });

  it("動きを減らす設定では behavior を auto にする(強調は付ける)", async () => {
    mockReducedMotion(true);
    const el = addEl("a");
    await jumpToField("a");
    expect(el.scrollIntoView).toHaveBeenCalledWith({ behavior: "auto", block: "center" });
    expect(el.classList.contains(HIGHLIGHT_CLASS)).toBe(true);
  });

  it("あとから描画される要素(読み込み後に出る項目)を待って移動する", async () => {
    const p = jumpToField("late");
    await vi.advanceTimersByTimeAsync(300);
    const el = addEl("late");
    await vi.advanceTimersByTimeAsync(100);
    await expect(p).resolves.toBe(true);
    expect(el.scrollIntoView).toHaveBeenCalledTimes(1);
  });

  it("時間内に現れなければ false を返し、例外を出さない", async () => {
    const p = jumpToField("never", { timeoutMs: 1000 });
    await vi.advanceTimersByTimeAsync(1100);
    await expect(p).resolves.toBe(false);
  });

  it("続けて別の項目へ移動すると、前の強調を外す", async () => {
    const a = addEl("a");
    const b = addEl("b");
    await jumpToField("a");
    await jumpToField("b");
    expect(a.classList.contains(HIGHLIGHT_CLASS)).toBe(false);
    expect(b.classList.contains(HIGHLIGHT_CLASS)).toBe(true);
    vi.advanceTimersByTime(1500);
    expect(b.classList.contains(HIGHLIGHT_CLASS)).toBe(false);
  });

  it("cancelHighlight は強調を外し、あとからタイマーが走っても何も起きない", async () => {
    const a = addEl("a");
    await jumpToField("a");
    cancelHighlight();
    expect(a.classList.contains(HIGHLIGHT_CLASS)).toBe(false);
    expect(() => vi.advanceTimersByTime(2000)).not.toThrow();
  });
});
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run src/ui/settings/jumpToField.test.ts; echo "exit=$?"`
Expected: FAIL(`./jumpToField` が解決できない)

- [ ] **Step 3: `jumpToField.ts` を実装する**

```ts
// 検索結果の選択後に、項目の位置へスクロールして一瞬強調する(Issue #211)。
export const HIGHLIGHT_CLASS = "settings-field-highlight";

const POLL_MS = 50;
let current: { el: HTMLElement; timer: ReturnType<typeof setTimeout> } | null = null;

/** 強調を外してタイマーを止める。新しい移動の前と、設定を閉じるときに呼ぶ。 */
export function cancelHighlight(): void {
  if (!current) return;
  clearTimeout(current.timer);
  current.el.classList.remove(HIGHLIGHT_CLASS);
  current = null;
}

function prefersReducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * anchorId の要素へスクロールして強調する。読み込み後に描画される項目(MCP など)があるため、
 * 要素が現れるまで timeoutMs だけ待つ。現れなければ何もせず false(セクションの切替だけで済ませる)。
 */
export async function jumpToField(
  anchorId: string,
  opts: { timeoutMs?: number; highlightMs?: number } = {},
): Promise<boolean> {
  const { timeoutMs = 1000, highlightMs = 1500 } = opts;
  let el = document.getElementById(anchorId);
  for (let waited = 0; !el && waited < timeoutMs; waited += POLL_MS) {
    await sleep(POLL_MS);
    el = document.getElementById(anchorId);
  }
  if (!el) return false;

  cancelHighlight();
  el.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "center" });
  el.classList.add(HIGHLIGHT_CLASS);
  const target = el;
  current = {
    el: target,
    timer: setTimeout(() => {
      target.classList.remove(HIGHLIGHT_CLASS);
      if (current?.el === target) current = null;
    }, highlightMs),
  };
  return true;
}
```

- [ ] **Step 4: 通ることを確認する**

Run: `cd frontend && npx vitest run src/ui/settings/jumpToField.test.ts; echo "exit=$?"`
Expected: `exit=0`

- [ ] **Step 5: 強調の CSS を足す**

`frontend/src/app.css` の末尾に追加する。まず変数が存在することを確認する: `grep -n -- '--primary:\|--radius-md\|--radius:' frontend/src/app.css`。`--radius-md` が無ければ `border-radius: 0.375rem`(= `rounded-md` の 6px)とコメントで理由を書く。

```css
/* 設定の検索で選んだ項目の着地点(Issue #211)。jumpToField.ts が付け外しする。
   アウトラインは動きの無い表示なので、prefers-reduced-motion でもそのまま出す(フェードだけやめる)。 */
.settings-field-highlight {
  outline: 2px solid var(--primary);
  outline-offset: 4px;
  border-radius: var(--radius-md);
  animation: settings-field-highlight 1.5s ease-out forwards;
}
@keyframes settings-field-highlight {
  0%,
  60% {
    outline-color: var(--primary);
  }
  100% {
    outline-color: transparent;
  }
}
@media (prefers-reduced-motion: reduce) {
  .settings-field-highlight {
    animation: none;
  }
}
```

- [ ] **Step 6: 型・lint・テストを確認する**

Run: `cd frontend && pnpm check; echo "check=$?"; pnpm lint; echo "lint=$?"; npx vitest run src/ui/settings/jumpToField.test.ts; echo "test=$?"`
Expected: すべて `=0`

- [ ] **Step 7: Commit**

```bash
git add frontend/src/ui/settings/jumpToField.ts frontend/src/ui/settings/jumpToField.test.ts frontend/src/app.css
git commit -m "feat(settings): 検索結果への移動と強調を追加 (#211)"
```

---

### Task 4: アンカーとインデックス(整合テスト先行)

テストを先に作ると、インデックスが空なので全セクションで落ちる。セクションごとにアンカーとインデックスを足して、1セクションずつ緑にする。**コミットは全セクションが緑になってから1回。**

**Files:**
- Modify: `frontend/src/ui/settings/searchIndex.ts`(`SETTINGS_SEARCH_INDEX` を埋める)
- Modify: 下表の各 `*.svelte`(**既存の開始タグに `id="…"` を足すだけ。行を増やさない**)
- Test: `frontend/src/ui/Settings.search.test.ts`(整合の部分。UI の部分は Task 5)

**Interfaces:**
- Consumes: `SETTINGS_SEARCH_INDEX`, `SearchEntry`(Task 2)、`SECTION_LABELS`, `SectionId`(Task 1)
- Produces: 全 `SectionId` について 1 件以上のエントリを持つインデックス。`anchorId` は `field-<セクション>-<名前>`

- [ ] **Step 1: 整合テストを書く(`Settings.search.test.ts` の前半)**

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import type { Component } from "svelte";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("9.9.9") }));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { SETTINGS_SEARCH_INDEX } = await import("./settings/searchIndex");
const { SECTION_LABELS } = await import("./settings/sections");
type SectionId = keyof typeof SECTION_LABELS;

const noop = () => {};

// 各セクションが描画するコンポーネント(Settings.svelte の sections スニペットと同じ構成)。
type Comp = [() => Promise<{ default: Component<any> }>, Record<string, unknown>?];
const SECTION_COMPONENTS: Record<SectionId, Comp[]> = {
  accounts: [[() => import("./settings/AccountsSection.svelte"), { onAddAccount: noop, onReauth: noop }]],
  layout: [[() => import("./settings/LayoutSection.svelte")]],
  mobile: [[() => import("./settings/MobileSection.svelte")]],
  appearance: [[() => import("./settings/AppearanceSection.svelte")]],
  background: [[() => import("./settings/BackgroundSection.svelte")]],
  reaction: [[() => import("./settings/ReactionSection.svelte")]],
  externalIntegration: [[() => import("./settings/ExternalIntegrationSection.svelte")]],
  mcp: [[() => import("./settings/McpSection.svelte")]],
  data: [[() => import("./settings/DataSection.svelte")], [() => import("./settings/CacheBackendSettings.svelte")]],
  notify: [[() => import("./settings/NotifySection.svelte")]],
  speech: [[() => import("./settings/SpeechSection.svelte")]],
  mute: [[() => import("./settings/MuteSection.svelte")]],
  keys: [[() => import("./settings/KeysSection.svelte")]],
  about: [[() => import("./settings/AboutSection.svelte")]],
  developer: [[() => import("./settings/DeveloperSection.svelte")]],
};
const SECTION_IDS = Object.keys(SECTION_LABELS) as SectionId[];

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
});

async function renderSection(id: SectionId) {
  for (const [load, props] of SECTION_COMPONENTS[id]) {
    const { default: C } = await load();
    render(C, props ? { props } : undefined);
  }
}

describe("設定の検索インデックスの整合(Issue #211)", () => {
  it("すべてのセクションが1件以上のエントリを持つ", () => {
    for (const id of SECTION_IDS) {
      expect(
        SETTINGS_SEARCH_INDEX.some((e) => e.section === id),
        `${id} のエントリが無い`,
      ).toBe(true);
    }
  });

  it("section が SECTION_LABELS にあり、(section, fieldLabel) が重複せず、anchorId が field- で始まる", () => {
    const seen = new Set<string>();
    for (const e of SETTINGS_SEARCH_INDEX) {
      expect(SECTION_IDS, `不明な section: ${e.section}`).toContain(e.section);
      expect(e.anchorId, e.fieldLabel).toMatch(/^field-[a-z0-9-]+$/);
      const key = `${e.section}/${e.fieldLabel}`;
      expect(seen.has(key), `重複: ${key}`).toBe(false);
      seen.add(key);
    }
  });

  describe.each(SECTION_IDS)("%s", (id) => {
    it("インデックスの anchorId がすべて DOM にある", async () => {
      await renderSection(id);
      for (const e of SETTINGS_SEARCH_INDEX.filter((x) => x.section === id)) {
        await vi.waitFor(
          () => expect(document.getElementById(e.anchorId), `${e.fieldLabel} (#${e.anchorId})`).not.toBeNull(),
          { timeout: 2000 },
        );
      }
    });

    it("DOM にある field- の id がすべてインデックスにある(アンカーだけ足してインデックスを忘れた場合)", async () => {
      await renderSection(id);
      await new Promise((r) => setTimeout(r, 50)); // 読み込み後に描画される項目を待つ
      const indexed = new Set(SETTINGS_SEARCH_INDEX.filter((x) => x.section === id).map((x) => x.anchorId));
      for (const el of document.querySelectorAll('[id^="field-"]')) {
        expect(indexed.has(el.id), `インデックスに無いアンカー: #${el.id}`).toBe(true);
      }
    });
  });
});
```

(MCP と CacheBackend は読み込み後に描画される。Step 4 で `invokeMock` に応答を設定する。)

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run src/ui/Settings.search.test.ts; echo "exit=$?"`
Expected: FAIL(「エントリが無い」が全セクションで出る)

- [ ] **Step 3: セクション別にアンカーとインデックスを足す(A: 見た目の設定)**

下表の「行」は現時点の行番号で、**開始タグの属性に `id` を足すだけ**なので行はずれない。まず該当行を読み、表の `fieldLabel` が画面の文言と一致するか確認する(違えば画面の文言を正とする)。

`LayoutSection.svelte`

| 行 | 要素 | anchorId | fieldLabel |
|---|---|---|---|
| 61 | `<div class="mb-3 flex flex-col …">`(UIモード) | `field-layout-ui-mode` | UIモード |
| 77 | 同(投稿欄の位置) | `field-layout-compose-position` | 投稿欄の位置 |
| 94 | 同(タブバーの位置) | `field-layout-tabbar-position` | タブバーの位置 |
| 111 | `<label …>`(新規カラムの既定幅) | `field-layout-column-width` | 新規カラムの既定幅(px, 220〜720) |
| 117 | `<label …>`(メディアサムネイル) | `field-layout-media-thumb-height` | メディアサムネイルの高さ上限(px, 80〜600) |

`MobileSection.svelte`: 30 行 `<label …>` → `field-mobile-haptics` / ハプティクス(振動)を有効にする

`AppearanceSection.svelte`

| 行 | 要素 | anchorId | fieldLabel | 備考 |
|---|---|---|---|---|
| 255 | `<div …>`(テーマ) | `field-appearance-theme` | テーマ | |
| 270 | 同 | `field-appearance-instance-ticker` | Instance Ticker（投稿元インスタンス表示） | |
| 289 | 同 | `field-appearance-nyaize` | 猫化 | |
| 308 | `<label …>` | `field-appearance-avatar-radius` | アイコンの丸み | |
| 325 | `<label …>`(`{#if !isMobilePlatform}` の中) | `field-appearance-ui-scale` | UIスケール | `desktopOnly: true` |
| 355 | `<div …>` | `field-appearance-presets` | プリセットテーマ | |
| 377 | 同 | `field-appearance-custom-themes` | カスタムテーマ | |
| 424 | 同 | `field-appearance-code-theme` | コードハイライトテーマ | |
| 462 | 同 | `field-appearance-syntax-themes` | カスタムシンタックステーマ | |
| 513 | 同 | `field-appearance-emoji-style` | 絵文字のスタイル | |
| 543 | `<label …>` | `field-appearance-low-bandwidth` | 低帯域幅モードを有効にする | |
| 554 | `<label …>` | `field-appearance-mfm-animation` | MFMアニメーション($[shake]等)を有効にする | |
| 564 | `<div …>` | `field-appearance-font` | フォント | |
| 590 | `<div …>`(カスタムCSS) | `field-appearance-custom-css` | カスタムCSS | |

(ラベルの `({avatarRadius}%)` のような動的な部分は `fieldLabel` に含めない。)

`BackgroundSection.svelte`: 152 行の `<div …>`(背景メディア)に `field-background-media`。次の項目は `{#if backgroundKind}` の中(背景未設定では描画されない)なので、**すべて同じ `field-background-media`** に寄せる: 背景メディア（画像/動画）/ 背景画像の配置方法 / 基準点 / 背景の暗さ / 背景のぼかし / カラムの不透明度。

- [ ] **Step 4: 続けて(B: 連携・データ・通知)**

`ExternalIntegrationSection.svelte`

| 行 | anchorId | fieldLabel |
|---|---|---|
| 100 `<div …>` | `field-external-search-engine` | MFM検索構文($[search]相当)で使う検索エンジン |
| 128 `<div …>` | `field-external-url-preview` | 投稿本文中のURLにリンクプレビューを表示する |
| 152 `<div …>` | `field-external-translate-engine` | 翻訳エンジン |
| 162 `<div …>` | `field-external-translate-lang` | 翻訳先言語 |

加えて: 128〜151 行のブロックを読み、プレビュー用プロキシ(summaly)などの入力が別にあれば、その画面上のラベルを同じ `field-external-url-preview` で登録する。`{#if translateEngine === "local"}` の中のローカル翻訳モデル(`LocalModelCard`)は「ローカル翻訳モデル」として `field-external-translate-engine` に寄せる。

`McpSection.svelte`(`{#if status}` の中=`getMcpStatus` の応答後に描画。ラベルは該当行を読んで画面の文言に合わせる)

| 行 | anchorId | fieldLabel(想定) |
|---|---|---|
| 153 `<label …>` | `field-mcp-enabled` | MCPサーバーを有効にする |
| 170 `<div …>` | `field-mcp-accounts` | 公開するアカウント |
| 186 `<label …>` | `field-mcp-port` | ポート(1024〜65535) |
| 199 `<div …>` | `field-mcp-endpoint` | エンドポイント |
| 209 `<div …>` | `field-mcp-token` | トークン |
| 235 `<div …>` | `field-mcp-snippet` | Claude Code に登録するコマンド |

テストでは、`invokeMock` に `get_mcp_status` の応答を設定してから描画する。応答の形は `frontend/src/bindings/tauri.gen.ts` の `McpStatus`(と `getMcpStatus` が invoke する コマンド名)を読んで作り、`enabled: true`(状態表示の行まで出る形)にする。`Settings.search.test.ts` の `renderSection` に `if (id === "mcp") invokeMock.mockImplementation(async (cmd) => (cmd === "get_mcp_status" ? MCP_STATUS : null))` を足す(`MCP_STATUS` はテスト内の定数)。

`DataSection.svelte` / `CacheBackendSettings.svelte`(どちらも `section: "data"`)

| ファイル・行 | anchorId | fieldLabel |
|---|---|---|
| Data 47 `<label …>` | `field-data-cache-max-notes` | ノートキャッシュの保持件数上限 |
| Data 51 | `field-data-cache-max-days` | ノートキャッシュの保持日数上限 |
| Data 55 | `field-data-cache-max-size` | ノートキャッシュのサイズ上限 |
| Data 65 | `field-data-startup-gap-fill` | 起動時のギャップ埋め |
| CacheBackend 96 `<h3 …>` | `field-data-cache-backend` | ノートキャッシュのバックエンド |

`CacheBackendSettings` の下の項目は、読み込み後・接続先の選択後にだけ出るので、すべて `field-data-cache-backend`(h3)に寄せて、それぞれの `fieldLabel` で登録する: SQLite / PostgreSQL / MySQL・MariaDB / ホスト / ポート / データベース名 / ユーザー名 / パスワード / TLS / CA 証明書(PEM)。(`fieldLabel` が他の項目と重ならないこと。重なる場合は「キャッシュ DB のホスト」のように区別する。)

`NotifySection.svelte`

| 行 | anchorId | fieldLabel |
|---|---|---|
| 39 `<label …>` | `field-notify-desktop` | デスクトップ通知を出す |
| 40 `<label …>` | `field-notify-sound` | 通知音を鳴らす |

「通知音の種類」(43 行、`{#if sound}` の中)は `field-notify-sound` に寄せて「通知音の種類」で登録する。

- [ ] **Step 5: 続けて(C: 読み上げ・NG・その他)**

`SpeechSection.svelte`

| 行 | anchorId | fieldLabel |
|---|---|---|
| 134 `<label …>` | `field-speech-enabled` | 読み上げを使う |
| 142 `<fieldset …>`(音声合成エンジン、143 行の `<legend>` の親) | `field-speech-engine` | 音声合成エンジン |
| 178 `<div …>` | `field-speech-voice` | 既定の声 |
| 192 `<label …>` | `field-speech-speed` | 話速 |
| 196 `<label …>` | `field-speech-volume` | 音量 |
| 201 `<div …>` | `field-speech-try` | 試し聞き |

エンジンの選択によって出る項目(外部エンジンの URL・接続テスト、内蔵エンジン `SpeechCoreSection` の取得・削除)は、`field-speech-engine` に寄せて、画面の文言で登録する: 音声合成エンジンの URL / 接続テスト / 内蔵の音声合成エンジン(VOICEVOX CORE)。

`MuteSection.svelte`: 41 → `field-mute-words` / NGワード、45 → `field-mute-users` / NGユーザ、49 → `field-mute-instances` / NGインスタンス

`KeysSection.svelte`: 94 行の `<div class="mb-2 flex items-center justify-between">` → `field-keys-bindings`、fieldLabel は「キー割り当て」「すべて既定に戻す」の2件(同じ anchorId)。

`AccountsSection.svelte`: 43 行の `<h3>` → `field-accounts-list`(アカウント一覧 / 既定に設定 / 再認証 / アカウントの削除)、87 行の `<div class="flex justify-start">` → `field-accounts-add`(アカウントを追加)。

`ReactionSection.svelte`: 90 行の `<h3>` → `field-reaction-pinned` / ピン留めする絵文字(絵文字ピッカーのピン留めタブ)

`AboutSection.svelte`: `<dt>` の4つ(58・68・71・77 行)→ `field-about-version`(バージョン)、`field-about-commit`(コミット)、`field-about-license`(ライセンス)、`field-about-repository`(リポジトリ)

`DeveloperSection.svelte`: 30 行 `<label …>` → `field-developer-file-logging` / 動作ログをファイルに残す(デバッグ用)

- [ ] **Step 6: `SETTINGS_SEARCH_INDEX` を書く**

Step 3〜5 の表を、`searchIndex.ts` の配列に転記する。並びは**ナビの順(アカウント → レイアウト → モバイル → 外観 → 背景 → リアクション → 外部連携 → MCP → データ → 通知 → 読み上げ → NG → キー操作 → Tsumugiについて → 開発者オプション)、セクション内は画面上の順**。形式:

```ts
export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [
  { section: "layout", fieldLabel: "UIモード", anchorId: "field-layout-ui-mode" },
  // …
  { section: "appearance", fieldLabel: "UIスケール", anchorId: "field-appearance-ui-scale", desktopOnly: true },
  // …
];
```

- [ ] **Step 7: 通ることを確認する**

Run: `cd frontend && npx vitest run src/ui/Settings.search.test.ts; echo "exit=$?"`
Expected: `exit=0`。落ちた場合、メッセージの `#<anchorId>` / `インデックスに無いアンカー` を見て、アンカーの付け忘れ・付け違いか、(非同期セクションなら)モックの不足かを切り分ける。テストが通らないからといって、インデックスから項目を外さない。

- [ ] **Step 8: 既存テストへの影響を確認する**

Run: `cd frontend && pnpm check; echo "check=$?"; pnpm lint; echo "lint=$?"; pnpm test; echo "test=$?"`
Expected: すべて `=0`(`id` の追加だけなので、既存の挙動・テストは変わらない)

- [ ] **Step 9: Commit**

```bash
git add frontend/src/ui/settings/searchIndex.ts frontend/src/ui/Settings.search.test.ts frontend/src/ui/settings/LayoutSection.svelte frontend/src/ui/settings/MobileSection.svelte frontend/src/ui/settings/AppearanceSection.svelte frontend/src/ui/settings/BackgroundSection.svelte frontend/src/ui/settings/ExternalIntegrationSection.svelte frontend/src/ui/settings/McpSection.svelte frontend/src/ui/settings/DataSection.svelte frontend/src/ui/settings/CacheBackendSettings.svelte frontend/src/ui/settings/NotifySection.svelte frontend/src/ui/settings/SpeechSection.svelte frontend/src/ui/settings/MuteSection.svelte frontend/src/ui/settings/KeysSection.svelte frontend/src/ui/settings/AccountsSection.svelte frontend/src/ui/settings/ReactionSection.svelte frontend/src/ui/settings/AboutSection.svelte frontend/src/ui/settings/DeveloperSection.svelte
git commit -m "feat(settings): 設定項目のアンカーと検索インデックスを追加 (#211)"
```

---

### Task 5: 検索 UI(デスクトップ)

**Files:**
- Create: `frontend/src/ui/settings/SettingsSearchBox.svelte`
- Create: `frontend/src/ui/settings/SettingsSearchResults.svelte`
- Modify: `frontend/src/ui/Settings.svelte`(スクリプトとテンプレート。モバイルの結果表示も同時に入れる=Task 6 のテストで確認)
- Test: `frontend/src/ui/Settings.search.test.ts`(後半を追記)

**Interfaces:**
- Consumes: `SETTINGS_SEARCH_INDEX`・`SearchEntry`(Task 2/4)、`searchSettings`(Task 2)、`jumpToField`・`cancelHighlight`(Task 3)、`SECTION_LABELS`(Task 1)
- Produces:
  - `SettingsSearchBox` の props: `query: string`(`$bindable`)、`activeIndex: number`(`$bindable`)、`results: readonly SearchEntry[]`、`onselect: (entry: SearchEntry) => void`
  - `SettingsSearchResults` の props: `results: readonly SearchEntry[]`、`activeIndex: number`、`onselect: (entry: SearchEntry) => void`
  - `data-testid`: `settings-search-input` / `settings-search-result`(各候補)/ `settings-search-empty`

- [ ] **Step 1: 失敗する UI テストを書く(`Settings.search.test.ts` に追記)**

ファイル先頭の import に `fireEvent` と `tick` を足す(`import { cleanup, fireEvent, render } from "@testing-library/svelte"; import { tick } from "svelte";`)。末尾に追記:

```ts
const { default: Settings } = await import("./Settings.svelte");
const { app } = await import("../lib/store.svelte");

function renderSettings() {
  return render(Settings, { props: { onclose: () => {}, onAddAccount: () => {}, onReauth: () => {} } });
}

async function type(input: HTMLElement, value: string) {
  await fireEvent.input(input, { target: { value } });
}

describe("設定の検索 UI(デスクトップ)", () => {
  const scrollSpy = vi.fn();
  beforeEach(() => {
    invokeMock.mockResolvedValue(null);
    Element.prototype.scrollIntoView = scrollSpy;
    scrollSpy.mockClear();
  });
  afterEach(() => {
    app.ui = { ...app.ui, developerOptionsEnabled: false };
  });

  it("入力するとナビのボタンの代わりに『項目名 + セクション名』の候補を出す", async () => {
    const { getByTestId, queryByTestId, getAllByTestId } = renderSettings();
    expect(queryByTestId("settings-tab-layout")).not.toBeNull();
    await type(getByTestId("settings-search-input"), "背景");
    expect(queryByTestId("settings-tab-layout")).toBeNull();
    const texts = getAllByTestId("settings-search-result").map((b) => b.textContent ?? "");
    expect(texts.some((t) => t.includes("背景メディア") && t.includes("背景"))).toBe(true);
  });

  it("空に戻すと通常のナビに戻る。空白だけでも戻る", async () => {
    const { getByTestId, queryByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "背景");
    await type(input, "   ");
    expect(queryByTestId("settings-tab-layout")).not.toBeNull();
    expect(queryByTestId("settings-search-result")).toBeNull();
  });

  it("一致が無ければ『見つかりませんでした』を出す", async () => {
    const { getByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "zzzz存在しない");
    expect(getByTestId("settings-search-empty").textContent).toContain("見つかりませんでした");
  });

  it("候補をクリックすると、そのセクションに切り替え、項目へスクロールし、検索欄を空にする", async () => {
    const { getByTestId, getAllByTestId, queryByTestId } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景メディア");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await tick();
    await vi.waitFor(() => expect(scrollSpy).toHaveBeenCalled());
    const el = document.getElementById("field-background-media");
    expect(el).not.toBeNull();
    expect(scrollSpy.mock.contexts[0]).toBe(el);
    expect(input.value).toBe("");
    expect(queryByTestId("settings-tab-layout")).not.toBeNull();
  });

  it("↓ で候補を移して Enter で選べる", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "ＮＧ");
    await fireEvent.keyDown(input, { key: "Enter" });
    await vi.waitFor(() => expect(scrollSpy).toHaveBeenCalled());
    expect((scrollSpy.mock.contexts[0] as HTMLElement).id).toMatch(/^field-mute-/);
  });

  it("日本語入力の変換中(isComposing)の Enter・Escape は無視する", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景");
    await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    await fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
    await fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    expect(scrollSpy).not.toHaveBeenCalled();
    expect(input.value).toBe("背景");
  });

  it("Escape で検索欄を空にする", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景");
    await fireEvent.keyDown(input, { key: "Escape" });
    expect(input.value).toBe("");
  });

  it("開発者オプション未解除なら、開発者オプションの項目を結果に出さない。解除すると出る", async () => {
    const r = renderSettings();
    await type(r.getByTestId("settings-search-input"), "動作ログ");
    expect(r.getByTestId("settings-search-empty")).not.toBeNull();
    cleanup();
    app.ui = { ...app.ui, developerOptionsEnabled: true };
    const r2 = renderSettings();
    await type(r2.getByTestId("settings-search-input"), "動作ログ");
    expect(r2.getAllByTestId("settings-search-result").length).toBeGreaterThan(0);
  });

  it("MCP の項目は、読み込み後に描画されてもその位置へ移動する", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd !== "get_mcp_status") return null;
      await new Promise((r) => setTimeout(r, 200)); // 応答が遅い
      return MCP_STATUS;
    });
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "ポート 1024");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(scrollSpy).toHaveBeenCalled(), { timeout: 2000 });
    expect((scrollSpy.mock.contexts[0] as HTMLElement).id).toBe("field-mcp-port");
  });
});
```

`beforeEach` を import に足す。`MCP_STATUS` は Task 4 Step 4 で定義した定数(ファイル上部に移して共有する)。

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run src/ui/Settings.search.test.ts -t "検索 UI"; echo "exit=$?"`
Expected: FAIL(`settings-search-input` が無い)

- [ ] **Step 3: `SettingsSearchResults.svelte` を作る**

```svelte
<script lang="ts">
  import { SECTION_LABELS } from "./sections";
  import type { SearchEntry } from "./searchIndex";

  let {
    results,
    activeIndex,
    onselect,
  }: {
    results: readonly SearchEntry[];
    activeIndex: number;
    onselect: (entry: SearchEntry) => void;
  } = $props();
</script>

{#if results.length === 0}
  <p class="m-0 px-2.5 py-2 text-sm text-muted-foreground" role="status" data-testid="settings-search-empty">
    見つかりませんでした
  </p>
{:else}
  <div id="settings-search-results" role="listbox" aria-label="設定の検索結果" class="flex flex-col gap-0.5">
    {#each results as r, i (r.section + "/" + r.fieldLabel)}
      <button
        type="button"
        role="option"
        tabindex="-1"
        id={`settings-search-option-${i}`}
        aria-selected={i === activeIndex}
        class="rounded-md px-2.5 py-2 text-left text-foreground hover:bg-background aria-selected:bg-background aria-selected:ring-2 aria-selected:ring-ring/50"
        data-testid="settings-search-result"
        onclick={() => onselect(r)}
      >
        <span class="block text-sm">{r.fieldLabel}</span>
        <span class="block text-xs text-muted-foreground">{SECTION_LABELS[r.section]}</span>
      </button>
    {/each}
  </div>
{/if}
```

- [ ] **Step 4: `SettingsSearchBox.svelte` を作る**

```svelte
<script lang="ts">
  import type { SearchEntry } from "./searchIndex";

  let {
    query = $bindable(""),
    activeIndex = $bindable(0),
    results,
    onselect,
  }: {
    query: string;
    activeIndex: number;
    results: readonly SearchEntry[];
    onselect: (entry: SearchEntry) => void;
  } = $props();

  const searching = $derived(query.trim() !== "");

  function onkeydown(e: KeyboardEvent) {
    // 日本語入力の変換中は、確定の Enter や取り消しの Escape を検索側で扱わない。
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === "ArrowDown" && results.length > 0) {
      e.preventDefault();
      activeIndex = Math.min(results.length - 1, activeIndex + 1);
    } else if (e.key === "ArrowUp" && results.length > 0) {
      e.preventDefault();
      activeIndex = Math.max(0, activeIndex - 1);
    } else if (e.key === "Enter" && results.length > 0) {
      e.preventDefault();
      onselect(results[Math.min(activeIndex, results.length - 1)]);
    } else if (e.key === "Escape" && query !== "") {
      // 入力があるときの Escape は検索欄を空にするだけ。モーダルは閉じない。
      e.preventDefault();
      e.stopPropagation();
      query = "";
    }
  }
</script>

<input
  type="text"
  role="combobox"
  aria-label="設定を検索"
  aria-expanded={searching && results.length > 0}
  aria-controls={searching && results.length > 0 ? "settings-search-results" : undefined}
  aria-activedescendant={searching && results.length > 0 ? `settings-search-option-${activeIndex}` : undefined}
  placeholder="設定を検索"
  autocomplete="off"
  spellcheck="false"
  class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-sm text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
  data-testid="settings-search-input"
  bind:value={query}
  oninput={() => (activeIndex = 0)}
  {onkeydown}
/>
```

- [ ] **Step 5: `Settings.svelte` のスクリプトに検索の状態を足す**

import を追加:

```ts
  import { onDestroy, tick } from "svelte";
  import SettingsSearchBox from "./settings/SettingsSearchBox.svelte";
  import SettingsSearchResults from "./settings/SettingsSearchResults.svelte";
  import { SETTINGS_SEARCH_INDEX, type SearchEntry } from "./settings/searchIndex";
  import { searchSettings } from "./settings/search";
  import { cancelHighlight, jumpToField } from "./settings/jumpToField";
```

`let active = …` の下に追加:

```ts
  // 設定の検索(Issue #211)。デスクトップに出ないタブ(モバイル専用・MCP・未解除の開発者オプション)と、
  // モバイルに無い項目(desktopOnly)は結果に出さない: 選んでも移動先が無いため。
  let query = $state("");
  let activeIndex = $state(0);
  const searching = $derived(query.trim() !== "");
  const visibleSections = $derived(new Set<SectionId>(nav.map((n) => n.id)));
  const results = $derived(
    searchSettings(
      SETTINGS_SEARCH_INDEX,
      query,
      (e) => visibleSections.has(e.section) && !(e.desktopOnly && isMobilePlatform),
    ),
  );

  async function selectResult(entry: SearchEntry) {
    active = entry.section;
    query = "";
    await tick();
    await jumpToField(entry.anchorId);
  }

  onDestroy(cancelHighlight);
```

- [ ] **Step 6: `Settings.svelte` のテンプレートを組み替える**

`{@render sections()}` を含む `<section>` と、その直前の `<svelte:element …>` ナビを、次の構造にする(`<Modal …>` と外側 2 つの `<div>`、`{#snippet sections()}` は変更しない)。

要点: ① ナビ列を `<div>`(枠)で包み、中に「検索入力」と「ナビ/タブ帯」を置く。枠の幅・罫線・sticky は枠に移す。② `<section>` の位置と種類は変えない(UI モード切替で本文を作り直さない、という既存コメントの制約)。③ モバイルで検索中は本文を**消さずに** `hidden` にする(未保存の入力を失わない)。

```svelte
      <div
        class={mobileUi
          ? "sticky -top-4 z-10 border-b border-border bg-background"
          : "flex w-40 flex-none flex-col overflow-hidden border-r border-border bg-muted"}
      >
        <div class={mobileUi ? "px-3 pt-2" : "px-2 pt-2.5"}>
          <SettingsSearchBox bind:query bind:activeIndex {results} onselect={selectResult} />
        </div>
        <svelte:element
          this={mobileUi ? "div" : "nav"}
          bind:this={stripEl}
          class={mobileUi
            ? "flex gap-1 overflow-x-auto px-3 py-2 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
            : "flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-2.5"}
          role={mobileUi ? "tablist" : undefined}
          data-testid={mobileUi ? "settings-tab-strip" : undefined}
        >
          {#if searching && !mobileUi}
            <SettingsSearchResults {results} {activeIndex} onselect={selectResult} />
          {:else}
            {#each nav as item (item.id)}
              <!-- 既存のボタン(変更なし) -->
            {/each}
          {/if}
        </svelte:element>
      </div>
      <section
        class={mobileUi ? "min-w-0 px-4 py-4" : "min-w-0 flex-1 overflow-y-auto px-5 py-[18px]"}
        data-testid="settings-section"
      >
        <!-- モバイルで検索中は、結果を本文の位置に出す。本文は消さず隠す(未保存の入力を失わないため)。 -->
        <div class={searching && mobileUi ? "hidden" : "contents"}>
          {@render sections()}
        </div>
        {#if searching && mobileUi}
          <SettingsSearchResults {results} {activeIndex} onselect={selectResult} />
        {/if}
      </section>
```

`<!-- 既存のボタン(変更なし) -->` の位置には、現行の `<button …>…{item.label}</button>`(153〜170 行)を**そのまま**入れる。Modal のコメントブロック(128〜137 行)の説明は、枠を足したことと検索のための `hidden` を、1〜2 文で追記する。

- [ ] **Step 7: Modal の Escape の扱いを確認する**

`frontend/src/ui/Modal.svelte` を読み、Escape を `window`/`document` のリスナーで処理しているか確認する。処理が検索入力の `keydown` より先に走る(capture など)ために、検索欄を空にする Escape でモーダルが閉じてしまう場合は、`SettingsSearchBox` の Escape で閉じないよう、Modal 側の条件(入力中の要素が検索欄なら閉じない等)を最小限で調整し、`Settings.search.test.ts` に「検索欄に入力があるときの Escape でも `onclose` が呼ばれない」テストを足す。バブリングで `stopPropagation` が効くなら変更不要。

- [ ] **Step 8: 通ることを確認する**

Run: `cd frontend && npx vitest run src/ui/Settings.search.test.ts src/ui/Settings.test.ts src/ui/Settings.mobile.test.ts; echo "exit=$?"; pnpm check; echo "check=$?"; pnpm lint; echo "lint=$?"`
Expected: すべて `=0`

- [ ] **Step 9: Commit**

```bash
git add frontend/src/ui/settings/SettingsSearchBox.svelte frontend/src/ui/settings/SettingsSearchResults.svelte frontend/src/ui/Settings.svelte frontend/src/ui/Settings.search.test.ts
git commit -m "feat(settings): 設定画面に検索欄と候補一覧を追加 (#211)"
```

(Step 7 で `Modal.svelte` を変えた場合は、それも `git add` する。)

---

### Task 6: モバイルの検証と `desktopOnly` の整合

実装は Task 5 のテンプレートに含まれている。ここは android 固定のモックで、モバイルの結果表示と、`desktopOnly` の宣言が実際の DOM と合っていることをテストで固定する。

**Files:**
- Test: `frontend/src/ui/Settings.search.mobile.test.ts`(新規)

**Interfaces:**
- Consumes: Task 4 のインデックス、Task 5 の UI

- [ ] **Step 1: テストを書く**

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";

// isMobilePlatform はモジュール読み込み時に決まるので、android 固定のモックで別ファイルにしている。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "android" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("9.9.9") }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: Settings } = await import("./Settings.svelte");
const { default: AppearanceSection } = await import("./settings/AppearanceSection.svelte");
const { SETTINGS_SEARCH_INDEX } = await import("./settings/searchIndex");

const scrollSpy = vi.fn();
beforeEach(() => {
  Element.prototype.scrollIntoView = scrollSpy;
  scrollSpy.mockClear();
});
afterEach(() => cleanup());

function renderSettings() {
  return render(Settings, { props: { onclose: () => {}, onAddAccount: () => {}, onReauth: () => {} } });
}
async function type(input: HTMLElement, value: string) {
  await fireEvent.input(input, { target: { value } });
}

describe("設定の検索(モバイル)", () => {
  it("検索中もタブ帯は残り、結果は本文の位置に出る。本文は消えずに隠れる", async () => {
    const { getByTestId, queryByTestId } = renderSettings();
    const section = getByTestId("settings-section");
    const before = section.querySelector("h3")?.textContent; // 初期タブ(通知)の本文
    expect(before).toBeTruthy();
    await type(getByTestId("settings-search-input"), "背景");
    expect(queryByTestId("settings-tab-strip")).not.toBeNull();
    expect(section.querySelectorAll('[data-testid="settings-search-result"]').length).toBeGreaterThan(0);
    expect(section.querySelector("h3")).not.toBeNull(); // 本文は DOM に残る
    expect(section.querySelector(".hidden h3")).not.toBeNull(); // 隠されている
  });

  it("結果を選ぶとそのセクションに切り替わり、項目へスクロールし、本文が戻る", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "背景メディア");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(scrollSpy).toHaveBeenCalled());
    expect((scrollSpy.mock.contexts[0] as HTMLElement).id).toBe("field-background-media");
    expect(getByTestId("settings-section").querySelector(".hidden")).toBeNull();
  });

  it("モバイルに無い MCP と UIスケール(desktopOnly)は結果に出ない", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "MCP");
    expect(getByTestId("settings-search-empty")).not.toBeNull();
    await type(input, "UIスケール");
    expect(getByTestId("settings-search-empty")).not.toBeNull();
  });

  it("desktopOnly のエントリは、モバイルでは実際に DOM に無い(宣言と実装のずれを検出)", () => {
    render(AppearanceSection);
    const desktopOnly = SETTINGS_SEARCH_INDEX.filter((e) => e.desktopOnly);
    expect(desktopOnly.length).toBeGreaterThan(0);
    for (const e of desktopOnly) expect(document.getElementById(e.anchorId), e.fieldLabel).toBeNull();
  });

  it("モバイル専用のハプティクスは結果に出る", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "ハプティクス");
    expect(getAllByTestId("settings-search-result").length).toBe(1);
  });
});
```

- [ ] **Step 2: 実行する**

Run: `cd frontend && npx vitest run src/ui/Settings.search.mobile.test.ts; echo "exit=$?"`
Expected: `exit=0`。モバイルの UI 切替が `uiMode: "auto"` で true にならずテストが落ちる場合は、`Settings.test.ts` / `store.svelte.ts` の `useMobileUi` の条件を読み、`app.ui = { ...app.ui, uiMode: "mobile" }` を `beforeEach` に足す。

- [ ] **Step 3: 全体を確認する**

Run: `cd frontend && pnpm check; echo "check=$?"; pnpm lint; echo "lint=$?"; pnpm test; echo "test=$?"`
Expected: すべて `=0`

- [ ] **Step 4: Commit**

```bash
git add frontend/src/ui/Settings.search.mobile.test.ts
git commit -m "test(settings): モバイルの設定検索とdesktopOnlyの整合を確認 (#211)"
```

---

### Task 7: ドキュメントと実画面の確認

**Files:**
- Modify: `docs/guide/user-guide.md`(設定の節に1段落)
- Modify: `CLAUDE.md`(`frontend/src layout` の節に1行)
- Modify: `docs/design/style-guide.md` §9(項目追加時にインデックスも足す、を1文)

- [ ] **Step 1: ユーザーガイドに追記する**

`grep -n '設定' docs/guide/user-guide.md | head -20` で設定画面の説明の節を探し、その節に次の趣旨を1段落で足す(既存の文体に合わせる): 設定画面の左上(スマホでは上部)の検索欄に項目名を入れると、該当する項目が一覧に出る。選ぶとその項目へ移動して、一瞬枠で示される。Esc で検索欄を空にできる。

- [ ] **Step 2: CLAUDE.md と style-guide を更新する**

`CLAUDE.md` の `### frontend/src layout` の `ui/` の行の下に、1行で足す:

```
- `ui/settings/searchIndex.ts` — 設定画面の検索インデックス(Issue #211、設計は `docs/superpowers/specs/2026-12-07-issue-211-settings-search-design.md`)。**設定項目を足す・消す・名前を変えるときは、項目に `id="field-…"` を付け、ここにも登録する**(手順はファイル先頭のコメント。`Settings.search.test.ts` がアンカーとの食い違いを検出するが、アンカーもインデックスも足し忘れた場合は検出できない)。
```

`docs/design/style-guide.md` §9 の「新しい設定項目を追加する際は…」の文に、`searchIndex.ts` への登録も要る旨を1文足す。

- [ ] **Step 3: 全テストを通す**

Run: `cd frontend && pnpm check; echo "check=$?"; pnpm lint; echo "lint=$?"; pnpm test; echo "test=$?"`
Expected: すべて `=0`

- [ ] **Step 4: Commit(ドキュメント)**

```bash
git add docs/guide/user-guide.md CLAUDE.md docs/design/style-guide.md
git commit -m "docs: 設定画面の検索の説明と項目追加の手順を書く (#211)"
```

- [ ] **Step 5: 実画面で確認する(単体テストの代わりにしない)**

メモリの手順に従う: 利用者の実画面(Wayland)に出さないため、**Xvfb 越し**で行い、`WAYLAND_DISPLAY` も unset する。`e2e/README.md` の使い捨て wdio spec(Compose の Misskey + 8443)か、debug bridge(隔離した短い XDG パス + `dbus-run-session`)で、ビルドしたアプリを起動して画像を撮り、**自分で見る**。起動した `cargo tauri dev` などのプロセスは、完了前に正確な PID で止める(`pkill` は使わない)。確認項目:

  1. デスクトップ幅: 入力 → 候補(2行、セクション名つき)→ クリック → セクション切替・スクロール・枠の強調(約1.5秒で消える)。Enter / ↑↓ / Escape。空に戻すと通常のナビ。マッチなしの文言。
  2. 条件付き項目: 背景を未設定のまま「基準点」を検索 → 「背景メディア」へ着地する。
  3. MCP の項目: 検索で選ぶと、読み込み後にその位置へ着地する(要素が出るまで待てているか)。
  4. モバイル UI(`uiMode` をモバイルに): タブ帯が残る、検索中は結果が本文の位置に出る、選ぶと戻る、sticky の枠がスクロールで崩れない、`SaveBar` の sticky が検索の追加前と同じに効く。
  5. 日本語入力(IME)で、変換中の Enter が候補を選んでしまわないか。(自動化できないので、利用者に確認を頼む項目として報告する)
  6. 強調の枠が、項目の幅・角丸で自然に見えるか(`outline-offset: 4px` が隣の項目に被らないか)。

結果(確認できたもの・できなかったもの)を、そのまま報告する。

---

## Self-Review(計画の作成者が実施)

**1. Spec coverage**

| spec | 対応 |
|---|---|
| §2 `sections.ts`、`SECTION_LABELS`、`SearchEntry`、条件付きは親へ、`DataSection`+`CacheBackend` は `data`、非表示タブを除外 | Task 1, 2, 4(表)、5(`visibleSections`) |
| §3 アンカー(外側の要素に `id`) | Task 4 |
| §4 NFKC・AND・インデックス順・マッチなし・スクロール | Task 2, 5(結果は `overflow-y-auto` のナビ内) |
| §5 デスクトップ(入力・キー操作・2行の候補・aria) | Task 5 |
| §5 モバイル(タブ帯の上に入力、本文の位置に結果) | Task 5 のテンプレート、Task 6 |
| §5 選択時の動作 1〜5(`tick`、`scrollIntoView`、reduced-motion、強調、空に戻す) | Task 3, 5 |
| §6 テスト 1〜5(+残るリスクの緩和: ファイル先頭コメント・CLAUDE.md・各セクション1件以上) | Task 4, 5, 6, 7 |
| §8 検証(check / lint / test、実画面) | Task 7 Step 3, 5 |
| §9 順序 | Task 1 → 2 →(3)→ 4 → 5 → 6 → 7 |
| §1 スコープ外(#212、値の検索、あいまい検索) | Global Constraints |

**2. Placeholder scan:** Task 4 の MCP のラベルは「想定」で、実装時にファイルの画面文言に合わせる指示を書いた(ラベルは画面から読めるため、推測のまま確定しない)。`MCP_STATUS` の中身は `McpStatus` 型から作る指示で、コマンド名・形はコードで確定する。CacheBackend / Speech / ExternalIntegration の「寄せる項目」は、画面上の文言を読んで登録する指示にした。これらは実装時に確認すべき事実で、設計の穴ではない。

**3. Type consistency:** `SectionId` / `SECTION_LABELS`(Task 1)、`SearchEntry { section, fieldLabel, anchorId, desktopOnly? }` と `SETTINGS_SEARCH_INDEX`(Task 2)、`searchSettings(index, query, isVisible)`(Task 2)、`jumpToField(anchorId, opts?)` / `cancelHighlight()` / `HIGHLIGHT_CLASS`(Task 3)、`SettingsSearchBox` の `query` / `activeIndex` / `results` / `onselect`、`SettingsSearchResults` の `results` / `activeIndex` / `onselect`(Task 5)は、各タスクで同じ名前・型を使っている。`data-testid`(`settings-search-input` / `settings-search-result` / `settings-search-empty`)は Task 5 の実装とテスト、Task 6 のテストで一致。

**4. Review Focus:** 1 → Task 3(遅れて現れる要素)・Task 5(MCP の遅い応答)、2 → Task 5(`isComposing` / 229)、3 → Task 2(空白・記号・全角)、4 → Task 2・5・6、5 → Task 3(連続移動・`cancelHighlight`)。`onDestroy(cancelHighlight)` は Task 5 Step 5 にある(単体の自動テストは無い: コンポーネントの破棄後のタイマーは `cancelHighlight` のテストで足りる)。
