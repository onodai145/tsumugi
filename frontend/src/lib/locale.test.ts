import { afterEach, describe, expect, it, vi } from "vitest";
import indexHtml from "../../index.html?raw";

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

  it("打ち切った後に返っても反映する", async () => {
    vi.useFakeTimers();
    setCurrentLocale("xx");
    let resolve!: (value: string) => void;
    invokeMock.mockReturnValue(new Promise<string>((r) => (resolve = r)));
    const done = refreshLocale();
    await vi.advanceTimersByTimeAsync(LOCALE_TIMEOUT_MS);
    await done;
    expect(localeState.current).toBe("xx");
    resolve("ja");
    await vi.advanceTimersByTimeAsync(0);
    expect(localeState.current).toBe("ja");
  });

  it("古い呼び出しが後から返っても、新しい結果を残す", async () => {
    const resolvers: ((value: string) => void)[] = [];
    invokeMock.mockImplementation(() => new Promise<string>((r) => resolvers.push(r)));
    const first = refreshLocale();
    const second = refreshLocale();
    resolvers[1]("new");
    await second;
    resolvers[0]("old");
    await first;
    expect(localeState.current).toBe("new");
  });

  it("言語が取れなくても、html の lang は既定の言語になる", () => {
    const doc = new DOMParser().parseFromString(indexHtml, "text/html");
    expect(doc.documentElement.lang).toBe(localeState.current);
  });
});
