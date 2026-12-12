import { afterEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { localeState, setCurrentLocale } = await import("./locale.svelte");
const { refreshLocale, LOCALE_TIMEOUT_MS } = await import("./refreshLocale");

describe("refreshLocale", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    invokeMock.mockReset();
    setCurrentLocale("ja");
  });

  it("Rust が決めた言語を使う", async () => {
    setCurrentLocale("xx");
    invokeMock.mockResolvedValue("ja");
    await refreshLocale();
    expect(localeState.current).toBe("ja");
  });

  it("取得に失敗しても例外を出さず、今の言語のまま", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    invokeMock.mockRejectedValue(new Error("boom"));
    await expect(refreshLocale()).resolves.toBeUndefined();
    expect(localeState.current).toBe("ja");
  });

  it("返らなくても打ち切る", async () => {
    vi.useFakeTimers();
    invokeMock.mockReturnValue(new Promise(() => {}));
    const done = refreshLocale();
    await vi.advanceTimersByTimeAsync(LOCALE_TIMEOUT_MS);
    await expect(done).resolves.toBeUndefined();
    expect(localeState.current).toBe("ja");
  });
});
