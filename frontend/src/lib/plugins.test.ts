import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PluginInfo } from "../bindings/tauri.gen";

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

const { plugins, actionsFor, runPlugin, livePluginItems, livePluginActions, pluginKeyItem, findPluginAction } =
  await import("./plugins.svelte");

const info = (over: Partial<PluginInfo> = {}): PluginInfo => ({
  id: "p",
  name: "P",
  version: "1",
  author: "",
  description: "",
  enabled: true,
  permissions: [],
  apiRead: [],
  apiWrite: [],
  actions: [{ id: "a", on: "note", label: "A" }],
  problem: null,
  ...over,
});
const item = { key: "p/a", pluginId: "p", actionId: "a", label: "A", pluginName: "P" };
const target = { type: "note", noteId: "n" } as const;

beforeEach(() => {
  invokeMock.mockReset();
  plugins.enabled = true;
  plugins.list = [];
  plugins.notice = null;
  plugins.running = [];
});

describe("actionsFor", () => {
  it("有効で問題の無いプラグインの、対象が合う操作だけを返す", () => {
    plugins.list = [
      info(),
      info({ id: "off", enabled: false }),
      info({ id: "bad", problem: { code: "pluginFile" } }),
      info({ id: "u", actions: [{ id: "a", on: "user", label: "U" }] }),
    ];
    expect(actionsFor("note").map((a) => a.key)).toEqual(["p/a"]);
    plugins.enabled = false;
    expect(actionsFor("note")).toEqual([]);
  });
});

describe("runPlugin", () => {
  it("実行中の同じ操作は始めない。終わったら message を通知する", async () => {
    let finish!: (v: unknown) => void;
    invokeMock.mockReturnValue(new Promise((r) => (finish = r)));
    const first = runPlugin("acc", item, target);
    expect(await runPlugin("acc", item, target)).toBeNull();
    finish({ message: "done", compose: null });
    await first;
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(plugins.notice).toMatchObject({ text: "P: done", error: false });
    expect(plugins.running).toEqual([]);
  });

  it("失敗はエラーとして通知する", async () => {
    invokeMock.mockRejectedValue({ kind: "localized", message: { code: "pluginBusy" } });
    expect(await runPlugin("acc", item, target)).toBeNull();
    expect(plugins.notice?.error).toBe(true);
    expect(plugins.notice?.text).toContain("実行待ち");
    expect(plugins.running).toEqual([]);
  });
});

describe("キーからの引き当て", () => {
  const two = () => [
    info({
      actions: [
        { id: "a", on: "note", label: "A" },
        { id: "u", on: "user", label: "U" },
        { id: "c", on: "compose", label: "C" },
      ],
    }),
    info({ id: "off", enabled: false, actions: [{ id: "x", on: "note", label: "X" }] }),
    info({ id: "bad", problem: { code: "pluginFile" }, actions: [{ id: "y", on: "note", label: "Y" }] }),
  ];

  it("livePluginItems: 有効で問題の無いプラグインの操作を、対象の種類つきで返す", () => {
    plugins.list = two();
    expect(livePluginItems().map((i) => `${i.pluginId}/${i.actionId}:${i.on}`)).toEqual([
      "p/a:note",
      "p/u:user",
      "p/c:compose",
    ]);
  });

  it("livePluginActions: 操作名の一覧。全体スイッチがオフなら空", () => {
    plugins.list = two();
    expect([...livePluginActions()].sort()).toEqual(["plugin:p/a", "plugin:p/c", "plugin:p/u"]);
    plugins.enabled = false;
    expect(livePluginActions()).toEqual([]);
  });

  it("pluginKeyItem: 割り当てたキーと種類が合う操作を返す", () => {
    plugins.list = two();
    const overrides = { "plugin:p/a": "g", "plugin:p/c": "ctrl+k" };
    expect(pluginKeyItem("g", overrides, "note")?.actionId).toBe("a");
    expect(pluginKeyItem("ctrl+k", overrides, "compose")?.actionId).toBe("c");
  });

  it("pluginKeyItem: 種類が違う、未割り当て、無効なプラグインは null", () => {
    plugins.list = two();
    const overrides = { "plugin:p/a": "g", "plugin:off/x": "h" };
    expect(pluginKeyItem("g", overrides, "user")).toBeNull();
    expect(pluginKeyItem("z", overrides, "note")).toBeNull();
    expect(pluginKeyItem("h", overrides, "note")).toBeNull();
  });

  it("pluginKeyItem: 予約済みのキー(保存されていても)は返さない", () => {
    plugins.list = two();
    expect(pluginKeyItem("ctrl+c", { "plugin:p/a": "ctrl+c" }, "note")).toBeNull();
    expect(pluginKeyItem("ctrl+Enter", { "plugin:p/c": "ctrl+Enter" }, "compose")).toBeNull();
  });

  it("findPluginAction: ID から見つける。無効なものは null", () => {
    plugins.list = two();
    expect(findPluginAction("p", "u")?.on).toBe("user");
    expect(findPluginAction("off", "x")).toBeNull();
    expect(findPluginAction("p", "nope")).toBeNull();
  });
});
