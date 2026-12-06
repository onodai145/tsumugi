import { beforeEach, describe, expect, it, vi } from "vitest";

// store.svelte.ts が起動時に plugin-os を呼ぶため、Tauri ランタイム外で import が失敗しないようスタブする。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { app } = await import("./store.svelte");

beforeEach(() => {
  invokeMock.mockReset();
});

describe("通知音と背景の選択(Issue #612)", () => {
  it("通知音はRust側のダイアログで選び、data URLを受け取る", async () => {
    invokeMock.mockResolvedValue("data:audio/wav;base64,AAAA");
    const url = await app.pickNotifySoundFile();
    expect(url).toBe("data:audio/wav;base64,AAAA");
    expect(invokeMock).toHaveBeenCalledWith("pick_notify_sound");
  });

  it("通知音のダイアログをキャンセルするとnullになる", async () => {
    invokeMock.mockResolvedValue(null);
    expect(await app.pickNotifySoundFile()).toBeNull();
  });

  it("背景はRust側のダイアログで選び、種類とコピー後のパスを受け取る", async () => {
    invokeMock.mockResolvedValue({ kind: "video", absolutePath: "/data/backgrounds/x.mp4" });
    const media = await app.pickBackgroundMedia();
    expect(media).toEqual({ kind: "video", absolutePath: "/data/backgrounds/x.mp4" });
    expect(invokeMock).toHaveBeenCalledWith("pick_background_media");
  });

  it("背景のダイアログをキャンセルするとnullになる", async () => {
    invokeMock.mockResolvedValue(null);
    expect(await app.pickBackgroundMedia()).toBeNull();
  });
});
