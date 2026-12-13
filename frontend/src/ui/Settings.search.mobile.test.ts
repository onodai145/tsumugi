import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";

// isMobilePlatform はモジュール読み込み時に決まるので、android 固定のモックで別ファイルにしている。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "android" }));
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

const scrollSpy = vi.fn();
// Settings 自身も選択中のタブを scrollIntoView するので、項目(field-)への呼び出しだけを見る。
const fieldTargets = () => (scrollSpy.mock.contexts as HTMLElement[]).filter((el) => el.id?.startsWith("field-"));

beforeEach(() => {
  Element.prototype.scrollIntoView = scrollSpy;
  scrollSpy.mockClear();
  app.ui = { ...app.ui, uiMode: "mobile" };
});
afterEach(() => {
  cleanup();
  app.ui = { ...app.ui, uiMode: "auto" };
});

function renderSettings() {
  return render(Settings, { props: { onclose: () => {}, onAddAccount: () => {}, onReauth: () => {} } });
}
async function type(input: HTMLElement, value: string) {
  await fireEvent.input(input, { target: { value } });
}

describe("設定の検索(モバイル)", () => {
  it("検索中もタブ帯は残り、結果は本文の位置に出る。本文は消えずに隠れる", async () => {
    const { getByTestId, queryByTestId } = renderSettings();
    const section = getByTestId("settings-section");
    expect(section.querySelector("h3")).not.toBeNull(); // 初期タブ(通知)の本文
    await type(getByTestId("settings-search-input"), "背景");
    expect(queryByTestId("settings-tab-strip")).not.toBeNull();
    expect(section.querySelectorAll('[data-testid="settings-search-result"]').length).toBeGreaterThan(0);
    expect(section.querySelector(".hidden h3")).not.toBeNull(); // 本文は DOM に残り、隠されている
  });

  it("結果を選ぶとそのセクションに切り替わり、項目へスクロールし、本文が戻る", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "背景メディア");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    expect(fieldTargets()[0].id).toBe("field-background-media");
    expect(getByTestId("settings-section").querySelector(".hidden")).toBeNull();
  });

  it("モバイルに無い MCP は結果に出ない", async () => {
    const { getByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "MCP");
    expect(getByTestId("settings-search-empty")).not.toBeNull();
  });

  it("UIスケールはモバイルでも結果に出て、選ぶと項目へ移動する", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "UIスケール");
    expect(getAllByTestId("settings-search-result").length).toBe(1);
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    expect(fieldTargets()[0].id).toBe("field-appearance-ui-scale");
  });

  it("desktopOnly のエントリは、モバイルでは実際に DOM に無い(宣言と実装のずれを検出)", () => {
    render(AppearanceSection);
    // 今は desktopOnly の項目が無いが、仕組み(Settings.svelte の絞り込み)は残してあるため、この検査も残す。
    const desktopOnly = SETTINGS_SEARCH_INDEX.filter((e) => e.desktopOnly);
    for (const e of desktopOnly) expect(document.getElementById(e.anchorId), e.fieldLabel()).toBeNull();
  });

  it("モバイル専用のハプティクスは結果に出る", async () => {
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "ハプティクス");
    expect(getAllByTestId("settings-search-result").length).toBe(1);
  });
});
