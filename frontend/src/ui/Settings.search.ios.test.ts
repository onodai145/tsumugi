import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";

// platform はモジュール読み込み時に決まるので、ios 固定のモックで別ファイルにしている。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "ios" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("9.9.9") }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: Settings } = await import("./Settings.svelte");
const { default: AppearanceSection } = await import("./settings/AppearanceSection.svelte");
const { SETTINGS_SEARCH_INDEX } = await import("./settings/searchIndex");
const { app } = await import("../lib/store.svelte");

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
  app.ui = { ...app.ui, uiMode: "mobile" };
});
afterEach(() => {
  cleanup();
  app.ui = { ...app.ui, uiMode: "auto" };
});

describe("設定の検索(iOS)", () => {
  it("効かない UIスケール(notIos)は結果に出ない", async () => {
    const { getByTestId } = render(Settings, { props: { onclose: () => {}, onAddAccount: () => {}, onReauth: () => {} } });
    await fireEvent.input(getByTestId("settings-search-input"), { target: { value: "UIスケール" } });
    expect(getByTestId("settings-search-empty")).not.toBeNull();
  });

  it("notIos のエントリは、iOS では実際に DOM に無い(宣言と実装のずれを検出)", () => {
    render(AppearanceSection);
    const notIos = SETTINGS_SEARCH_INDEX.filter((e) => e.notIos);
    expect(notIos.length).toBeGreaterThan(0);
    for (const e of notIos) expect(document.getElementById(e.anchorId), e.fieldLabel()).toBeNull();
  });
});
