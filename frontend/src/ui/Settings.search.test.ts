import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import type { Component } from "svelte";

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
      expect(e.anchorId, e.fieldLabel).toMatch(/^field-[a-z0-9-]+$/);
      const key = `${e.section}/${e.fieldLabel}`;
      expect(seen.has(key), `重複: ${key}`).toBe(false);
      seen.add(key);
    }
  });

  describe.each(SECTION_IDS)("%s", (id) => {
    it("インデックスの anchorId がすべて DOM にある", async () => {
      await renderSection(id);
      for (const e of SETTINGS_SEARCH_INDEX.filter((x) => x.section === id)) {
        await vi.waitFor(
          () => expect(document.getElementById(e.anchorId), `${e.fieldLabel} (#${e.anchorId})`).not.toBeNull(),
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
