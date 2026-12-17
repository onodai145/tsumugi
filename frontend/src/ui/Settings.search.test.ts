import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { tick, type Component } from "svelte";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("9.9.9") }));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { SETTINGS_SEARCH_INDEX } = await import("./settings/searchIndex");
const { SECTION_LABELS } = await import("./settings/sections");
type SectionId = keyof typeof SECTION_LABELS;

// MCP の項目は get_mcp_status の応答後に描画される(生成された commands.* は invoke の生の戻り値を包む)。
const MCP_STATUS = { enabled: true, port: 51234, state: { type: "running" }, exposedAccountIds: [] };

const noop = () => {};

// 各セクションが描画するコンポーネント(Settings.svelte の sections スニペットと同じ構成)。
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Comp = [() => Promise<{ default: Component<any> }>, Record<string, unknown>?];
const SECTION_COMPONENTS: Record<SectionId, Comp[]> = {
  accounts: [[() => import("./settings/AccountsSection.svelte"), { onAddAccount: noop, onReauth: noop }]],
  layout: [[() => import("./settings/LayoutSection.svelte")]],
  mobile: [[() => import("./settings/MobileSection.svelte")]],
  appearance: [[() => import("./settings/AppearanceSection.svelte")]],
  background: [[() => import("./settings/BackgroundSection.svelte")]],
  reaction: [[() => import("./settings/ReactionSection.svelte")]],
  externalIntegration: [[() => import("./settings/ExternalIntegrationSection.svelte")]],
  mcp: [[() => import("./settings/McpSection.svelte")]],
  plugins: [[() => import("./settings/PluginSection.svelte")]],
  data: [[() => import("./settings/DataSection.svelte")], [() => import("./settings/CacheBackendSettings.svelte")]],
  notify: [[() => import("./settings/NotifySection.svelte")]],
  speech: [[() => import("./settings/SpeechSection.svelte")]],
  mute: [[() => import("./settings/MuteSection.svelte")]],
  keys: [[() => import("./settings/KeysSection.svelte")]],
  about: [[() => import("./settings/AboutSection.svelte")]],
  developer: [[() => import("./settings/DeveloperSection.svelte")]],
};
const SECTION_IDS = Object.keys(SECTION_LABELS) as SectionId[];

// 重いセクション(外観など)の初回 import は5秒を超えうるので、先にまとめて読み込む。
beforeAll(async () => {
  for (const comps of Object.values(SECTION_COMPONENTS)) for (const [load] of comps) await load();
}, 120_000);

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
});

async function renderSection(id: SectionId) {
  invokeMock.mockImplementation(async (cmd: string) => {
    if (cmd === "get_mcp_status") return MCP_STATUS;
    if (cmd === "get_cache_backend") return { type: "sqlite" };
    return null;
  });
  for (const [load, props] of SECTION_COMPONENTS[id]) {
    const { default: C } = await load();
    render(C, props ? { props } : undefined);
  }
}

describe("設定の検索インデックスの整合(Issue #211)", () => {
  it("すべてのセクションが1件以上のエントリを持つ", () => {
    for (const id of SECTION_IDS) {
      expect(
        SETTINGS_SEARCH_INDEX.some((e) => e.section === id),
        `${id} のエントリが無い`,
      ).toBe(true);
    }
  });

  it("section が SECTION_LABELS にあり、(section, fieldLabel) が重複せず、anchorId が field- で始まる", () => {
    const seen = new Set<string>();
    for (const e of SETTINGS_SEARCH_INDEX) {
      expect(SECTION_IDS, `不明な section: ${e.section}`).toContain(e.section);
      expect(e.anchorId, e.fieldLabel()).toMatch(/^field-[a-z0-9-]+$/);
      const key = `${e.section}/${e.fieldLabel()}`;
      expect(seen.has(key), `重複: ${key}`).toBe(false);
      seen.add(key);
    }
  });

  describe.each(SECTION_IDS)("%s", (id) => {
    it("インデックスの anchorId がすべて DOM にある", async () => {
      await renderSection(id);
      for (const e of SETTINGS_SEARCH_INDEX.filter((x) => x.section === id)) {
        await vi.waitFor(
          () => expect(document.getElementById(e.anchorId), `${e.fieldLabel()} (#${e.anchorId})`).not.toBeNull(),
          { timeout: 2000 },
        );
      }
    });

    it("DOM にある field- の id がすべてインデックスにある(アンカーだけ足してインデックスを忘れた場合)", async () => {
      await renderSection(id);
      await new Promise((r) => setTimeout(r, 50)); // 読み込み後に描画される項目を待つ
      const indexed = new Set(SETTINGS_SEARCH_INDEX.filter((x) => x.section === id).map((x) => x.anchorId));
      for (const el of document.querySelectorAll('[id^="field-"]')) {
        expect(indexed.has(el.id), `インデックスに無いアンカー: #${el.id}`).toBe(true);
      }
    });
  });
});

const { default: Settings } = await import("./Settings.svelte");
const { app } = await import("../lib/store.svelte");

function renderSettings() {
  return render(Settings, { props: { onclose: () => {}, onAddAccount: () => {}, onReauth: () => {} } });
}

async function type(input: HTMLElement, value: string) {
  await fireEvent.input(input, { target: { value } });
}

describe("設定の検索 UI(デスクトップ)", () => {
  const scrollSpy = vi.fn();
  // Settings 自身も選択中のタブを scrollIntoView するので、項目(field-)への呼び出しだけを見る。
  const fieldTargets = () => (scrollSpy.mock.contexts as HTMLElement[]).filter((el) => el.id?.startsWith("field-"));

  beforeEach(() => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_mcp_status") return MCP_STATUS;
      if (cmd === "get_cache_backend") return { type: "sqlite" };
      return null;
    });
    Element.prototype.scrollIntoView = scrollSpy;
    scrollSpy.mockClear();
  });
  afterEach(() => {
    app.ui = { ...app.ui, developerOptionsEnabled: false };
  });

  it("入力するとナビのボタンの代わりに『項目名 + セクション名』の候補を出す", async () => {
    const { getByTestId, container, getAllByTestId } = renderSettings();
    const nav = container.ownerDocument.querySelector("nav") as HTMLElement;
    expect(nav.getAttribute("aria-hidden")).toBeNull();
    await type(getByTestId("settings-search-input"), "背景");
    // ナビ列の高さを保つため、ボタンは描画したまま見えなくする(invisible + aria-hidden)。
    expect(nav.getAttribute("aria-hidden")).toBe("true");
    expect(nav.className).toMatch(/(^|\s)invisible(\s|$)/);
    const texts = getAllByTestId("settings-search-result").map((b) => b.textContent ?? "");
    expect(texts.some((t) => t.includes("背景メディア") && t.includes("背景"))).toBe(true);
  });

  it("空に戻すと通常のナビに戻る。空白だけでも戻る", async () => {
    const { getByTestId, queryByTestId, container } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "背景");
    await type(input, "   ");
    const nav = container.ownerDocument.querySelector("nav") as HTMLElement;
    expect(nav.getAttribute("aria-hidden")).toBeNull();
    expect(nav.className).not.toMatch(/(^|\s)invisible(\s|$)/);
    expect(queryByTestId("settings-search-result")).toBeNull();
  });

  it("一致が無ければ『見つかりませんでした』を出す", async () => {
    const { getByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "zzzz存在しない");
    expect(getByTestId("settings-search-empty").textContent).toContain("見つかりませんでした");
  });

  it("候補をクリックすると、そのセクションに切り替え、項目へスクロールし、検索欄を空にする", async () => {
    const { getByTestId, getAllByTestId, container } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景メディア");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await tick();
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    const el = document.getElementById("field-background-media");
    expect(el).not.toBeNull();
    expect(fieldTargets()[0]).toBe(el);
    expect(input.value).toBe("");
    expect(container.ownerDocument.querySelector("nav")?.getAttribute("aria-hidden")).toBeNull();
  });

  it("Enter で先頭の候補を選べる", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "ＮＧ");
    await fireEvent.keyDown(input, { key: "Enter" });
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    expect(fieldTargets()[0].id).toBe("field-mute-words");
  });

  it("↓ で次の候補へ移して Enter で選べる", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "ＮＧ");
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    await fireEvent.keyDown(input, { key: "Enter" });
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0));
    expect(fieldTargets()[0].id).toBe("field-mute-users");
  });

  it("↓ で選んだ候補が枠の外にあっても見えるようにスクロールする", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input");
    await type(input, "ＮＧ");
    scrollSpy.mockClear();
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    await tick();
    const optionCalls = (scrollSpy.mock.contexts as HTMLElement[])
      .map((el, i) => ({ el, arg: scrollSpy.mock.calls[i][0] }))
      .filter((c) => c.el.id?.startsWith("settings-search-option-"));
    expect(optionCalls.map((c) => c.el.id)).toContain("settings-search-option-1");
    expect(optionCalls.at(-1)?.arg).toEqual({ block: "nearest" });
  });

  it("日本語入力の変換中(isComposing)の Enter・Escape は無視する", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景");
    await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    await fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });
    await fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    expect(fieldTargets()).toHaveLength(0);
    expect(input.value).toBe("背景");
  });

  it("Escape で検索欄を空にする", async () => {
    const { getByTestId } = renderSettings();
    const input = getByTestId("settings-search-input") as HTMLInputElement;
    await type(input, "背景");
    await fireEvent.keyDown(input, { key: "Escape" });
    expect(input.value).toBe("");
  });

  it("検索欄の Escape(入力あり・変換中)では設定を閉じない。入力が空の Escape は閉じる", async () => {
    const onclose = vi.fn();
    const { getByTestId } = render(Settings, { props: { onclose, onAddAccount: () => {}, onReauth: () => {} } });
    const input = getByTestId("settings-search-input");
    await type(input, "背景");
    await fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    await fireEvent.keyDown(input, { key: "Escape" }); // 入力を空にするだけ
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.keyDown(input, { key: "Escape" }); // 空のとき
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("開発者オプション未解除なら、開発者オプションの項目を結果に出さない。解除すると出る", async () => {
    const r = renderSettings();
    await type(r.getByTestId("settings-search-input"), "動作ログ");
    expect(r.getByTestId("settings-search-empty")).not.toBeNull();
    cleanup();
    app.ui = { ...app.ui, developerOptionsEnabled: true };
    const r2 = renderSettings();
    await type(r2.getByTestId("settings-search-input"), "動作ログ");
    expect(r2.getAllByTestId("settings-search-result").length).toBeGreaterThan(0);
  });

  it("MCP の項目は、読み込み後に描画されてもその位置へ移動する", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd !== "get_mcp_status") return null;
      await new Promise((r) => setTimeout(r, 200)); // 応答が遅い
      return MCP_STATUS;
    });
    const { getByTestId, getAllByTestId } = renderSettings();
    await type(getByTestId("settings-search-input"), "ポート 1024");
    await fireEvent.click(getAllByTestId("settings-search-result")[0]);
    await vi.waitFor(() => expect(fieldTargets().length).toBeGreaterThan(0), { timeout: 2000 });
    expect(fieldTargets()[0].id).toBe("field-mcp-port");
  });
});
