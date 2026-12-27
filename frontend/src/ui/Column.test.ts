import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: Column } = await import("./Column.svelte");
const { app } = await import("../lib/store.svelte");
import type { GroupView, TabView } from "../lib/store.svelte";

function tab(id: string): TabView {
  return {
    id,
    accountId: "a1",
    kind: { type: "home" },
    title: "ホーム",
    customTitle: id,
    filter: { kind: "none" },
    notifyDesktop: false,
    notifySound: false,
    notifySoundChoice: "",
    notes: [],
    notifications: [],
    state: "connected",
    loadingMore: false,
    gapMarker: null,
    fillingGap: false,
    epoch: 0,
    selectedNoteId: null,
    selectionMoveSeq: 0,
  } as unknown as TabView;
}

const group: GroupView = { id: "g1", width: 300, auto: false, tabs: [tab("t1"), tab("t2")], activeTabId: "t1" };

function renderColumn() {
  return render(Column, {
    group,
    onAddTab: vi.fn(),
    onEditTab: vi.fn(),
    onEditGroup: vi.fn(),
    onSplitDown: vi.fn(),
    onSplitRight: vi.fn(),
  });
}

/// タブバー(`data-testid="column-tabbar"`)とタブ本文領域(カラム直下の `.min-h-0.flex-1`)を返す。
function layout(container: HTMLElement) {
  const bar = container.querySelector<HTMLElement>('[data-testid="column-tabbar"]');
  const section = container.querySelector<HTMLElement>("section.column-root");
  const body = section?.querySelector<HTMLElement>(":scope > .min-h-0.flex-1");
  return { bar, body };
}

afterEach(() => {
  cleanup();
  app.ui = { ...app.ui, tabBarPosition: "top", uiMode: "auto" };
});

describe("Column タブバーの位置(Issue #577)", () => {
  it("既定(top)ではタブバーが本文より前にあり、区切り線は下側・アクセント線は上端に付く", () => {
    const { container } = renderColumn();
    const { bar, body } = layout(container);
    expect(bar).not.toBeNull();
    expect(body).not.toBeNull();
    expect(bar!.compareDocumentPosition(body!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(bar!.classList.contains("border-b")).toBe(true);
    expect(bar!.classList.contains("border-t-2")).toBe(true);
    expect(bar!.classList.contains("border-t")).toBe(false);
  });

  it("bottomではタブバーが本文より後ろにあり、区切り線は上側・アクセント線は下端に付く", () => {
    app.ui = { ...app.ui, tabBarPosition: "bottom" };
    const { container } = renderColumn();
    const { bar, body } = layout(container);
    expect(bar).not.toBeNull();
    expect(body).not.toBeNull();
    expect(body!.compareDocumentPosition(bar!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(bar!.classList.contains("border-t")).toBe(true);
    expect(bar!.classList.contains("border-b-2")).toBe(true);
    expect(bar!.classList.contains("border-b")).toBe(false);
  });

  it("未知の値はtop扱いになる", () => {
    app.ui = { ...app.ui, tabBarPosition: "left" };
    const { container } = renderColumn();
    const { bar, body } = layout(container);
    expect(bar!.compareDocumentPosition(body!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("アクティブタブの強調線は、topでは上側・bottomでは下側(本文と反対側)に付く", () => {
    const top = renderColumn();
    const topActive = top.container.querySelector<HTMLElement>('[data-tab-id="t1"]')!;
    expect(topActive.className).toContain("inset_0_2px");
    expect(topActive.className).not.toContain("inset_0_-2px");
    cleanup();

    app.ui = { ...app.ui, tabBarPosition: "bottom" };
    const bottom = renderColumn();
    const bottomActive = bottom.container.querySelector<HTMLElement>('[data-tab-id="t1"]')!;
    expect(bottomActive.className).toContain("inset_0_-2px");
    expect(bottomActive.className).not.toContain("inset_0_2px");
  });

  it("メニューは、topではボタンの下に、bottomではボタンの上に開く", async () => {
    const top = renderColumn();
    await fireEvent.click(top.getByTitle("メニュー"));
    expect(top.getByRole("menu").getAttribute("style")).toMatch(/top:/);
    expect(top.getByRole("menu").getAttribute("style")).not.toMatch(/bottom:/);
    cleanup();

    app.ui = { ...app.ui, tabBarPosition: "bottom" };
    const bottom = renderColumn();
    await fireEvent.click(bottom.getByTitle("メニュー"));
    expect(bottom.getByRole("menu").getAttribute("style")).toMatch(/bottom:/);
    expect(bottom.getByRole("menu").getAttribute("style")).not.toMatch(/top:/);
  });
});

describe("Column タブバーの折り返し(Issue #111)", () => {
  it("タブ群は横スクロールせず、収まらないときは折り返す", () => {
    const { container } = renderColumn();
    const tabs = container.querySelector<HTMLElement>("[data-tabbar-group-id]")!;
    expect(tabs.classList.contains("flex-wrap")).toBe(true);
    expect(tabs.classList.contains("overflow-x-auto")).toBe(false);
  });

  it("メニューボタンはタブ群の外にあり、折り返しても1行目に揃う", () => {
    const { container, getByTitle } = renderColumn();
    const tabs = container.querySelector<HTMLElement>("[data-tabbar-group-id]")!;
    const menu = getByTitle("メニュー");
    expect(tabs.contains(menu)).toBe(false);
    expect(menu.classList.contains("self-start")).toBe(true);
    expect(menu.classList.contains("self-end")).toBe(false);
  });

  it("bottomではメニューボタンが画面端に近い最終行に揃う(モバイルのFABの固定位置と重ならないため)", () => {
    app.ui = { ...app.ui, tabBarPosition: "bottom" };
    const { getByTitle } = renderColumn();
    const menu = getByTitle("メニュー");
    expect(menu.classList.contains("self-end")).toBe(true);
    expect(menu.classList.contains("self-start")).toBe(false);
  });
});

describe("Column タブの形(Issue #772)", () => {
  const tabEl = (container: HTMLElement, id: string) => container.querySelector<HTMLElement>(`[data-tab-id="${id}"]`)!;

  it("topでは全タブが上の角丸の輪郭を持ち、選択中だけが本文と同じ背景で区切り線に被さる", () => {
    const { container } = renderColumn();
    const active = tabEl(container, "t1");
    const inactive = tabEl(container, "t2");
    for (const el of [active, inactive]) {
      expect(el.classList.contains("rounded-t-md")).toBe(true);
      expect(el.classList.contains("border")).toBe(true);
      expect(el.classList.contains("border-b-0")).toBe(true);
    }
    expect(active.classList.contains("col-bg")).toBe(true);
    expect(active.classList.contains("-mb-px")).toBe(true);
    // 被せる1pxを内側の余白で相殺する(行に選択中しか無いカラムだけ1px低くならないように)。
    expect(active.classList.contains("pb-px")).toBe(true);
    expect(inactive.classList.contains("pb-px")).toBe(false);
    expect(inactive.classList.contains("col-bg")).toBe(false);
    expect(inactive.classList.contains("-mb-px")).toBe(false);
  });

  it("bottomでは上下が反転する", () => {
    app.ui = { ...app.ui, tabBarPosition: "bottom" };
    const { container } = renderColumn();
    const active = tabEl(container, "t1");
    const inactive = tabEl(container, "t2");
    for (const el of [active, inactive]) {
      expect(el.classList.contains("rounded-b-md")).toBe(true);
      expect(el.classList.contains("border-t-0")).toBe(true);
      expect(el.classList.contains("rounded-t-md")).toBe(false);
    }
    expect(active.classList.contains("-mt-px")).toBe(true);
    expect(active.classList.contains("pt-px")).toBe(true);
    expect(active.classList.contains("pb-px")).toBe(false);
    expect(active.classList.contains("-mb-px")).toBe(false);
    expect(inactive.classList.contains("-mt-px")).toBe(false);
  });

  it("非選択タブは半透明にせず、文字を薄い色にする", () => {
    const { container } = renderColumn();
    const name = (id: string) => tabEl(container, id).querySelector<HTMLElement>('[data-testid="column-tab-name"]')!;
    expect(tabEl(container, "t2").classList.contains("opacity-65")).toBe(false);
    expect(name("t2").classList.contains("text-muted-foreground")).toBe(true);
    expect(name("t2").classList.contains("text-foreground")).toBe(false);
    expect(name("t1").classList.contains("text-foreground")).toBe(true);
    expect(name("t1").classList.contains("text-muted-foreground")).toBe(false);
  });
});
