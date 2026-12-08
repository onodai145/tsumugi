import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";

// isMobilePlatform / isAndroidPlatform はモジュール読み込み時に決まるので、android 固定のモックで別ファイルにしている。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "android" }));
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

describe("AppearanceSection UIスケール(Android)", () => {
  it("スライダーが出て、範囲と刻みはデスクトップと同じ", () => {
    const { container } = render(AppearanceSection);
    const label = container.querySelector("#field-appearance-ui-scale");
    expect(label).not.toBeNull();
    const slider = label!.querySelector('input[type="range"]') as HTMLInputElement;
    expect(slider.min).toBe("50");
    expect(slider.max).toBe("200");
    expect(slider.step).toBe("5");
  });

  it("デスクトップ向けの説明(カラム数が減る)も、効くかどうか未確認のピンチ操作の説明も出さない", () => {
    const { container } = render(AppearanceSection);
    expect(container.textContent).toContain("UI全体の大きさを変えます");
    expect(container.textContent).not.toContain("ピンチ操作");
    expect(container.textContent).not.toContain("カラム数");
  });
});
