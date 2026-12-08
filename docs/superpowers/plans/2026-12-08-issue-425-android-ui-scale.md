# AndroidのUIスケール 実装計画(Issue #425)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** #40 のUIスケール設定(50〜200%)を、メタビューポートによる拡縮として Android でも使えるようにする。

**Architecture:** フロントが倍率に応じてメタビューポートを書き換え(`lib/uiScale.ts`)、Kotlin が `useWideViewPort` を有効にしてキーボードとセーフエリアの**生の px** を渡し、フロント(`lib/nativeInsets.ts`)が `density × visualViewport.scale` で CSS px に換算して `--keyboard-inset` と `--safe-*` を設定する。デスクトップの `setZoom` 経路と Rust 側は変えない。

**Tech Stack:** Svelte 5 + TypeScript + Vitest(jsdom)、Kotlin(`MainActivity.kt`、`androidx.webkit` 1.14.0)、Android WebView。

**Spec:** `docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md`(承認済み。実装者は必ず先に読む)

## Global Constraints

- ブランチは `feat/issue-425-android-ui-scale`(作成済み)。`main` には直接コミットしない。
- コミットメッセージは **件名のみ**(本文・箇条書きなし)。`type(scope): 件名 (#425)` の形式。トレーラー `Co-Authored-By: ...` は、セッションの指示に従って末尾に付ける。`--no-verify` は使わない。`git commit` が失敗・タイムアウトしたら、リトライせず利用者に報告する。
- スライダーの範囲と刻みは #40 と共通(`UI_SCALE_MIN` 50、`UI_SCALE_MAX` 200、`UI_SCALE_STEP` 5。定数は変えない)。
- 倍率が 100% のときは、メタビューポートも `--safe-*` も書き換えない。
- 倍率が 100% 以外のときは、`minimum-scale` / `maximum-scale` を倍率に固定する(ピンチ操作で倍率を変えられない)。
- 対象は Android のみ。デスクトップは `setZoom` のまま。iOS は何もしない。
- Rust(`src-tauri/src`)、`tauri-specta` のバインディング、`capabilities`、`UiPrefs.ui_scale` の保存形式は変えない。
- `addJavascriptInterface` は使わない。ネイティブからフロントへは `evaluateJavascript` と `WebViewCompat.addDocumentStartJavaScript` だけで渡す。
- `frontend/src/bindings/tauri.gen.ts` は手編集しない(今回は変わらない)。
- テストの実行は `cd frontend && npx vitest run <パス>`(`pnpm test -- <パス>` はパスを無視して全体を走らせる)。テストの合否は **終了コード**で判断する(件数の行だけで成功と報告しない)。
- 新しいUIの値(角丸、フォントサイズなど)を作らない。今回、新しいUI部品は無い。

## Review Focus

仕様が暗黙に求めているが、通常の正常系テストでは触れにくい入力や条件。各行のテストは、担当のタスクに入れてある。

1. **基準幅の揺れ(±1px)でメタを書き換え続けない**: `visualViewport.width × scale` は丸めで ±1 揺れる。書き換えるたびに `resize` が飛ぶので、閾値が無いと無限ループになる(Task 1)。
2. **倍率を 100% に戻したとき、元のメタと `--safe-*` が確実に戻る**: 戻らないと、使わない人にも影響が残る(Task 1、Task 2)。
3. **ネイティブが不正な値(NaN、`density` が 0、数値でない値、`null`)を渡しても、CSS 変数が壊れない**: 壊れると画面全体のレイアウトが崩れる(Task 2)。
4. **`visualViewport` またはメタタグが無い環境**: 例外を投げて何も書き換えない(呼び出し側の `store` が警告ログに出す)。`nativeInsets` は `visualViewport` が無くても倍率 1 として動く(Task 1、Task 2)。
5. **画面の回転・分割表示で基準幅が変わる**: 回転後に古い幅が残ると、横にはみ出す(Task 1)。
6. **保存値が範囲外・壊れた値**: `normalizeUiScale` を通るので、`width` が `NaN` / `Infinity` にならない(Task 1)。

## File Structure

| ファイル | 責務 | 操作 |
|---|---|---|
| `frontend/src/lib/platform.ts` | プラットフォーム判定 | 変更(`isAndroidPlatform` を足す) |
| `frontend/src/lib/uiScale.ts` | 倍率の正規化と、プラットフォームごとの反映 | 変更(Android のメタビューポート反映を足す) |
| `frontend/src/lib/nativeInsets.ts` | ネイティブの生の px を CSS px にして CSS 変数へ | 新規 |
| `frontend/src/main.ts` | `installNativeInsets()` の登録 | 変更 |
| `frontend/src/ui/settings/AppearanceSection.svelte` | スライダーをモバイルでも出す | 変更 |
| `frontend/src/ui/settings/searchIndex.ts` | 「UIスケール」の `desktopOnly` を外す | 変更 |
| `frontend/src/lib/store.svelte.ts` | `#applyUiScale` のコメント更新 | 変更(コメントのみ) |
| `src-tauri/gen/android/app/src/main/java/com/onodai/tsumugi/MainActivity.kt` | `useWideViewPort`、生のインセットの通知 | 変更 |
| `docs/guide/user-guide.md`、`CLAUDE.md`、spec | ドキュメント | 変更 |

テストは、`lib/uiScale.test.ts`(変更)、`lib/uiScale.android.test.ts`(新規)、`lib/nativeInsets.test.ts`(新規)、`ui/Settings.search.mobile.test.ts`(変更)、`ui/settings/AppearanceSection.test.ts`(変更)、`ui/settings/AppearanceSection.mobile.test.ts`(新規)。

## Task 1: Android のメタビューポート反映(`platform.ts` と `uiScale.ts`)

**Files:**
- Modify: `frontend/src/lib/platform.ts`
- Modify: `frontend/src/lib/uiScale.ts`
- Modify: `frontend/src/lib/store.svelte.ts`(コメントのみ。`#applyUiScale` の直前)
- Modify: `frontend/src/lib/uiScale.test.ts`
- Create: `frontend/src/lib/uiScale.android.test.ts`

**Interfaces:**
- Consumes: `normalizeUiScale(value: number | null | undefined): number`(既存)、`UI_SCALE_DEFAULT`(既存)。
- Produces:
  - `isAndroidPlatform: boolean`(`lib/platform.ts`)。
  - `viewportContentFor(scale: number | null | undefined, baseWidth: number): string`(`lib/uiScale.ts`、純関数)。
  - `applyUiScale(value: number | null | undefined): Promise<void>`(既存の関数。Android ではメタを書き換える。失敗は例外で投げる)。

- [ ] **Step 1: 既存テストのモックに `isAndroidPlatform` を足し、純関数 `viewportContentFor` の失敗するテストを書く**

`frontend/src/lib/uiScale.test.ts` の先頭の `platformMock` を、次のように直す。

```ts
const platformMock = vi.hoisted(() => ({ isMobilePlatform: false, isAndroidPlatform: false }));
```

`beforeEach` に `platformMock.isAndroidPlatform = false;` を足す。import の分割代入に `viewportContentFor` を足す。

```ts
const { normalizeUiScale, snapUiScaleToStep, applyUiScale, viewportContentFor, UI_SCALE_MIN, UI_SCALE_MAX, UI_SCALE_DEFAULT } =
  await import("./uiScale");
```

ファイル末尾に次を足す。

```ts
describe("viewportContentFor", () => {
  it("幅は 基準幅÷倍率 を四捨五入し、倍率を固定する", () => {
    expect(viewportContentFor(150, 412)).toBe(
      "width=275, initial-scale=1.5, minimum-scale=1.5, maximum-scale=1.5, viewport-fit=cover",
    );
    expect(viewportContentFor(80, 412)).toBe(
      "width=515, initial-scale=0.8, minimum-scale=0.8, maximum-scale=0.8, viewport-fit=cover",
    );
    expect(viewportContentFor(60, 412)).toBe(
      "width=687, initial-scale=0.6, minimum-scale=0.6, maximum-scale=0.6, viewport-fit=cover",
    );
    expect(viewportContentFor(200, 412)).toBe(
      "width=206, initial-scale=2, minimum-scale=2, maximum-scale=2, viewport-fit=cover",
    );
  });

  it("範囲外・壊れた値は正規化してから使う(width が NaN や Infinity にならない)", () => {
    expect(viewportContentFor(1000, 412)).toBe(viewportContentFor(200, 412));
    expect(viewportContentFor(0, 412)).toBe(viewportContentFor(50, 412));
    expect(viewportContentFor(undefined, 412)).toBe(
      "width=412, initial-scale=1, minimum-scale=1, maximum-scale=1, viewport-fit=cover",
    );
    expect(viewportContentFor(Number.NaN, 412)).toBe(viewportContentFor(100, 412));
  });
});
```

- [ ] **Step 2: テストが失敗することを確認する**

Run: `cd frontend && npx vitest run src/lib/uiScale.test.ts`
Expected: FAIL(`viewportContentFor is not a function`)。終了コードが 0 でないこと。

- [ ] **Step 3: `platform.ts` に `isAndroidPlatform` を足す**

`frontend/src/lib/platform.ts` の末尾に足す。

```ts

// Android 実行時だけ true。UIスケールのメタビューポート反映など、Android の WebView 固有の処理に使う(Issue #425)。
export const isAndroidPlatform = current === "android";
```

- [ ] **Step 4: `uiScale.ts` を書き換える**

`frontend/src/lib/uiScale.ts` の全体を、次の内容にする。

```ts
// UI全体のスケール（Issue #40, #425）。
// デスクトップ: Tauri の Webview::set_zoom（ブラウザのズームと同じ仕組み）で、文字・余白・アイコン・画像をまとめて拡縮する。
// Android: set_zoom は非対応で、CSS zoom は WebView の版で座標の意味が変わる。代わりにメタビューポートの
//   width / initial-scale を書き換え、レイアウトビューポートごと拡縮する（座標・100vh・innerWidth が一貫する）。
//   設計は docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md。
// iOS: 何もしない。
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { isAndroidPlatform, isMobilePlatform } from "./platform";

export const UI_SCALE_MIN = 50;
export const UI_SCALE_MAX = 200;
export const UI_SCALE_DEFAULT = 100;
export const UI_SCALE_STEP = 5;

/// 保存値を適用可能な整数%（50〜200）にする。壊れた値（null/NaN/Infinity）は既定の100に倒す。
export function normalizeUiScale(value: number | null | undefined): number {
  if (value == null || !Number.isFinite(value)) return UI_SCALE_DEFAULT;
  return Math.min(UI_SCALE_MAX, Math.max(UI_SCALE_MIN, Math.round(value)));
}

/// 設定画面のスライダー用。正規化したうえで、スライダーの刻み(UI_SCALE_STEP)の最寄りに丸める。
/// 手編集などで刻みに乗らない値が保存されていても、ラベルとつまみの位置が食い違わないようにする。
export function snapUiScaleToStep(value: number | null | undefined): number {
  return Math.round(normalizeUiScale(value) / UI_SCALE_STEP) * UI_SCALE_STEP;
}

/// Android のメタビューポートの content。`baseWidth` は倍率100%のときのレイアウト幅(CSS px)。
/// 幅を「基準幅÷倍率」にし、倍率を固定する(ピンチ操作で倍率を変えられなくして、座標系を一貫させる)。
export function viewportContentFor(scale: number | null | undefined, baseWidth: number): string {
  const s = normalizeUiScale(scale) / 100;
  const width = Math.round(baseWidth / s);
  return `width=${width}, initial-scale=${s}, minimum-scale=${s}, maximum-scale=${s}, viewport-fit=cover`;
}

// --- Android: メタビューポートの反映 ---

/// 最初に適用したときのメタの content。100% に戻すときに、これへ戻す。
let originalViewportContent: string | null = null;
let androidScale = UI_SCALE_DEFAULT;
/// 直前に書き込んだ倍率と基準幅。基準幅は丸めで ±1 揺れるので、この範囲の変化では書き直さない
/// (書き直すと resize が飛び、無限に繰り返すため)。100% のとき(元のまま)は null。
let applied: { scale: number; base: number } | null = null;
let listening = false;

function syncAndroidViewport(): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (!meta) throw new Error("viewport メタタグが見つかりません");
  const vv = window.visualViewport;
  if (!vv) throw new Error("visualViewport が使えません");
  originalViewportContent ??= meta.content;

  if (androidScale === UI_SCALE_DEFAULT) {
    if (applied) {
      meta.content = originalViewportContent;
      applied = null;
    }
    return;
  }
  // 現在の倍率に関係なく100%時の幅を得られる(分割表示・回転・折りたたみにも追従する)。
  const base = Math.round(vv.width * vv.scale);
  if (!(base > 0)) return;
  if (applied && applied.scale === androidScale && Math.abs(applied.base - base) <= 1) return;
  meta.content = viewportContentFor(androidScale, base);
  applied = { scale: androidScale, base };
}

function onViewportResize(): void {
  try {
    syncAndroidViewport();
  } catch {
    // 起動時の適用で、同じ理由の失敗を呼び出し側が警告ログに出している。
  }
}

function applyAndroidViewport(scale: number): void {
  androidScale = scale;
  syncAndroidViewport();
  if (!listening) {
    window.visualViewport?.addEventListener("resize", onViewportResize);
    listening = true;
  }
}

/// UIスケールを反映する。失敗（未対応環境・IPCエラー・メタタグなし）は投げるので、呼び出し側でログする。
export async function applyUiScale(value: number | null | undefined): Promise<void> {
  const normalized = normalizeUiScale(value);
  if (isAndroidPlatform) {
    applyAndroidViewport(normalized);
    return;
  }
  if (isMobilePlatform) return; // iOS など。対象外。
  await getCurrentWebview().setZoom(normalized / 100);
}
```

- [ ] **Step 5: `store.svelte.ts` のコメントを直す**

`frontend/src/lib/store.svelte.ts` の `#applyUiScale` の直前のコメントのうち、1 行目だけを直す(ロジックは変えない)。

old:
```ts
  /// UI全体のスケールを WebView のズームに反映する（Issue #40）。
```
new:
```ts
  /// UI全体のスケールを反映する（Issue #40, #425）。デスクトップは WebView のズーム、Android はメタビューポート。
```

- [ ] **Step 6: 既存のテストと `viewportContentFor` のテストが通ることを確認する**

Run: `cd frontend && npx vitest run src/lib/uiScale.test.ts`
Expected: PASS(終了コード 0)。「モバイルでは setZoom を呼ばない」(iOS 相当: `isMobilePlatform` が true で `isAndroidPlatform` が false)も通る。

- [ ] **Step 7: Android の反映の失敗するテストを書く**

`frontend/src/lib/uiScale.android.test.ts` を新規作成する。

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// 状態(元のメタ・直前の書き込み)をモジュール内に持つので、テストごとに読み込み直す。
vi.mock("./platform", () => ({ isMobilePlatform: true, isAndroidPlatform: true }));
const setZoomMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ setZoom: setZoomMock }) }));

const ORIGINAL = "width=device-width, initial-scale=1.0, viewport-fit=cover";

// jsdom には visualViewport が無いので差し替える。
class FakeVisualViewport extends EventTarget {
  width = 412;
  scale = 1;
}
let vv: FakeVisualViewport;

const meta = () => document.querySelector<HTMLMetaElement>('meta[name="viewport"]')!;
const load = () => import("./uiScale");

beforeEach(() => {
  vi.resetModules();
  setZoomMock.mockReset();
  document.head.innerHTML = `<meta name="viewport" content="${ORIGINAL}">`;
  vv = new FakeVisualViewport();
  Object.defineProperty(window, "visualViewport", { value: vv, configurable: true });
});
afterEach(() => {
  Object.defineProperty(window, "visualViewport", { value: undefined, configurable: true });
  document.head.innerHTML = "";
});

describe("applyUiScale(Android)", () => {
  it("倍率に応じてメタを書き換え、setZoom は呼ばない", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    expect(meta().content).toBe("width=275, initial-scale=1.5, minimum-scale=1.5, maximum-scale=1.5, viewport-fit=cover");
    expect(setZoomMock).not.toHaveBeenCalled();
  });

  it("最初から100%なら、メタに触らない", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(100);
    expect(meta().content).toBe(ORIGINAL);
    await applyUiScale(undefined);
    expect(meta().content).toBe(ORIGINAL);
  });

  it("100%に戻すと、元の content にそのまま戻る", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    expect(meta().content).not.toBe(ORIGINAL);
    await applyUiScale(100);
    expect(meta().content).toBe(ORIGINAL);
  });

  it("範囲外・壊れた値でも、有限の width で書く", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(1000);
    expect(meta().content).toBe("width=206, initial-scale=2, minimum-scale=2, maximum-scale=2, viewport-fit=cover");
    await applyUiScale(Number.NaN);
    expect(meta().content).toBe(ORIGINAL);
  });

  it("倍率を直接変えるときは、現在の倍率から基準幅を求め直す", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    // 実機では 150% の間、visualViewport は width≒274.67・scale=1.5 になる。
    vv.width = 274.67;
    vv.scale = 1.5;
    await applyUiScale(80);
    expect(meta().content).toBe("width=515, initial-scale=0.8, minimum-scale=0.8, maximum-scale=0.8, viewport-fit=cover");
  });

  it("回転などで基準幅が変わったら、resize で幅を書き直す", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    // 横向き: 倍率は 1.5 のまま、visualViewport の幅だけが 610 になる(基準幅 915)。
    vv.width = 610;
    vv.scale = 1.5;
    vv.dispatchEvent(new Event("resize"));
    expect(meta().content).toBe("width=610, initial-scale=1.5, minimum-scale=1.5, maximum-scale=1.5, viewport-fit=cover");
  });

  it("基準幅の丸めによる ±1 の揺れでは、書き直さない(resize の連鎖を防ぐ)", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    const first = meta().content;
    const writes = vi.fn();
    new MutationObserver(writes).observe(meta(), { attributes: true });
    vv.width = 275.3; // 基準幅 413(412 から +1)
    vv.scale = 1.5;
    vv.dispatchEvent(new Event("resize"));
    vv.width = 273.9; // 基準幅 411(412 から -1)
    vv.dispatchEvent(new Event("resize"));
    await Promise.resolve();
    expect(meta().content).toBe(first);
    expect(writes).not.toHaveBeenCalled();
  });

  it("100%のときの resize では、メタに触らない", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    await applyUiScale(100);
    vv.width = 600;
    vv.dispatchEvent(new Event("resize"));
    expect(meta().content).toBe(ORIGINAL);
  });

  it("メタタグが無いときは例外を投げる", async () => {
    document.head.innerHTML = "";
    const { applyUiScale } = await load();
    await expect(applyUiScale(150)).rejects.toThrow("viewport");
  });

  it("visualViewport が無いときは例外を投げ、メタに触らない", async () => {
    Object.defineProperty(window, "visualViewport", { value: undefined, configurable: true });
    const { applyUiScale } = await load();
    await expect(applyUiScale(150)).rejects.toThrow("visualViewport");
    expect(meta().content).toBe(ORIGINAL);
  });
});
```

- [ ] **Step 8: 実装済みなので、テストが通ることを確認する**

Run: `cd frontend && npx vitest run src/lib/uiScale.android.test.ts src/lib/uiScale.test.ts`
Expected: PASS(終了コード 0)。

実装を壊して失敗することも確かめる(テストが実際に検出できるかの確認)。`uiScale.ts` の `Math.abs(applied.base - base) <= 1` を一時的に `< 0` に変えて同じコマンドを実行し、「±1 の揺れでは、書き直さない」が FAIL することを確認してから、元に戻す。

- [ ] **Step 9: 型チェックと Lint**

Run: `cd frontend && pnpm check && pnpm lint`
Expected: どちらも終了コード 0。

- [ ] **Step 10: コミット**

```bash
git add frontend/src/lib/platform.ts frontend/src/lib/uiScale.ts frontend/src/lib/uiScale.test.ts frontend/src/lib/uiScale.android.test.ts frontend/src/lib/store.svelte.ts
git commit -m "$(cat <<'EOF'
feat(android): UIスケールをメタビューポートで反映する (#425)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
EOF
)"
```

## Task 2: ネイティブの生の値を CSS px にする(`nativeInsets.ts` と `main.ts`)

**Files:**
- Create: `frontend/src/lib/nativeInsets.ts`
- Create: `frontend/src/lib/nativeInsets.test.ts`
- Modify: `frontend/src/main.ts`

**Interfaces:**
- Consumes: なし(`window.visualViewport` だけ)。
- Produces:
  - `type NativeInsets = { keyboard: number; top: number; right: number; bottom: number; left: number; density: number }`(すべて端末の生の px。`density` は `displayMetrics.density`)。
  - `applyNativeInsets(raw: unknown): void`(不正な値は無視する)。
  - `installNativeInsets(): void`(`window.__tsumugiNativeInsets` を登録し、`window.__tsumugiNativeInsetsInitial` があれば適用する)。
  - Kotlin(Task 4)は `window.__tsumugiNativeInsets({keyboard, top, right, bottom, left, density})` を呼び、`window.__tsumugiNativeInsetsInitial = {...}` を document-start で設定する。

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/lib/nativeInsets.test.ts` を新規作成する。

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

class FakeVisualViewport extends EventTarget {
  width = 412;
  scale = 1;
}
let vv: FakeVisualViewport;

const root = () => document.documentElement.style;
const prop = (name: string) => root().getPropertyValue(name);

// 実機で測った値: キーボード 883px、上 74px、下 63px、density 2.625。
const RAW = { keyboard: 883, top: 74, right: 0, bottom: 63, left: 0, density: 2.625 };

const load = () => import("./nativeInsets");

beforeEach(() => {
  vi.resetModules();
  vv = new FakeVisualViewport();
  Object.defineProperty(window, "visualViewport", { value: vv, configurable: true });
  root().cssText = "";
  Reflect.deleteProperty(window, "__tsumugiNativeInsets");
  Reflect.deleteProperty(window, "__tsumugiNativeInsetsInitial");
});
afterEach(() => {
  Object.defineProperty(window, "visualViewport", { value: undefined, configurable: true });
  root().cssText = "";
});

describe("applyNativeInsets", () => {
  it("倍率1: キーボードは density で割る。セーフエリアは上書きしない", async () => {
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--keyboard-inset")).toBe("336.4px");
    expect(prop("--safe-top")).toBe("");
    expect(prop("--safe-bottom")).toBe("");
  });

  it("倍率1.5: density × scale で割り、セーフエリアも設定する", async () => {
    vv.scale = 1.5;
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--keyboard-inset")).toBe("224.3px");
    expect(prop("--safe-top")).toBe("18.8px");
    expect(prop("--safe-right")).toBe("0.0px");
    expect(prop("--safe-bottom")).toBe("16.0px");
    expect(prop("--safe-left")).toBe("0.0px");
  });

  it("倍率0.8: 縮小のときも同じ式で換算する", async () => {
    vv.scale = 0.8;
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--keyboard-inset")).toBe("420.5px");
    expect(prop("--safe-top")).toBe("35.2px");
    expect(prop("--safe-bottom")).toBe("30.0px");
  });

  it("倍率が1に戻ったら(resize)、--safe-* の上書きを外し、キーボードは再計算する", async () => {
    vv.scale = 1.5;
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--safe-top")).toBe("18.8px");
    vv.scale = 1;
    vv.dispatchEvent(new Event("resize"));
    expect(prop("--safe-top")).toBe("");
    expect(prop("--safe-right")).toBe("");
    expect(prop("--safe-bottom")).toBe("");
    expect(prop("--safe-left")).toBe("");
    expect(prop("--keyboard-inset")).toBe("336.4px");
  });

  it("倍率が変わったら(resize)、保持した生の値から再計算する", async () => {
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    vv.scale = 1.5;
    vv.dispatchEvent(new Event("resize"));
    expect(prop("--keyboard-inset")).toBe("224.3px");
    expect(prop("--safe-top")).toBe("18.8px");
  });

  it("倍率のごく小さなずれ(1.003)は 1 とみなす", async () => {
    vv.scale = 1.003;
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--safe-top")).toBe("");
  });

  it("visualViewport が無くても、倍率1として動く", async () => {
    Object.defineProperty(window, "visualViewport", { value: undefined, configurable: true });
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    expect(prop("--keyboard-inset")).toBe("336.4px");
  });

  it("不正な値は無視し、直前の値を保つ", async () => {
    const { applyNativeInsets } = await load();
    applyNativeInsets(RAW);
    const bad: unknown[] = [
      null,
      undefined,
      "x",
      { ...RAW, density: 0 },
      { ...RAW, density: -1 },
      { ...RAW, density: Number.NaN },
      { ...RAW, keyboard: Number.NaN },
      { ...RAW, top: Number.POSITIVE_INFINITY },
      { ...RAW, bottom: "63" },
      { keyboard: 1 },
    ];
    for (const b of bad) applyNativeInsets(b);
    expect(prop("--keyboard-inset")).toBe("336.4px");
    expect(prop("--keyboard-inset")).not.toContain("NaN");
  });
});

describe("installNativeInsets", () => {
  it("window に口を登録し、呼ぶと反映される", async () => {
    const { installNativeInsets } = await load();
    installNativeInsets();
    expect(typeof window.__tsumugiNativeInsets).toBe("function");
    window.__tsumugiNativeInsets?.(RAW);
    expect(prop("--keyboard-inset")).toBe("336.4px");
  });

  it("document-start で渡された初期値があれば、登録時に反映する", async () => {
    window.__tsumugiNativeInsetsInitial = { ...RAW, keyboard: 0 };
    const { installNativeInsets } = await load();
    installNativeInsets();
    expect(prop("--keyboard-inset")).toBe("0.0px");
  });

  it("初期値が不正なら、何も設定しない", async () => {
    window.__tsumugiNativeInsetsInitial = { density: 0 };
    const { installNativeInsets } = await load();
    installNativeInsets();
    expect(prop("--keyboard-inset")).toBe("");
  });
});
```

- [ ] **Step 2: テストが失敗することを確認する**

Run: `cd frontend && npx vitest run src/lib/nativeInsets.test.ts`
Expected: FAIL(`./nativeInsets` が無い)。終了コードが 0 でないこと。

- [ ] **Step 3: `nativeInsets.ts` を実装する**

`frontend/src/lib/nativeInsets.ts` を新規作成する。

```ts
// ネイティブ(Android の MainActivity.kt)が渡す、キーボードとセーフエリアの「端末の生の px」を、
// 現在のページの倍率に合わせた CSS px にして CSS 変数へ反映する(Issue #425)。
//
// UIスケールをメタビューポートで実現するため、1 CSS px = density × visualViewport.scale 端末 px になる。
// ネイティブが density だけで割って渡すと、倍率が 1 でないとずれる。そこで換算はこちらで行う。
// 消費側(Modal / SaveBar / popoverPosition など)は、これまでどおり --keyboard-inset と --safe-* を読むだけでよい。

export type NativeInsets = {
  keyboard: number;
  top: number;
  right: number;
  bottom: number;
  left: number;
  density: number;
};

declare global {
  interface Window {
    /// ネイティブが変化のたびに呼ぶ。
    __tsumugiNativeInsets?: (raw: unknown) => void;
    /// ネイティブが document-start で設定する、ページ読み込み直後の初期値。
    __tsumugiNativeInsetsInitial?: unknown;
  }
}

/// 倍率が 1 とみなせる許容差。
const SCALE_EPSILON = 0.005;

const SAFE_PROPS = [
  ["--safe-top", "top"],
  ["--safe-right", "right"],
  ["--safe-bottom", "bottom"],
  ["--safe-left", "left"],
] as const;

/// 最後に受け取った有効な生の値。倍率の変化(resize)で再計算するために持つ。
let last: NativeInsets | null = null;
let listening = false;

function isNativeInsets(v: unknown): v is NativeInsets {
  if (typeof v !== "object" || v === null) return false;
  const o = v as Record<string, unknown>;
  const finite = (x: unknown): x is number => typeof x === "number" && Number.isFinite(x);
  return (
    finite(o.keyboard) &&
    finite(o.top) &&
    finite(o.right) &&
    finite(o.bottom) &&
    finite(o.left) &&
    finite(o.density) &&
    o.density > 0
  );
}

function render(): void {
  if (!last) return;
  const scale = window.visualViewport?.scale ?? 1;
  const divisor = last.density * scale;
  if (!(divisor > 0)) return;
  const css = (px: number) => `${(px / divisor).toFixed(1)}px`;
  const style = document.documentElement.style;
  style.setProperty("--keyboard-inset", css(last.keyboard));
  if (Math.abs(scale - 1) < SCALE_EPSILON) {
    // 倍率が 1 のときは、app.css の env(safe-area-inset-*) に任せる(使わない人への影響を残さない)。
    for (const [name] of SAFE_PROPS) style.removeProperty(name);
  } else {
    for (const [name, key] of SAFE_PROPS) style.setProperty(name, css(last[key]));
  }
}

/// ネイティブから受け取った生の値を反映する。不正な値は無視し、直前の値を保つ。
export function applyNativeInsets(raw: unknown): void {
  if (!isNativeInsets(raw)) return;
  last = raw;
  render();
  if (!listening) {
    window.visualViewport?.addEventListener("resize", render);
    listening = true;
  }
}

/// ネイティブが呼ぶ口を window に登録し、document-start で渡された初期値があれば反映する。
export function installNativeInsets(): void {
  window.__tsumugiNativeInsets = applyNativeInsets;
  if (window.__tsumugiNativeInsetsInitial !== undefined) applyNativeInsets(window.__tsumugiNativeInsetsInitial);
}
```

- [ ] **Step 4: テストが通ることを確認する**

Run: `cd frontend && npx vitest run src/lib/nativeInsets.test.ts`
Expected: PASS(終了コード 0)。

実装を壊して失敗することも確かめる。`render()` の `Math.abs(scale - 1) < SCALE_EPSILON` の分岐を一時的に `false` に変えて同じコマンドを実行し、「倍率が1に戻ったら…」が FAIL することを確認してから、元に戻す。

- [ ] **Step 5: `main.ts` に登録を足す**

`frontend/src/main.ts` の import に足す。

```ts
import { installNativeInsets } from './lib/nativeInsets'
```

`const app = isFramed()` の直前に足す。

```ts
// Android のネイティブが渡す、キーボード・セーフエリアの生の値を CSS px にして反映する口(Issue #425)。
// 埋め込み先(isFramed)では登録しない。アプリの起動を iframe の中で行わない方針と同じ。
if (!isFramed()) installNativeInsets()

```

- [ ] **Step 6: 全体のテスト・型・Lint**

Run: `cd frontend && npx vitest run src/lib/ && pnpm check && pnpm lint`
Expected: すべて終了コード 0。

- [ ] **Step 7: コミット**

```bash
git add frontend/src/lib/nativeInsets.ts frontend/src/lib/nativeInsets.test.ts frontend/src/main.ts
git commit -m "$(cat <<'EOF'
feat(android): ネイティブの生のインセットを倍率に合わせて CSS px にする (#425)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
EOF
)"
```

## Task 3: 設定画面で Android でもスライダーを出す

**Files:**
- Modify: `frontend/src/ui/settings/AppearanceSection.svelte`(import と 324〜345 行付近)
- Modify: `frontend/src/ui/settings/searchIndex.ts:36`
- Modify: `frontend/src/ui/Settings.search.mobile.test.ts`
- Modify: `frontend/src/ui/settings/AppearanceSection.test.ts`
- Create: `frontend/src/ui/settings/AppearanceSection.mobile.test.ts`

**Interfaces:**
- Consumes: `isAndroidPlatform`(Task 1)、`UI_SCALE_*`(既存)。
- Produces: なし(画面の変更)。

- [ ] **Step 1: 失敗するテストを書く**

`frontend/src/ui/settings/AppearanceSection.mobile.test.ts` を新規作成する(`isMobilePlatform` / `isAndroidPlatform` はモジュール読み込み時に決まるので、別ファイルにする)。

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "android" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: AppearanceSection } = await import("./AppearanceSection.svelte");

afterEach(() => cleanup());

describe("AppearanceSection UIスケール(Android)", () => {
  it("スライダーが出て、範囲と刻みはデスクトップと同じ", () => {
    const { container } = render(AppearanceSection);
    const label = container.querySelector("#field-appearance-ui-scale");
    expect(label).not.toBeNull();
    const slider = label!.querySelector('input[type="range"]') as HTMLInputElement;
    expect(slider.min).toBe("50");
    expect(slider.max).toBe("200");
    expect(slider.step).toBe("5");
  });

  it("説明に、100%以外の間はピンチ操作できないことが出る", () => {
    const { container } = render(AppearanceSection);
    expect(container.textContent).toContain("ピンチ操作");
  });
});
```

`frontend/src/ui/settings/AppearanceSection.test.ts` の末尾に足す(デスクトップでもスライダーが出て、ピンチの説明は出ない)。

```ts

describe("AppearanceSection UIスケール(デスクトップ)", () => {
  it("スライダーが出て、ピンチ操作の説明は出ない", () => {
    const { container } = render(AppearanceSection);
    expect(container.querySelector("#field-appearance-ui-scale")).not.toBeNull();
    expect(container.textContent).not.toContain("ピンチ操作");
    expect(container.textContent).toContain("同時に表示できるカラム数は減ります");
  });
});
```

`frontend/src/ui/Settings.search.mobile.test.ts` を直す。

(a) 「モバイルに無い MCP と UIスケール(desktopOnly)は結果に出ない」のテストを、次に置き換える。

```ts
  it("モバイルに無い MCP は結果に出ない", async () => {
    const { getByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "MCP");
    expect(getByTestId("settings-search-empty")).not.toBeNull();
  });

  it("UIスケールはモバイルでも結果に出て、選ぶと項目へ移動する", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "UIスケール");
    expect(getAllByTestId("settings-search-result").length).toBe(1);
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    expect(fieldTargets()[0].id).toBe("field-appearance-ui-scale");
  });
```

(b) 「desktopOnly のエントリは、モバイルでは実際に DOM に無い」のテストから、`expect(desktopOnly.length).toBeGreaterThan(0);` の 1 行を削除し、直前にコメントを足す。

```ts
  it("desktopOnly のエントリは、モバイルでは実際に DOM に無い(宣言と実装のずれを検出)", () => {
    render(AppearanceSection);
    // 今は desktopOnly の項目が無いが、仕組み(Settings.svelte の絞り込み)は残してあるため、この検査も残す。
    const desktopOnly = SETTINGS_SEARCH_INDEX.filter((e) => e.desktopOnly);
    for (const e of desktopOnly) expect(document.getElementById(e.anchorId), e.fieldLabel).toBeNull();
  });
```

- [ ] **Step 2: テストが失敗することを確認する**

Run: `cd frontend && npx vitest run src/ui/settings/AppearanceSection.mobile.test.ts src/ui/Settings.search.mobile.test.ts`
Expected: FAIL(スライダーが DOM に無い、「UIスケール」の検索結果が 0 件)。終了コードが 0 でないこと。

- [ ] **Step 3: 画面を直す**

`frontend/src/ui/settings/AppearanceSection.svelte`:

(a) 12 行目の import を直す(`isMobilePlatform` は他で使われていない)。

old: `  import { isMobilePlatform } from "../../lib/platform";`
new: `  import { isAndroidPlatform } from "../../lib/platform";`

(b) `{#if !isMobilePlatform}` から対応する `{/if}` までを、次に置き換える。

```svelte
<label id="field-appearance-ui-scale" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">UIスケール({uiScale}%)</span>
  <span class="flex items-center gap-2">
    <input
      class="w-full max-w-[320px] accent-primary"
      type="range"
      min={UI_SCALE_MIN}
      max={UI_SCALE_MAX}
      step={UI_SCALE_STEP}
      bind:value={uiScale}
    />
    <Button type="button" variant="outline" size="sm" onclick={() => (uiScale = UI_SCALE_DEFAULT)}>
      100%に戻す
    </Button>
  </span>
</label>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  文字・余白・アイコン・画像を含むUI全体の大きさを変えます。保存すると反映されます。
  {#if isAndroidPlatform}
    100%以外の間は、ピンチ操作で画面を拡大縮小できません。
  {:else}
    拡大すると同時に表示できるカラム数は減ります。
  {/if}
</p>
```

`frontend/src/ui/settings/searchIndex.ts` の 36 行目から `, desktopOnly: true` を外す。

old: `  { section: "appearance", fieldLabel: "UIスケール", anchorId: "field-appearance-ui-scale", desktopOnly: true },`
new: `  { section: "appearance", fieldLabel: "UIスケール", anchorId: "field-appearance-ui-scale" },`

- [ ] **Step 4: テストが通ることを確認する**

Run: `cd frontend && npx vitest run src/ui/settings/AppearanceSection.mobile.test.ts src/ui/settings/AppearanceSection.test.ts src/ui/Settings.search.mobile.test.ts src/ui/Settings.search.test.ts`
Expected: PASS(終了コード 0)。

- [ ] **Step 5: 全体の確認**

Run: `cd frontend && npx vitest run && pnpm check && pnpm lint`
Expected: すべて終了コード 0。失敗が出たら、`./platform` を `isMobilePlatform` だけでモックしている他のテストが `isAndroidPlatform` を参照していないかを確認する(`uiScale.ts` の `applyUiScale` を本物のまま呼ぶテストが対象)。

- [ ] **Step 6: コミット**

```bash
git add frontend/src/ui/settings/AppearanceSection.svelte frontend/src/ui/settings/searchIndex.ts frontend/src/ui/Settings.search.mobile.test.ts frontend/src/ui/settings/AppearanceSection.test.ts frontend/src/ui/settings/AppearanceSection.mobile.test.ts
git commit -m "$(cat <<'EOF'
feat(settings): AndroidでもUIスケールの設定を出す (#425)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
EOF
)"
```

## Task 4: Kotlin(`useWideViewPort` と生のインセットの通知)

**Files:**
- Modify: `src-tauri/gen/android/app/src/main/java/com/onodai/tsumugi/MainActivity.kt`

**Interfaces:**
- Consumes: フロントの `window.__tsumugiNativeInsets(raw)` と `window.__tsumugiNativeInsetsInitial`(Task 2)。`raw` は `{keyboard, top, right, bottom, left, density}`(すべて端末の生の px、`density` は `resources.displayMetrics.density`)。
- Produces: なし。

Kotlin の単体テストの仕組みは無い。確認は、コンパイルと Task 6 の手動検証で行う。

- [ ] **Step 1: 現状を確認する**

`MainActivity.kt` を Read で開き、次の 3 か所を確認する。

- `lastKeyboardInsetCssPx` のフィールドとコメント(`/// 直前に WebView へ渡した --keyboard-inset(px)…` から `private var lastKeyboardInsetCssPx = -1f` まで)。
- `onWebViewCreate`(`/// ソフトキーボード(IME)が WebView の下端を覆う高さを…` のコメントから、`ViewCompat.requestApplyInsets(root)` を含む関数の終わりまで)。
- `publishKeyboardInset`(関数全体)。

- [ ] **Step 2: import を足す**

既存の import 群に、アルファベット順の位置で足す。

```kotlin
import android.content.pm.ApplicationInfo
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
```

(`android.content.pm.ApplicationInfo` は `android.content.Intent` の次、`androidx.webkit.*` は `androidx.core.view.WindowInsetsCompat` の次。`Locale`、`max`、`WindowInsetsCompat` は引き続き使う。)

- [ ] **Step 3: フィールドと 2 つの関数を置き換える**

Step 1 で確認した 3 か所のうち、`lastKeyboardInsetCssPx` のフィールド(コメントを含む)を次に置き換える。

```kotlin
    /// 直前に通知した生のインセット(JSON)。同じ値を何度も通知しないための記録。
    private var lastInsetsJson: String? = null

    /// ページの読み込みごとに先に効く、インセットの初期値の document-start スクリプト。値が変わるたびに登録し直す。
    private var insetsInitialScript: ScriptHandler? = null
```

`onWebViewCreate` のコメントと関数全体を、次に置き換える。

```kotlin
    /// WebView はキーボードで縮まず(adjustNothing)キーボードが重なるため、フロントは CSS だけではキーボード上端を
    /// 知れない。ルートビューのインセットリスナーで、IME の重なりとシステムバー・カットアウトのインセットを受け取り、
    /// **端末の生の px** のままフロントへ渡す(Issue #425)。CSS px への換算は、ページの倍率(visualViewport.scale)を
    /// 知っているフロントの lib/nativeInsets.ts が行う。
    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        // UIスケールをメタビューポートで実現するために有効にする。無効(wry の既定)だと、メタの width が
        // 効かず、100% より小さい倍率(縮小)が反映されない。
        webView.settings.useWideViewPort = true
        val root = window.decorView
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
            publishInsets(webView, insets)
            // 既定のインセット処理(システムバーの確保等)は変えない。リスナーを付けると既定処理が
            // 置き換わるため、ここで明示的に既定処理へ委ねて、その結果を返す。
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        ViewCompat.requestApplyInsets(root)
    }
```

(Step 1 で確認した `onWebViewCreate` の中身が上と違う場合は、既存の処理を消さずに、`useWideViewPort` の 1 行と、`publishKeyboardInset` から `publishInsets` への呼び替えだけを反映する。)

`publishKeyboardInset` の関数全体を、次に置き換える。

```kotlin
    private fun publishInsets(webView: WebView, insets: WindowInsetsCompat) {
        val imeVisible = insets.isVisible(WindowInsetsCompat.Type.ime())
        val imeBottomPx = if (imeVisible) insets.getInsets(WindowInsetsCompat.Type.ime()).bottom else 0
        // 重なり = max(0, WebView下端 − IME上端)。座標はどちらもウィンドウ内の座標。
        val windowHeight = webView.rootView.height
        val location = IntArray(2)
        webView.getLocationInWindow(location)
        val webViewBottomPx = location[1] + webView.height
        val imeTopPx = windowHeight - imeBottomPx
        val overlapPx = if (imeVisible) max(0, webViewBottomPx - imeTopPx) else 0
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val json = String.format(
            Locale.US,
            "{\"keyboard\":%d,\"top\":%d,\"right\":%d,\"bottom\":%d,\"left\":%d,\"density\":%.4f}",
            overlapPx, bars.top, bars.right, bars.bottom, bars.left, resources.displayMetrics.density,
        )
        if (json == lastInsetsJson) return
        lastInsetsJson = json
        // 表示中のページへ。フロントが口を登録する前(読み込み中)に呼ばれても、無害に何もしない。
        webView.evaluateJavascript("window.__tsumugiNativeInsets&&window.__tsumugiNativeInsets($json)", null)
        registerInitialInsets(webView, json)
    }

    /// ページの読み込みごとに、フロントの起動前に初期値を window へ置く。ページを読み込み直しても(次のインセットの
    /// 変化を待たずに)セーフエリアが 0 にならないようにする。addJavascriptInterface は、埋め込み iframe を含む
    /// 全フレームに橋渡しを露出するため使わない。許可するオリジンは、本番ではアプリ自身(http://tauri.localhost)だけ。
    /// デバッグビルドでは、cargo tauri dev の開発サーバー(ホストの IP が変わる)に合わせて全オリジンにする。
    private fun registerInitialInsets(webView: WebView, json: String) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return
        val debuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        val origins = if (debuggable) setOf("*") else setOf("http://tauri.localhost")
        insetsInitialScript?.remove()
        insetsInitialScript = WebViewCompat.addDocumentStartJavaScript(
            webView,
            "window.__tsumugiNativeInsetsInitial=$json;",
            origins,
        )
    }
```

- [ ] **Step 4: コンパイルを確認する**

エミュレーターや Docker が動いていないことを確認してから(メモリ不足で落ちるため)、Gradle だけをビルドする(Rust のビルドは飛ばす)。

```bash
cd src-tauri/gen/android
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk ANDROID_HOME=$HOME/Android/Sdk ANDROID_NDK_ROOT=$HOME/Android/Sdk/ndk/27.2.12479018
systemd-run --user --scope -p MemoryHigh=7G -p MemoryMax=9G -p MemorySwapMax=0 \
  ./gradlew --offline --max-workers=3 :app:assembleX86_64Debug -x rustBuildX86_64Debug 2>&1 | grep -E "BUILD|^e: |error:"
./gradlew --stop
```

Expected: `BUILD SUCCESSFUL`。`e:` で始まるエラーが出たら直す(`ScriptHandler` や `WebViewCompat` の import 漏れが典型)。`jniLibs/x86_64/libtsumugi_lib.so`(ビルド済みの Rust ライブラリへのシンボリックリンク)が無い場合は、先に `cd src-tauri && cargo tauri android build --debug --target x86_64 --apk` を単独で実行して作る。

- [ ] **Step 5: コミット**

```bash
git add src-tauri/gen/android/app/src/main/java/com/onodai/tsumugi/MainActivity.kt
git commit -m "$(cat <<'EOF'
feat(android): useWideViewPort を有効にし、生のインセットをフロントへ渡す (#425)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
EOF
)"
```

## Task 5: ドキュメント

**Files:**
- Modify: `docs/guide/user-guide.md`(312 行付近)
- Modify: `CLAUDE.md`(Android の節の `MainActivity.kt` の段落)
- Modify: `docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md`(失敗時の挙動の記述)

**Interfaces:** なし。

- [ ] **Step 1: ユーザーガイド**

`docs/guide/user-guide.md` の外観設定の段落で、次の部分を置き換える。

old:
```
UIスケール（50～200%。文字・余白・アイコン・画像を含むUI全体の拡大縮小。既定100%。デスクトップ版のみ）
```
new:
```
UIスケール（50～200%。文字・余白・アイコン・画像を含むUI全体の拡大縮小。既定100%。Android版では、100%以外の間はピンチ操作で画面を拡大縮小できません）
```

- [ ] **Step 2: `CLAUDE.md`**

Android の節の、次の文を置き換える。

old(段落の最初の 1 文):
```
`MainActivity.kt` が IME(ソフトキーボード)のインセットから、キーボードが WebView 下端を覆う高さを CSS 変数 `--keyboard-inset` として WebView に設定する(マニフェストは `adjustNothing` で WebView は縮まない)。フロントはこの変数だけを参照する。
```
new:
```
`MainActivity.kt` が IME(ソフトキーボード)の重なりとシステムバー・カットアウトのインセットを**端末の生の px** で WebView に渡し(`window.__tsumugiNativeInsets` の呼び出しと、ページ読み込みごとの document-start スクリプトによる `window.__tsumugiNativeInsetsInitial`。`addJavascriptInterface` は iframe に橋渡しを露出するので使わない)、フロントの `lib/nativeInsets.ts` が `density × visualViewport.scale` で CSS px にして `--keyboard-inset` を設定する(マニフェストは `adjustNothing` で WebView は縮まない)。UIスケールが 100% 以外のときは、`--safe-*` も同じ換算で上書きする。フロントはこれらの変数だけを参照する。UIスケール(Issue #425)は、`useWideViewPort = true` にしたうえで、`lib/uiScale.ts` がメタビューポートの `width` / `initial-scale` を書き換えて実現する(CSS `zoom` は WebView の版で座標の意味が変わり、`100vh` もはみ出すので使わない。設計は `docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md`)。
```

- [ ] **Step 3: spec の失敗時の挙動を、実装に合わせる**

実装は「例外を投げ、呼び出し側(`store` の既存の catch)が警告ログに出す」。spec の 2 か所を直す。

old(設計 > フロント > `lib/uiScale.ts`):
```
- `visualViewport` が無い、またはメタ要素が無いときは、書き換えずに警告ログを出す。
```
new:
```
- `visualViewport` が無い、またはメタ要素が無いときは、何も書き換えずに例外を投げる(`applyUiScale` の既存の約束。`store` の `#applyUiScale` が警告ログに出す)。
```

old(テスト > 自動テスト):
```
  - メタ要素が無い・`visualViewport` が無いとき、例外にならず警告ログだけ出す。
```
new:
```
  - メタ要素が無い・`visualViewport` が無いとき、何も書き換えずに例外を投げる(警告ログは `store` が出す)。
```

- [ ] **Step 4: コミット**

```bash
git add docs/guide/user-guide.md CLAUDE.md docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md
git commit -m "$(cat <<'EOF'
docs: AndroidのUIスケールの説明を追加する (#425)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
EOF
)"
```

## Task 6: 手動検証(Android エミュレーター)

**Files:** なし(結果は PR の本文に書く)。

**Interfaces:** なし。

モバイルの E2E が無いため、実際の画面で確認する。**ビルド(Task 4 の Step 4 とは別に、Rust を含む APK のフルビルド)を単独で先に終え、そのあとでエミュレーターを起動する**(同時に動かすとメモリ不足で落ちる)。エミュレーターは必ず `systemd-run` の上限付きで起動する。実機(adb に出ている Pixel 8 Pro)には、利用者の承認なしに触らない。adb は常に `-s emulator-5570` を付ける。

- [ ] **Step 1: APK をビルドする(単独)**

```bash
cd src-tauri
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk ANDROID_HOME=$HOME/Android/Sdk ANDROID_NDK_ROOT=$HOME/Android/Sdk/ndk/27.2.12479018
CARGO_BUILD_JOBS=3 cargo tauri android build --debug --target x86_64 --apk
```

Expected: `src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` ができる。ユーザーの `cargo tauri dev` が動いていれば(`ss -ltn | grep 5173`)、`CARGO_TARGET_DIR=$HOME/.cache/tsumugi-425/target` で別の出力先にする。

- [ ] **Step 2: エミュレーターを起動する**

`~/.config/.android/avd/tsumugi-e2e.avd`(API 36、WebView 133。ログイン済みアカウントとノートのキャッシュがある)を `~/.cache/tsumugi-425/avd/` へ `cp -r --reflink=auto` でコピーし、`.ini` の `path=` を書き換えて使う。

```bash
W=$HOME/.cache/tsumugi-425
(cd $W && nohup env -u WAYLAND_DISPLAY ANDROID_AVD_HOME=$W/avd systemd-run --user --scope -p MemoryHigh=5500M -p MemoryMax=6G -p MemorySwapMax=0 \
  ~/Android/Sdk/emulator/emulator -avd tsumugi-425b -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect -no-snapshot -memory 2048 -port 5570 > $W/emulator.log 2>&1 &)
```

起動の完了は `adb -s emulator-5570 shell getprop sys.boot_completed` が `1` になるまで待つ。APK は `adb -s emulator-5570 install -r <apk>`、起動は `adb -s emulator-5570 shell monkey -p com.onodai.tsumugi.debug -c android.intent.category.LAUNCHER 1`(復元に 20 秒ほどかかる)。

- [ ] **Step 3: WebView を CDP で読めるようにする**

スクラッチに `cdp.mjs` を作る(リポジトリには入れない)。

```js
// usage: node cdp.mjs <port> <js-file>  — WebView で式を評価し、結果を JSON で出す
import fs from "node:fs";
const [port, file] = process.argv.slice(2);
const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = list.find((t) => t.type === "page") ?? list[0];
const ws = new WebSocket(page.webSocketDebuggerUrl);
ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression: fs.readFileSync(file, "utf8"), awaitPromise: true, returnByValue: true } }));
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) { console.log(JSON.stringify(d.result?.result?.value ?? d)); process.exit(0); } };
setTimeout(() => { console.error("timeout"); process.exit(1); }, 20000);
```

接続: `PID=$(adb -s emulator-5570 shell pidof com.onodai.tsumugi.debug | tr -d '\r'); adb -s emulator-5570 forward tcp:9334 localabstract:webview_devtools_remote_$PID`。アプリを起動し直したら PID が変わるので、`forward --remove` してからやり直す。

倍率を変える: 設定画面のスライダーを操作して「保存」を押す(本物のタップ)。または CDP から `window.__TAURI_INTERNALS__.invoke` で設定を保存する。確認用の測定式の例:

```js
(() => ({ scale: +visualViewport.scale.toFixed(3), innerW: innerWidth, innerH: innerHeight,
  meta: document.querySelector('meta[name=viewport]').content,
  kb: getComputedStyle(document.documentElement).getPropertyValue("--keyboard-inset"),
  safeTop: getComputedStyle(document.documentElement).getPropertyValue("--safe-top"),
  rootH: document.getElementById("app").getBoundingClientRect().height }))()
```

- [ ] **Step 4: 検証の表を埋める**

操作は `adb -s emulator-5570 shell input tap` の本物のタップ(CDP の `.click()` は使わない)。画面は `adb -s emulator-5570 exec-out screencap -p > <ファイル>` で撮って目で確認する。倍率は設定画面で保存して反映させる。

| 項目 | 倍率 | 合格の基準 |
|---|---|---|
| ホーム画面(カラム、下端のステータスバー、FAB) | 50 / 60 / 80 / 100 / 150 / 200 | 下端のバーが画面内にあり、横にはみ出さない。`rootH` ≒ `innerH` |
| ノートの「…」、リアクションピッカー、アカウント選択、メニュー類 | 60 / 150 / 200 | アンカーの近くに正しく出て、画面外に出ない |
| 投稿欄とキーボード | 60 / 150 / 200 | `--keyboard-inset` × `density × scale` が生のキーボード高さ(約 883px)と一致。フォーカスした欄が見える |
| 設定画面と `SaveBar`(キーボード表示中を含む) | 60 / 150 / 200 | 保存ボタンがキーボードの上に出る |
| プロフィール(全画面)、メディアビューア | 150 | 画面に収まる |
| 横スワイプの Scroll Snap(カラムの切り替え) | 60 / 150 | 1 カラムずつ吸着する |
| 画面の回転(`adb -s emulator-5570 shell settings put system accelerometer_rotation 0; ... user_rotation 1`) | 80 / 150 | メタの `width` が新しい基準幅に変わり、横にはみ出さない |
| 150 → 100 に戻す | — | メタが元の `width=device-width, initial-scale=1.0, viewport-fit=cover` に戻り、`--safe-*` のインライン指定が消える |
| 100% のときの挙動が変更前と同じ(`useWideViewPort` の影響) | 100 | `innerWidth` が変更前と同じ。ダブルタップで拡大されない。ピンチの挙動が変わっていない |

**50% が崩れたとき**: 判断基準(spec の「決定事項」)は「ノート、メニュー、投稿欄、設定画面が横にはみ出さず、操作できること」。満たさなければ、`UI_SCALE_MIN` を Android だけ 60 にする変更を、この Task の追加コミットとして行う(テストと説明文も合わせる)。

API 34(WebView 113)のエミュレーターでも、拡大側(100 / 150 / 200)で、ホーム画面、ノートのメニュー、投稿欄とキーボードを確認する。

- [ ] **Step 5: 後片付け**

```bash
adb -s emulator-5570 forward --remove tcp:9334
adb -s emulator-5570 emu kill
rm -rf $HOME/.cache/tsumugi-425
```

`pkill` / `killall` は使わない。自分で起動したプロセスだけを、正確な PID で止める。

- [ ] **Step 6: 結果を記録する**

表の結果(合格 / 不合格、気付いた点、スクリーンショットで見た内容)を、PR の本文に「手動検証」として書く。実機(Pixel 8 Pro)での確認は、利用者の承認を取ってから行い、WebView の版、100% のときの `env(safe-area-inset-*)` と Kotlin のインセットの一致、主要項目の結果を、同じ PR に追記する。

## 完了後

- `cd frontend && npx vitest run && pnpm check && pnpm lint` を実行し、すべて終了コード 0 であること。
- **push と PR は、利用者に確認してから行う**(`CLAUDE.md`: PR の本文は `.github/pull_request_template.md` の構造に手で合わせる。`Fixes #425` を入れる。push のあとに CI を待たない)。
- マージは通常のマージコミット(`gh pr merge --merge`)。
