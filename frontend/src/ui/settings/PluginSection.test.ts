import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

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

const { default: PluginSection } = await import("./PluginSection.svelte");
const { plugins } = await import("../../lib/plugins.svelte");

const info = {
  id: "p",
  name: "あとで読む",
  version: "1.2",
  author: "me",
  description: "説明",
  enabled: true,
  permissions: ["url:open"],
  apiRead: ["notes/show"],
  apiWrite: ["clips/add-note"],
  actions: [],
  problem: null,
};
const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd);
const serve = (enabled: boolean, list: unknown[], over: Record<string, () => Promise<unknown>> = {}) =>
  invokeMock.mockImplementation((cmd: string) =>
    over[cmd] ? over[cmd]() : Promise.resolve({ enabled, plugins: list }),
  );

beforeEach(() => {
  invokeMock.mockReset();
  plugins.enabled = false;
  plugins.list = [];
});
afterEach(() => cleanup());

describe("PluginSection", () => {
  it("既定はオフで注意書きがある。一覧に権限と API を出す", async () => {
    serve(false, [info]);
    const { getByTestId, findByTestId } = render(PluginSection);
    const row = await findByTestId("plugin-p");
    expect((getByTestId("plugins-enabled") as HTMLInputElement).checked).toBe(false);
    expect(getByTestId("plugins-warning").textContent).toContain("信頼できる");
    for (const part of ["あとで読む", "1.2", "me", "説明", "notes/show", "clips/add-note", "URL を開く"]) {
      expect(row.textContent).toContain(part);
    }
  });

  it("有効化に失敗したら、チェックを戻して理由を出す", async () => {
    serve(false, [], {
      set_plugins_enabled: () => Promise.reject({ kind: "localized", message: { code: "pluginFile" } }),
    });
    const { getByTestId, findByRole } = render(PluginSection);
    const box = getByTestId("plugins-enabled") as HTMLInputElement;
    await fireEvent.click(box);
    expect((await findByRole("alert")).textContent).toContain("読み書き");
    expect(box.checked).toBe(false);
  });

  it("削除は確認してから", async () => {
    serve(true, [info]);
    const { findByTestId, getByText } = render(PluginSection);
    await fireEvent.click(await findByTestId("plugin-remove-p"));
    expect(calls("remove_plugin")).toHaveLength(0);
    await fireEvent.click(getByText("削除する"));
    await waitFor(() => expect(calls("remove_plugin")[0][1]).toEqual({ id: "p" }));
  });
});
