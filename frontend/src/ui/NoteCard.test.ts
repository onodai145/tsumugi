import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { tick } from "svelte";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import type { Note, UiMessage, User } from "../bindings/tauri.gen";
import { AppError } from "../lib/ipc";
import { app } from "../lib/store.svelte";

// store.svelte.ts が起動時に @tauri-apps/plugin-os の platform() を呼ぶため、
// Tauri ランタイム外(jsdom)で import が失敗しないようスタブする。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
vi.mock("../lib/profileModal.svelte", () => ({ openProfile: vi.fn() }));

const { default: NoteCard } = await import("./NoteCard.svelte");
const { openProfile } = await import("../lib/profileModal.svelte");

afterEach(() => {
  cleanup();
  app.ui = { ...app.ui, instanceTicker: "remote", catMode: "respect", lowBandwidth: false };
});

function makeUser(overrides: Partial<User> = {}): User {
  return {
    id: "u1",
    username: "alice",
    host: null,
    name: "Alice",
    avatarUrl: null,
    isBot: false,
    isCat: false,
    followersCount: 0,
    followingCount: 0,
    notesCount: 0,
    ...overrides,
  };
}

function makeNote(overrides: Partial<Note> = {}): Note {
  return {
    id: "n1",
    createdAt: 0,
    text: "hello",
    cw: null,
    visibility: "public",
    localOnly: false,
    user: makeUser(),
    replyId: null,
    replyUserId: null,
    reply: null,
    renoteId: null,
    renote: null,
    files: [],
    poll: null,
    tags: [],
    mentions: [],
    emojis: {},
    channelId: null,
    via: null,
    lang: null,
    reactions: {},
    reactionCount: 0,
    renoteCount: 0,
    replyCount: 0,
    myReaction: null,
    isRenotedByMe: false,
    isFavoritedByMe: false,
    isPinned: false,
    ...overrides,
  };
}

describe("NoteCard action banner", () => {
  it("shows a renote banner for a pure renote by default", () => {
    const note = makeNote({
      text: null,
      user: makeUser({ id: "u2", name: "Bob" }),
      renote: makeNote({ id: "n0", user: makeUser({ id: "u1", name: "Alice" }) }),
    });
    const { getByText } = render(NoteCard, { props: { note } });
    expect(getByText(/がRenote/)).toBeTruthy();
  });

  it("hides the renote banner when hideActionBanner is set", () => {
    const note = makeNote({
      text: null,
      user: makeUser({ id: "u2", name: "Bob" }),
      renote: makeNote({ id: "n0", user: makeUser({ id: "u1", name: "Alice" }) }),
    });
    const { queryByText } = render(NoteCard, { props: { note, hideActionBanner: true } });
    expect(queryByText(/がRenote/)).toBeNull();
  });

  it("shows a reply banner for a reply by default", () => {
    const note = makeNote({ replyId: "parent1" });
    const { getByText } = render(NoteCard, { props: { note } });
    expect(getByText("返信")).toBeTruthy();
  });

  it("hides the reply banner when hideActionBanner is set", () => {
    const note = makeNote({ replyId: "parent1" });
    const { queryByText } = render(NoteCard, { props: { note, hideActionBanner: true } });
    expect(queryByText("返信")).toBeNull();
  });

  it("does not show the quoted note's own reactions", () => {
    const note = makeNote({
      text: "見て",
      renote: makeNote({ id: "n0", reactions: { "👍": 3 }, reactionCount: 3 }),
    });
    const { container } = render(NoteCard, { props: { note } });
    expect(container.querySelector('[data-testid="note-reaction-wrap"]')).toBeNull();
  });

  describe("reply banner without showReplyCard", () => {
    const target = () =>
      makeNote({
        id: "parent1",
        text: "元のノートの本文",
        user: makeUser({ id: "u2", name: "Bob", username: "bob" }),
      });

    it("shows only the plain reply label even when the target is available", () => {
      const note = makeNote({ replyId: "parent1", reply: target() });
      const { getByText, queryByTestId, container } = render(NoteCard, { props: { note } });
      expect(getByText("返信")).toBeTruthy();
      expect(queryByTestId("reply-preview")).toBeNull();
      expect(queryByTestId("reply-card")).toBeNull();
      expect(container.textContent).not.toContain("元のノートの本文");
    });

    it("shows nothing when hideActionBanner is set", () => {
      const note = makeNote({ replyId: "parent1", reply: target() });
      const { queryByText, queryByTestId } = render(NoteCard, { props: { note, hideActionBanner: true } });
      expect(queryByText("返信")).toBeNull();
      expect(queryByTestId("reply-preview")).toBeNull();
      expect(queryByTestId("reply-card")).toBeNull();
    });

    it("shows the plain reply label when the target is unavailable", () => {
      const note = makeNote({ replyId: "parent1", reply: null });
      const { getByText, queryByTestId } = render(NoteCard, { props: { note } });
      expect(getByText("返信")).toBeTruthy();
      expect(queryByTestId("reply-preview")).toBeNull();
      expect(queryByTestId("reply-card")).toBeNull();
    });
  });

  describe("reply target card (showReplyCard)", () => {
    const target = () =>
      makeNote({
        id: "parent1",
        text: "元のノートの本文",
        user: makeUser({ id: "u2", name: "Bob", username: "bob" }),
      });

    it("shows the card instead of the plain reply label", () => {
      const note = makeNote({ replyId: "parent1", reply: target() });
      const { getByTestId, queryByText } = render(NoteCard, { props: { note, showReplyCard: true } });
      expect(queryByText("返信")).toBeNull();
      const card = getByTestId("reply-card");
      expect(card.textContent).toContain("Bob");
      expect(card.textContent).toContain("@bob");
      expect(card.textContent).toContain("元のノートの本文");
    });

    it("shows the card even when hideActionBanner is set", () => {
      const note = makeNote({ replyId: "parent1", reply: target() });
      const { getByTestId } = render(NoteCard, {
        props: { note, showReplyCard: true, hideActionBanner: true },
      });
      expect(getByTestId("reply-card")).toBeTruthy();
    });

    it("shows nothing when the target is unavailable and hideActionBanner is set", () => {
      const note = makeNote({ replyId: "parent1", reply: null });
      const { queryByText, queryByTestId } = render(NoteCard, {
        props: { note, showReplyCard: true, hideActionBanner: true },
      });
      expect(queryByTestId("reply-card")).toBeNull();
      expect(queryByText("返信")).toBeNull();
    });

    it("shows the plain reply label when the target is unavailable", () => {
      const note = makeNote({ replyId: "parent1", reply: null });
      const { getByText, queryByTestId } = render(NoteCard, { props: { note, showReplyCard: true } });
      expect(getByText("返信")).toBeTruthy();
      expect(queryByTestId("reply-card")).toBeNull();
    });

    it("still hides the Renote banner with hideActionBanner but shows the card for a renoted reply", () => {
      const inner = makeNote({ id: "r1", replyId: "parent1", reply: target() });
      const note = makeNote({ id: "rn", text: null, renote: inner, renoteId: "r1" });
      const { getByTestId, container } = render(NoteCard, {
        props: { note, showReplyCard: true, hideActionBanner: true },
      });
      expect(getByTestId("reply-card")).toBeTruthy();
      expect(container.textContent).not.toContain("がRenote");
    });

    it("resolves the viewing instance's local custom emojis in the card body", () => {
      app.emojis = {
        acc1: [
          { name: "localmoji", host: null, url: "https://local.example/localmoji.png", category: null, aliases: [] },
        ],
      };
      try {
        const note = makeNote({
          replyId: "parent1",
          reply: makeNote({ id: "parent1", text: "やあ :localmoji:" }),
        });
        const { getByTestId } = render(NoteCard, {
          props: { note, showReplyCard: true, emojiAccountId: "acc1" },
        });
        const img = getByTestId("reply-card-body").querySelector("img.custom-emoji");
        expect(img?.getAttribute("src")).toBe("https://local.example/localmoji.png");
      } finally {
        app.emojis = {};
      }
    });

    it("opens the target's profile with the accountId when the card name is clicked", async () => {
      const note = makeNote({ replyId: "parent1", reply: target() });
      const { getByTestId } = render(NoteCard, { props: { note, showReplyCard: true, accountId: "acc1" } });
      await fireEvent.click(getByTestId("reply-card-name"));
      expect(openProfile).toHaveBeenCalledWith({ userId: "u2" }, "acc1");
    });
  });
});

describe("NoteCard showActions", () => {
  it("hides the action footer for a quoted note by default even with accountId", () => {
    const note = makeNote({ id: "n1" });
    const { queryByLabelText } = render(NoteCard, {
      props: { note, quoted: true, accountId: "a1" },
    });
    expect(queryByLabelText("返信")).toBeNull();
  });

  it("shows the action footer for a quoted note when showActions is set", () => {
    const note = makeNote({ id: "n1" });
    const { getByLabelText } = render(NoteCard, {
      props: { note, quoted: true, accountId: "a1", showActions: true },
    });
    expect(getByLabelText("返信")).toBeTruthy();
  });

  it("still shows the action footer for a non-quoted note with accountId (unchanged default)", () => {
    const note = makeNote({ id: "n1" });
    const { getByLabelText } = render(NoteCard, {
      props: { note, accountId: "a1" },
    });
    expect(getByLabelText("返信")).toBeTruthy();
  });
});

describe("低帯域幅モードのアバター(Issue #591)", () => {
  it("オンでは、avatarUrl があってもアバターを描画せず、名前からプロフィールを開ける", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    const note = makeNote({ user: makeUser({ avatarUrl: "https://example.com/a.png" }) });
    const { container, getByTestId } = render(NoteCard, { props: { note, accountId: "acc1" } });
    expect(container.querySelector('[data-testid="note-avatar"]')).toBeNull();
    expect(container.querySelector('img[src="https://example.com/a.png"]')).toBeNull();
    await fireEvent.click(getByTestId("note-name"));
    expect(openProfile).toHaveBeenCalledWith({ userId: note.user.id }, "acc1");
  });

  it("オフなら従来どおりアバターを描画する", () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    const note = makeNote({ user: makeUser({ avatarUrl: "https://example.com/a.png" }) });
    const { container } = render(NoteCard, { props: { note, accountId: "acc1" } });
    expect(container.querySelector('img[data-testid="note-avatar"]')).not.toBeNull();
  });
});

describe("プロフィール導線", () => {
  it("アバタークリックでopenProfileが呼ばれる（プレースホルダー: avatarUrl未設定）", () => {
    const note = makeNote();
    const { container } = render(NoteCard, { props: { note, accountId: "acc1" } });
    const avatar = container.querySelector('[data-testid="note-avatar"]') as HTMLElement;
    avatar.click();
    expect(openProfile).toHaveBeenCalledWith({ userId: note.user.id }, "acc1");
  });

  it("アバタークリックでopenProfileが呼ばれる（imgタグ: avatarUrl設定あり）", () => {
    const note = makeNote({ user: makeUser({ avatarUrl: "https://example.com/a.png" }) });
    const { container } = render(NoteCard, { props: { note, accountId: "acc1" } });
    const avatar = container.querySelector('img[data-testid="note-avatar"]') as HTMLElement;
    expect(avatar).toBeTruthy();
    avatar.click();
    expect(openProfile).toHaveBeenCalledWith({ userId: note.user.id }, "acc1");
  });

  it("表示名クリックでopenProfileが呼ばれる", () => {
    const note = makeNote();
    const { container } = render(NoteCard, { props: { note, accountId: "acc1" } });
    const name = container.querySelector('[data-testid="note-name"]') as HTMLElement;
    name.click();
    expect(openProfile).toHaveBeenCalledWith({ userId: note.user.id }, "acc1");
  });

  it("acctクリックでopenProfileが呼ばれる", () => {
    const note = makeNote();
    const { container } = render(NoteCard, { props: { note, accountId: "acc1" } });
    const acctEl = container.querySelector('[data-testid="note-acct"]') as HTMLElement;
    acctEl.click();
    expect(openProfile).toHaveBeenCalledWith({ userId: note.user.id }, "acc1");
  });
});

describe("投稿削除メニュー", () => {
  // アサーション失敗時にも確実に実行されるよう、account/spy の後始末は
  // 各 it() 末尾ではなく afterEach に置く(app はファイル全体で共有される
  // モジュール単位シングルトンのため、失敗による後始末漏れが後続テストに漏れる)。
  // vi.restoreAllMocks() は使わない — このファイルの他ブロックが
  // vi.mock(...) のモジュールファクトリで持つ実装(isPermissionGranted等)まで
  // まとめて剥がしてしまうため、このブロックで張った spy だけを個別に restore する。
  let deleteSpy: ReturnType<typeof vi.spyOn> | null = null;
  const originalClipboardDescriptor = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  afterEach(async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.length = 0;
    deleteSpy?.mockRestore();
    deleteSpy = null;
    if (originalClipboardDescriptor) {
      Object.defineProperty(navigator, "clipboard", originalClipboardDescriptor);
    } else {
      // @ts-expect-error テスト用スタブで追加したプロパティを取り除く(元は存在しなかった)
      delete navigator.clipboard;
    }
  });

  it("自分の投稿では削除項目を表示する", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const note = makeNote({ user: makeUser({ id: "u1" }) });
    const { baseElement, getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(getByText("削除")).toBeTruthy();
    // @lucide/svelte 1.41.0 で Trash2 が trash-2.svelte から trash.svelte(name="trash")の
    // 別名エクスポートに統合され、生成される class が lucide-trash-2 → lucide-trash に変わった。
    expect(baseElement.querySelector("svg.lucide-trash")).toBeTruthy();
  });

  it("他人の投稿では削除項目を表示しない", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const note = makeNote({ user: makeUser({ id: "other-user" }) });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("削除")).toBeNull();
  });

  it("削除ボタン→確認ダイアログで確定するとdeleteNoteが呼ばれる", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    deleteSpy = vi.spyOn(app, "deleteNote").mockResolvedValue(undefined);
    const note = makeNote({ id: "n-delete-1", user: makeUser({ id: "u1" }) });
    const { baseElement, getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();
    await getByText("削除").click();

    // ConfirmDialogがNoteCardのメニュー用backdrop(z-[1010])の下に隠れないよう、
    // NoteMenuからz=1020が渡っていることをstyle経由で確認する回帰ガード
    // (jsdomはヒットテストできないため、実クリックの可否そのものは検証できない)。
    // NoteCard自身のbackdropはTailwindのz-[1010]クラスでインラインstyleを持たないため、
    // style.zIndexが設定されている要素 = ConfirmDialogのoverlayとして特定する。
    const overlays = Array.from(baseElement.querySelectorAll('[role="presentation"]')) as HTMLElement[];
    const confirmOverlay = overlays.find((el) => el.style.zIndex !== "");
    expect(confirmOverlay?.style.zIndex).toBe("1020");

    await getByText("削除する").click();

    expect(deleteSpy).toHaveBeenCalledWith("acc1", "n-delete-1");
  });

  it("削除ボタン→確認ダイアログをキャンセルするとdeleteNoteが呼ばれない", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const deleteSpy = vi.spyOn(app, "deleteNote").mockResolvedValue(undefined);
    const note = makeNote({ id: "n-delete-2", user: makeUser({ id: "u1" }) });
    const { getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();
    await getByText("削除").click();
    await getByText("キャンセル").click();

    expect(deleteSpy).not.toHaveBeenCalled();
  });

  it("本文がある投稿では「内容をコピー」項目を表示し、クリックでクリップボードにコピーしてメニューを閉じる", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    const note = makeNote({ text: "**bold** です" });
    const { getByLabelText, getByText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();
    await getByText("内容をコピー").click();

    expect(writeText).toHaveBeenCalledWith("**bold** です");
    expect(queryByText("内容をコピー")).toBeNull();
  });

  it("カラム内のノート(tabIdあり)では「この投稿より前を取得」を表示し、クリックで一覧上のノートidを渡して閉じる", async () => {
    const spy = vi.spyOn(app, "fillGapBelow").mockResolvedValue(undefined);
    const note = makeNote({ id: "n9" });
    const { getByLabelText, getByText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1", tabId: "tab1" },
    });

    await getByLabelText("その他").click();
    await getByText("この投稿より前を取得").click();

    expect(spy).toHaveBeenCalledWith("tab1", "n9");
    expect(queryByText("この投稿より前を取得")).toBeNull();
    spy.mockRestore();
  });

  it("純リノートでは、リノート先ではなくカラムの一覧上のノート(リノート自身)のidを渡す", async () => {
    const spy = vi.spyOn(app, "fillGapBelow").mockResolvedValue(undefined);
    const target = makeNote({ id: "target1", text: "元の投稿" });
    const renote = makeNote({ id: "rn9", text: null, renoteId: "target1", renote: target });
    const { getByLabelText, getByText } = render(NoteCard, {
      props: { note: renote, accountId: "acc1", tabId: "tab1" },
    });

    await getByLabelText("その他").click();
    await getByText("この投稿より前を取得").click();

    expect(spy).toHaveBeenCalledWith("tab1", "rn9");
    spy.mockRestore();
  });

  it("カラム外(tabIdなし: プロフィール・検索・引用内)では「この投稿より前を取得」を表示しない", async () => {
    const note = makeNote({ id: "n9" });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("この投稿より前を取得")).toBeNull();
  });

  it("本文がnullのノートでは「内容をコピー」項目を表示しない", async () => {
    const note = makeNote({ text: null });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("内容をコピー")).toBeNull();
  });

  it("本文が空文字のノートでは「内容をコピー」項目を表示しない", async () => {
    const note = makeNote({ text: "" });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("内容をコピー")).toBeNull();
  });
});

describe("instance ticker", () => {
  function remoteUser(): User {
    return makeUser({
      host: "remote.example",
      instance: {
        name: "Remote Instance",
        iconUrl: "https://remote.example/icon.png",
        themeColor: "#ff8800",
      },
    });
  }

  it("shows the ticker for a remote author by default (mode=remote)", async () => {
    const { getByText } = render(NoteCard, {
      note: makeNote({ user: remoteUser() }),
    });
    expect(getByText("Remote Instance")).toBeTruthy();
  });

  it("低帯域幅モードでは、ティッカーのアイコン画像を取得せずラベルだけを出す(Issue #591)", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    const { getByText } = render(NoteCard, {
      note: makeNote({ user: remoteUser() }),
    });
    expect(getByText("Remote Instance")).toBeTruthy();
    expect(document.querySelector("[data-testid='note-instance-ticker'] img")).toBeNull();
  });

  it("低帯域幅モードでなければ、ティッカーのアイコン画像を出す", async () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    render(NoteCard, { note: makeNote({ user: remoteUser() }) });
    expect(
      document.querySelector("[data-testid='note-instance-ticker'] img")?.getAttribute("src"),
    ).toBe("https://remote.example/icon.png");
  });

  // Instance Ticker(Issue #103)実装前にキャッシュされたノートはpayloadにuser.instanceが
  // 無いため(search機能はキャッシュのみを読み、再取得による最新化が起きない)、リモート
  // ユーザーと分かっていてもtickerが一切出ない問題があった。host名だけの簡素な表示に
  // フォールバックする。
  it("falls back to a plain host-only ticker for a remote author with no instance info", async () => {
    const { getByText } = render(NoteCard, {
      note: makeNote({ user: makeUser({ host: "old.example", instance: undefined }) }),
    });
    expect(getByText("old.example")).toBeTruthy();
    expect(document.querySelector("[data-testid='note-instance-ticker']")).toBeTruthy();
  });

  it("hides the ticker entirely when mode=off", async () => {
    app.ui = { ...app.ui, instanceTicker: "off" };
    const { queryByText } = render(NoteCard, {
      note: makeNote({ user: remoteUser() }),
    });
    expect(queryByText("Remote Instance")).toBeNull();
  });

  it("does not show a ticker for a local author when mode=remote", async () => {
    const { queryByText } = render(NoteCard, {
      note: makeNote({ user: makeUser({ host: null }) }),
    });
    expect(queryByText("Alice")).toBeTruthy(); // 投稿者名は出る
    expect(document.querySelector("[data-testid='note-instance-ticker']")).toBeNull();
  });

  it("ignores a malicious themeColor and falls back to the plain style (no CSS injection)", async () => {
    const maliciousUser = makeUser({
      host: "evil.example",
      instance: {
        name: "Evil Instance",
        iconUrl: null,
        themeColor: "red;position:fixed;top:0;left:0;width:100vw;height:100vh;z-index:99999",
      },
    });
    render(NoteCard, { note: makeNote({ user: maliciousUser }) });

    const ticker = document.querySelector("[data-testid='note-instance-ticker']");
    expect(ticker).toBeTruthy();
    // 不正な値そのものはstyle属性に一切反映されないが、見た目はthemeColor不在時と
    // 同じグラデーション（CSS変数var(--color-muted)使用）+ text-muted-foregroundになる。
    const style = ticker!.getAttribute("style") ?? "";
    expect(style).not.toContain("red;position:fixed");
    expect(style).toContain("var(--color-muted)");
    expect(ticker!.classList.contains("text-muted-foreground")).toBe(true);
  });

  it("shows the viewing account's instance for a local author when mode=always", async () => {
    app.ui = { ...app.ui, instanceTicker: "always" };
    const accountsBackup = app.accounts.slice();
    app.accounts.push({
      id: "acc-always-local",
      host: "local.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
      instance: { name: "Local Instance", iconUrl: null, themeColor: "#112233" },
    });

    try {
      const { getByText } = render(NoteCard, {
        note: makeNote({ user: makeUser({ host: null }) }),
        accountId: "acc-always-local",
        emojiAccountId: "acc-always-local",
      });
      expect(getByText("Local Instance")).toBeTruthy();
    } finally {
      app.accounts.length = 0;
      app.accounts.push(...accountsBackup);
    }
  });
});

describe("投稿時刻の自動更新", () => {
  it("app.nowが進むと相対時刻の表示が更新される", async () => {
    vi.useFakeTimers();
    try {
      const nowSec = Math.floor(Date.now() / 1000);
      const note = makeNote({ createdAt: nowSec - 30 }); // 30秒前
      const { getByTitle } = render(NoteCard, { props: { note } });

      const timeEl = getByTitle(new Date(note.createdAt * 1000).toLocaleString("ja"));
      expect(timeEl.textContent?.trim()).toBe("30s");

      // 90秒進める（分単位表示に切り替わるはず）
      vi.setSystemTime(Date.now() + 90_000);
      app.now = Date.now();
      await vi.advanceTimersByTimeAsync(0);

      expect(timeEl.textContent?.trim()).toBe("2m");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("本文の折りたたみ", () => {
  it("301文字では初期状態で「もっと見る」ボタンを表示し、本文コンテナに折りたたみクラスが付く", () => {
    const note = makeNote({ text: "あ".repeat(301) });
    const { container, getByTestId } = render(NoteCard, { props: { note } });

    expect(getByTestId("note-text-expand")).toBeTruthy();
    const textEl = getByTestId("note-text");
    expect(textEl.classList.contains("note-text-collapsed")).toBe(true);
    void container;
  });

  it("300文字ちょうどでは「もっと見る」ボタンを表示しない", () => {
    const note = makeNote({ text: "あ".repeat(300) });
    const { queryByTestId, getByTestId } = render(NoteCard, { props: { note } });

    expect(queryByTestId("note-text-expand")).toBeNull();
    expect(getByTestId("note-text").classList.contains("note-text-collapsed")).toBe(false);
  });

  it("サロゲートペア(絵文字)151文字は.lengthでは302だが実文字数は300文字未満のため折りたたまない", () => {
    const note = makeNote({ text: "🐱".repeat(151) });
    const { queryByTestId, getByTestId } = render(NoteCard, { props: { note } });

    expect(queryByTestId("note-text-expand")).toBeNull();
    expect(getByTestId("note-text").classList.contains("note-text-collapsed")).toBe(false);
  });

  it("「もっと見る」をクリックすると全文表示になりボタンが消える", async () => {
    const note = makeNote({ text: "あ".repeat(301) });
    const { getByTestId, queryByTestId } = render(NoteCard, { props: { note } });

    await getByTestId("note-text-expand").click();

    expect(queryByTestId("note-text-expand")).toBeNull();
    expect(getByTestId("note-text").classList.contains("note-text-collapsed")).toBe(false);
  });

  it("CWを開いた結果の本文が長文の場合も折りたたみが効く", async () => {
    const note = makeNote({ cw: "注意書き", text: "あ".repeat(301) });
    const { getByText, getByTestId, queryByTestId } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    expect(queryByTestId("note-text-expand")).toBeNull(); // CWが閉じている間は本文自体が無い

    await getByText("続きを見る").click();

    expect(getByTestId("note-text-expand")).toBeTruthy();
  });

  it("引用Renoteのネスト表示でも長文の折りたたみが効く", () => {
    const note = makeNote({
      text: "見て",
      renote: makeNote({ id: "n-quoted", text: "い".repeat(301) }),
    });
    const { container } = render(NoteCard, { props: { note } });

    expect(container.querySelectorAll('[data-testid="note-text-expand"]').length).toBe(1);
  });
});

describe("猫耳アバター", () => {
  it("投稿者がisCatのとき猫耳(.ears)を描画する", () => {
    const note = makeNote({ user: makeUser({ isCat: true }) });
    const { container } = render(NoteCard, { props: { note, accountId: "a1" } });
    expect(container.querySelector(".ears")).not.toBeNull();
  });

  it("投稿者がisCatでないとき猫耳(.ears)を描画しない", () => {
    const note = makeNote({ user: makeUser({ isCat: false }) });
    const { container } = render(NoteCard, { props: { note, accountId: "a1" } });
    expect(container.querySelector(".ears")).toBeNull();
  });
});

describe("catMode によるnyaize切替", () => {
  it("cat: isCatでない投稿者の本文もにゃん語化される", () => {
    app.ui = { ...app.ui, catMode: "cat" };
    const note = makeNote({ text: "こんな", user: makeUser({ isCat: false }) });
    const { container } = render(NoteCard, { props: { note, accountId: "a1" } });
    expect(container.textContent).toContain("こんにゃ");
  });

  it("human: isCatの投稿者の本文もにゃん語化されない", () => {
    app.ui = { ...app.ui, catMode: "human" };
    const note = makeNote({ text: "こんな", user: makeUser({ isCat: true }) });
    const { container } = render(NoteCard, { props: { note, accountId: "a1" } });
    expect(container.textContent).toContain("こんな");
    expect(container.textContent).not.toContain("こんにゃ");
  });
});

describe("リアクションユーザー一覧ポップオーバーのz-index", () => {
  it("ホバー時、body直下にportalされるposition:fixedラッパー自身にz-[1010]が付き、Modal(z-[1000])より前面に出る（Issue #301）", async () => {
    const note = makeNote({ reactions: { "👍": 1 }, reactionCount: 1 });
    const { container } = render(NoteCard, { props: { note, accountId: "a1" } });
    const wrap = container.querySelector('[data-testid="note-reaction-wrap"]') as HTMLElement;
    wrap.dispatchEvent(new MouseEvent("mouseenter", { bubbles: true }));
    // enterHover は150ms遅延後にhoverTargetをセットするので待つ
    await new Promise((resolve) => setTimeout(resolve, 200));

    const popover = document.body.querySelector('div[class*="z-[1010]"]') as HTMLElement | null;
    expect(popover).not.toBeNull();
    // position:fixedはそれ自身が新しいスタッキングコンテキストを作るため、z-indexは
    // 中の子要素ではなく、この position:fixed なラッパー自身に付いていないと
    // Modal.svelte (z-[1000]) を含む祖先のスタッキングコンテキストと正しく比較されない。
    const fixedWrapper = popover!.closest('[style*="position: fixed"]') as HTMLElement | null;
    expect(fixedWrapper).not.toBeNull();
    expect(fixedWrapper!.className).toContain("z-[1010]");
  });
});

describe("Renote取り消しメニュー", () => {
  let undoSpy: ReturnType<typeof vi.spyOn> | null = null;
  afterEach(async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.length = 0;
    undoSpy?.mockRestore();
    undoSpy = null;
  });

  function makePureRenote(overrides: { renoterId: string; renoteId?: string }): Note {
    return makeNote({
      id: overrides.renoteId ?? "n-renote-1",
      text: null,
      user: makeUser({ id: overrides.renoterId }),
      renote: makeNote({ id: "n0", user: makeUser({ id: "other-original-author" }) }),
    });
  }

  it("自分のRenoteノートでは取り消し項目を表示する", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const note = makePureRenote({ renoterId: "u1" });
    const { getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(getByText("Renote取り消し")).toBeTruthy();
  });

  it("他人のRenoteノートでは取り消し項目を表示しない", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const note = makePureRenote({ renoterId: "someone-else" });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("Renote取り消し")).toBeNull();
  });

  it("純粋Renoteでない自分の投稿では取り消し項目を表示しない", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    const note = makeNote({ user: makeUser({ id: "u1" }) });
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();

    expect(queryByText("Renote取り消し")).toBeNull();
  });

  it("取り消しボタン→確認ダイアログで確定するとdeleteNoteがRenoteノート自身のIDで呼ばれる", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    undoSpy = vi.spyOn(app, "deleteNote").mockResolvedValue(undefined);
    const note = makePureRenote({ renoterId: "u1", renoteId: "n-renote-2" });
    const { getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();
    await getByText("Renote取り消し").click();
    await getByText("取り消す").click();

    expect(undoSpy).toHaveBeenCalledWith("acc1", "n-renote-2");
  });

  it("取り消しボタン→確認ダイアログをキャンセルするとdeleteNoteが呼ばれない", async () => {
    const { app } = await import("../lib/store.svelte");
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    undoSpy = vi.spyOn(app, "deleteNote").mockResolvedValue(undefined);
    const note = makePureRenote({ renoterId: "u1", renoteId: "n-renote-3" });
    const { getByLabelText, getByText } = render(NoteCard, {
      props: { note, accountId: "acc1" },
    });

    await getByLabelText("その他").click();
    await getByText("Renote取り消し").click();
    await getByText("キャンセル").click();

    expect(undoSpy).not.toHaveBeenCalled();
  });
});

describe("キーボード選択移動時のみスクロールする(Issue #363)", () => {
  let scrollIntoViewMock: ReturnType<typeof vi.fn>;
  const originalScrollIntoView = Element.prototype.scrollIntoView;

  beforeEach(() => {
    scrollIntoViewMock = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoViewMock as typeof Element.prototype.scrollIntoView;
  });

  afterEach(() => {
    Element.prototype.scrollIntoView = originalScrollIntoView;
  });

  it("selected=trueで初回マウントしてもscrollIntoViewは呼ばれない(タブ再表示時の再マウントを再現)", () => {
    const note = makeNote();
    render(NoteCard, { props: { note, selected: true, selectionMoveSeq: 3 } });

    expect(scrollIntoViewMock).not.toHaveBeenCalled();
  });

  it("マウント後にselectionMoveSeqが変化するとscrollIntoViewが呼ばれる(矢印キー選択移動を再現)", async () => {
    const note = makeNote();
    const { rerender } = render(NoteCard, {
      props: { note, selected: true, selectionMoveSeq: 0 },
    });
    expect(scrollIntoViewMock).not.toHaveBeenCalled();

    await rerender({ note, selected: true, selectionMoveSeq: 1 });

    expect(scrollIntoViewMock).toHaveBeenCalledWith({ block: "nearest" });
  });

  it("selectionMoveSeqが変化せずselectedだけがfalse→trueになってもscrollIntoViewは呼ばれない(モバイルのrole変化: prev/next→activeを再現)", async () => {
    const note = makeNote();
    const { rerender } = render(NoteCard, {
      props: { note, selected: false, selectionMoveSeq: 5 },
    });

    await rerender({ note, selected: true, selectionMoveSeq: 5 });

    expect(scrollIntoViewMock).not.toHaveBeenCalled();
  });

  it("selectedがfalse→trueかつselectionMoveSeqも変化した場合はscrollIntoViewが呼ばれる(矢印キーで別ノートへ移動)", async () => {
    const note = makeNote();
    const { rerender } = render(NoteCard, { props: { note, selected: false, selectionMoveSeq: 0 } });

    await rerender({ note, selected: true, selectionMoveSeq: 1 });

    expect(scrollIntoViewMock).toHaveBeenCalledWith({ block: "nearest" });
  });
});

describe("ノート翻訳", () => {
  // app はファイル全体で共有されるシングルトンなので、spy とアカウントは afterEach で必ず戻す。
  let availSpy: ReturnType<typeof vi.spyOn> | null = null;
  let translateSpy: ReturnType<typeof vi.spyOn> | null = null;
  afterEach(() => {
    app.accounts.length = 0;
    app.ui = { ...app.ui, translateEngine: "server" };
    availSpy?.mockRestore();
    translateSpy?.mockRestore();
    availSpy = null;
    translateSpy = null;
  });

  function setup(available: boolean, translateImpl?: (accountId: string, noteId: string) => Promise<unknown>) {
    app.accounts.push({
      id: "acc1",
      host: "misskey.example",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
    });
    availSpy = vi.spyOn(app, "getTranslatorAvailable").mockResolvedValue(available);
    translateSpy = vi
      .spyOn(app, "translateNote")
      .mockImplementation((translateImpl ?? (async () => ({ sourceLang: "EN", text: "こんにちは" }))) as never);
  }

  it("翻訳できないサーバーでは「翻訳」項目を出さない", async () => {
    setup(false);
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note: makeNote({ text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await waitFor(() => expect(availSpy).toHaveBeenCalled());
    expect(queryByText("翻訳")).toBeNull();
  });

  it("本文のないノートでは「翻訳」項目を出さない", async () => {
    setup(true);
    const { getByLabelText, queryByText } = render(NoteCard, {
      props: { note: makeNote({ text: null }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await waitFor(() => expect(availSpy).toHaveBeenCalled());
    expect(queryByText("翻訳")).toBeNull();
  });

  it("翻訳すると本文の下に検出元言語と翻訳文が出て、閉じられる", async () => {
    setup(true);
    const { getByLabelText, findByText, getByTestId, queryByTestId, getByText } = render(NoteCard, {
      props: { note: makeNote({ id: "n-tr-1", text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();

    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("こんにちは"));
    expect(getByTestId("note-translation").textContent).toContain("EN");
    expect(translateSpy).toHaveBeenCalledWith("acc1", "n-tr-1", "hello");

    await getByText("翻訳を閉じる").click();
    expect(queryByTestId("note-translation")).toBeNull();
  });

  it("結果なし(null)はエラーではなく「翻訳結果がありません」と表示する", async () => {
    setup(true, async () => null);
    const { getByLabelText, findByText, getByTestId } = render(NoteCard, {
      props: { note: makeNote({ text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("翻訳結果がありません"));
  });

  it("サーバー未対応(UNAVAILABLE)と一般エラーで文言を出し分ける", async () => {
    setup(true, async () => {
      throw new Error("api: notes/translate: UNAVAILABLE Translate of notes unavailable.");
    });
    const first = render(NoteCard, { props: { note: makeNote({ text: "hello" }), accountId: "acc1" } });
    await first.getByLabelText("その他").click();
    await (await first.findByText("翻訳")).click();
    await waitFor(() =>
      expect(first.getByTestId("note-translation").textContent).toContain("このサーバーは翻訳に対応していません"),
    );
    cleanup();

    translateSpy!.mockImplementation((async () => {
      throw new Error("network: timeout");
    }) as never);
    const second = render(NoteCard, { props: { note: makeNote({ text: "hello" }), accountId: "acc1" } });
    await second.getByLabelText("その他").click();
    await (await second.findByText("翻訳")).click();
    await waitFor(() => expect(second.getByTestId("note-translation").textContent).toContain("翻訳に失敗しました"));
  });

  it("翻訳文の <b> やMFM記法は解釈せず、そのまま文字として表示する", async () => {
    setup(true, async () => ({ sourceLang: "EN", text: "<b>bold</b> $[spin x]" }));
    const { getByLabelText, findByText, getByTestId } = render(NoteCard, {
      props: { note: makeNote({ text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("<b>bold</b> $[spin x]"));
    expect(getByTestId("note-translation").querySelector("b")).toBeNull();
  });

  it("純リノートではリノート先のノートを翻訳する", async () => {
    setup(true);
    const target = makeNote({ id: "n-target", text: "original" });
    const rn = makeNote({ id: "n-rn", text: null, renoteId: "n-target", renote: target });
    const { getByLabelText, findByText } = render(NoteCard, { props: { note: rn, accountId: "acc1" } });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(translateSpy).toHaveBeenCalledWith("acc1", "n-target", "original"));
  });

  it("翻訳元言語が分からない(null)ときは、言語を出さず「翻訳」とだけ表示する", async () => {
    setup(true, async () => ({ sourceLang: null, text: "Hello" }));
    const { getByLabelText, findByText, getByTestId } = render(NoteCard, {
      props: { note: makeNote({ text: "こんにちは" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("Hello"));
    expect(getByTestId("note-translation").textContent).not.toContain("null");
    expect(getByTestId("note-translation").textContent).not.toContain("から翻訳");
  });

  it("ローカル翻訳では、メニューも結果欄も「PLaMo で翻訳」と表示する", async () => {
    app.ui = { ...app.ui, translateEngine: "local" };
    setup(true, async () => ({ sourceLang: null, text: "Hello" }));
    const { getByLabelText, findByText, getByTestId, queryByText } = render(NoteCard, {
      props: { note: makeNote({ text: "こんにちは" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await findByText("PLaMo で翻訳");
    // サーバー翻訳の「翻訳」項目は出ない。
    expect(queryByText("翻訳")).toBeNull();
    await (await findByText("PLaMo で翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("Hello"));
    expect(getByTestId("note-translation").textContent).toContain("PLaMo で翻訳");
  });

  it("エンジンの値は Rust と同じく、前後の空白と大文字小文字を無視する(手で編集した設定でも表示が実際の動作と食い違わない)", async () => {
    app.ui = { ...app.ui, translateEngine: " LOCAL " };
    setup(true, async () => ({ sourceLang: null, text: "Hello" }));
    const { getByLabelText, findByText, getByTestId } = render(NoteCard, {
      props: { note: makeNote({ text: "こんにちは" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("PLaMo で翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("PLaMo で翻訳"));
  });

  it("サーバー翻訳では、「PLaMo で翻訳」は出ず、元の「翻訳」と「{言語} から翻訳」になる", async () => {
    app.ui = { ...app.ui, translateEngine: "server" };
    setup(true);
    const { getByLabelText, findByText, getByTestId, queryByText } = render(NoteCard, {
      props: { note: makeNote({ text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await findByText("翻訳");
    expect(queryByText("PLaMo で翻訳")).toBeNull();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("EN から翻訳"));
  });

  it("ローカル翻訳のエラーを種類ごとの文言で表示する", async () => {
    app.ui = { ...app.ui, translateEngine: "local" };
    const cases: [UiMessage["code"], string][] = [
      ["translateModelNotReady", "PLaMo のモデルが未取得か、読み込めません。設定の「外部連携」の「翻訳エンジン」からモデルをダウンロードしてください"],
      ["translateTextTooLong", "ノートが長すぎるため翻訳できません"],
      ["translateLangUnsupported", "翻訳先の言語に PLaMo は対応していません"],
      ["translateUnsupported", "この環境では PLaMo による翻訳は使えません"],
    ];
    setup(true, async () => {
      throw new Error("x");
    });
    for (const [code, text] of cases) {
      translateSpy!.mockImplementation((async () => {
        throw new AppError("x", code);
      }) as never);
      const r = render(NoteCard, { props: { note: makeNote({ text: "こんにちは" }), accountId: "acc1" } });
      await r.getByLabelText("その他").click();
      await (await r.findByText("PLaMo で翻訳")).click();
      await waitFor(() => expect(r.getByTestId("note-translation").textContent).toContain(text));
      cleanup();
    }
  });

  it("同じidの新しいノートオブジェクトに差し替わっても(リアクション更新など)、表示中の翻訳は消えない", async () => {
    setup(true);
    const { getByLabelText, findByText, getByTestId, rerender } = render(NoteCard, {
      props: { note: makeNote({ id: "n-same", text: "hello" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();
    await waitFor(() => expect(getByTestId("note-translation").textContent).toContain("こんにちは"));

    await rerender({ note: makeNote({ id: "n-same", text: "hello", reactions: { "👍": 1 } }), accountId: "acc1" });
    await new Promise((r) => setTimeout(r, 0));
    await tick();

    expect(getByTestId("note-translation").textContent).toContain("こんにちは");
  });

  it("翻訳の読み込み中に別のノートへ入れ替わったら、古い結果を新しいノートの下に出さない", async () => {
    let resolveFirst!: (v: unknown) => void;
    setup(true, () => new Promise((r) => (resolveFirst = r)));
    const { getByLabelText, findByText, queryByTestId, rerender } = render(NoteCard, {
      props: { note: makeNote({ id: "n-old", text: "old" }), accountId: "acc1" },
    });
    await getByLabelText("その他").click();
    await (await findByText("翻訳")).click();

    await rerender({ note: makeNote({ id: "n-new", text: "new" }), accountId: "acc1" });
    resolveFirst({ sourceLang: "EN", text: "古い翻訳" });
    // 解決後のPromise連鎖とSvelteのDOM反映(flush)を待ってから、何も出ていないことを確認する。
    await new Promise((r) => setTimeout(r, 0));
    await tick();

    expect(queryByTestId("note-translation")).toBeNull();
  });
});

describe("NoteCard リアクションピッカーの位置", () => {
  // ピッカーは開くと絵文字の一覧を読む(配列が返る前提)。
  beforeEach(() => void vi.spyOn(app, "loadEmojis").mockResolvedValue([]));
  afterEach(() => vi.mocked(app.loadEmojis).mockRestore());

  it("幅の狭い画面(UIスケール200%相当の224px)でも、左端が画面外にならない", async () => {
    const original = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { value: 224, configurable: true });
    try {
      const { getByRole } = render(NoteCard, { props: { note: makeNote(), accountId: "acc1" } });
      await fireEvent.click(getByRole("button", { name: "リアクション" }));
      const box = await waitFor(() => {
        const el = document.querySelector<HTMLElement>("div.fixed.inset-0 > div.fixed");
        if (!el) throw new Error("ピッカーがまだ出ていない");
        return el;
      });
      expect(Number.parseFloat(box.style.left)).toBeGreaterThanOrEqual(8);
    } finally {
      Object.defineProperty(window, "innerWidth", { value: original, configurable: true });
      app.reactPicker = null;
    }
  });
});

describe("NoteCard リアクションピッカーとキーボード", () => {
  beforeEach(() => void vi.spyOn(app, "loadEmojis").mockResolvedValue([]));
  afterEach(() => vi.mocked(app.loadEmojis).mockRestore());

  it("開いた後にキーボードが出たら、その上に収まるように置き直す", async () => {
    try {
      const { getByRole } = render(NoteCard, { props: { note: makeNote(), accountId: "acc1" } });
      await fireEvent.click(getByRole("button", { name: "リアクション" }));
      await waitFor(() => expect(document.querySelector("div.fixed.inset-0 > div.fixed")).not.toBeNull());
      const box = () => document.querySelector<HTMLElement>("div.fixed.inset-0 > div.fixed")!;
      const bottom = () =>
        Number.parseFloat(box().style.top) + Number.parseFloat(box().style.getPropertyValue("--picker-max-h"));
      // 開いた後にキーボードが出る(ピッカーの検索欄をタップしたときなど)。
      document.documentElement.style.setProperty("--keyboard-inset", "500px");
      await waitFor(() => expect(bottom()).toBeLessThanOrEqual(window.innerHeight - 500 - 8));
    } finally {
      document.documentElement.style.removeProperty("--keyboard-inset");
      app.reactPicker = null;
    }
  });
});
