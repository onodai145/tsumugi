import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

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

const { plugins, notify } = await import("../lib/plugins.svelte");
const { default: PluginNotice } = await import("./PluginNotice.svelte");

afterEach(() => {
  cleanup();
  plugins.notice = null;
});

describe("PluginNotice", () => {
  it("プラグインの文字列は、HTML にせず文字のまま出して、閉じられる", async () => {
    const { findByTestId, queryByTestId, getByTitle } = render(PluginNotice);
    notify("<b>x</b>", true);
    const box = await findByTestId("plugin-notice");
    expect(box.textContent).toContain("<b>x</b>");
    expect(box.querySelector("b")).toBeNull();
    await fireEvent.click(getByTitle("閉じる"));
    expect(queryByTestId("plugin-notice")).toBeNull();
  });
});
