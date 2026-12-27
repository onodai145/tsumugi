import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { settleHistory } from "../test-history";

// history.back()のpopstateは非同期なので、イベントループを少し回して待つ
const settle = settleHistory;
// release直後に積まれるマイクロタスク(history.goの一括発行)を流す
const flushMicrotasks = () => Promise.resolve();

let mod: typeof import("./modalHistory");
const releases: Array<() => void> = [];

function open(onclose = vi.fn()) {
  const release = mod.pushModalHistory(onclose);
  releases.push(release);
  return { onclose, release };
}

const depth = () => (history.state as { tsumugiModal?: number } | null)?.tsumugiModal ?? 0;

beforeEach(async () => {
  // モジュール内のスタック/カウンタをテストごとに初期化する
  vi.resetModules();
  mod = await import("./modalHistory");
});

afterEach(async () => {
  vi.useRealTimers();
  releases.splice(0).forEach((r) => r());
  await settle();
  vi.restoreAllMocks();
});

describe("modalHistory", () => {
  it("開くと履歴を1つ積む", () => {
    const push = vi.spyOn(history, "pushState");
    open();
    expect(push).toHaveBeenCalledTimes(1);
    expect(push.mock.calls[0][0]).toEqual({ tsumugiModal: expect.any(Number) });
  });

  it("UIで閉じると履歴を1つ戻し、そのpopstateではoncloseを呼ばない", async () => {
    const go = vi.spyOn(history, "go");
    const { onclose, release } = open();
    release();
    await flushMicrotasks();
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith(-1);
    await settle();
    expect(onclose).not.toHaveBeenCalled();
  });

  it("戻る操作で最上段のoncloseを呼び、その後のreleaseでは履歴を戻さない", async () => {
    const { onclose, release } = open();
    history.back();
    await settle();
    expect(onclose).toHaveBeenCalledTimes(1);
    const go = vi.spyOn(history, "go");
    release();
    await flushMicrotasks();
    expect(go).not.toHaveBeenCalled();
  });

  it("重なっていると戻る操作ごとに1枚ずつ閉じる", async () => {
    const a = open();
    const b = open();
    history.back();
    await settle();
    expect(b.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).not.toHaveBeenCalled();
    b.release();
    history.back();
    await settle();
    expect(a.onclose).toHaveBeenCalledTimes(1);
  });

  it("同一tickに2枚閉じると1段ずつ戻し、二重にoncloseせず、その後のpushは即時に行われる", async () => {
    const start = depth();
    const go = vi.spyOn(history, "go");
    const a = open();
    const b = open();
    b.release();
    a.release();
    await flushMicrotasks();
    expect(go.mock.calls).toEqual([[-1]]); // 着地するまで次は出さない
    await settle();
    expect(go.mock.calls).toEqual([[-1], [-1]]);
    expect(depth()).toBe(start);
    expect(a.onclose).not.toHaveBeenCalled();
    expect(b.onclose).not.toHaveBeenCalled();
    const push = vi.spyOn(history, "pushState");
    open();
    expect(push).toHaveBeenCalledTimes(1);
  });

  it("releaseの二重呼び出しは何もしない", async () => {
    const go = vi.spyOn(history, "go");
    const { release } = open();
    release();
    release();
    await flushMicrotasks();
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith(-1);
  });

  it("自分の履歴に着地したpopstate(遅れて届いたもの等)ではoncloseしない", () => {
    const push = vi.spyOn(history, "pushState");
    const a = open();
    const id = push.mock.calls[0][0].tsumugiModal;
    window.dispatchEvent(new PopStateEvent("popstate", { state: { tsumugiModal: id } }));
    expect(a.onclose).not.toHaveBeenCalled();
  });

  it("より下の履歴に着地したpopstateは、積んである複数枚をまとめて閉じる", () => {
    const a = open();
    const b = open();
    window.dispatchEvent(new PopStateEvent("popstate", { state: null }));
    expect(b.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).toHaveBeenCalledTimes(1);
  });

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

  it("2枚を閉じる移動より先に利用者の戻るが着地しても、その戻るで閉じる画面は1枚だけ", async () => {
    const start = depth();
    const a = open();
    const b = open();
    const c = open();
    const d = open();
    // jsdom は、前の移動が適用される前の現在地から行き先を決めるので、出した順に適用する形を手で作る。
    const moves = [-1]; // 先に始まっていた利用者の戻る
    vi.spyOn(history, "go").mockImplementation((delta) => void moves.push(delta ?? 0));
    const landAll = () => {
      while (moves.length) {
        history.replaceState({ tsumugiModal: depth() + moves.shift()! }, "");
        window.dispatchEvent(new PopStateEvent("popstate", { state: history.state }));
      }
    };
    d.release();
    c.release();
    await flushMicrotasks();
    landAll();
    expect(b.onclose).toHaveBeenCalledTimes(1);
    expect(a.onclose).not.toHaveBeenCalled();
    expect(depth()).toBe(start + 1);
    // 後のテストに移動中の状態を残さない
    a.release();
    await flushMicrotasks();
    landAll();
    expect(depth()).toBe(start);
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
});
