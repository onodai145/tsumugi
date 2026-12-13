import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { app } = await import("./store.svelte");
const commandsCalled = () => invokeMock.mock.calls.map((c) => c[0]);

describe("表示言語の保存", () => {
  it("表示言語を変えたときだけ、言語を取り直す", async () => {
    invokeMock.mockImplementation(async (cmd: string) => (cmd === "get_ui_locale" ? "ja" : null));
    await app.updateUiPrefs({ theme: "dark" });
    expect(commandsCalled()).not.toContain("get_ui_locale");
    await app.updateUiPrefs({ uiLanguage: "ja" });
    expect(commandsCalled()).toContain("get_ui_locale");
  });

  it("言語の取得が返らなくても、保存の後の反映を待たせない", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation((cmd: string) => (cmd === "get_ui_locale" ? new Promise(() => {}) : Promise.resolve(null)));
    let done = false;
    const saved = app.updateUiPrefs({ uiLanguage: "ja", theme: "dark" }).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(0);
    const appliedWithoutWaiting = done && document.documentElement.classList.contains("dark");
    await vi.advanceTimersByTimeAsync(5000);
    await saved;
    vi.useRealTimers();
    expect(appliedWithoutWaiting).toBe(true);
  });

  it("未知の言語を保存しようとしたら、自動にする", async () => {
    invokeMock.mockImplementation(async (cmd: string) => (cmd === "get_ui_locale" ? "ja" : null));
    await app.updateUiPrefs({ uiLanguage: "fr" });
    expect(app.ui.uiLanguage).toBe("auto");
  });

  it("起動時に読んだ未知の言語は、自動として扱う", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_ui_prefs") return { ...app.ui, uiLanguage: "fr" };
      if (cmd === "get_ui_locale") return "ja";
      if (cmd === "get_notify") return { ...app.notify };
      return ["list_accounts", "list_groups", "list_columns", "accounts_without_token"].includes(cmd) ? [] : null;
    });
    app.ui = { ...app.ui, uiLanguage: "ja" };
    await app.boot().catch(() => {});
    app.teardown();
    expect(app.ui.uiLanguage).toBe("auto");
  });
});
