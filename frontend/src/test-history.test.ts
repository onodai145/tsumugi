import { describe, expect, it, vi } from "vitest";
import { settleHistory } from "./test-history";

// CI で、テストのプロセスが止まった場合を再現する。
const stall = (ms: number) => {
  for (const start = Date.now(); Date.now() - start < ms; );
};

describe("settleHistory", () => {
  it("待ちの間にプロセスが止まっても、popstate を受けてから解ける", async () => {
    history.pushState({ n: 1 }, "");
    const onPop = vi.fn();
    addEventListener("popstate", onPop, { once: true });
    history.back();
    const waiting = settleHistory();
    stall(50);
    await waiting;
    expect(onPop).toHaveBeenCalledTimes(1);
  });

  it("popstate の中で次の移動を出しても、続く移動まで待つ", async () => {
    for (let n = 1; n <= 4; n++) history.pushState({ n }, "");
    const landed: unknown[] = [];
    const onPop = (e: PopStateEvent) => {
      landed.push(e.state?.n);
      if (landed.length < 4) history.go(-1);
    };
    addEventListener("popstate", onPop);
    history.go(-1);
    const waiting = settleHistory();
    stall(50);
    await waiting;
    removeEventListener("popstate", onPop);
    expect(landed).toEqual([3, 2, 1, undefined]);
  });
});
