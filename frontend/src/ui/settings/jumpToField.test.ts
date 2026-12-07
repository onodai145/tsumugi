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
