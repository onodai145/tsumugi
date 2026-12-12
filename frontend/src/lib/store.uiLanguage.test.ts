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
});
