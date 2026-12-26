import { cleanup, fireEvent, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { t } from "../../lib/i18n";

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

const { default: KeysSection } = await import("./KeysSection.svelte");
const { app } = await import("../../lib/store.svelte");
const { plugins } = await import("../../lib/plugins.svelte");

const base = {
  version: "1", author: "", description: "", enabled: true,
  permissions: [], apiRead: [], apiWrite: [], problem: null,
};

beforeEach(() => {
  plugins.enabled = true;
  plugins.list = [
    {
      ...base, id: "p", name: "P",
      actions: [
        { id: "n", on: "note", label: "Note one" },
        { id: "c", on: "compose", label: "Compose one" },
      ],
    },
    { ...base, id: "off", name: "Off", enabled: false, actions: [{ id: "x", on: "note", label: "Hidden" }] },
  ];
  app.ui = { ...app.ui, keymap: {} };
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  plugins.enabled = false;
  plugins.list = [];
  app.ui = { ...app.ui, keymap: {} };
});

function rowOf(r: { getByText: (text: string) => HTMLElement }, label: string): HTMLElement {
  return r.getByText(label).closest("tr") as HTMLElement;
}

async function assign(row: HTMLElement, key: string, mods: KeyboardEventInit = {}) {
  await fireEvent.click(within(row).getByRole("button", { name: t("settings_keys_change") }));
  await fireEvent.keyDown(window, { key, ...mods });
}

describe("KeysSection のプラグインの操作(Issue #559)", () => {
  it("有効なプラグインの操作だけが、未割り当てで並ぶ", () => {
    const r = render(KeysSection);
    expect(within(rowOf(r, "P: Note one")).getByText(t("settings_keys_unassigned"))).toBeTruthy();
    expect(r.getByText("P: Compose one")).toBeTruthy();
    expect(r.queryByText("Off: Hidden")).toBeNull();
  });

  it("プラグインが無ければ、見出しも出さない", () => {
    plugins.list = [];
    const r = render(KeysSection);
    expect(r.queryByText(t("settings_keys_plugins"))).toBeNull();
  });

  it("割り当てると、操作名をキーにして保存する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "g");
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "plugin:p/n": "g" }));
  });

  it("解除すると、その操作の割り当てだけを消す", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:p/n": "g", "note.next": "x" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await fireEvent.click(within(rowOf(r, "P: Note one")).getByRole("button", { name: t("settings_keys_unassign") }));
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "note.next": "x" }));
  });

  it("組み込みの操作と同じキーは、保存せずに拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "j"); // note.next の既定
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: t("keymap_note_next") }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("別のプラグインの操作と同じキーも拒否する", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:p/n": "ctrl+k" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "k", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: "P: Note one" }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("投稿欄の操作は、修飾キーなしを拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "g");
    await waitFor(() => expect(r.getByText(t("settings_keys_need_modifier"))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("投稿欄の操作は、修飾キー付きなら割り当てられる", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Compose one"), "g", { ctrlKey: true });
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "plugin:p/c": "ctrl+g" }));
  });

  it("文字編集のキーと、投稿のキーは拒否する", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "c", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_edit_reserved"))).toBeTruthy());
    // 拒否したあともキー入力待ちが続く(押し直せる)ので、「変更」は押さずにキーだけ押す。
    await fireEvent.keyDown(window, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_edit_reserved"))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("無効なプラグインの保存済みのキーとも、重複を拒否する", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:off/x": "ctrl+k" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "k", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: "Off: Hidden" }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("削除したプラグインの保存済みのキーとも、重複を拒否する(ID で示す)", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:gone/z": "ctrl+l" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, "P: Note one"), "l", { ctrlKey: true });
    await waitFor(() => expect(r.getByText(t("settings_keys_conflict", { label: "gone/z" }))).toBeTruthy());
    expect(save).not.toHaveBeenCalled();
  });

  it("「すべて既定に戻す」は、見えない(無効なプラグインの)割り当てを残す", async () => {
    app.ui = { ...app.ui, keymap: { "plugin:off/x": "ctrl+k", "note.next": "w" } };
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await fireEvent.click(r.getByRole("button", { name: t("settings_keys_reset_all") }));
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "plugin:off/x": "ctrl+k" }));
  });

  it("見える割り当てが無ければ、「すべて既定に戻す」は押せない", () => {
    app.ui = { ...app.ui, keymap: { "plugin:off/x": "ctrl+k" } };
    const r = render(KeysSection);
    expect((r.getByRole("button", { name: t("settings_keys_reset_all") }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("組み込みの操作の割り当ては、今までどおり動く", async () => {
    const save = vi.spyOn(app, "setKeymap").mockResolvedValue();
    const r = render(KeysSection);
    await assign(rowOf(r, t("keymap_note_next")), "w");
    await waitFor(() => expect(save).toHaveBeenCalledWith({ "note.next": "w" }));
  });
});
