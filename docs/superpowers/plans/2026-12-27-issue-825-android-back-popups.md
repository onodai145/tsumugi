# Android のポップアップを戻る操作で閉じる 実装計画(Issue #825)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** スマホの画面でポップアップを開いたまま戻る操作をすると、そのポップアップだけが閉じる。

**Architecture:** `lib/modalHistory.ts` を「積んでいる段数を合わせる」方式に書き換え、閉じる順番に依存しないようにする。そのうえで、共通の Svelte アクション `closeOnBack` を各ポップアップの要素に付ける。

**Tech Stack:** Svelte 5、TypeScript、Vitest(jsdom)、@testing-library/svelte

**Spec:** `docs/superpowers/specs/2026-12-27-issue-825-android-back-popups-design.md`

## Global Constraints

- `pushModalHistory(onclose: () => void): () => void` の型は変えない。
- PC の画面(`app.useMobileUi()` が false)の動きは変えない。
- `history.state` は `{ tsumugiModal: 段数 }`。`go` は同時に 1 つだけ。
- 文言は足さない(`messages/ja.json` は変えない)。
- コミットは件名 1 行(Conventional Commits)と `Co-Authored-By` だけ。`--no-verify` は使わない。失敗したら再試行せず報告する。
- ブランチは `fix/issue-825-android-back-popups`。`packaging/aur/` などの作業ツリーの未コミットの変更は、コミットに含めない。
- `npx vitest run <path>` で 1 ファイルを実行する(`pnpm test -- <path>` は全部走る)。`npx` と `pnpm` は `frontend/` で、`git` はリポジトリのルートで実行する(コミットのコマンドのパスはルートからの相対)。

## Review Focus

利用者に影響しやすい順。どれも該当するタスクにテストがある。

1. 同じポップアップを何度も開閉しても、履歴の段が増えない(Task 1)。
2. ポップアップを開いたまま親が消える(ストリーミングで削除されたノートなど)と、履歴が残らない(Task 4)。
3. 何も表示していない Renote の一覧が、戻る操作を 1 回食わない(Task 4)。
4. 開いたまま UI モードが PC に変わっても、積んだ分は戻る(Task 2)。
5. WebView の再読み込みで段が残っていても、閉じる対象を取り違えない(Task 1)。

---

### Task 1: `modalHistory` を段数を合わせる方式にする

**Files:**
- Modify: `frontend/src/lib/modalHistory.ts`(全体を置き換え)
- Test: `frontend/src/lib/modalHistory.test.ts`
- Test: `frontend/src/ui/settings/PluginEditor.test.ts`(戻る 2 回のテスト)

**Interfaces:**
- Produces: `pushModalHistory(onclose: () => void): () => void`(型は今のまま)。下の画面を先に `release` しても、上の画面は閉じない。

- [ ] **Step 1: テストを書き換える・足す**

`frontend/src/lib/modalHistory.test.ts` の `open()` の下に、段数を読む関数を足す。

```ts
const depth = () => (history.state as { tsumugiModal?: number } | null)?.tsumugiModal ?? 0;
```

次の 2 件は削除する: 「閉じた直後に開いたモーダルのpushは、履歴を戻す操作の完了まで遅延される」、「history.goがpopstateを起こさなくても、一定時間後に遅延pushが再開する」。

`describe` の末尾に足す。

```ts
  it("下の画面を閉じても上の画面は開いたままで、戻るで上の画面が閉じる", async () => {
    const start = depth();
    const a = open();
    const b = open();
    a.release();
    await settle();
    expect(b.onclose).not.toHaveBeenCalled();
    expect(depth()).toBe(start + 1);
    history.back();
    await settle();
    expect(b.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).not.toHaveBeenCalled();
  });

  it("同じタイミングで閉じてから開くと、履歴は動かず、戻るで新しい画面が閉じる", async () => {
    const a = open();
    const go = vi.spyOn(history, "go");
    const push = vi.spyOn(history, "pushState");
    a.release();
    const b = open();
    await settle();
    expect(go).not.toHaveBeenCalled();
    expect(push).not.toHaveBeenCalled();
    history.back();
    await settle();
    expect(b.onclose).toHaveBeenCalledTimes(1);
  });

  it("履歴の移動中にさらに閉じたり開いたりしても、次の go は待たせて、着地後に段数が合う", async () => {
    const start = depth();
    const a = open();
    const b = open();
    const c = open();
    c.release();
    await flushMicrotasks(); // go(-1) を発行した
    const go = vi.spyOn(history, "go");
    b.release();
    const d = open();
    await flushMicrotasks();
    expect(go).not.toHaveBeenCalled();
    await settle();
    expect(depth()).toBe(start + 2);
    expect(d.onclose).not.toHaveBeenCalled();
    history.back();
    await settle();
    expect(d.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).not.toHaveBeenCalled();
  });

  it("履歴の移動中に利用者が戻っても、残った画面が閉じる", async () => {
    vi.spyOn(history, "go").mockImplementation(() => {});
    const a = open();
    const b = open();
    b.release();
    await flushMicrotasks(); // go(-1) は発行したが、まだ着地していない
    history.back(); // go の着地の代わり
    await settle();
    expect(a.onclose).not.toHaveBeenCalled();
    history.back(); // 利用者の戻る
    await settle();
    expect(a.onclose).toHaveBeenCalledTimes(1);
    expect(b.onclose).not.toHaveBeenCalled();
  });

  it("onclose が閉じるのを断っても(release しない)、余分に積まない", async () => {
    const start = depth();
    const a = open();
    history.back();
    await settle();
    const b = open();
    expect(depth()).toBe(start + 1);
    history.back();
    await settle();
    expect(b.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).toHaveBeenCalledTimes(1);
  });

  it("開閉を繰り返しても履歴の段は増えない", async () => {
    const start = depth();
    for (let i = 0; i < 3; i++) {
      const byBack = open();
      history.back();
      await settle();
      byBack.release();
      open().release();
      await settle();
    }
    expect(depth()).toBe(start);
  });

  it("読み込み前の段が残っていればそこを起点にし、それより下に戻ったら起点を下げる", async () => {
    history.pushState({ tsumugiModal: 5 }, "");
    vi.resetModules();
    mod = await import("./modalHistory");
    const a = open();
    expect(depth()).toBe(6);
    history.back();
    await settle();
    expect(a.onclose).toHaveBeenCalledTimes(1);
    history.replaceState(null, "");
    window.dispatchEvent(new PopStateEvent("popstate", { state: null }));
    open();
    expect(depth()).toBe(1);
  });

  // このテストは最後に置く。移動中のままのモジュールが popstate を受けると、後のテストで go を出しうる。
  it("history.go が popstate を起こさなくても、一定時間後に足りない分を積む", async () => {
    vi.useFakeTimers();
    vi.spyOn(history, "go").mockImplementation(() => {});
    const a = open();
    a.release();
    await flushMicrotasks();
    const push = vi.spyOn(history, "pushState");
    open();
    open();
    expect(push).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1500);
    expect(push).toHaveBeenCalledTimes(1);
  });
```

`frontend/src/ui/settings/PluginEditor.test.ts` の「モバイルで、戻る操作を 2 回しても確認が出る」を置き換える。ファイル先頭の `await import` の並びに `const { pushModalHistory } = await import("../../lib/modalHistory");` を足す。

```ts
  it("モバイルで、戻る操作を 2 回しても確認が出て、下の画面は閉じない", async () => {
    const before = app.ui.uiMode;
    app.ui.uiMode = "mobile";
    const settle = () => new Promise<void>((r) => setTimeout(r, 30));
    const below = vi.fn(); // 下の設定画面の代わり
    const releaseBelow = pushModalHistory(below);
    try {
      const { findByText, queryByText, getAllByRole, onclose } = open();
      type("changed");
      history.back();
      await findByText("破棄する");
      const confirm = getAllByRole("dialog").at(-1)!;
      await fireEvent.click(within(confirm).getByText("キャンセル"));
      await waitFor(() => expect(queryByText("破棄する")).toBeNull());
      await settle();
      history.back();
      await findByText("破棄する");
      expect(onclose).not.toHaveBeenCalled();
      expect(below).not.toHaveBeenCalled();
    } finally {
      cleanup();
      releaseBelow();
      app.ui.uiMode = before;
      await settle();
    }
  });
```

- [ ] **Step 2: 失敗を確かめる**

Run: `npx vitest run src/lib/modalHistory.test.ts`
Expected: FAIL。少なくとも「下の画面を閉じても上の画面は開いたまま」(`b.onclose` が呼ばれる)と「同じタイミングで閉じてから開く」(`go` が呼ばれる)が失敗する。

- [ ] **Step 3: `modalHistory.ts` を書き換える**

```ts
// モバイルの戻る操作で閉じる画面の履歴管理(Issue #450、#825)。
//
// 開いている画面を開いた順の一覧(live)で持ち、履歴の段数を「起点 + 件数」に合わせる。
// history.state には段数を入れる。戻る操作(Android WebViewではgoBack→popstate)では、
// 着地した段数より上の画面を閉じる。件数の増減は数えず state の段数を読むので、
// WebViewが履歴を飛ばしても取りこぼさない。
//
// 段数だけを合わせるので、下の画面を先に閉じても上の画面は閉じない。同じタイミングの
// 「閉じる → 開く」は履歴を動かさず、前の段を引き継ぐ。
// 閉じたときの合わせ込みはマイクロタスクでまとめ、history.go() は同時に 1 つしか出さない
// (移動は非同期で、完了前の pushState は後から来る移動に消される)。

type Entry = { onclose: () => void; reflected: boolean };

// popstate が来ないまま履歴の移動待ちで固まらないための猶予(ms)
const GO_TIMEOUT_MS = 1000;

const live: Entry[] = [];
let inFlight = false;
let goTimer: ReturnType<typeof setTimeout> | undefined;
let syncScheduled = false;

function depthOf(state: unknown): number {
  return (state as { tsumugiModal?: number } | null)?.tsumugiModal ?? 0;
}

// 再読み込み前に積んだ段が残っていれば、その上から数える。
let base = typeof window !== "undefined" ? depthOf(history.state) : 0;

// reflected は「履歴の段数がその画面の位置まで届いた」印。届く前の画面は popstate で閉じない。
function markReflected() {
  for (const entry of live) entry.reflected = true;
}

function sync() {
  if (inFlight) return;
  const current = depthOf(history.state);
  if (current < base) base = current;
  const target = base + live.length;
  if (current > target) {
    inFlight = true;
    goTimer = setTimeout(onGoTimeout, GO_TIMEOUT_MS);
    history.go(target - current);
    return;
  }
  for (let d = current + 1; d <= target; d++) history.pushState({ tsumugiModal: d }, "");
  markReflected();
}

function onGoTimeout() {
  inFlight = false;
  // go はやり直さない(popstate が来ない環境で繰り返さない)。足りない分だけ積む。
  if (depthOf(history.state) > base + live.length) markReflected();
  else sync();
}

function scheduleSync() {
  if (syncScheduled) return;
  syncScheduled = true;
  queueMicrotask(() => {
    syncScheduled = false;
    sync();
  });
}

function onPopState(e: PopStateEvent) {
  const landed = depthOf(e.state);
  if (landed < base) base = landed;
  const wasInFlight = inFlight;
  inFlight = false;
  clearTimeout(goTimer);
  // 着地した段数より上の画面は履歴から外れている。onclose より先に一覧から抜く
  // (あとから呼ばれる release は何もしない。onclose が閉じるのを断っても戻さない)。
  const keep = landed - base;
  const closing = live.filter((entry, i) => i >= keep && entry.reflected);
  for (const entry of closing) live.splice(live.indexOf(entry), 1);
  for (const entry of closing.reverse()) entry.onclose();
  if (wasInFlight) sync();
}

if (typeof window !== "undefined") {
  window.addEventListener("popstate", onPopState);
}

/// 画面の表示開始時に呼ぶ。戻り値のreleaseは、画面が閉じられたとき(アンマウント時)に呼ぶ。
export function pushModalHistory(onclose: () => void): () => void {
  const entry: Entry = { onclose, reflected: false };
  live.push(entry);
  // 合わせ込みの待ちがあれば、そこでまとめて合わせる。
  if (!syncScheduled) sync();

  return () => {
    const i = live.indexOf(entry);
    if (i < 0) return;
    live.splice(i, 1);
    scheduleSync();
  };
}
```

- [ ] **Step 4: 通ることを確かめる**

Run: `npx vitest run src/lib/modalHistory.test.ts src/ui/settings/PluginEditor.test.ts src/ui/Modal.test.ts src/ui/ConfirmDialog.test.ts src/ui/NoteMenu.test.ts src/ui/ReportUserDialog.test.ts src/render/MediaViewer.test.ts`
Expected: すべて PASS。失敗した場合は、テストの期待を変える前に、原因が実装かを確かめる。

- [ ] **Step 5: コミット**

```bash
git add frontend/src/lib/modalHistory.ts frontend/src/lib/modalHistory.test.ts frontend/src/ui/settings/PluginEditor.test.ts
git commit -m "fix: 下の画面を先に閉じると上の画面まで閉じる履歴管理を直す (#825)

Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>"
```

---

### Task 2: `closeOnBack` アクションと、単独のポップアップ 7 か所

**Files:**
- Create: `frontend/src/lib/closeOnBack.ts`
- Create: `frontend/src/ui/popupBack.test.ts`
- Modify: `frontend/src/ui/AppMenu.svelte`、`Dropdown.svelte`、`VisibilitySelect.svelte`、`ReactionAcceptanceSelect.svelte`、`AccountSelect.svelte`、`Column.svelte`、`Backstage.svelte`

**Interfaces:**
- Consumes: `pushModalHistory`(Task 1)
- Produces: `closeOnBack(node: HTMLElement, close: () => void): { destroy?: () => void }`(`use:closeOnBack={() => ...}`)

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/ui/popupBack.test.ts`:

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import { app } from "../lib/store.svelte";
import type { GroupView, TabView } from "../lib/store.svelte";
import { pushModalHistory } from "../lib/modalHistory";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const { default: AppMenu } = await import("./AppMenu.svelte");
const { default: Dropdown } = await import("./Dropdown.svelte");
const { default: VisibilitySelect } = await import("./VisibilitySelect.svelte");
const { default: ReactionAcceptanceSelect } = await import("./ReactionAcceptanceSelect.svelte");
const { default: AccountSelect } = await import("./AccountSelect.svelte");
const { default: Column } = await import("./Column.svelte");
const { default: Backstage } = await import("./Backstage.svelte");

const account = {
  id: "a1",
  host: "misskey.io",
  username: "me",
  userId: "u9",
  displayName: "Me",
  avatarUrl: null,
  instance: null,
} as unknown as (typeof app.accounts)[number];

const settle = () => new Promise<void>((r) => setTimeout(r, 30));
async function back() {
  history.back();
  await settle();
}

const $ = (selector: string) => document.querySelector<HTMLElement>(selector);

/// ポップアップの下にある画面の代わり。ポップアップが履歴に登録していなければ、戻るはここに届く。
let below: ReturnType<typeof vi.fn<() => void>>;
let releaseBelow: () => void;

/// ポップアップを開いた状態で呼ぶ。戻るでポップアップだけが閉じ、次の戻るが下の画面に届く
/// (余分な履歴が残っていない)ことを確かめる。
async function expectClosedByBack(popup: () => Element | null) {
  await waitFor(() => expect(popup()).not.toBeNull());
  await settle();
  await back();
  expect(popup()).toBeNull();
  expect(below).not.toHaveBeenCalled();
  await back();
  expect(below).toHaveBeenCalledTimes(1);
}

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation((cmd: string) =>
    Promise.resolve(/^list_|emoji|^get_user_notes$|^get_note_(reactions|renotes)$/.test(cmd) ? [] : null),
  );
  app.ui = { ...app.ui, uiMode: "mobile" };
  app.accounts = [account];
  below = vi.fn();
  releaseBelow = pushModalHistory(below);
});

afterEach(async () => {
  cleanup();
  releaseBelow();
  app.ui = { ...app.ui, uiMode: "auto" };
  app.accounts = [];
  await settle();
  vi.restoreAllMocks();
});

const options = [
  { value: "a", label: "A" },
  { value: "b", label: "B" },
];

describe("戻る操作でポップアップを閉じる(Issue #825)", () => {
  it("アプリメニュー", async () => {
    const r = render(AppMenu, { onAddColumn: vi.fn(), onOpenSearch: vi.fn(), onOpenSettings: vi.fn() });
    await fireEvent.click(r.getByTestId("app-menu-trigger"));
    await expectClosedByBack(() => $('[data-testid="app-menu-open-settings"]'));
  });

  it("汎用の選択", async () => {
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await expectClosedByBack(() => $('[data-testid="dd-option-b"]'));
  });

  it("公開範囲", async () => {
    const r = render(VisibilitySelect, { value: "public" });
    await fireEvent.click(r.getByTitle("公開範囲: 公開"));
    await expectClosedByBack(() => $('[role="listbox"]'));
  });

  it("リアクションの受け付け", async () => {
    const r = render(ReactionAcceptanceSelect, { value: "all" });
    await fireEvent.click(r.getByTitle("リアクション受け入れ: 全て"));
    await expectClosedByBack(() => $('[role="listbox"]'));
  });

  it("アカウントの選択", async () => {
    const r = render(AccountSelect, { value: "a1", accounts: [account] });
    await fireEvent.click(r.getByTestId("account-select-trigger"));
    await expectClosedByBack(() => $('[data-testid="account-select-option-a1"]'));
  });

  it("カラムの「…」メニュー", async () => {
    const tab = {
      id: "t1",
      accountId: "a1",
      kind: { type: "home" },
      title: "ホーム",
      customTitle: "t1",
      filter: { kind: "none" },
      notifyDesktop: false,
      notifySound: false,
      notifySoundChoice: "",
      notes: [],
      notifications: [],
      state: "connected",
      loadingMore: false,
      gapMarker: null,
      fillingGap: false,
      epoch: 0,
      selectedNoteId: null,
      selectionMoveSeq: 0,
    } as unknown as TabView;
    const group: GroupView = { id: "g1", width: 300, auto: false, tabs: [tab], activeTabId: "t1" };
    const r = render(Column, {
      group,
      onAddTab: vi.fn(),
      onEditTab: vi.fn(),
      onEditGroup: vi.fn(),
      onSplitDown: vi.fn(),
      onSplitRight: vi.fn(),
    });
    await fireEvent.click(r.getByTitle("メニュー"));
    await expectClosedByBack(() => $('[role="menu"]'));
  });

  it("操作ログ", async () => {
    const r = render(Backstage, { onReauth: vi.fn() });
    await fireEvent.click(r.getByTitle("操作ログ (Backstage)"));
    await expectClosedByBack(() => r.queryByText("メトリクス"));
  });

  it("メニューから開いた画面は開いたままで、戻るで閉じる", async () => {
    const settingsClose = vi.fn();
    let releaseSettings = () => {};
    const r = render(AppMenu, {
      onAddColumn: vi.fn(),
      onOpenSearch: vi.fn(),
      // メニューが消えるより先に積む(順番がいちばん悪い場合)。
      onOpenSettings: () => (releaseSettings = pushModalHistory(settingsClose)),
    });
    await fireEvent.click(r.getByTestId("app-menu-trigger"));
    await settle();
    await fireEvent.click(r.getByTestId("app-menu-open-settings"));
    await settle();
    expect(settingsClose).not.toHaveBeenCalled();
    await back();
    expect(settingsClose).toHaveBeenCalledTimes(1);
    expect(below).not.toHaveBeenCalled();
    releaseSettings();
  });

  it("開いたまま UI が PC に変わっても、閉じたら積んだ分が戻る", async () => {
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await settle();
    app.ui = { ...app.ui, uiMode: "desktop" };
    await fireEvent.click(r.getByTestId("dd-option-b"));
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });

  it("PC の画面では履歴を積まない", async () => {
    app.ui = { ...app.ui, uiMode: "desktop" };
    const push = vi.spyOn(history, "pushState");
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await settle();
    expect(push).not.toHaveBeenCalled();
  });
});
```

- [ ] **Step 2: 失敗を確かめる**

Run: `npx vitest run src/ui/popupBack.test.ts`
Expected: 各ポップアップの 7 件が FAIL(戻る操作のあともポップアップが残る)。

- [ ] **Step 3: アクションを書く**

`frontend/src/lib/closeOnBack.ts`:

```ts
import { pushModalHistory } from "./modalHistory";
import { app } from "./store.svelte";

/// ポップアップの `{#if}` の中の要素に付ける(Issue #825)。要素がある間、モバイルの戻る操作で
/// `close` を呼ぶ。UI の種類は要素ができたときにだけ見る。
export function closeOnBack(_node: HTMLElement, close: () => void) {
  if (!app.useMobileUi()) return {};
  return { destroy: pushModalHistory(close) };
}
```

- [ ] **Step 4: 7 か所に付ける**

各ファイルの `<script>` に import を足す(`ui/` の直下なのでパスは同じ)。

```ts
  import { closeOnBack } from "../lib/closeOnBack";
```

`AppMenu.svelte`、`Dropdown.svelte`、`VisibilitySelect.svelte`、`ReactionAcceptanceSelect.svelte`、`AccountSelect.svelte` は、重ね合わせの 1 行を次にする。

```svelte
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (open = false)} onclick={() => (open = false)} role="presentation">
```

`Column.svelte`:

```svelte
    <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (menuOpen = false)} onclick={() => (menuOpen = false)} role="presentation">
```

`Backstage.svelte` は、`{#if open}` の直後の要素(タブの並び)に付ける。

```svelte
    <div class="flex gap-1 border-b border-border bg-card px-2.5 pt-1.5" use:closeOnBack={() => (open = false)}>
```

- [ ] **Step 5: 通ることを確かめる**

Run: `npx vitest run src/ui src/App.test.ts`
Expected: PASS

`closeOnBack` は `store.svelte` を読み込み、`store.svelte` は読み込み時に `platform()` を呼ぶ。選択の部品やアプリメニューは、これまで store を直接読み込んでいなかった。`@tauri-apps/plugin-os` をモックしていないテストや、store を一部だけモックするテストが壊れた場合は、アクションは変えず、そのテストに足りないモックを足して、同じコミットに含める。

- [ ] **Step 6: コミット**

```bash
git add frontend/src/lib/closeOnBack.ts frontend/src/ui/popupBack.test.ts frontend/src/ui/{AppMenu,Dropdown,VisibilitySelect,ReactionAcceptanceSelect,AccountSelect,Column,Backstage}.svelte
git commit -m "fix(android): メニューと選択の一覧を戻る操作で閉じる (#825)

Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>"
```

---

### Task 3: プロフィールのユーザーメニューと、投稿欄の 4 か所

**Files:**
- Modify: `frontend/src/ui/ProfileModal.svelte`、`frontend/src/ui/ComposeBar.svelte`
- Test: `frontend/src/ui/popupBack.test.ts`

**Interfaces:**
- Consumes: `closeOnBack`(Task 2)、テストの `expectClosedByBack` / `back` / `settle` / `below` / `$`(Task 2)

- [ ] **Step 1: 失敗するテストを足す**

import の並びに足す。

```ts
const { default: ProfileModal } = await import("./ProfileModal.svelte");
const { default: ComposeBar } = await import("./ComposeBar.svelte");
const { plugins } = await import("../lib/plugins.svelte");
```

ファイル末尾に足す。

```ts
describe("プロフィールのユーザーメニュー(Issue #825)", () => {
  it("戻るでメニューだけ閉じ、次の戻るでプロフィールが閉じる", async () => {
    const profile = {
      user: {
        id: "u1", username: "alice", host: null, name: "Alice", avatarUrl: null, avatarBlurhash: null,
        isBot: false, isCat: false, followersCount: 0, followingCount: 0, notesCount: 0,
        emojis: {}, bio: null, bannerUrl: null,
      },
      isFollowing: false, isMuted: false, isBlocking: false, isRenoteMuted: false,
      profileUrl: null, isSelf: false,
    };
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === "get_user_profile" ? profile : cmd === "get_user_notes" ? [] : null),
    );
    const onclose = vi.fn();
    const r = render(ProfileModal, { target: { userId: "u1" }, accountId: "a1", onclose });
    await fireEvent.click(await r.findByRole("button", { name: "ユーザーメニュー" }));
    const menu = () => $('[data-testid="user-menu"]');
    await waitFor(() => expect(menu()).not.toBeNull());
    await settle();

    await back();
    expect(menu()).toBeNull();
    expect(onclose).not.toHaveBeenCalled();
    await back();
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});

describe("投稿欄のメニュー(Issue #825)", () => {
  beforeEach(() => {
    app.booting = false;
  });
  afterEach(() => {
    cleanup();
    app.booting = true;
    plugins.enabled = false;
    plugins.list = [];
  });

  it("添付", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("画像を添付"));
    await expectClosedByBack(() => r.queryByText("ドライブから選択"));
  });

  it("下書き", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("下書き"));
    await expectClosedByBack(() => r.queryByText("現在の内容を下書き保存"));
  });

  it("絵文字", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("絵文字を挿入"));
    await expectClosedByBack(() => r.queryByPlaceholderText("絵文字を検索…"));
  });

  it("プラグイン", async () => {
    plugins.enabled = true;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "compose", label: "Do it" }],
      },
    ];
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTestId("compose-plugins"));
    await expectClosedByBack(() => r.queryByText("Do it"));
  });

  it("添付からドライブを開くと、ドライブは開いたままで、戻るで閉じる", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("画像を添付"));
    await settle();
    await fireEvent.click(r.getByText("ドライブから選択"));
    await settle();
    // メニューは消え、同じ文言を見出しに持つドライブの画面が開いている。
    await expectClosedByBack(() => r.queryByText("ドライブから選択"));
  });
});
```

- [ ] **Step 2: 失敗を確かめる**

Run: `npx vitest run src/ui/popupBack.test.ts`
Expected: ユーザーメニュー、添付、下書き、絵文字、プラグインの 5 件が FAIL。

- [ ] **Step 3: 付ける**

両方のファイルに import を足す。

```ts
  import { closeOnBack } from "../lib/closeOnBack";
```

`ProfileModal.svelte`:

```svelte
            <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (userMenuOpen = false)} onclick={() => (userMenuOpen = false)} role="presentation">
```

`ComposeBar.svelte` の 4 か所:

```svelte
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (showAttachMenu = false)} onclick={() => (showAttachMenu = false)} role="presentation">
```
```svelte
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (showDraftMenu = false)} onclick={() => (showDraftMenu = false)} role="presentation">
```
```svelte
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (showPluginMenu = false)} onclick={() => (showPluginMenu = false)} role="presentation">
```
```svelte
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (showEmojiPicker = false)} onclick={() => (showEmojiPicker = false)} role="presentation">
```

- [ ] **Step 4: 通ることを確かめる**

Run: `npx vitest run src/ui/popupBack.test.ts src/ui/ProfileModal.test.ts src/ui/ComposeBar.test.ts src/ui/ComposeBar.haptics.test.ts`
Expected: PASS

- [ ] **Step 5: コミット**

```bash
git add frontend/src/ui/ProfileModal.svelte frontend/src/ui/ComposeBar.svelte frontend/src/ui/popupBack.test.ts
git commit -m "fix(android): ユーザーメニューと投稿欄のメニューを戻る操作で閉じる (#825)

Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>"
```

---

### Task 4: ノートのリアクションの選択と、ユーザーの一覧

**Files:**
- Modify: `frontend/src/ui/NoteCard.svelte`、`frontend/src/ui/ReactionUsersPopover.svelte`、`frontend/src/ui/NoteMenu.svelte`(コメントのみ)
- Test: `frontend/src/ui/popupBack.test.ts`

**Interfaces:**
- Consumes: `closeOnBack`、テストの補助(Task 2)
- Produces: `ReactionUsersPopover` の必須の引数 `onclose: () => void`

- [ ] **Step 1: 失敗するテストを足す**

import の並びに足す。

```ts
const { default: NoteCard } = await import("./NoteCard.svelte");
import type { Note } from "../bindings/tauri.gen";
```

ファイル末尾に足す。

```ts
describe("ノートのポップアップ(Issue #825)", () => {
  const note = (overrides: Partial<Note> = {}) =>
    ({
      id: "n1", createdAt: 0, text: "hello", cw: null, visibility: "public", localOnly: false,
      user: {
        id: "u1", username: "alice", host: null, name: "Alice", avatarUrl: null,
        isBot: false, isCat: false, followersCount: 0, followingCount: 0, notesCount: 0,
      },
      replyId: null, replyUserId: null, reply: null, renoteId: null, renote: null, files: [], poll: null,
      tags: [], mentions: [], emojis: {}, channelId: null, via: null, lang: null, reactions: {},
      reactionCount: 0, renoteCount: 0, replyCount: 0, myReaction: null, isRenotedByMe: false,
      isFavoritedByMe: false, isPinned: false, ...overrides,
    }) as Note;
  const picker = () => $('input[placeholder="絵文字を検索…"]');
  const userList = () => $('[data-testid="reaction-users-popover"]');
  const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

  afterEach(() => {
    cleanup();
    app.reactPicker = null;
  });

  it("リアクションの選択", async () => {
    const r = render(NoteCard, { note: note(), accountId: "a1" });
    await fireEvent.click(r.getByRole("button", { name: "リアクション" }));
    await expectClosedByBack(picker);
  });

  it("選択を開いたままノートが消えても、履歴は残らない", async () => {
    const r = render(NoteCard, { note: note(), accountId: "a1" });
    await fireEvent.click(r.getByRole("button", { name: "リアクション" }));
    await waitFor(() => expect(picker()).not.toBeNull());
    await settle();
    r.unmount();
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });

  it("リアクションしたユーザーの一覧", async () => {
    const r = render(NoteCard, { note: note({ reactions: { "👍": 1 } }), accountId: "a1" });
    await fireEvent.mouseEnter(r.getByTestId("note-reaction-wrap"));
    await expectClosedByBack(userList);
  });

  it("一覧を出してから画面を開くと、一覧が遅れて消えても画面は開いたまま", async () => {
    const r = render(NoteCard, { note: note({ reactions: { "👍": 1 } }), accountId: "a1" });
    const wrap = r.getByTestId("note-reaction-wrap");
    await fireEvent.mouseEnter(wrap);
    await waitFor(() => expect(userList()).not.toBeNull());
    await settle();
    const composeClose = vi.fn(); // 投稿画面の代わり
    const releaseCompose = pushModalHistory(composeClose);
    await fireEvent.mouseLeave(wrap);
    await wait(200);
    await settle();
    expect(userList()).toBeNull();
    expect(composeClose).not.toHaveBeenCalled();
    await back();
    expect(composeClose).toHaveBeenCalledTimes(1);
    expect(below).not.toHaveBeenCalled();
    releaseCompose();
  });

  it("何も表示していない Renote の一覧は、戻る操作を受け取らない", async () => {
    const r = render(NoteCard, { note: note(), accountId: "a1" });
    await fireEvent.mouseEnter(r.getByRole("button", { name: "Renote" }));
    await wait(200);
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });
});
```

- [ ] **Step 2: 失敗を確かめる**

Run: `npx vitest run src/ui/popupBack.test.ts`
Expected: 「リアクションの選択」「ユーザーの一覧」「一覧を出してから画面を開く」が FAIL。

- [ ] **Step 3: `ReactionUsersPopover.svelte` を直す**

import を足す。

```ts
  import { closeOnBack } from "../lib/closeOnBack";
```

引数に `onclose` を足す(分割代入と型の両方)。

```ts
    instanceHost,
    onclose,
  }: {
    ...
    instanceHost?: string;
    /// モバイルの戻る操作で閉じるときに呼ぶ(Issue #825)。
    onclose: () => void;
  } = $props();
```

`{#if !hideWhenEmpty}` の直下の `<div>` に、属性を 2 つ足す。

```svelte
  <div class="fixed z-[1010] min-w-[160px] max-w-[240px] max-h-[280px] overflow-y-auto rounded-md border border-border bg-muted p-1 shadow-[0_4px_16px_rgba(0,0,0,0.25)]" style={`left:${left}px;top:${top}px`} data-testid="reaction-users-popover" use:closeOnBack={onclose}>
```

- [ ] **Step 4: `NoteCard.svelte` を直す**

import を足す。

```ts
  import { closeOnBack } from "../lib/closeOnBack";
```

`keepHover` の下に足す。

```ts
  // モバイルの戻る操作で一覧を閉じる(Issue #825)。待っている表示も取り消す。
  function closeHover() {
    if (hoverShowTimer) clearTimeout(hoverShowTimer);
    keepHover();
    hoverShowTimer = null;
    hoverTarget = null;
    hoverBtn = null;
  }
```

`<ReactionUsersPopover` の引数に足す。

```svelte
        onclose={closeHover}
```

リアクションの選択の重ね合わせ:

```svelte
              <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (app.reactPicker = null)} onclick={() => (app.reactPicker = null)} role="presentation">
```

- [ ] **Step 5: `NoteMenu.svelte` のコメントを直す**

`confirmDelete` の上の 3 行のコメントを置き換える。コードは変えない。

```ts
  // 確認とメニューは、サーバーの応答を待たずに同時に閉じる(Issue #823)。
```

- [ ] **Step 6: 通ることを確かめる**

Run: `npx vitest run src/ui/popupBack.test.ts src/ui/NoteCard.test.ts src/ui/NoteMenu.test.ts`
Expected: PASS

- [ ] **Step 7: コミット**

```bash
git add frontend/src/ui/NoteCard.svelte frontend/src/ui/ReactionUsersPopover.svelte frontend/src/ui/NoteMenu.svelte frontend/src/ui/popupBack.test.ts
git commit -m "fix(android): リアクションの選択とユーザーの一覧を戻る操作で閉じる (#825)

Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>"
```

---

### Task 5: 文書、全体の確認、エミュレーター

**Files:**
- Modify: `docs/design/style-guide.md`(125 行目付近)、`docs/guide/user-guide.md`(220 行目付近)

- [ ] **Step 1: 文書を直す**

`docs/design/style-guide.md` の `pushModalHistory` を呼ぶと書いた段落の末尾に足す。

```markdown
メニューや選択の一覧などのポップアップは、`{#if}` の中の要素に `use:closeOnBack={閉じる関数}`(`lib/closeOnBack.ts`、Issue #825)を付ける。
```

`docs/guide/user-guide.md` の「モバイル版での画面表示」の項で、「画像・動画の拡大表示も、端末の戻る操作で閉じます。」の後に足す。

```markdown
メニュー、選択の一覧、リアクションの選択、操作ログも、端末の戻る操作で閉じます。
```

- [ ] **Step 2: 全体を確かめる**

Run: `pnpm test && pnpm check && pnpm lint`
Expected: すべて成功(終了コード 0)。`pnpm check` の既存の警告 1 件は可。

- [ ] **Step 3: コミット**

```bash
git add docs/design/style-guide.md docs/guide/user-guide.md
git commit -m "docs: ポップアップを戻る操作で閉じることを書く (#825)

Co-Authored-By: Claude Sonnet 5.6 <noreply@anthropic.com>"
```

- [ ] **Step 4: Android エミュレーターで確かめる**

手順はメモリの `reference-android-emulator-environment.md`。起動前に `free -h` でメモリとスワップを確認し、`systemd-run` で上限を付ける。タップは `adb shell input tap`、戻るは `adb shell input keyevent 4` を使う(CDP の `.click()` は使わない)。ログインにはテスト用の Misskey(`e2e/` の Compose)を使う。

確かめること:

1. 対象の各ポップアップが、戻る操作で閉じる(アプリは終了しない)。
2. アプリメニュー → 設定 → 戻るで設定が閉じる。添付 → ドライブ、ユーザーメニュー → 通報も同じ。
3. すべて閉じたあと、メイン画面の 1 回の戻るでアプリが終了する。
4. リアクションを押したときに、ユーザーの一覧が出るか。出る場合、続けて「返信」を押して投稿画面が開いたままになる。
5. 添付 → ローカルから選択 → ファイル選択を閉じたあと、戻る操作が正しく動く。

エミュレーターで確かめられなかった項目は、PR に理由と一緒に書く。
