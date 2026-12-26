import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GroupView, TabView } from "./store.svelte";
import type { Account, ColumnKind, FilterQuery, Note, Notification, UiPrefs, User } from "../bindings/tauri.gen";
import { t } from "./i18n";

// store.svelte.ts が起動時に @tauri-apps/plugin-os の platform() を呼ぶため、
// Tauri ランタイム外(jsdom/node)で import が失敗しないようスタブする（NoteCard.test.ts と同じ構成）。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.fn().mockResolvedValue({ status: "ok", data: null });
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
// applyUiScale は実 WebView を触るため差し替える。boot() を呼ぶ既存テストでも例外にならないよう、
// 既定で resolve する Promise を返す。
const applyUiScaleMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock("./uiScale", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./uiScale")>()),
  applyUiScale: applyUiScaleMock,
}));

const { app, applyOwnReactionEvent, stripMutedReply } = await import("./store.svelte");

const ACCOUNT_ID = "acc1";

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

function makeNotification(overrides: Partial<Notification> = {}): Notification {
  return {
    id: "notif1",
    createdAt: 0,
    type: "reaction",
    user: makeUser(),
    note: null,
    reaction: null,
    ...overrides,
  };
}

/// 通知カラムのみに note を保持する TabView（どの t.notes にも存在しない状態を再現する）。
function makeNotificationOnlyTab(note: Note): TabView {
  return {
    id: "tab1",
    accountId: ACCOUNT_ID,
    kind: { type: "notifications" },
    title: "通知",
    customTitle: null,
    filter: { kind: "keywords", value: [] },
    notifyDesktop: false,
    notifySound: false,
    notifySoundChoice: "",
    speech: { enabled: false, speakAuthor: true, queueLimit: 5, voiceId: "" },
    notes: [],
    notifications: [makeNotification({ note })],
    state: "connected",
    loadingMore: false,
    gapMarker: null,
    fillingGap: false,
    selectedNoteId: null,
    selectionMoveSeq: 0,
    epoch: 0,
  };
}

function makeGroup(tabs: TabView[]): GroupView {
  return {
    id: "group1",
    width: 400,
    auto: false,
    tabs,
    activeTabId: tabs[0]?.id ?? "",
  };
}

beforeEach(() => {
  invokeMock.mockClear();
  invokeMock.mockResolvedValue({ status: "ok", data: null });
  app.groups = [];
});

afterEach(() => {
  app.groups = [];
});

describe("notification-only note actions (Issue #50 follow-up)", () => {
  it("toggleReaction reaches a note that only exists inside a notification", async () => {
    const note = makeNote({ id: "note-only-in-notification" });
    app.groups = [makeGroup([makeNotificationOnlyTab(note)])];

    await app.toggleReaction(ACCOUNT_ID, note.id, "👍");

    expect(invokeMock).toHaveBeenCalledWith(
      "react",
      expect.objectContaining({ accountId: ACCOUNT_ID, noteId: note.id, reaction: "👍" }),
    );
  });

  it("toggleReaction also reaches the inner note of a pure-renote notification", async () => {
    const inner = makeNote({ id: "inner-note" });
    const wrapper = makeNote({ id: "wrapper-note", text: null, renote: inner });
    app.groups = [makeGroup([makeNotificationOnlyTab(wrapper)])];

    await app.toggleReaction(ACCOUNT_ID, inner.id, "👍");

    expect(invokeMock).toHaveBeenCalledWith(
      "react",
      expect.objectContaining({ accountId: ACCOUNT_ID, noteId: inner.id, reaction: "👍" }),
    );
  });

  it("toggleFavorite reaches a note that only exists inside a notification", async () => {
    const note = makeNote({ id: "note-only-in-notification-fav" });
    app.groups = [makeGroup([makeNotificationOnlyTab(note)])];

    await app.toggleFavorite(ACCOUNT_ID, note.id);

    expect(invokeMock).toHaveBeenCalledWith(
      "favorite_note",
      expect.objectContaining({ accountId: ACCOUNT_ID, noteId: note.id }),
    );
  });

  it("votePoll reaches a poll note that only exists inside a notification", async () => {
    const note = makeNote({
      id: "note-only-in-notification-poll",
      poll: {
        choices: [
          { text: "A", votes: 0, isVoted: false },
          { text: "B", votes: 0, isVoted: false },
        ],
        multiple: false,
        expiresAt: null,
      },
    });
    app.groups = [makeGroup([makeNotificationOnlyTab(note)])];

    await app.votePoll(ACCOUNT_ID, note.id, 0);

    expect(invokeMock).toHaveBeenCalledWith(
      "vote_poll",
      expect.objectContaining({ accountId: ACCOUNT_ID, noteId: note.id, choice: 0 }),
    );
  });

  it("does nothing (no backend call) when the note isn't in any tab's notes or notifications", async () => {
    app.groups = [makeGroup([makeNotificationOnlyTab(makeNote({ id: "unrelated" }))])];

    await app.toggleReaction(ACCOUNT_ID, "totally-absent-note", "👍");

    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("noteを直接渡せば、どのタブにも通知にも無くてもリアクションを送る", async () => {
    app.groups = [makeGroup([makeNotificationOnlyTab(makeNote({ id: "unrelated" }))])];
    const note = makeNote({ id: "search-only-note" });

    await app.toggleReaction(ACCOUNT_ID, note.id, "👍", note);

    expect(invokeMock).toHaveBeenCalledWith(
      "react",
      expect.objectContaining({ accountId: ACCOUNT_ID, noteId: note.id, reaction: "👍" }),
    );
    expect(note.myReaction).toBe("👍");
  });
});

describe("app.getUserProfile / followUser / unfollowUser", () => {
  it("getUserProfileはコマンド結果をそのまま返す", async () => {
    const profile = { user: makeUser(), isFollowing: false, isSelf: false };
    invokeMock.mockResolvedValueOnce(profile);
    const result = await app.getUserProfile(ACCOUNT_ID, "u1");
    expect(result).toEqual(profile);
    expect(invokeMock).toHaveBeenCalledWith(
      "get_user_profile",
      expect.objectContaining({ accountId: ACCOUNT_ID, userId: "u1" }),
    );
  });

  it("followUserはfollow_userコマンドを呼ぶ", async () => {
    invokeMock.mockResolvedValueOnce({ status: "ok", data: null });
    await app.followUser(ACCOUNT_ID, "u1");
    expect(invokeMock).toHaveBeenCalledWith(
      "follow_user",
      expect.objectContaining({ accountId: ACCOUNT_ID, userId: "u1" }),
    );
  });

  it("unfollowUserはunfollow_userコマンドを呼ぶ", async () => {
    invokeMock.mockResolvedValueOnce({ status: "ok", data: null });
    await app.unfollowUser(ACCOUNT_ID, "u1");
    expect(invokeMock).toHaveBeenCalledWith(
      "unfollow_user",
      expect.objectContaining({ accountId: ACCOUNT_ID, userId: "u1" }),
    );
  });

  // ProfileModal/FollowListModal は自前のエラー表示を持つため、これらのメソッドは失敗時に
  // グローバルエラーモーダル(app.errorModal)を出さずBackstageログ(app.logs)にのみ記録する
  // 必要がある(投稿欄の下に重複してエラーが出る、というユーザー報告への修正の回帰テスト)。
  it("getUserProfileが失敗してもapp.errorModalは変化せずBackstageに記録される", async () => {
    app.errorModal = null;
    const logsBefore = app.logs.length;
    invokeMock.mockRejectedValueOnce(new Error("boom"));
    await expect(app.getUserProfile(ACCOUNT_ID, "u1")).rejects.toThrow("boom");
    expect(app.errorModal).toBeNull();
    expect(app.logs.length).toBe(logsBefore + 1);
    // #log は新しいログを先頭に追加するため、最新エントリはlogs[0]。
    expect(app.logs[0].level).toBe("error");
  });
});

// jsdomはmatchMediaを実装していないため、"(prefers-color-scheme: dark)"に対してのみ
// 指定のmatchesを返すスタブを用意する。addEventListener("change", ...)は登録したリスナーを
// 保持し、テストからdispatchChange()で疑似的なOS設定変化を発火できるようにする。
function mockPrefersColorSchemeDark(matches: boolean) {
  const changeListeners: Array<(e: { matches: boolean }) => void> = [];
  const mql = {
    matches,
    media: "(prefers-color-scheme: dark)",
    addEventListener: (type: string, listener: (e: { matches: boolean }) => void) => {
      if (type === "change") changeListeners.push(listener);
    },
    removeEventListener: (type: string, listener: (e: { matches: boolean }) => void) => {
      if (type !== "change") return;
      const i = changeListeners.indexOf(listener);
      if (i !== -1) changeListeners.splice(i, 1);
    },
    dispatchEvent: () => false,
  };
  vi.stubGlobal("matchMedia", (query: string) => {
    if (query === "(prefers-color-scheme: dark)") return mql;
    return { matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {}, dispatchEvent: () => false };
  });
  return {
    dispatchChange: (nextMatches: boolean) => {
      mql.matches = nextMatches;
      for (const listener of changeListeners) listener({ matches: nextMatches });
    },
    listenerCount: () => changeListeners.length,
  };
}

describe("#applyTheme (Issue #170: data-theme属性から.darkクラスへ移行)", () => {
  afterEach(() => {
    document.documentElement.classList.remove("dark", "light");
    vi.unstubAllGlobals();
  });

  it("theme='dark'のとき<html>にdarkクラスが付与される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "dark" });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.classList.contains("light")).toBe(false);
  });

  it("theme='light'のとき<html>にlightクラスが付与される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "light" });
    expect(document.documentElement.classList.contains("light")).toBe(true);
    expect(document.documentElement.classList.contains("dark")).toBe(false);
  });

  it("theme='auto'のときOSがdark選好なら<html>にdarkクラスが付与される", async () => {
    mockPrefersColorSchemeDark(true);
    await app.updateUiPrefs({ theme: "auto" });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.classList.contains("light")).toBe(false);
  });

  it("theme='auto'のときOSがdark選好でなければ<html>にdark/lightどちらのクラスも付与されない", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "dark" });
    await app.updateUiPrefs({ theme: "auto" });
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(document.documentElement.classList.contains("light")).toBe(false);
  });

  it("theme='preset:*'のとき<html>にdark/lightどちらのクラスも付与されない(プリセット/カスタムテーマは既存動作を維持)", async () => {
    mockPrefersColorSchemeDark(true);
    await app.updateUiPrefs({ theme: "preset:tokyo-night" });
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(document.documentElement.classList.contains("light")).toBe(false);
  });

  it("light→darkへの直接遷移でdarkが付与されlightは外れる", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "light" });
    await app.updateUiPrefs({ theme: "dark" });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.classList.contains("light")).toBe(false);
  });

  it("theme='auto'適用中にOS設定がライブでdarkに変わると<html>にdarkクラスが付与される", async () => {
    const { dispatchChange } = mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "auto" });
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    dispatchChange(true);
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("#applyThemeを繰り返し呼んでもmatchMediaのchangeリスナーは多重登録されない", async () => {
    const { listenerCount } = mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "auto" });
    await app.updateUiPrefs({ theme: "auto" });
    expect(listenerCount()).toBe(1);
  });

  it("theme='auto'から他テーマへ切り替えるとmatchMediaのchangeリスナーが解除される", async () => {
    const { listenerCount } = mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ theme: "auto" });
    expect(listenerCount()).toBe(1);
    await app.updateUiPrefs({ theme: "light" });
    expect(listenerCount()).toBe(0);
  });
});

function makeNormalTab(overrides: Partial<TabView> = {}): TabView {
  return {
    id: "tab1",
    accountId: ACCOUNT_ID,
    kind: { type: "home" },
    title: "ホーム",
    customTitle: null,
    filter: { kind: "keywords", value: [] },
    notifyDesktop: false,
    notifySound: false,
    notifySoundChoice: "",
    speech: { enabled: false, speakAuthor: true, queueLimit: 5, voiceId: "" },
    notes: [],
    notifications: [],
    state: "connected",
    loadingMore: false,
    gapMarker: null,
    fillingGap: false,
    selectedNoteId: null,
    selectionMoveSeq: 0,
    epoch: 0,
    ...overrides,
  };
}

describe("ユーザー直接操作の失敗はerrorModalに記録される(Issue #183)", () => {
  beforeEach(() => {
    app.errorModal = null;
  });

  it("renoteが失敗するとerrorModalがセットされる", async () => {
    invokeMock.mockRejectedValueOnce(new Error("renote failed"));
    await app.renote(ACCOUNT_ID, "note1");
    expect(app.errorModal).toContain("renote failed");
  });

  it("toggleReactionが失敗するとerrorModalがセットされる", async () => {
    const note = makeNote({ id: "note-react", myReaction: null });
    app.groups = [makeGroup([makeNormalTab({ notes: [note] })])];
    invokeMock.mockRejectedValueOnce(new Error("react failed"));
    await app.toggleReaction(ACCOUNT_ID, "note-react", "👍");
    expect(app.errorModal).toContain("react failed");
  });

  it("toggleFavoriteが失敗するとerrorModalがセットされる", async () => {
    const note = makeNote({ id: "note-fav", isFavoritedByMe: false });
    app.groups = [makeGroup([makeNormalTab({ notes: [note] })])];
    invokeMock.mockRejectedValueOnce(new Error("favorite failed"));
    await app.toggleFavorite(ACCOUNT_ID, "note-fav");
    expect(app.errorModal).toContain("favorite failed");
  });

  it("votePollが失敗するとerrorModalがセットされる", async () => {
    const note = makeNote({
      id: "note-poll",
      poll: { choices: [{ text: "a", votes: 0, isVoted: false }], multiple: false, expiresAt: null },
    });
    app.groups = [makeGroup([makeNormalTab({ notes: [note] })])];
    invokeMock.mockRejectedValueOnce(new Error("vote failed"));
    await app.votePoll(ACCOUNT_ID, "note-poll", 0);
    expect(app.errorModal).toContain("vote failed");
  });

  it("addNoteToClipが失敗するとerrorModalがセットされる", async () => {
    invokeMock.mockRejectedValueOnce(new Error("clip failed"));
    await app.addNoteToClip(ACCOUNT_ID, "clip1", "note1");
    expect(app.errorModal).toContain("clip failed");
  });

  it("renameTabが失敗するとerrorModalがセットされる", async () => {
    app.groups = [makeGroup([makeNormalTab()])];
    invokeMock.mockRejectedValueOnce(new Error("rename failed"));
    await app.renameTab("tab1", "新しい名前");
    expect(app.errorModal).toContain("rename failed");
  });

  it("setColumnNotifyが失敗するとerrorModalがセットされる", async () => {
    app.groups = [makeGroup([makeNormalTab()])];
    invokeMock.mockRejectedValueOnce(new Error("notify failed"));
    await app.setColumnNotify("tab1", true, true, "default");
    expect(app.errorModal).toContain("notify failed");
  });

  it("persistGroupWidthが失敗してもerrorModalは変化しない(レイアウト操作は対象外)", async () => {
    invokeMock.mockRejectedValueOnce(new Error("width failed"));
    await app.persistGroupWidth("g1", 300);
    expect(app.errorModal).toBeNull();
  });
});

function makeNoteTab(notes: Note[], overrides: Partial<TabView> = {}): TabView {
  return {
    id: "tab1",
    accountId: ACCOUNT_ID,
    kind: { type: "home" },
    title: "ホーム",
    customTitle: null,
    filter: { kind: "keywords", value: [] },
    notifyDesktop: false,
    notifySound: false,
    notifySoundChoice: "",
    speech: { enabled: false, speakAuthor: true, queueLimit: 5, voiceId: "" },
    notes,
    notifications: [],
    state: "connected",
    loadingMore: false,
    gapMarker: null,
    fillingGap: false,
    selectedNoteId: null,
    selectionMoveSeq: 0,
    epoch: 0,
    ...overrides,
  };
}

describe("app.loadMore (Issue #239)", () => {
  it("通常の上スクロールはキャッシュ優先を使う(bypassCache=false で fetch_backfill を呼ぶ, Issue #427)", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0002", createdAt: 2 })]);
    app.groups = [makeGroup([tab])];

    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        expect(args).toMatchObject({ columnId: tab.id, untilId: "n0002", bypassCache: false });
        return [];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.loadMore(tab.id);

    expect(invokeMock).toHaveBeenCalledWith("fetch_backfill", expect.objectContaining({ bypassCache: false }));
  });

  it("MAX_NOTES(300件)到達後もbackfillで取得した古いノートを保持し、最古IDが前進すること", async () => {
    // MAX_NOTES は store.svelte.ts からは export されていないため、ここではリテラルの
    // 300 を使う(既存の GAP_CONTINUE_MAX_PAGES=10 のテストと同じ慣習)。
    // id は Misskey の aidx 同様、辞書順が新しい順と一致するよう時系列順の値にする。
    const notes = Array.from({ length: 300 }, (_, i) =>
      makeNote({ id: `n${String(300 - i).padStart(4, "0")}`, createdAt: 300 - i }),
    );
    const tab = makeNoteTab(notes);
    app.groups = [makeGroup([tab])];

    const oldestBefore = notes[notes.length - 1].id; // "n0001"
    const older = makeNote({ id: "n0000", createdAt: 0 });

    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        expect(args).toMatchObject({ untilId: oldestBefore });
        return [older];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.loadMore(tab.id);

    const live = app.groups[0].tabs[0];
    // 取得した古いノートが切り捨てられず残っており、最古IDが前進していること。
    // (このアサーションは修正前は失敗する: 追加直後に slice(0, MAX_NOTES) で捨てられるため)
    expect(live.notes[live.notes.length - 1].id).toBe("n0000");

    // 2回目の loadMore が同じ until_id を繰り返さないこと(前進した最古IDを使うこと)
    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        expect(args).toMatchObject({ untilId: "n0000" });
        return [];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });
    await app.loadMore(tab.id);
  });

  it("MAX_NOTES超過後も先頭(最新ノート)を切り捨てないこと(遡った後に一番上へ戻ると最新に見えない不具合)", async () => {
    const notes = Array.from({ length: 300 }, (_, i) =>
      makeNote({ id: `n${String(300 - i).padStart(4, "0")}`, createdAt: 300 - i }),
    );
    const tab = makeNoteTab(notes);
    app.groups = [makeGroup([tab])];
    const newestId = notes[0].id; // "n0300"

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") return [makeNote({ id: "n0000", createdAt: 0 })];
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.loadMore(tab.id);

    const live = app.groups[0].tabs[0];
    // 300件を超えても先頭は元々の最新ノートのままであること
    // (slice(-MAX_NOTES) で先頭=最新側を切り捨てると、一番上へスクロールしても
    // 最新のノートが表示されなくなる)
    expect(live.notes[0].id).toBe(newestId);
    expect(live.notes.length).toBe(301);
  });
});

describe("app.fillRemainingGap (Issue #148)", () => {
  it("gapMarkerが無ければ何もしない", async () => {
    const tab = makeNoteTab([makeNote({ id: "n1" })]);
    app.groups = [makeGroup([tab])];

    await app.fillRemainingGap(tab.id);

    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("targetIdに到達したらgapMarkerを消し、取得したノートをマージする", async () => {
    // id は Misskey の aidx 同様、辞書順が新しい順（sort比較は id 文字列比較のため、
    // 本物のidに近い辞書順=時系列順のIDを使う。"target"のような非時系列語は使わない）。
    const existing = [makeNote({ id: "n5", createdAt: 50 }), makeNote({ id: "n1", createdAt: 10 })];
    const tab = makeNoteTab(existing, { gapMarker: { boundaryId: "n4", targetId: "n1" } });
    app.groups = [makeGroup([tab])];

    // invoke は Tauri の Result<T,E> の生の解決値を返す(成功時はTをそのまま解決、
    // typedError側で {status,data} に包む)。ここで {status,data} を返すと二重包装になる。
    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        expect(args).toMatchObject({ columnId: "tab1", untilId: "n4" });
        return [makeNote({ id: "n3", createdAt: 30 }), makeNote({ id: "n1", createdAt: 10 })];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillRemainingGap(tab.id);

    // app.groups = [...] で渡した時点で Svelte の $state が渡したオブジェクトを
    // リアクティブプロキシ化するため、以降のミューテーションは元の `tab` 参照ではなく
    // app.groups 経由で読んだプロキシ側に反映される。
    const live = app.groups[0].tabs[0];
    expect(live.gapMarker).toBeNull();
    expect(live.fillingGap).toBe(false);
    expect(live.notes.map((n) => n.id)).toEqual(["n5", "n3", "n1"]);
  });

  it("targetIdに到達しないままページ上限に達したらgapMarkerを新しい境界で更新する", async () => {
    // targetId は全ページIDより辞書順で小さい値にする(=時系列でより古い)。
    // <= 比較で「到達」判定されないようにするため("target"のような非時系列語は使わない)。
    const tab = makeNoteTab(
      [makeNote({ id: "n5", createdAt: 50 })],
      { gapMarker: { boundaryId: "n4", targetId: "a0" } },
    );
    app.groups = [makeGroup([tab])];

    let call = 0;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") {
        call += 1;
        return [makeNote({ id: `page${call}`, createdAt: 100 - call })];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillRemainingGap(tab.id);

    expect(call).toBe(10); // GAP_CONTINUE_MAX_PAGES
    const live = app.groups[0].tabs[0];
    expect(live.gapMarker).toEqual({ boundaryId: "page10", targetId: "a0" });
    expect(live.fillingGap).toBe(false);
  });

  it("APIが失敗したらgapMarkerを維持しfillingGapをfalseに戻し、errorModalをセットする(Issue #183)", async () => {
    const tab = makeNoteTab(
      [makeNote({ id: "n5", createdAt: 50 })],
      { gapMarker: { boundaryId: "n4", targetId: "a0" } },
    );
    app.groups = [makeGroup([tab])];
    app.errorModal = null;
    // invoke は Rust側の Err(Error) を reject として伝える(実行時のTauri invoke挙動)。
    // typedError は plain object の reject を {status:"error",error} に変換する。
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") throw { kind: "network", message: "boom" };
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillRemainingGap(tab.id);

    const live = app.groups[0].tabs[0];
    expect(live.gapMarker).toEqual({ boundaryId: "n4", targetId: "a0" });
    expect(live.fillingGap).toBe(false);
    expect(app.errorModal).not.toBeNull();
  });

  it("MAX_NOTES(300件)到達後も取得した古いノートを切り捨てず、マーカーの基準ノートが一覧に残る(Issue #433)", async () => {
    // 300件ちょうど。gapMarker の基準(boundaryId)は表示中の最古ノート。
    const notes = Array.from({ length: 300 }, (_, i) =>
      makeNote({ id: `n${String(1300 - i).padStart(4, "0")}`, createdAt: 1300 - i }),
    );
    const tab = makeNoteTab(notes, { gapMarker: { boundaryId: "n1001", targetId: "a0" } });
    app.groups = [makeGroup([tab])];

    let call = 0;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") {
        call += 1;
        // 1ページ目だけ古いノートを返し、2ページ目で空を返してループを止める
        return call === 1 ? [makeNote({ id: "n0900", createdAt: 900 })] : [];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillRemainingGap(tab.id);

    const live = app.groups[0].tabs[0];
    // slice(0, MAX_NOTES) で古い側を切り捨てると、更新後の boundaryId("n0900")が
    // 一覧から消え、Column.svelte がマーカーを描画できなくなる。
    expect(live.notes.map((n) => n.id)).toContain("n0900");
    expect(live.notes).toHaveLength(301);
    expect(live.gapMarker).toEqual({ boundaryId: "n0900", targetId: "a0" });
    expect(live.notes.some((n) => n.id === live.gapMarker?.boundaryId)).toBe(true);
  });

  it("全ページで bypassCache=true を指定してキャッシュHitを避ける(Issue #427)", async () => {
    const tab = makeNoteTab(
      [makeNote({ id: "n5", createdAt: 50 })],
      { gapMarker: { boundaryId: "n4", targetId: "a0" } },
    );
    app.groups = [makeGroup([tab])];

    const calls: unknown[] = [];
    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        calls.push(args);
        // 2ページ目で targetId("a0") に到達させる
        return calls.length === 1
          ? [makeNote({ id: "n3", createdAt: 30 })]
          : [makeNote({ id: "a0", createdAt: 1 })];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillRemainingGap(tab.id);

    expect(calls).toHaveLength(2);
    for (const args of calls) {
      expect(args).toMatchObject({ columnId: tab.id, bypassCache: true });
    }
    expect(calls[0]).toMatchObject({ untilId: "n4" });
    expect(calls[1]).toMatchObject({ untilId: "n3" });
  });
});

describe("app.fillGapBelow (ノートメニュー「この投稿より前を取得」)", () => {
  /// invoke("fetch_backfill") を、渡された ページ列 で順に返す。呼び出し引数を calls に積む。
  function mockBackfillPages(pages: Note[][], calls: unknown[]) {
    let call = 0;
    invokeMock.mockImplementation(async (cmd: string, args: unknown) => {
      if (cmd === "fetch_backfill") {
        calls.push(args);
        return pages[call++] ?? [];
      }
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });
  }

  it("一覧に無いノートなら何もしない", async () => {
    const tab = makeNoteTab([makeNote({ id: "n9", createdAt: 90 })]);
    app.groups = [makeGroup([tab])];

    await app.fillGapBelow(tab.id, "nope");

    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("次のノートに到達するまで、キャッシュを使わずに取得して穴の位置へマージする", async () => {
    // n9 の次の表示ノートは n5。間 (n5, n9) が穴。
    const tab = makeNoteTab([
      makeNote({ id: "n9", createdAt: 90 }),
      makeNote({ id: "n5", createdAt: 50 }),
      makeNote({ id: "n1", createdAt: 10 }),
    ]);
    app.groups = [makeGroup([tab])];
    const calls: unknown[] = [];
    mockBackfillPages(
      [
        [makeNote({ id: "n8", createdAt: 80 }), makeNote({ id: "n7", createdAt: 70 })],
        [makeNote({ id: "n6", createdAt: 60 }), makeNote({ id: "n5", createdAt: 50 })],
      ],
      calls,
    );

    await app.fillGapBelow(tab.id, "n9");

    // 1ページ目は押したノートから、2ページ目は1ページ目の最古から。どちらもキャッシュバイパス。
    expect(calls).toEqual([
      { columnId: tab.id, untilId: "n9", bypassCache: true },
      { columnId: tab.id, untilId: "n7", bypassCache: true },
    ]);
    const live = app.groups[0].tabs[0];
    expect(live.notes.map((n) => n.id)).toEqual(["n9", "n8", "n7", "n6", "n5", "n1"]);
    expect(live.fillingGap).toBe(false);
  });

  it("穴が無ければ1回の取得で止まる", async () => {
    const tab = makeNoteTab([makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "n8", createdAt: 80 })]);
    app.groups = [makeGroup([tab])];
    const calls: unknown[] = [];
    mockBackfillPages([[makeNote({ id: "n8", createdAt: 80 }), makeNote({ id: "n7", createdAt: 70 })]], calls);

    await app.fillGapBelow(tab.id, "n9");

    expect(calls).toHaveLength(1);
  });

  it("一覧の最後のノートでは、到達点が無いので1ページだけ取得して続きに追加する", async () => {
    const tab = makeNoteTab([makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "n8", createdAt: 80 })]);
    app.groups = [makeGroup([tab])];
    const calls: unknown[] = [];
    mockBackfillPages(
      [[makeNote({ id: "n7", createdAt: 70 }), makeNote({ id: "n6", createdAt: 60 })], [makeNote({ id: "n5", createdAt: 50 })]],
      calls,
    );

    await app.fillGapBelow(tab.id, "n8");

    expect(calls).toEqual([{ columnId: tab.id, untilId: "n8", bypassCache: true }]);
    expect(app.groups[0].tabs[0].notes.map((n) => n.id)).toEqual(["n9", "n8", "n7", "n6"]);
  });

  it("到達できなくてもページ上限(10回)で止まる", async () => {
    const tab = makeNoteTab([makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "a0", createdAt: 1 })]);
    app.groups = [makeGroup([tab])];
    const calls: unknown[] = [];
    mockBackfillPages(
      Array.from({ length: 12 }, (_, i) => [makeNote({ id: `n${String(80 - i).padStart(2, "0")}`, createdAt: 80 - i })]),
      calls,
    );

    await app.fillGapBelow(tab.id, "n9");

    expect(calls).toHaveLength(10);
    expect(app.groups[0].tabs[0].fillingGap).toBe(false);
  });

  it("ギャップマーカーと同じ穴を埋め切ったらマーカーを消す", async () => {
    const tab = makeNoteTab(
      [makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "n5", createdAt: 50 })],
      { gapMarker: { boundaryId: "n9", targetId: "n5" } },
    );
    app.groups = [makeGroup([tab])];
    mockBackfillPages([[makeNote({ id: "n7", createdAt: 70 }), makeNote({ id: "n5", createdAt: 50 })]], []);

    await app.fillGapBelow(tab.id, "n9");

    expect(app.groups[0].tabs[0].gapMarker).toBeNull();
  });

  it("取得中の再実行は無視し、失敗時は fillingGap を戻してエラーモーダルを出す", async () => {
    const tab = makeNoteTab([makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "n5", createdAt: 50 })], {
      fillingGap: true,
    });
    app.groups = [makeGroup([tab])];
    await app.fillGapBelow(tab.id, "n9");
    expect(invokeMock).not.toHaveBeenCalled();

    app.groups = [makeGroup([makeNoteTab([makeNote({ id: "n9", createdAt: 90 }), makeNote({ id: "n5", createdAt: 50 })])])];
    app.errorModal = null;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") throw { kind: "network", message: "boom" };
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.fillGapBelow("tab1", "n9");

    expect(app.groups[0].tabs[0].fillingGap).toBe(false);
    expect(app.errorModal).not.toBeNull();
  });
});

describe("AppStore.now (共有tick)", () => {
  beforeEach(() => {
    // boot() は list_accounts の結果を this.accounts に代入し、その直後に
    // #refreshInstanceMeta() を await せず呼ぶ(fire-and-forget)。デフォルトの
    // モック({status:"ok",data:null}を返す)だと typedError の二重ラップにより
    // this.accounts が配列でなくなり、#refreshInstanceMeta 内の
    // this.accounts.map が例外を投げて未捕捉rejectionになる。
    // list_accounts だけ実配列を返すよう上書きする。
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_accounts") return [];
      return { status: "ok", data: null };
    });
  });

  afterEach(() => {
    app.teardown();
    vi.useRealTimers();
  });

  it("boot()後、5秒ごとにnowが更新される", async () => {
    vi.useFakeTimers();
    const before = app.now;
    // boot()はネットワーク呼び出しを含み失敗しうるが、失敗してもfinallyでタイマーは起動される
    const bootPromise = app.boot();
    await vi.advanceTimersByTimeAsync(0);
    await bootPromise.catch(() => {});

    vi.setSystemTime(Date.now() + 5_000);
    await vi.advanceTimersByTimeAsync(5_000);

    expect(app.now).toBeGreaterThan(before);
  });

  it("teardown()後はnowが更新されなくなる", async () => {
    vi.useFakeTimers();
    const bootPromise = app.boot();
    await vi.advanceTimersByTimeAsync(0);
    await bootPromise.catch(() => {});

    app.teardown();
    const after = app.now;
    await vi.advanceTimersByTimeAsync(5_000);

    expect(app.now).toBe(after);
  });
});

describe("#applyAvatarRadius (Issue #94: アイコンの丸みカスタマイズ)", () => {
  beforeEach(() => {
    // 直前の "AppStore.now" ブロックが boot() を list_accounts 以外 data:null で
    // 呼び出すため、this.ui.theme が undefined のまま残ることがある(#applyTheme が
    // parseThemeRef(undefined) で例外を投げるのを防ぐため、既知の値に戻しておく)。
    app.ui = { ...app.ui, theme: "auto" };
  });

  afterEach(() => {
    document.documentElement.style.removeProperty("--avatar-radius");
    vi.unstubAllGlobals();
  });

  it("updateUiPrefsでavatarRadiusを指定すると--avatar-radius CSS変数に反映される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ avatarRadius: 65 });
    expect(document.documentElement.style.getPropertyValue("--avatar-radius")).toBe("65%");
  });

  it("avatarRadiusが範囲外(100超)でも100%にクランプされる", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ avatarRadius: 150 });
    expect(document.documentElement.style.getPropertyValue("--avatar-radius")).toBe("100%");
  });

  it("avatarRadiusが範囲外(負数)でも0%にクランプされる", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ avatarRadius: -10 });
    expect(document.documentElement.style.getPropertyValue("--avatar-radius")).toBe("0%");
  });
});

describe("UIスケール(Issue #40)", () => {
  beforeEach(() => {
    applyUiScaleMock.mockReset();
    applyUiScaleMock.mockResolvedValue(undefined);
    app.ui = { ...app.ui, theme: "auto" };
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("updateUiPrefsでuiScaleを指定するとapplyUiScaleに渡される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ uiScale: 130 });
    expect(applyUiScaleMock).toHaveBeenCalledWith(130);
    expect(app.ui.uiScale).toBe(130);
  });

  it("uiScaleが未設定(旧データ)なら100で適用される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ uiScale: undefined });
    expect(applyUiScaleMock).toHaveBeenCalledWith(100);
    expect(app.ui.uiScale).toBe(100);
  });

  it("範囲外のuiScaleは正規化されてapp.uiに保持され、正規化後の値が適用される", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ uiScale: 1000 });
    expect(app.ui.uiScale).toBe(200);
    expect(applyUiScaleMock).toHaveBeenLastCalledWith(200);
  });

  it("同じ倍率の保存ではapplyUiScaleを繰り返し呼ばない", async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({ uiScale: 170 });
    await app.updateUiPrefs({ uiScale: 170 });
    expect(applyUiScaleMock.mock.calls.filter(([v]) => v === 170)).toHaveLength(1);
    await app.updateUiPrefs({ uiScale: 180 });
    expect(applyUiScaleMock).toHaveBeenLastCalledWith(180);
  });

  it("適用に失敗した後、同じ倍率の保存では再試行される", async () => {
    mockPrefersColorSchemeDark(false);
    const warnCount = () => app.logs.filter((l) => l.level === "warn" && l.text.includes("UIスケール")).length;
    const before = warnCount();
    applyUiScaleMock.mockRejectedValueOnce(new Error("unsupported"));
    await app.updateUiPrefs({ uiScale: 190 });
    await vi.waitFor(() => expect(warnCount()).toBe(before + 1));
    await app.updateUiPrefs({ uiScale: 190 });
    expect(applyUiScaleMock.mock.calls.filter(([v]) => v === 190)).toHaveLength(2);
  });

  it("applyUiScaleが失敗しても設定の保存は成功し、警告ログが残る", async () => {
    mockPrefersColorSchemeDark(false);
    applyUiScaleMock.mockRejectedValue(new Error("unsupported"));
    await expect(app.updateUiPrefs({ uiScale: 150 })).resolves.toBeUndefined();
    await vi.waitFor(() => {
      expect(app.logs.some((l) => l.level === "warn" && l.text.includes("UIスケール"))).toBe(true);
    });
  });
});

describe("矢印キー選択移動とselectionMoveSeq(Issue #363)", () => {
  beforeEach(() => {
    app.groups = [];
    app.focusedGroupId = "";
  });

  it("runKeyAction(\"note.next\")はselectedNoteIdを進め、selectionMoveSeqをインクリメントする", () => {
    const notes = [makeNote({ id: "n1" }), makeNote({ id: "n2" })];
    app.groups = [makeGroup([makeNoteTab(notes, { selectedNoteId: "n1" })])];
    app.focusedGroupId = "group1";
    const tab = app.groups[0].tabs[0];

    expect(tab.selectionMoveSeq).toBe(0);
    app.runKeyAction("note.next");

    expect(tab.selectedNoteId).toBe("n2");
    expect(tab.selectionMoveSeq).toBe(1);
  });

  it("runKeyAction(\"note.prev\")もselectionMoveSeqをインクリメントする", () => {
    const notes = [makeNote({ id: "n1" }), makeNote({ id: "n2" })];
    app.groups = [makeGroup([makeNoteTab(notes, { selectedNoteId: "n2" })])];
    app.focusedGroupId = "group1";
    const tab = app.groups[0].tabs[0];

    app.runKeyAction("note.prev");

    expect(tab.selectedNoteId).toBe("n1");
    expect(tab.selectionMoveSeq).toBe(1);
  });

  it("selectNote(クリック/タップ選択)ではselectionMoveSeqが変化しない", () => {
    const notes = [makeNote({ id: "n1" }), makeNote({ id: "n2" })];
    app.groups = [makeGroup([makeNoteTab(notes)])];
    app.focusedGroupId = "group1";
    const tab = app.groups[0].tabs[0];

    app.selectNote("tab1", "n2");

    expect(tab.selectedNoteId).toBe("n2");
    expect(tab.selectionMoveSeq).toBe(0);
  });

  it("未選択状態でキーバインド操作(暗黙選択)するとselectionMoveSeqがインクリメントされる", () => {
    const notes = [makeNote({ id: "n1" }), makeNote({ id: "n2" })];
    const tab = makeNoteTab(notes); // selectedNoteId未指定=null
    app.groups = [makeGroup([tab])];
    app.focusedGroupId = "group1";

    app.runKeyAction("note.react");

    const t = app.groups[0].tabs[0];
    expect(t.selectedNoteId).toBe("n1");
    expect(t.selectionMoveSeq).toBe(1);
  });
});

describe("自分のアカウントによるreacted/unreactedイベントの反映(Issue #28)", () => {
  it("他クライアントで付けたリアクションのreactedでmyReactionと件数が反映される", () => {
    const note = makeNote({ reactions: { "❤️": 2 }, reactionCount: 2, myReaction: null });

    applyOwnReactionEvent(note, { type: "reacted", reaction: "👍" });

    expect(note.myReaction).toBe("👍");
    expect(note.reactions).toEqual({ "❤️": 2, "👍": 1 });
    expect(note.reactionCount).toBe(3);
  });

  it("tsumugi自身の操作で反映済み(myReactionが同じ)のreactedは二重加算しない", () => {
    const note = makeNote({ reactions: { "👍": 1 }, reactionCount: 1, myReaction: "👍" });

    applyOwnReactionEvent(note, { type: "reacted", reaction: "👍" });

    expect(note.myReaction).toBe("👍");
    expect(note.reactions).toEqual({ "👍": 1 });
    expect(note.reactionCount).toBe(1);
  });

  it("他クライアントで別の絵文字へ付け替えたreactedは旧リアクションを外して付け直す", () => {
    const note = makeNote({ reactions: { "👍": 1, "❤️": 1 }, reactionCount: 2, myReaction: "👍" });

    applyOwnReactionEvent(note, { type: "reacted", reaction: "😀" });

    expect(note.myReaction).toBe("😀");
    expect(note.reactions).toEqual({ "❤️": 1, "😀": 1 });
    expect(note.reactionCount).toBe(2);
  });

  it("他クライアントで外したリアクションのunreactedでmyReactionと件数が反映される", () => {
    const note = makeNote({ reactions: { "👍": 2 }, reactionCount: 2, myReaction: "👍" });

    applyOwnReactionEvent(note, { type: "unreacted", reaction: "👍" });

    expect(note.myReaction).toBeNull();
    expect(note.reactions).toEqual({ "👍": 1 });
    expect(note.reactionCount).toBe(1);
  });

  it("tsumugi自身の取り消しで反映済み(myReactionがnull)のunreactedは二重減算しない", () => {
    const note = makeNote({ reactions: { "👍": 1 }, reactionCount: 1, myReaction: null });

    applyOwnReactionEvent(note, { type: "unreacted", reaction: "👍" });

    expect(note.myReaction).toBeNull();
    expect(note.reactions).toEqual({ "👍": 1 });
    expect(note.reactionCount).toBe(1);
  });

  it("付け替え後に遅れて届く旧リアクションのunreactedは現在のリアクションに影響しない", () => {
    const note = makeNote({ reactions: { "😀": 1 }, reactionCount: 1, myReaction: "😀" });

    applyOwnReactionEvent(note, { type: "unreacted", reaction: "👍" });

    expect(note.myReaction).toBe("😀");
    expect(note.reactions).toEqual({ "😀": 1 });
    expect(note.reactionCount).toBe(1);
  });
});

describe("タブ編集で名前だけ変えた場合はノートを保持する(Issue #59)", () => {
  it("kind/filterが同一ならrename_columnだけ呼びupdate_columnは呼ばない", async () => {
    const note = makeNote({ id: "keep-me" });
    app.groups = [makeGroup([makeNormalTab({ notes: [note], selectedNoteId: "keep-me" })])];

    await app.updateColumn("tab1", { type: "home" }, { kind: "keywords", value: [] }, "新しい名前");

    const commandsCalled = invokeMock.mock.calls.map((c) => c[0]);
    expect(commandsCalled).toEqual(["rename_column"]);
    const tab = app.groups[0].tabs[0];
    expect(tab.customTitle).toBe("新しい名前");
    expect(tab.notes.map((n) => n.id)).toEqual(["keep-me"]);
    expect(tab.selectedNoteId).toBe("keep-me");
    expect(tab.state).toBe("connected");
  });

  it("filterのキー順が違っても同一とみなす", async () => {
    app.groups = [
      makeGroup([
        makeNormalTab({
          kind: { type: "tql" },
          filter: { kind: "tql", value: "from home" },
        }),
      ]),
    ];

    await app.updateColumn(
      "tab1",
      { type: "tql" },
      { value: "from home", kind: "tql" } as never,
      "名前",
    );

    expect(invokeMock.mock.calls.map((c) => c[0])).toEqual(["rename_column"]);
  });

  it("名前を空にすると自動生成名に戻す", async () => {
    app.groups = [makeGroup([makeNormalTab({ customTitle: "旧名" })])];

    await app.updateColumn("tab1", { type: "home" }, { kind: "keywords", value: [] }, "  ");

    expect(invokeMock).toHaveBeenCalledWith("rename_column", { columnId: "tab1", title: null });
    expect(app.groups[0].tabs[0].customTitle).toBeNull();
  });

  it("kindが変わったら従来どおりupdate_columnで再取得する", async () => {
    const opened = {
      column: {
        id: "tab1",
        accountId: ACCOUNT_ID,
        kind: { type: "local" },
        filter: { kind: "keywords", value: [] },
        title: null,
      },
      group: { id: "group1" },
      notes: [],
      notifications: [],
    };
    invokeMock.mockResolvedValueOnce(opened);
    app.groups = [makeGroup([makeNormalTab({ notes: [makeNote({ id: "old" })] })])];

    await app.updateColumn("tab1", { type: "local" }, { kind: "keywords", value: [] }, undefined);

    expect(invokeMock.mock.calls[0][0]).toBe("update_column");
    expect(app.groups[0].tabs[0].notes).toEqual([]);
  });

  it("filterが変わったら従来どおりupdate_columnで再取得する", async () => {
    const opened = {
      column: {
        id: "tab1",
        accountId: ACCOUNT_ID,
        kind: { type: "home" },
        filter: { kind: "keywords", value: ["foo"] },
        title: null,
      },
      group: { id: "group1" },
      notes: [],
      notifications: [],
    };
    invokeMock.mockResolvedValueOnce(opened);
    app.groups = [makeGroup([makeNormalTab({ notes: [makeNote({ id: "old" })] })])];

    await app.updateColumn("tab1", { type: "home" }, { kind: "keywords", value: ["foo"] }, undefined);

    expect(invokeMock.mock.calls[0][0]).toBe("update_column");
  });
});

describe("updateColumn をまたぐ backfill の結果は捨てる(Issue #446)", () => {
  const opened = (tabId: string) => ({
    column: {
      id: tabId,
      accountId: ACCOUNT_ID,
      kind: { type: "local" },
      order: 0,
      filter: { kind: "keywords", value: [] },
      notifyDesktop: false,
      notifySound: false,
      notifySoundChoice: "",
      speech: { enabled: false, speakAuthor: true, queueLimit: 5, voiceId: "" },
      groupId: "group1",
      title: null,
    },
    group: { id: "group1", order: 0, width: 400, auto: false },
    notes: [] as Note[],
    notifications: [],
  });

  /// 最初の fetch_backfill の応答を、テスト側が好きなタイミングで返せるようにする。
  /// 2回目以降は空で即座に返す(ループ中のページ取得がテストを止めないように)。
  function deferFirstBackfill(tabId: string) {
    let resolveFirst!: (notes: Note[]) => void;
    let calls = 0;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_backfill") {
        calls += 1;
        if (calls === 1) return new Promise<Note[]>((resolve) => (resolveFirst = resolve));
        return [];
      }
      if (cmd === "update_column") return opened(tabId);
      if (cmd === "rename_column") return null;
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });
    return { resolveFirst: (notes: Note[]) => resolveFirst(notes) };
  }

  const local: ColumnKind = { type: "local" };
  const keywords: FilterQuery = { kind: "keywords", value: [] };

  it("loadMore: updateColumn をまたいで返った結果は tab.notes に足さない", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0002", createdAt: 2 })]);
    app.groups = [makeGroup([tab])];
    const backfill = deferFirstBackfill(tab.id);

    const pending = app.loadMore(tab.id);
    await app.updateColumn(tab.id, local, keywords);
    backfill.resolveFirst([makeNote({ id: "n0001", createdAt: 1 })]);
    await pending;

    const live = app.groups[0].tabs[0];
    expect(live.epoch).toBe(1);
    expect(live.notes).toEqual([]); // updateColumn が差し替えた一覧へ、旧フィルタの結果は混ざらない
  });

  it("loadMore: updateColumn が無ければ従来どおり結果を足す", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0002", createdAt: 2 })]);
    app.groups = [makeGroup([tab])];
    const backfill = deferFirstBackfill(tab.id);

    const pending = app.loadMore(tab.id);
    backfill.resolveFirst([makeNote({ id: "n0001", createdAt: 1 })]);
    await pending;

    expect(app.groups[0].tabs[0].notes.map((n) => n.id)).toEqual(["n0002", "n0001"]);
  });

  it("loadMore: 名前だけの変更は epoch を進めず、進行中の結果を捨てない", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0002", createdAt: 2 })]);
    app.groups = [makeGroup([tab])];
    const backfill = deferFirstBackfill(tab.id);

    const pending = app.loadMore(tab.id);
    await app.updateColumn(tab.id, tab.kind, tab.filter, "新しい名前"); // ソース/フィルタは同じ
    backfill.resolveFirst([makeNote({ id: "n0001", createdAt: 1 })]);
    await pending;

    const live = app.groups[0].tabs[0];
    expect(live.epoch).toBe(0);
    expect(live.notes.map((n) => n.id)).toEqual(["n0002", "n0001"]);
  });

  it("loadMore(通知): updateColumn で通知から別種別に変わった後に返った結果は tab.notifications に足さない(Issue #456)", async () => {
    const tab: TabView = { ...makeNotificationOnlyTab(makeNote({ id: "n0001" })), id: "tab1" };
    app.groups = [makeGroup([tab])];
    let resolveNotifications!: (list: Notification[]) => void;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "fetch_notifications_backfill") {
        return new Promise<Notification[]>((resolve) => (resolveNotifications = resolve));
      }
      if (cmd === "update_column") return opened(tab.id);
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    const pending = app.loadMore(tab.id);
    await app.updateColumn(tab.id, local, keywords); // 通知 → ローカル(notifications は [] に差し替わる)
    resolveNotifications([makeNotification({ id: "notif0" })]);
    await pending;

    const live = app.groups[0].tabs[0];
    expect(live.epoch).toBe(1);
    expect(live.notifications).toEqual([]); // 旧通知カラムの結果が、差し替え後のタブへ混ざらない
  });

  it("updateColumn: 内容が変わると旧定義の gapMarker を消す(Issue #456)", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0005", createdAt: 5 })], { gapMarker: { boundaryId: "n0005", targetId: "n0001" } });
    app.groups = [makeGroup([tab])];
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "update_column") return opened(tab.id);
      if (cmd === "capture_notes") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.updateColumn(tab.id, local, keywords);

    expect(app.groups[0].tabs[0].gapMarker).toBeNull();
  });

  it("updateColumn: 名前だけの変更は gapMarker を消さない(Issue #456)", async () => {
    const marker = { boundaryId: "n0005", targetId: "n0001" };
    const tab = makeNoteTab([makeNote({ id: "n0005", createdAt: 5 })], { gapMarker: marker });
    app.groups = [makeGroup([tab])];
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "rename_column") return null;
      throw new Error(`unexpected command: ${cmd}`);
    });

    await app.updateColumn(tab.id, tab.kind, tab.filter, "新しい名前"); // ソース/フィルタは同じ

    expect(app.groups[0].tabs[0].gapMarker).toEqual(marker);
  });

  it("fillRemainingGap: updateColumn をまたいだ結果は混ぜず、取得中に消えたギャップマーカーを復活させない", async () => {
    const marker = { boundaryId: "n0005", targetId: "n0001" };
    const tab = makeNoteTab([makeNote({ id: "n0005", createdAt: 5 })], { gapMarker: marker });
    app.groups = [makeGroup([tab])];
    const backfill = deferFirstBackfill(tab.id);

    const pending = app.fillRemainingGap(tab.id);
    await app.updateColumn(tab.id, local, keywords); // 旧定義の marker はここで消える(Issue #456)
    // targetId(n0001)に到達する結果。ガードが無いと旧 marker を基にした更新が走る
    backfill.resolveFirst([makeNote({ id: "n0001", createdAt: 1 })]);
    await pending;

    const live = app.groups[0].tabs[0];
    expect(live.notes).toEqual([]);
    expect(live.gapMarker).toBeNull();
  });

  it("fillGapBelow: updateColumn をまたいだ結果は一覧に混ぜない", async () => {
    const tab = makeNoteTab([makeNote({ id: "n0005", createdAt: 5 }), makeNote({ id: "n0003", createdAt: 3 })]);
    app.groups = [makeGroup([tab])];
    const backfill = deferFirstBackfill(tab.id);

    const pending = app.fillGapBelow(tab.id, "n0005");
    await app.updateColumn(tab.id, local, keywords);
    backfill.resolveFirst([makeNote({ id: "n0004", createdAt: 4 })]);
    await pending;

    expect(app.groups[0].tabs[0].notes).toEqual([]);
  });
});

describe("定期的なサーバー側ミュート同期(Issue #456)", () => {
  const SIX_HOURS = 6 * 60 * 60 * 1000;
  const account = (id: string): Account => ({
    id,
    host: "misskey.test",
    username: `user_${id}`,
    userId: `uid_${id}`,
    displayName: id,
    avatarUrl: null,
  });
  /// 呼ばれた `sync_server_mutes` の accountId(呼ばれた順)。
  const syncedAccounts = () =>
    invokeMock.mock.calls.filter(([cmd]) => cmd === "sync_server_mutes").map(([, args]) => (args as { accountId: string }).accountId);
  const syncLogs = () => app.logs.filter((l) => l.text.includes("サーバのミュート/ブロックを同期"));
  type SyncResultShape = { blockedUsers: number; wordRules: number; nextExpiryAt: number | null };
  /// kind を持つ値は、Rust 側のエラー(`{ kind, message }`)。非 Error を throw すると、生成コードの
  /// typedError がエラー結果に変換する(unwrapAcc が kind: "forbidden" を ForbiddenError にする)。
  type SyncErrorShape = { kind: "forbidden"; message: string };
  let syncResult: SyncResultShape | SyncErrorShape | Error;
  /// mute_user / unmute_user の戻り値(再同期の結果。同期に失敗したときは null)。
  let muteCommandResult: SyncResultShape | null;

  beforeEach(() => {
    syncResult = { blockedUsers: 3, wordRules: 1, nextExpiryAt: null };
    muteCommandResult = null;
    invokeMock.mockClear();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_accounts") return [];
      if (cmd === "sync_server_mutes") {
        if (syncResult instanceof Error || "kind" in syncResult) throw syncResult;
        return syncResult;
      }
      if (cmd === "mute_user" || cmd === "unmute_user") return muteCommandResult;
      return { status: "ok", data: null };
    });
    app.logs = [];
    // 直前のテストの boot() が、this.ui.theme を undefined のまま残すことがある(#applyTheme が
    // 例外を投げて、boot() が起動時の同期まで進まなくなる)。既知の値に戻しておく。
    app.ui = { ...app.ui, theme: "auto" };
  });

  afterEach(() => {
    app.teardown();
    vi.useRealTimers();
    // boot() が書き換えるので、後ろに足されるテストへ漏らさない
    app.accounts = [];
    app.groups = [];
  });

  /// フェイクタイマーで boot() し、その間の呼び出しを数えないよう、記録を空にする。
  async function bootAndForgetCalls() {
    vi.useFakeTimers();
    const bootPromise = app.boot();
    await vi.advanceTimersByTimeAsync(0);
    await bootPromise.catch(() => {});
    invokeMock.mockClear();
    app.logs = [];
  }

  it("boot()の6時間後に、その時点の全アカウントで同期を呼ぶ(後から追加したアカウントも含む)", async () => {
    await bootAndForgetCalls();
    app.accounts = [account("acc1"), account("acc2")]; // boot() の後に増えた

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts().sort()).toEqual(["acc1", "acc2"]);
  });

  it("発火時のアカウント一覧を使う(boot()の後に削除したアカウントは対象外)", async () => {
    await bootAndForgetCalls();
    app.accounts = [account("acc2")]; // boot() の時点で acc1 が居ても、発火時に居なければ対象外

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts()).toEqual(["acc2"]);
  });

  it("アカウントが0件でも、何も呼ばず、例外も出ない", async () => {
    await bootAndForgetCalls();
    app.accounts = [];

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts()).toEqual([]);
  });

  it("boot()を2回呼んでも、定期同期は多重にならない(1周期に、1アカウントあたり1回)", async () => {
    vi.useFakeTimers();
    for (let i = 0; i < 2; i++) {
      const bootPromise = app.boot();
      await vi.advanceTimersByTimeAsync(0);
      await bootPromise.catch(() => {});
    }
    invokeMock.mockClear();
    app.accounts = [account("acc1")];

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts()).toEqual(["acc1"]);
  });

  it("定期実行は、成功しても、同期のログを出さない", async () => {
    await bootAndForgetCalls();
    app.accounts = [account("acc1")];

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts()).toEqual(["acc1"]); // 同期は実際に走っている
    expect(syncLogs()).toEqual([]);
  });

  it("定期実行の失敗は、警告ログを出す", async () => {
    await bootAndForgetCalls();
    app.accounts = [account("acc1")];
    syncResult = new Error("boom");

    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    const warns = app.logs.filter((l) => l.level === "warn" && l.text.includes("サーバミュート同期に失敗"));
    expect(warns).toHaveLength(1);
  });

  // このテストが見るのは、boot() が起動時の同期を呼んで、成功のログを出すところまで。同期の後の boot() は、
  // モックの形が足りず(list_groups が配列でない)途中で失敗するが、このテストの関心の外(失敗は握りつぶす)。
  it("起動時の同期は、これまでどおり、成功のログを出す(quiet は定期実行だけ)", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_accounts") return [account("acc1")];
      if (cmd === "get_ui_prefs") return { ...app.ui }; // boot() が、同期まで進めるように、妥当な設定を返す
      if (cmd === "sync_server_mutes") return syncResult;
      return { status: "ok", data: null };
    });
    vi.useFakeTimers();

    const bootPromise = app.boot();
    await vi.advanceTimersByTimeAsync(0);
    await bootPromise.catch(() => {});

    expect(syncedAccounts()).toEqual(["acc1"]); // boot() が、起動時の同期まで進んだ
    expect(syncLogs().map((l) => l.text)).toEqual(["サーバのミュート/ブロックを同期: ユーザ3件・ワード1件"]);
  });

  it("teardown()の後は、同期が呼ばれない", async () => {
    await bootAndForgetCalls();
    app.accounts = [account("acc1")];

    app.teardown();
    await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000);

    expect(syncedAccounts()).toEqual([]);
  });

  describe("時限ミュートの期限切れ再同期(Issue #545)", () => {
    const callsOf = (cmd: string) => invokeMock.mock.calls.filter(([c]) => c === cmd);

    it("muteUserは、mute_userを呼ぶ", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];

      await app.muteUser("acc1", "u1", "oneHour");

      expect(callsOf("mute_user")).toHaveLength(1);
      expect(callsOf("mute_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1", period: "oneHour" });
    });

    it("unmuteUserは、unmute_userを呼ぶ", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];

      await app.unmuteUser("acc1", "u1");

      expect(callsOf("unmute_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
    });

    it("次の期限が近ければ、その少し後に1回だけ再同期する", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 60_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(59_000);
      expect(syncedAccounts()).toEqual([]); // まだ

      await vi.advanceTimersByTimeAsync(3_000);
      expect(syncedAccounts()).toEqual(["acc1"]); // 期限の後に1回
    });

    it("次の期限が6時間より先なら、タイマーは張らない(定期同期に任せる)", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + SIX_HOURS + 60_000 };
      await app.muteUser("acc1", "u1", "oneWeek");
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(SIX_HOURS - 1_000);

      expect(syncedAccounts()).toEqual([]);
    });

    it("期限がなければ(null)、前に張ったタイマーも消す", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 60_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      muteCommandResult = { blockedUsers: 0, wordRules: 0, nextExpiryAt: null }; // 解除した
      await app.unmuteUser("acc1", "u1");
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(120_000);

      expect(syncedAccounts()).toEqual([]);
    });

    it("同期に失敗した(null)ときは、タイマーを張らず、操作は成功として返す", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = null;

      await expect(app.muteUser("acc1", "u1", "oneDay")).resolves.toBeUndefined();
      invokeMock.mockClear();
      await vi.advanceTimersByTimeAsync(120_000);

      expect(syncedAccounts()).toEqual([]);
    });

    it("同じアカウントで続けて期限を更新しても、タイマーは1本(再同期は1回)", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      muteCommandResult = { blockedUsers: 2, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u2", "tenMinutes");
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(40_000);

      expect(syncedAccounts()).toEqual(["acc1"]);
    });

    it("発火時にそのアカウントが削除されていたら、同期を呼ばない(警告も出さない)", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      app.accounts = []; // 期限の前に削除された
      invokeMock.mockClear();
      app.logs = [];

      await vi.advanceTimersByTimeAsync(40_000);

      expect(syncedAccounts()).toEqual([]);
      expect(app.logs.filter((l) => l.level === "warn")).toEqual([]);
    });

    it("teardownでタイマーを消す", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      app.teardown();
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(40_000);

      expect(syncedAccounts()).toEqual([]);
    });

    it("期限後の再同期が失敗したら、間隔を空けて再試行し、成功したら止める", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      invokeMock.mockClear();
      syncResult = new Error("offline"); // 復帰直後でネットワークがまだ戻っていない

      await vi.advanceTimersByTimeAsync(32_000);
      expect(syncedAccounts()).toEqual(["acc1"]); // 期限後の1回目は失敗

      syncResult = { blockedUsers: 0, wordRules: 0, nextExpiryAt: null }; // 回復
      await vi.advanceTimersByTimeAsync(61_000);
      expect(syncedAccounts()).toEqual(["acc1", "acc1"]); // 1分後の再試行で成功

      await vi.advanceTimersByTimeAsync(30 * 60_000);
      expect(syncedAccounts()).toEqual(["acc1", "acc1"]); // 成功したので、もう呼ばない
    });

    it("失敗が続いても、再試行は回数に上限がある(その後は定期同期に任せる)", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      invokeMock.mockClear();
      syncResult = new Error("offline");

      await vi.advanceTimersByTimeAsync(2 * 60 * 60_000);

      expect(syncedAccounts()).toHaveLength(6); // 期限後の1回 + 再試行5回
    });

    it("権限不足(403)の失敗では、再試行しない(再認証が必要なため)", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 30_000 };
      await app.muteUser("acc1", "u1", "tenMinutes");
      invokeMock.mockClear();
      syncResult = { kind: "forbidden", message: "no permission" };

      await vi.advanceTimersByTimeAsync(60 * 60_000);

      expect(syncedAccounts()).toEqual(["acc1"]);
    });

    it("次の期限が欠けていても(undefined)、再同期のタイマーを張らず、同期を連打しない", async () => {
      await bootAndForgetCalls();
      app.accounts = [account("acc1")];
      // 古いバックエンド/モックのように、nextExpiryAt を返さない結果
      syncResult = { blockedUsers: 1, wordRules: 0 } as unknown as SyncResultShape;

      await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000); // 定期同期が1回走る
      await vi.advanceTimersByTimeAsync(120_000);

      expect(syncedAccounts()).toEqual(["acc1"]);
    });

    it("結果が前後して届いても、後から始めた操作のタイマーを、先に始めた古い結果で消さない", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      const base = invokeMock.getMockImplementation()!;
      const pending: Array<(v: SyncResultShape | null) => void> = [];
      invokeMock.mockImplementation((cmd: string, args?: unknown) =>
        cmd === "mute_user" ? new Promise((resolve) => pending.push(resolve)) : base(cmd, args),
      );
      const first = app.muteUser("acc1", "u1", "tenMinutes");
      const second = app.muteUser("acc1", "u2", "tenMinutes");
      await vi.advanceTimersByTimeAsync(0);

      // 後から始めた方が先に返り(期限あり)、先に始めた方が古い状態(期限なし)で後から返る
      pending[1]({ blockedUsers: 2, wordRules: 0, nextExpiryAt: Date.now() + 30_000 });
      await second;
      pending[0]({ blockedUsers: 1, wordRules: 0, nextExpiryAt: null });
      await first;
      invokeMock.mockClear();
      invokeMock.mockImplementation(base);

      await vi.advanceTimersByTimeAsync(40_000);

      expect(syncedAccounts()).toEqual(["acc1"]); // 新しい方のタイマーが残っている
    });

    it("定期同期の結果の次の期限でも、再同期のタイマーを張る(他クライアントで作った時限ミュート)", async () => {
      await bootAndForgetCalls();
      app.accounts = [account("acc1")];
      syncResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + SIX_HOURS + 30_000 };

      await vi.advanceTimersByTimeAsync(SIX_HOURS + 1_000); // 定期同期が1回走る
      expect(syncedAccounts()).toEqual(["acc1"]);

      // 期限が過ぎれば、サーバーはそのミュートを返さなくなる(次の期限は無い)
      syncResult = { blockedUsers: 0, wordRules: 0, nextExpiryAt: null };
      await vi.advanceTimersByTimeAsync(40_000); // 期限(定期同期の30秒後)の後の再同期が1回だけ走る
      expect(syncedAccounts()).toEqual(["acc1", "acc1"]);
    });
  });

  describe("ブロック・リノートミュート・通報・リスト(Issue #546)", () => {
    const callsOf = (cmd: string) => invokeMock.mock.calls.filter(([c]) => c === cmd);

    it("blockUserはblock_userを呼び、再同期の結果の期限でタイマーを張る", async () => {
      vi.useFakeTimers();
      app.accounts = [account("acc1")];
      muteCommandResult = { blockedUsers: 1, wordRules: 0, nextExpiryAt: Date.now() + 60_000 };
      invokeMock.mockImplementation(async (cmd: string) => {
        if (cmd === "list_accounts") return [];
        if (cmd === "block_user") return muteCommandResult;
        if (cmd === "sync_server_mutes") return syncResult;
        return null;
      });

      await app.blockUser("acc1", "u1");
      expect(callsOf("block_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
      invokeMock.mockClear();

      await vi.advanceTimersByTimeAsync(63_000);
      expect(syncedAccounts()).toEqual(["acc1"]);
    });

    it("unblockUserはunblock_userを呼ぶ", async () => {
      app.accounts = [account("acc1")];
      await app.unblockUser("acc1", "u1");
      expect(callsOf("unblock_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
    });

    it("renoteMuteUser / unrenoteMuteUserは、対応するコマンドを呼ぶ", async () => {
      app.accounts = [account("acc1")];
      await app.renoteMuteUser("acc1", "u1");
      await app.unrenoteMuteUser("acc1", "u1");
      expect(callsOf("renote_mute_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
      expect(callsOf("unrenote_mute_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
    });

    it("blockUserが失敗したら、エラーを投げ、ログに残す", async () => {
      app.accounts = [account("acc1")];
      invokeMock.mockImplementation(async (cmd: string) => {
        if (cmd === "block_user") throw new Error("blocking/create: ALREADY_BLOCKING");
        return null;
      });
      await expect(app.blockUser("acc1", "u1")).rejects.toThrow(/ALREADY_BLOCKING/);
      expect(app.logs.some((l) => l.text.includes("ALREADY_BLOCKING"))).toBe(true);
    });

    it("reportUserはreport_userにコメントを渡す", async () => {
      app.accounts = [account("acc1")];
      await app.reportUser("acc1", "u1", "スパムです");
      expect(callsOf("report_user")[0][1]).toEqual({ accountId: "acc1", userId: "u1", comment: "スパムです" });
    });

    it("listUserListsWithMembershipは、リストの一覧を返す", async () => {
      app.accounts = [account("acc1")];
      invokeMock.mockImplementation(async (cmd: string) => {
        if (cmd === "list_user_lists_with_membership") return [{ id: "L1", name: "友達", hasUser: true }];
        return null;
      });
      await expect(app.listUserListsWithMembership("acc1", "u1")).resolves.toEqual([
        { id: "L1", name: "友達", hasUser: true },
      ]);
      expect(callsOf("list_user_lists_with_membership")[0][1]).toEqual({ accountId: "acc1", userId: "u1" });
    });

    it("addUserToList / removeUserFromListは、リストIDとユーザーIDを渡す", async () => {
      app.accounts = [account("acc1")];
      await app.addUserToList("acc1", "L1", "u1");
      await app.removeUserFromList("acc1", "L1", "u1");
      expect(callsOf("add_user_to_list")[0][1]).toEqual({ accountId: "acc1", listId: "L1", userId: "u1" });
      expect(callsOf("remove_user_from_list")[0][1]).toEqual({ accountId: "acc1", listId: "L1", userId: "u1" });
    });
  });
});

// 起動時に、閉じている間に期限切れ・失敗になったローカル予約を一度だけ通知する(Issue #60 B)。
// スケジューラの最初の処理は webview ができる前に走るため、そのときのイベントは受け取れない。
describe("AppStore.boot(): ローカル予約の期限切れ・失敗の通知 (Issue #60 B)", () => {
  const acc = (id: string) => ({ id });
  type Local = { note: { id: string }; status: string; error: string | null };
  const local = (id: string, status: string): Local => ({ note: { id }, status, error: null });
  let byAccount: Record<string, Local[] | Error>;
  const scheduleLogs = () => app.logs.filter((l) => l.text.includes("予約投稿"));
  const listCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "list_local_scheduled_notes");

  async function boot() {
    vi.useFakeTimers();
    const bootPromise = app.boot();
    await vi.advanceTimersByTimeAsync(0);
    await bootPromise.catch(() => {});
  }

  beforeEach(() => {
    byAccount = {};
    invokeMock.mockClear();
    invokeMock.mockImplementation(async (cmd: string, args?: { accountId?: string }) => {
      if (cmd === "list_accounts") return [acc("acc1"), acc("acc2")];
      if (cmd === "list_local_scheduled_notes") {
        const r = byAccount[args?.accountId ?? ""] ?? [];
        if (r instanceof Error) throw r;
        return r;
      }
      return { status: "ok", data: null };
    });
    app.logs = [];
    app.ui = { ...app.ui, theme: "auto" };
  });

  afterEach(() => {
    app.teardown();
    vi.useRealTimers();
    app.accounts = [];
    app.groups = [];
  });

  it("expired / failed があれば、全アカウント分をまとめて1回だけ通知する", async () => {
    byAccount = {
      acc1: [local("a", "expired"), local("b", "pending"), local("c", "failed")],
      acc2: [local("d", "expired"), local("e", "posting")],
    };
    await boot();

    expect(listCalls().map(([, a]) => (a as { accountId: string }).accountId).sort()).toEqual(["acc1", "acc2"]);
    const logs = scheduleLogs();
    expect(logs).toHaveLength(1);
    expect(logs[0].level).toBe("error");
    expect(logs[0].text).toContain("期限切れ 2 件");
    expect(logs[0].text).toContain("失敗 1 件");
  });

  it("pending / posting だけなら通知しない", async () => {
    byAccount = { acc1: [local("a", "pending"), local("b", "posting")], acc2: [] };
    await boot();

    expect(scheduleLogs()).toHaveLength(0);
  });

  it("一部のアカウントの取得に失敗しても、他のアカウント分は通知する", async () => {
    byAccount = { acc1: new Error("boom"), acc2: [local("d", "failed")] };
    await boot();

    const logs = scheduleLogs();
    expect(logs).toHaveLength(1);
    expect(logs[0].text).toContain("失敗 1 件");
    expect(logs[0].text).not.toContain("期限切れ");
  });
});

describe("stripMutedReply (Issue #486)", () => {
  const cfg = (over: Partial<{ ngWords: string[]; ngUsers: string[]; ngInstances: string[] }> = {}) => ({
    ngWords: [],
    ngUsers: [],
    ngInstances: [],
    ...over,
  });
  const bob = () => makeUser({ id: "u2", username: "bob", name: "Bob" });
  const replyNote = (target: Note) => makeNote({ id: "n1", replyId: "r1", replyUserId: "u2", reply: target });

  it("NGユーザーの返信先は reply を null にし、replyId は残す", () => {
    const n = replyNote(makeNote({ id: "r1", user: bob() }));
    const got = stripMutedReply(n, cfg({ ngUsers: ["@bob"] }));
    expect(got.reply).toBeNull();
    expect(got.replyId).toBe("r1");
    expect(got.text).toBe("hello");
  });

  it("NGインスタンスの返信先を外す", () => {
    const n = replyNote(makeNote({ id: "r1", user: makeUser({ id: "u2", username: "bob", host: "bad.example" }) }));
    expect(stripMutedReply(n, cfg({ ngInstances: ["bad.example"] })).reply).toBeNull();
  });

  it("NGワードを含む返信先を外す(本文とCW)", () => {
    const byText = replyNote(makeNote({ id: "r1", user: bob(), text: "big SPOILER" }));
    expect(stripMutedReply(byText, cfg({ ngWords: ["spoiler"] })).reply).toBeNull();
    const byCw = replyNote(makeNote({ id: "r1", user: bob(), text: "body", cw: "spoiler" }));
    expect(stripMutedReply(byCw, cfg({ ngWords: ["spoiler"] })).reply).toBeNull();
  });

  it("Renote先の返信先も外し、Renote先は残す", () => {
    const inner = replyNote(makeNote({ id: "r1", user: bob() }));
    const wrapper = makeNote({ id: "rn", text: null, renoteId: "n1", renote: inner });
    const got = stripMutedReply(wrapper, cfg({ ngUsers: ["@bob"] }));
    expect(got.renote).not.toBeNull();
    expect(got.renote!.reply).toBeNull();
    expect(got.renote!.replyId).toBe("r1");
  });

  it("該当しなければ同じオブジェクトを返す", () => {
    const n = replyNote(makeNote({ id: "r1", user: bob() }));
    expect(stripMutedReply(n, cfg({ ngUsers: ["@someone"] }))).toBe(n);
    const plain = makeNote({ id: "p" });
    expect(stripMutedReply(plain, cfg({ ngUsers: ["@bob"] }))).toBe(plain);
  });
});

describe("app.setMute strips muted reply targets (Issue #486)", () => {
  it("表示中のノートと通知の返信先を外し、本体は残す", async () => {
    const target = () => makeNote({ id: "r1", user: makeUser({ id: "u2", username: "bob" }) });
    const inTimeline = makeNote({ id: "n1", replyId: "r1", reply: target() });
    const inNotification = makeNote({ id: "n2", replyId: "r1", reply: target() });
    const tab = makeNoteTab([inTimeline], {
      notifications: [makeNotification({ id: "x1", type: "reply", note: inNotification })],
    });
    app.groups = [makeGroup([tab])];

    await app.setMute({ ngWords: [], ngUsers: ["@bob"], ngInstances: [] });

    const live = app.groups[0].tabs[0];
    expect(live.notes).toHaveLength(1);
    expect(live.notes[0].reply).toBeNull();
    expect(live.notes[0].replyId).toBe("r1");
    expect(live.notifications).toHaveLength(1);
    expect(live.notifications[0].note?.reply).toBeNull();
  });

  it("返信先が変わらない通知はオブジェクトを再生成しない", async () => {
    const unrelated = makeNotification({
      id: "x1",
      type: "reply",
      note: makeNote({ id: "n2", replyId: "r1", reply: makeNote({ id: "r1", user: makeUser({ id: "u3", username: "carol" }) }) }),
    });
    app.groups = [makeGroup([makeNoteTab([], { notifications: [unrelated] })])];
    const before = app.groups[0].tabs[0].notifications[0];

    await app.setMute({ ngWords: [], ngUsers: ["@bob"], ngInstances: [] });

    expect(app.groups[0].tabs[0].notifications[0]).toBe(before);
  });

  it("note を持たない通知はそのまま残る", async () => {
    const tab = makeNoteTab([], { notifications: [makeNotification({ id: "x1", type: "follow", note: null })] });
    app.groups = [makeGroup([tab])];

    await app.setMute({ ngWords: [], ngUsers: ["@bob"], ngInstances: [] });

    expect(app.groups[0].tabs[0].notifications).toHaveLength(1);
    expect(app.groups[0].tabs[0].notifications[0].note).toBeNull();
  });
});

describe("updateUiPrefs: 保存の直列化(Issue #614)", () => {
  const prefsCalls = () =>
    invokeMock.mock.calls
      .filter((c) => c[0] === "set_ui_prefs")
      .map((c) => (c[1] as { prefs: UiPrefs }).prefs);

  beforeEach(async () => {
    mockPrefersColorSchemeDark(false);
    await app.updateUiPrefs({
      defaultColumnWidth: 300,
      defaultAccountId: "",
      recentEmojis: [],
      theme: "auto",
      backgroundPath: null,
    });
    invokeMock.mockClear();
    invokeMock.mockResolvedValue({ status: "ok", data: null });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("1. IPC の往復中に始めた別の保存が、先の変更を消さない", async () => {
    let release!: () => void;
    invokeMock.mockImplementationOnce(
      () => new Promise((resolve) => (release = () => resolve({ status: "ok", data: null }))),
    );
    const first = app.updateUiPrefs({ defaultColumnWidth: 311 });
    const second = app.updateUiPrefs({ defaultAccountId: "acc-x" });
    await vi.waitFor(() => expect(prefsCalls()).toHaveLength(1));
    // 先発の往復が終わるまで、後発は IPC を送らない(直列化)。
    expect(prefsCalls()).toHaveLength(1);
    release();
    await Promise.all([first, second]);
    const calls = prefsCalls();
    expect(calls).toHaveLength(2);
    expect(calls[1].defaultColumnWidth).toBe(311);
    expect(calls[1].defaultAccountId).toBe("acc-x");
    expect(app.ui.defaultColumnWidth).toBe(311);
    expect(app.ui.defaultAccountId).toBe("acc-x");
  });

  it("2. 続けて 2 回リアクションを付けても、履歴は両方残る", async () => {
    await Promise.all([app.recordEmojiUsage("🍣"), app.recordEmojiUsage("🍙")]);
    const last = prefsCalls().at(-1)!;
    expect(last.recentEmojis).toEqual(expect.arrayContaining(["🍣", "🍙"]));
    expect(app.ui.recentEmojis).toEqual(expect.arrayContaining(["🍣", "🍙"]));
  });

  it("2b. 設定の保存中にリアクションを付けても、保存した設定項目が消えない", async () => {
    let release!: () => void;
    invokeMock.mockImplementationOnce(
      () => new Promise((resolve) => (release = () => resolve({ status: "ok", data: null }))),
    );
    const settings = app.updateUiPrefs({ defaultColumnWidth: 322 });
    const reaction = app.recordEmojiUsage("🍣");
    await vi.waitFor(() => expect(prefsCalls()).toHaveLength(1));
    release();
    await Promise.all([settings, reaction]);
    const last = prefsCalls().at(-1)!;
    expect(last.defaultColumnWidth).toBe(322);
    expect(last.recentEmojis).toContain("🍣");
  });

  it("3. 1 件が失敗しても後続は実行され、失敗は呼んだ側だけに返り、this.ui は変わらない", async () => {
    invokeMock.mockRejectedValueOnce(new Error("boom"));
    const first = app.updateUiPrefs({ defaultColumnWidth: 333 });
    const second = app.updateUiPrefs({ defaultAccountId: "acc-y" });
    await expect(first).rejects.toThrow();
    await expect(second).resolves.toBeUndefined();
    expect(prefsCalls()[1].defaultColumnWidth).toBe(300);
    expect(app.ui.defaultColumnWidth).toBe(300);
    expect(app.ui.defaultAccountId).toBe("acc-y");
  });

  it("4. 関数形のパッチは、直前のタスクの結果を見る", async () => {
    const a = app.updateUiPrefs({ defaultColumnWidth: 340 });
    const b = app.updateUiPrefs((cur) => ({ defaultColumnWidth: cur.defaultColumnWidth + 1 }));
    await Promise.all([a, b]);
    expect(app.ui.defaultColumnWidth).toBe(341);
  });

  it("5. 関数形のパッチが空を返したら、IPC を送らない", async () => {
    await app.updateUiPrefs(() => ({}));
    expect(prefsCalls()).toHaveLength(0);
  });

  it("6. フォールバック待ちの間に別のテーマが選ばれたら、選ばれた方が勝つ", async () => {
    // 削除済みカスタムテーマを選ぶと、適用時に「auto へ戻す」フォールバックが積まれる。
    const gone = app.updateUiPrefs({ theme: "custom:gone" });
    const chosen = app.updateUiPrefs({ theme: "dark" });
    await Promise.all([gone, chosen]);
    // フォールバックは dark の後ろに並ぶ。まだ custom:gone のときだけ auto にするので、何もしない。
    await new Promise((r) => setTimeout(r, 0));
    expect(app.ui.theme).toBe("dark");
  });

  it("6b. 削除済みカスタムテーマを選んだだけなら、auto へ戻る", async () => {
    await app.updateUiPrefs({ theme: "custom:gone" });
    await vi.waitFor(() => expect(app.ui.theme).toBe("auto"));
  });

  it("7. null / undefined への更新は、マージで落ちずにそのまま送られる", async () => {
    await app.updateUiPrefs({ backgroundPath: "/tmp/a.png" });
    invokeMock.mockClear();
    invokeMock.mockResolvedValue({ status: "ok", data: null });
    await app.updateUiPrefs({ backgroundPath: null, uiScale: undefined });
    const sent = prefsCalls()[0];
    expect(sent.backgroundPath).toBeNull();
    expect(app.ui.backgroundPath).toBeNull();
  });
});

const { plugins } = await import("./plugins.svelte");

describe("プラグインの操作のキー(Issue #559)", () => {
  beforeEach(() => {
    plugins.enabled = true;
    plugins.running = [];
    plugins.notice = null;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [
          { id: "n", on: "note", label: "N" },
          { id: "u", on: "user", label: "U" },
          { id: "c", on: "compose", label: "C" },
        ],
      },
    ];
    app.focusedGroupId = "";
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "run_plugin_action" ? Promise.resolve({ message: null, compose: null }) : Promise.resolve(null),
    );
  });

  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
    plugins.notice = null;
  });

  function focus(notes: Note[], selectedNoteId: string | null) {
    app.groups = [makeGroup([makeNoteTab(notes, { selectedNoteId })])];
    app.focusedGroupId = "group1";
  }

  it("ノートの操作は、選択中のノートの ID で実行される", async () => {
    focus([makeNote({ id: "n1" }), makeNote({ id: "n2" })], "n2");
    app.runKeyAction("plugin:p/n");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("run_plugin_action", {
        accountId: ACCOUNT_ID,
        pluginId: "p",
        actionId: "n",
        target: { type: "note", noteId: "n2" },
      }),
    );
  });

  it("純粋なリノートでは、中身のノートの ID で実行される", async () => {
    const inner = makeNote({ id: "inner", user: makeUser({ id: "orig" }) });
    focus([makeNote({ id: "wrap", text: null, renote: inner })], "wrap");
    app.runKeyAction("plugin:p/n");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ target: { type: "note", noteId: "inner" } }),
      ),
    );
  });

  it("ユーザーの操作は、選択中のノートの投稿者の ID で実行される", async () => {
    focus([makeNote({ id: "n1", user: makeUser({ id: "author" }) })], "n1");
    app.runKeyAction("plugin:p/u");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ actionId: "u", target: { type: "user", userId: "author" } }),
      ),
    );
  });

  it("純粋なリノートでは、中身のノートの投稿者の ID で実行される", async () => {
    const inner = makeNote({ id: "inner", user: makeUser({ id: "orig" }) });
    focus([makeNote({ id: "wrap", text: null, renote: inner, user: makeUser({ id: "booster" }) })], "wrap");
    app.runKeyAction("plugin:p/u");
    await vi.waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith(
        "run_plugin_action",
        expect.objectContaining({ target: { type: "user", userId: "orig" } }),
      ),
    );
  });

  it("選択できるノートが無ければ、実行せずに通知する", () => {
    focus([], null);
    app.runKeyAction("plugin:p/n");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice?.error).toBe(true);
    expect(plugins.notice?.text).toBe(t("plugin_key_no_note"));
  });

  it("投稿欄の操作は、ここでは実行せず、フォーカスが投稿欄の外だと通知する", () => {
    focus([makeNote({ id: "n1" })], "n1");
    app.runKeyAction("plugin:p/c");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice?.text).toBe(t("plugin_key_no_compose"));
  });

  it("無効なプラグインの操作は、何もしない(通知もしない)", () => {
    plugins.list = [{ ...plugins.list[0], enabled: false }];
    focus([makeNote({ id: "n1" })], "n1");
    app.runKeyAction("plugin:p/n");
    expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    expect(plugins.notice).toBeNull();
  });
});
