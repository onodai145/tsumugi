import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, Column, Note, OpenedColumn } from "../bindings/tauri.gen";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
const handlers = vi.hoisted(() => new Map<string, (e: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: unknown }) => void) => {
    handlers.set(name, cb);
    return () => {};
  }),
}));
vi.mock("./uiScale", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./uiScale")>()),
  applyUiScale: vi.fn().mockResolvedValue(undefined),
}));

const { app } = await import("./store.svelte");

const fire = (name: string, payload: unknown) => handlers.get(name)!({ payload });

const account: Account = {
  id: "acc1",
  host: "misskey.test",
  username: "me",
  userId: "u1",
  displayName: "Me",
  avatarUrl: null,
  instance: null,
  isCat: false,
  avatarBlurhash: null,
};

const column: Column = {
  id: "c1",
  accountId: "acc1",
  kind: { type: "home" },
  order: 0,
  filter: { kind: "keywords", value: [] },
  notifySound: true,
  notifyDesktop: true,
  notifySoundChoice: "",
  groupId: "g1",
  title: null,
};

const note = (id: string) =>
  ({ id, createdAt: 0, text: "x", user: { id: "u2", username: "alice", host: null, name: null } }) as unknown as Note;

const opened = (notes: Note[] = []): OpenedColumn => ({
  column,
  group: { id: "g1", order: 0, width: 300, auto: false },
  notes,
  notifications: [],
});

const tab = () => app.groups.flatMap((g) => g.tabs).find((t) => t.id === "c1")!;
const called = (cmd: string) => invokeMock.mock.calls.some(([c]) => c === cmd);

/// `resume_column` の挙動。テストごとに差し替える。
let onResume: () => OpenedColumn;
let onUpdate: () => OpenedColumn;

beforeEach(() => {
  onResume = () => opened();
  onUpdate = () => opened();
  handlers.clear();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (cmd: string) => {
    switch (cmd) {
      case "list_accounts":
        return [account];
      case "accounts_without_token":
      case "list_local_scheduled_notes":
        return [];
      case "get_ui_prefs":
        return { ...app.ui };
      case "get_notify":
        return { desktop: true, sound: true };
      case "sync_server_mutes":
        return { blockedUsers: 0, wordRules: 0 };
      case "refresh_instance_meta":
      case "complete_miauth":
        return account;
      case "list_groups":
        return [{ id: "g1", order: 0, width: 300, auto: false }];
      case "load_pane_layout":
        return null;
      case "list_columns":
        return [column];
      case "resume_column":
        return onResume();
      case "update_column":
        return onUpdate();
      default:
        return null;
    }
  });
  app.logs = [];
  app.ui = { ...app.ui, theme: "auto" };
  app.needsLogin = new Set();
});

afterEach(() => {
  app.teardown();
  vi.useRealTimers();
  app.accounts = [];
  app.groups = [];
});

async function boot() {
  vi.useFakeTimers();
  const p = app.boot();
  await vi.advanceTimersByTimeAsync(0);
  await p.catch(() => {});
}

describe("タブが追加される前に届いたイベント(Issue #648)", () => {
  it("ノートとギャップ埋めを、通知せずに反映し、キャプチャする", async () => {
    onResume = () => {
      fire("column-note", { columnId: "c1", note: note("n3") });
      fire("column-gap-fill", {
        columnId: "c1",
        notes: [note("n2")],
        truncated: true,
        boundaryId: "n2",
        targetId: "n1",
      });
      return opened([note("n1")]);
    };

    await boot();

    expect(tab().notes.map((n) => n.id)).toEqual(["n3", "n2", "n1"]);
    expect(tab().gapMarker).toEqual({ boundaryId: "n2", targetId: "n1" });
    expect(invokeMock).toHaveBeenCalledWith("capture_notes", { columnId: "c1", noteIds: ["n3", "n2"] });
    expect(called("play_notify_sound")).toBe(false);
    expect(called("speak_note")).toBe(false);
  });

  it("通知と通知のギャップ埋めも反映する", async () => {
    onResume = () => {
      fire("column-notification", { columnId: "c1", notification: { id: "x2", type: "follow" } });
      fire("column-notification-gap-fill", { columnId: "c1", notifications: [{ id: "x1", type: "follow" }] });
      return opened();
    };

    await boot();

    expect(tab().notifications.map((n) => n.id)).toEqual(["x2", "x1"]);
    expect(called("play_notify_sound")).toBe(false);
  });

  it("resumeColumn が失敗したカラムの保管は、後で開き直しても混ざらない", async () => {
    let calls = 0;
    onResume = () => {
      calls += 1;
      if (calls === 1) {
        fire("column-note", { columnId: "c1", note: note("n9") });
        throw { kind: "unauthorized", message: "no token" };
      }
      return opened([note("n1")]);
    };
    await boot();

    await app.completeAccount("session1");

    expect(tab().notes.map((n) => n.id)).toEqual(["n1"]);
  });
});

describe("updateColumn の実行中に届いたギャップ埋め(Issue #648)", () => {
  it("一覧を差し替えたあとに反映する", async () => {
    await boot();
    onUpdate = () => {
      fire("column-gap-fill", {
        columnId: "c1",
        notes: [note("n5")],
        truncated: false,
        boundaryId: null,
        targetId: null,
      });
      return opened([note("n4")]);
    };

    await app.updateColumn("c1", { type: "local" }, { kind: "keywords", value: [] });

    expect(tab().notes.map((n) => n.id)).toEqual(["n5", "n4"]);
  });
});

describe("閉じたカラム宛てに、後から届いたイベント(Issue #648)", () => {
  it("保管しない", async () => {
    await boot();
    await app.closeTab("c1");
    fire("column-note", { columnId: "c1", note: note("n9") });
    onResume = () => opened([note("n1")]);

    // 同じ id が開き直されることは実際には無いが、保管の有無はこれで観測できる。
    await app.completeAccount("session1");

    expect(tab().notes.map((n) => n.id)).toEqual(["n1"]);
  });
});
