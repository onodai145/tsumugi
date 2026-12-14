import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { clampMenuTop, placeReactionPicker, placeVertically, placementStyle, visibleBottom } from "./popoverPosition";

const setViewport = (h: number) => Object.defineProperty(window, "innerHeight", { value: h, configurable: true });
const setKeyboard = (px: number | null) => {
  if (px === null) document.documentElement.style.removeProperty("--keyboard-inset");
  else document.documentElement.style.setProperty("--keyboard-inset", `${px}px`);
};

beforeEach(() => setViewport(800));
afterEach(() => setKeyboard(null));

describe("popoverPosition", () => {
  it("visibleBottomはキーボードが覆う高さを引く(未設定なら画面下端)", () => {
    expect(visibleBottom()).toBe(800);
    setKeyboard(300);
    expect(visibleBottom()).toBe(500);
  });

  it("下に十分な空きがあればアンカーの下に出す", () => {
    expect(placeVertically({ top: 100, bottom: 130 }, 200)).toEqual({ top: 134 });
  });

  it("下に空きが無く上にあるなら、アンカーの上に出す(画面下端からの距離で指定)", () => {
    // アンカー上端700 → 画面下端(800)からの距離100 + 隙間4
    expect(placeVertically({ top: 700, bottom: 730 }, 200)).toEqual({ bottom: 104 });
  });

  it("キーボードで可視領域が縮んだぶんも考慮して上に出す", () => {
    setKeyboard(300); // 可視下端500
    expect(placeVertically({ top: 440, bottom: 470 }, 200)).toEqual({ bottom: 364 });
  });

  it("上下どちらにも収まらないときは広い側(同じなら下)に出す", () => {
    setViewport(300);
    expect(placeVertically({ top: 100, bottom: 130 }, 400)).toEqual({ top: 134 }); // 下170 > 上100
    expect(placeVertically({ top: 180, bottom: 210 }, 400)).toEqual({ bottom: 124 }); // 下90 < 上180
  });

  it("placementStyleはtopまたはbottomの指定だけを含む", () => {
    expect(placementStyle(12, { top: 34 })).toBe("left:12px;top:34px");
    expect(placementStyle(12, { bottom: 56 })).toBe("left:12px;bottom:56px");
  });
});

describe("placeReactionPicker", () => {
  const setWidth = (w: number) => Object.defineProperty(window, "innerWidth", { value: w, configurable: true });
  const anchor = (left: number, top: number) => ({ left, right: left + 24, top, bottom: top + 24 });
  // ピッカーの実寸は 300×380(画面が狭いときは 100vw-16px まで縮む。ReactionPicker.svelte)。
  const width = () => Math.min(300, window.innerWidth - 16);

  it.each([
    [298, 100],
    [224, 170],
    [308, 280],
  ])("幅%ipxの画面でも、左右がはみ出さない(アンカー left=%i)", (w, left) => {
    setWidth(w);
    for (const align of ["start", "end"] as const) {
      const p = placeReactionPicker(anchor(left, 100), align);
      expect(p.left).toBeGreaterThanOrEqual(8);
      expect(p.left + width()).toBeLessThanOrEqual(w - 8);
    }
  });

  it("広い画面の右端では、実寸の幅(300px)で左へ寄せる", () => {
    setWidth(1000);
    expect(placeReactionPicker(anchor(900, 100), "start").left).toBe(692);
  });

  it("start はアンカーの左端、end はアンカーの右端に揃える", () => {
    setWidth(1000);
    expect(placeReactionPicker(anchor(400, 100), "start").left).toBe(400);
    expect(placeReactionPicker(anchor(400, 100), "end").left).toBe(124);
  });

  it("下に実寸の高さが入るなら下、入らないなら上に出す", () => {
    setWidth(1000);
    expect(placeReactionPicker(anchor(100, 100), "start", 6).top).toBe(130);
    expect(placeReactionPicker(anchor(100, 700), "start", 6).top).toBe(314);
  });

  it("上下どちらにも入りきらないときは、画面内に収まる位置にする", () => {
    setWidth(1000);
    setViewport(500);
    const p = placeReactionPicker(anchor(100, 250), "start");
    expect(p.top).toBeGreaterThanOrEqual(8);
    expect(p.top + 380).toBeLessThanOrEqual(500 - 8);
  });
});

describe("placeReactionPicker のステータスバー・ナビゲーションバー・キーボード", () => {
  const root = () => document.documentElement.style;
  const anchor = (top: number) => ({ left: 100, right: 124, top, bottom: top + 24 });
  beforeEach(() => Object.defineProperty(window, "innerWidth", { value: 298, configurable: true }));
  afterEach(() => {
    root().removeProperty("--safe-top");
    root().removeProperty("--safe-bottom");
  });

  it("空きが十分なら、高さは最大の380px", () => {
    setViewport(800);
    expect(placeReactionPicker(anchor(100), "start").maxHeight).toBe(380);
  });

  it("上端はステータスバー(--safe-top)に重ならない", () => {
    setViewport(498);
    root().setProperty("--safe-top", "25px");
    expect(placeReactionPicker(anchor(300), "start").top).toBeGreaterThanOrEqual(33);
  });

  it("下端はナビゲーションバー(--safe-bottom)に重ならない", () => {
    setViewport(420);
    root().setProperty("--safe-bottom", "24px");
    const p = placeReactionPicker(anchor(200), "start");
    expect(p.top + p.maxHeight).toBeLessThanOrEqual(420 - 24 - 8);
  });

  it("キーボードが出ているときは、その上に収まる高さと位置にする", () => {
    setViewport(665);
    root().setProperty("--safe-top", "33.5px");
    root().setProperty("--safe-bottom", "16px");
    setKeyboard(270);
    const p = placeReactionPicker(anchor(100), "end");
    expect(p.top).toBeGreaterThanOrEqual(41.5);
    expect(p.top + p.maxHeight).toBeLessThanOrEqual(665 - 270 - 8);
    expect(p.maxHeight).toBeLessThan(380);
  });

  it("空きが極端に小さくても、操作できる高さ(160px)は残す", () => {
    setViewport(300);
    setKeyboard(200);
    expect(placeReactionPicker(anchor(10), "start").maxHeight).toBe(160);
  });
});

describe("clampMenuTop", () => {
  it("下に収まれば位置を変えず、はみ出す分だけ上げ、上端より上には出さない", () => {
    expect(clampMenuTop(100, 200, 800)).toBe(100);
    expect(clampMenuTop(700, 200, 800)).toBe(592);
    expect(clampMenuTop(700, 900, 800)).toBe(8);
  });
});
