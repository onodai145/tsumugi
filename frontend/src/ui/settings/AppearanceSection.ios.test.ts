import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";

// isIosPlatform はモジュール読み込み時に決まるので、android 固定のモックで別ファイルにしている。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "ios" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: AppearanceSection } = await import("./AppearanceSection.svelte");

afterEach(() => cleanup());

describe("AppearanceSection UIスケール(iOS)", () => {
  it("効かないので、スライダーを出さない", () => {
    const { container } = render(AppearanceSection);
    expect(container.querySelector("#field-appearance-ui-scale")).toBeNull();
    expect(container.textContent).not.toContain("UI全体の大きさを変えます");
  });
});
