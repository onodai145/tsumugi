import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// 状態(元のメタ・直前の書き込み)をモジュール内に持つので、テストごとに読み込み直す。
vi.mock("./platform", () => ({ isMobilePlatform: true, isAndroidPlatform: true }));
const setZoomMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ setZoom: setZoomMock }) }));

const ORIGINAL = "width=device-width, initial-scale=1.0, viewport-fit=cover";
// 一度でも100%以外を適用したあとの100%。固定しないと、履歴を戻ったときに WebView が前の倍率を復元する(実機で確認)。
const LOCKED_100 = `${ORIGINAL}, minimum-scale=1, maximum-scale=1`;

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

  it("100%に戻すと、元の content に倍率1の固定を足したものになる", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    expect(meta().content).not.toBe(ORIGINAL);
    await applyUiScale(100);
    expect(meta().content).toBe(LOCKED_100);
  });

  it("倍率の変更と100%への復帰を繰り返しても、固定の指定が重ならない", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(150);
    await applyUiScale(100);
    await applyUiScale(60);
    await applyUiScale(100);
    expect(meta().content).toBe(LOCKED_100);
  });

  it("範囲外・壊れた値でも、有限の width で書く", async () => {
    const { applyUiScale } = await load();
    await applyUiScale(1000);
    expect(meta().content).toBe("width=206, initial-scale=2, minimum-scale=2, maximum-scale=2, viewport-fit=cover");
    await applyUiScale(Number.NaN);
    expect(meta().content).toBe(LOCKED_100);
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
    expect(meta().content).toBe(LOCKED_100);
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
