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
