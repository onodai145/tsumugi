import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import { app } from "../lib/store.svelte";
import type { GroupView, TabView } from "../lib/store.svelte";
import { pushModalHistory } from "../lib/modalHistory";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const { default: AppMenu } = await import("./AppMenu.svelte");
const { default: Dropdown } = await import("./Dropdown.svelte");
const { default: VisibilitySelect } = await import("./VisibilitySelect.svelte");
const { default: ReactionAcceptanceSelect } = await import("./ReactionAcceptanceSelect.svelte");
const { default: AccountSelect } = await import("./AccountSelect.svelte");
const { default: Column } = await import("./Column.svelte");
const { default: Backstage } = await import("./Backstage.svelte");
const { default: ProfileModal } = await import("./ProfileModal.svelte");
const { default: ComposeBar } = await import("./ComposeBar.svelte");
const { plugins } = await import("../lib/plugins.svelte");
const { default: NoteCard } = await import("./NoteCard.svelte");
import type { Note } from "../bindings/tauri.gen";
import { settleHistory } from "../test-history";

const account = {
  id: "a1",
  host: "misskey.io",
  username: "me",
  userId: "u9",
  displayName: "Me",
  avatarUrl: null,
  instance: null,
} as unknown as (typeof app.accounts)[number];

const settle = settleHistory;
async function back() {
  history.back();
  await settle();
}

const $ = (selector: string) => document.querySelector<HTMLElement>(selector);

/// ポップアップの下にある画面の代わり。ポップアップが履歴に登録していなければ、戻るはここに届く。
let below: ReturnType<typeof vi.fn<() => void>>;
let releaseBelow: () => void;

/// ポップアップを開いた状態で呼ぶ。戻るでポップアップだけが閉じ、次の戻るが下の画面に届く
/// (余分な履歴が残っていない)ことを確かめる。
async function expectClosedByBack(popup: () => Element | null) {
  await waitFor(() => expect(popup()).not.toBeNull());
  await settle();
  await back();
  expect(popup()).toBeNull();
  expect(below).not.toHaveBeenCalled();
  await back();
  expect(below).toHaveBeenCalledTimes(1);
}

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation((cmd: string) =>
    Promise.resolve(/^list_|emoji|^get_user_notes$|^get_note_(reactions|renotes)$/.test(cmd) ? [] : null),
  );
  app.ui = { ...app.ui, uiMode: "mobile" };
  app.accounts = [account];
  below = vi.fn();
  releaseBelow = pushModalHistory(below);
});

afterEach(async () => {
  cleanup();
  releaseBelow();
  app.ui = { ...app.ui, uiMode: "auto" };
  app.accounts = [];
  await settle();
  vi.restoreAllMocks();
});

const options = [
  { value: "a", label: "A" },
  { value: "b", label: "B" },
];

describe("戻る操作でポップアップを閉じる(Issue #825)", () => {
  it("アプリメニュー", async () => {
    const r = render(AppMenu, { onAddColumn: vi.fn(), onOpenSearch: vi.fn(), onOpenSettings: vi.fn() });
    await fireEvent.click(r.getByTestId("app-menu-trigger"));
    await expectClosedByBack(() => $('[data-testid="app-menu-open-settings"]'));
  });

  it("汎用の選択", async () => {
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await expectClosedByBack(() => $('[data-testid="dd-option-b"]'));
  });

  it("公開範囲", async () => {
    const r = render(VisibilitySelect, { value: "public" });
    await fireEvent.click(r.getByTitle("公開範囲: 公開"));
    await expectClosedByBack(() => $('[role="listbox"]'));
  });

  it("リアクションの受け付け", async () => {
    const r = render(ReactionAcceptanceSelect, { value: "all" });
    await fireEvent.click(r.getByTitle("リアクション受け入れ: 全て"));
    await expectClosedByBack(() => $('[role="listbox"]'));
  });

  it("アカウントの選択", async () => {
    const r = render(AccountSelect, { value: "a1", accounts: [account] });
    await fireEvent.click(r.getByTestId("account-select-trigger"));
    await expectClosedByBack(() => $('[data-testid="account-select-option-a1"]'));
  });

  it("カラムの「…」メニュー", async () => {
    const tab = {
      id: "t1",
      accountId: "a1",
      kind: { type: "home" },
      title: "ホーム",
      customTitle: "t1",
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
    const group: GroupView = { id: "g1", width: 300, auto: false, tabs: [tab], activeTabId: "t1" };
    const r = render(Column, {
      group,
      onAddTab: vi.fn(),
      onEditTab: vi.fn(),
      onEditGroup: vi.fn(),
      onSplitDown: vi.fn(),
      onSplitRight: vi.fn(),
    });
    await fireEvent.click(r.getByTitle("メニュー"));
    await expectClosedByBack(() => $('[role="menu"]'));
  });

  it("操作ログ", async () => {
    const r = render(Backstage, { onReauth: vi.fn() });
    await fireEvent.click(r.getByTitle("操作ログ (Backstage)"));
    await expectClosedByBack(() => r.queryByText("メトリクス"));
  });

  it("メニューから開いた画面は開いたままで、戻るで閉じる", async () => {
    const settingsClose = vi.fn();
    let releaseSettings = () => {};
    const r = render(AppMenu, {
      onAddColumn: vi.fn(),
      onOpenSearch: vi.fn(),
      // メニューが消えるより先に積む(順番がいちばん悪い場合)。
      onOpenSettings: () => (releaseSettings = pushModalHistory(settingsClose)),
    });
    await fireEvent.click(r.getByTestId("app-menu-trigger"));
    await settle();
    await fireEvent.click(r.getByTestId("app-menu-open-settings"));
    await settle();
    expect(settingsClose).not.toHaveBeenCalled();
    await back();
    expect(settingsClose).toHaveBeenCalledTimes(1);
    expect(below).not.toHaveBeenCalled();
    releaseSettings();
  });

  it("開いたまま UI が PC に変わっても、閉じたら積んだ分が戻る", async () => {
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await settle();
    app.ui = { ...app.ui, uiMode: "desktop" };
    await fireEvent.click(r.getByTestId("dd-option-b"));
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });

  it("PC の画面では履歴を積まない", async () => {
    app.ui = { ...app.ui, uiMode: "desktop" };
    const push = vi.spyOn(history, "pushState");
    const r = render(Dropdown, { value: "a", options, testid: "dd" });
    await fireEvent.click(r.getByTestId("dd"));
    await settle();
    expect(push).not.toHaveBeenCalled();
  });
});

describe("プロフィールのユーザーメニュー(Issue #825)", () => {
  it("戻るでメニューだけ閉じ、次の戻るでプロフィールが閉じる", async () => {
    const profile = {
      user: {
        id: "u1", username: "alice", host: null, name: "Alice", avatarUrl: null, avatarBlurhash: null,
        isBot: false, isCat: false, followersCount: 0, followingCount: 0, notesCount: 0,
        emojis: {}, bio: null, bannerUrl: null,
      },
      isFollowing: false, isMuted: false, isBlocking: false, isRenoteMuted: false,
      profileUrl: null, isSelf: false,
    };
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === "get_user_profile" ? profile : cmd === "get_user_notes" ? [] : null),
    );
    const onclose = vi.fn();
    const r = render(ProfileModal, { props: { target: { userId: "u1" }, accountId: "a1", onclose } });
    await fireEvent.click(await r.findByRole("button", { name: "ユーザーメニュー" }));
    const menu = () => $('[data-testid="user-menu"]');
    await waitFor(() => expect(menu()).not.toBeNull());
    await settle();

    await back();
    expect(menu()).toBeNull();
    expect(onclose).not.toHaveBeenCalled();
    await back();
    expect(onclose).toHaveBeenCalledTimes(1);
  });
});

describe("投稿欄のメニュー(Issue #825)", () => {
  beforeEach(() => {
    app.booting = false;
  });
  afterEach(() => {
    cleanup();
    app.booting = true;
    plugins.enabled = false;
    plugins.list = [];
  });

  it("添付", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("画像を添付"));
    await expectClosedByBack(() => r.queryByText("ドライブから選択"));
  });

  it("下書き", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("下書き"));
    await expectClosedByBack(() => r.queryByText("現在の内容を下書き保存"));
  });

  it("絵文字", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("絵文字を挿入"));
    await expectClosedByBack(() => r.queryByPlaceholderText("絵文字を検索…"));
  });

  it("プラグイン", async () => {
    plugins.enabled = true;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "compose", label: "Do it" }],
      },
    ];
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTestId("compose-plugins"));
    await expectClosedByBack(() => r.queryByText("Do it"));
  });

  it("添付からドライブを開くと、ドライブは開いたままで、戻るで閉じる", async () => {
    const r = render(ComposeBar);
    await fireEvent.click(r.getByTitle("画像を添付"));
    await settle();
    await fireEvent.click(r.getByText("ドライブから選択"));
    await settle();
    // メニューは消え、同じ文言を見出しに持つドライブの画面が開いている。
    await expectClosedByBack(() => r.queryByText("ドライブから選択"));
  });
});

describe("ノートのポップアップ(Issue #825)", () => {
  const note = (overrides: Partial<Note> = {}) =>
    ({
      id: "n1", createdAt: 0, text: "hello", cw: null, visibility: "public", localOnly: false,
      user: {
        id: "u1", username: "alice", host: null, name: "Alice", avatarUrl: null,
        isBot: false, isCat: false, followersCount: 0, followingCount: 0, notesCount: 0,
      },
      replyId: null, replyUserId: null, reply: null, renoteId: null, renote: null, files: [], poll: null,
      tags: [], mentions: [], emojis: {}, channelId: null, via: null, lang: null, reactions: {},
      reactionCount: 0, renoteCount: 0, replyCount: 0, myReaction: null, isRenotedByMe: false,
      isFavoritedByMe: false, isPinned: false, ...overrides,
    }) as Note;
  const picker = () => $('input[placeholder="絵文字を検索…"]');
  const userList = () => $('[data-testid="reaction-users-popover"]');
  const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

  afterEach(() => {
    cleanup();
    app.reactPicker = null;
  });

  it("リアクションの選択", async () => {
    const r = render(NoteCard, { props: { note: note(), accountId: "a1" } });
    await fireEvent.click(r.getByRole("button", { name: "リアクション" }));
    await expectClosedByBack(picker);
  });

  it("選択を開いたままノートが消えても、履歴は残らない", async () => {
    const r = render(NoteCard, { props: { note: note(), accountId: "a1" } });
    await fireEvent.click(r.getByRole("button", { name: "リアクション" }));
    await waitFor(() => expect(picker()).not.toBeNull());
    await settle();
    r.unmount();
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });

  it("リアクションしたユーザーの一覧", async () => {
    const r = render(NoteCard, { props: { note: note({ reactions: { "👍": 1 } }), accountId: "a1" } });
    await fireEvent.mouseEnter(r.getByTestId("note-reaction-wrap"));
    await expectClosedByBack(userList);
  });

  it("一覧を出してから画面を開くと、一覧が遅れて消えても画面は開いたまま", async () => {
    const r = render(NoteCard, { props: { note: note({ reactions: { "👍": 1 } }), accountId: "a1" } });
    const wrap = r.getByTestId("note-reaction-wrap");
    await fireEvent.mouseEnter(wrap);
    await waitFor(() => expect(userList()).not.toBeNull());
    await settle();
    const composeClose = vi.fn(); // 投稿画面の代わり
    const releaseCompose = pushModalHistory(composeClose);
    await fireEvent.mouseLeave(wrap);
    await wait(200);
    await settle();
    expect(userList()).toBeNull();
    expect(composeClose).not.toHaveBeenCalled();
    await back();
    expect(composeClose).toHaveBeenCalledTimes(1);
    expect(below).not.toHaveBeenCalled();
    releaseCompose();
  });

  it("何も表示していない Renote の一覧は、戻る操作を受け取らない", async () => {
    const r = render(NoteCard, { props: { note: note(), accountId: "a1" } });
    await fireEvent.mouseEnter(r.getByRole("button", { name: "Renote" }));
    await wait(200);
    await settle();
    await back();
    expect(below).toHaveBeenCalledTimes(1);
  });
});
