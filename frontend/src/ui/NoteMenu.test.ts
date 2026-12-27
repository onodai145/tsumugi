import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";
import type { Note } from "../bindings/tauri.gen";
import { settleHistory } from "../test-history";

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

const { default: NoteMenu } = await import("./NoteMenu.svelte");
const { app } = await import("../lib/store.svelte");

const note = { id: "n1", text: "hi", user: { id: "u2" } } as unknown as Note;
const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd);

beforeEach(() => {
  invokeMock.mockReset();
  app.accounts = [];
  app.errorModal = null;
});
afterEach(() => cleanup());

describe("NoteMenu のクリップ操作の途中失敗(Issue #615)", () => {
  function mockClips(failAdd: boolean) {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_clips") return Promise.resolve([{ id: "c0", name: "既存" }]);
      if (cmd === "create_clip") return Promise.resolve({ id: "c1", name: "新規" });
      if (cmd === "add_note_to_clip") return failAdd ? Promise.reject("追加に失敗") : Promise.resolve(null);
      return Promise.resolve(null);
    });
  }

  it("クリップ作成後に追加が失敗しても、メニューを閉じてエラーを出し、同名のクリップを重ねて作らない", async () => {
    mockClips(true);
    const onclose = vi.fn();
    const { getByText, findByPlaceholderText } = render(NoteMenu, { accountId: "acc1", note, onclose });

    await fireEvent.click(getByText("クリップに追加"));
    await fireEvent.click(await waitFor(() => getByText("＋ 新規クリップを作成")));
    const input = await findByPlaceholderText("クリップ名");
    await fireEvent.input(input, { target: { value: "新規" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(onclose).toHaveBeenCalled());

    expect(calls("create_clip")).toHaveLength(1);
    expect(app.errorModal).not.toBeNull();
  });

  it("既存クリップへの追加が失敗したら、利用者にエラーが見える", async () => {
    mockClips(true);
    const onclose = vi.fn();
    const { getByText, findByText } = render(NoteMenu, { accountId: "acc1", note, onclose });

    await fireEvent.click(getByText("クリップに追加"));
    await fireEvent.click(await findByText("既存"));
    await waitFor(() => expect(app.errorModal).not.toBeNull());
  });
});

const { plugins } = await import("../lib/plugins.svelte");

describe("プラグインの操作(Issue #559)", () => {
  beforeEach(() => {
    plugins.enabled = true;
    plugins.running = [];
    plugins.notice = null;
    plugins.list = [
      {
        id: "p", name: "P", version: "1", author: "", description: "", enabled: true,
        permissions: [], apiRead: [], apiWrite: [], problem: null,
        actions: [{ id: "a", on: "note", label: "Do it" }],
      },
    ];
  });
  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
  });

  it("ノートの ID を渡して実行し、メニューを閉じる", async () => {
    // マウント時の翻訳可否の問い合わせには、実行結果を返さない。
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(cmd === "run_plugin_action" ? { message: null, compose: null } : null),
    );
    const onclose = vi.fn();
    const { getByText } = render(NoteMenu, { accountId: "acc1", note, onclose });
    await fireEvent.click(getByText("Do it"));
    expect(onclose).toHaveBeenCalled();
    expect(calls("run_plugin_action")[0][1]).toEqual({
      accountId: "acc1",
      pluginId: "p",
      actionId: "a",
      target: { type: "note", noteId: "n1" },
    });
  });

  it("操作が無ければ出さない", () => {
    plugins.list = [];
    const { queryByText } = render(NoteMenu, { accountId: "acc1", note, onclose: () => {} });
    expect(queryByText("Do it")).toBeNull();
  });
});

describe("NoteMenu のモバイル履歴(Issue #823)", () => {
  const settle = settleHistory;
  const mobile = () => {
    app.ui = { ...app.ui, uiMode: "mobile" };
  };

  afterEach(async () => {
    cleanup();
    app.ui = { ...app.ui, uiMode: "auto" };
    // 履歴を戻すhistory.go()によるpopstateを次のテストに持ち越さない
    await settle();
    vi.restoreAllMocks();
  });

  it("モバイルでは開くと履歴を1つ積み、戻るでメニューを閉じる", async () => {
    mobile();
    const push = vi.spyOn(history, "pushState");
    const onclose = vi.fn();
    render(NoteMenu, { accountId: "acc1", note, onclose });
    await tick();
    expect(push).toHaveBeenCalledTimes(1);

    history.back();
    await settle();
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("項目を選ぶなどで閉じると、積んだ履歴を戻す", async () => {
    mobile();
    const go = vi.spyOn(history, "go");
    const { unmount } = render(NoteMenu, { accountId: "acc1", note, onclose: vi.fn() });
    await tick();
    unmount();
    await Promise.resolve();
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith(-1);
  });

  it("削除の確認を出しているときの戻るは、確認、メニューの順に閉じる", async () => {
    mobile();
    app.accounts = [{ id: "acc1", userId: "u2" }] as unknown as typeof app.accounts;
    const onclose = vi.fn();
    const { getByText, queryByText } = render(NoteMenu, { accountId: "acc1", note, onclose });
    await tick();
    await fireEvent.click(getByText("削除"));
    await tick();

    history.back();
    await settle();
    expect(queryByText("投稿の削除")).toBeNull();
    expect(onclose).not.toHaveBeenCalled();

    history.back();
    await settle();
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["削除", "削除する", "n1"],
    ["Renote取り消し", "取り消す", "renote1"],
  ])("%s を実行すると、積んだ 2 つの履歴がどちらも戻る", async (item, confirm, deletedId) => {
    mobile();
    app.accounts = [{ id: "acc1", userId: "u2" }] as unknown as typeof app.accounts;
    invokeMock.mockResolvedValue(null);
    const pureRenoteOf = item === "削除" ? undefined : ({ ...note, id: "renote1" } as Note);
    // 前のテストが残した履歴を基準にしないよう、現在の状態を空にする。
    history.replaceState(null, "");
    const onclose = vi.fn();
    const { getByText, unmount } = render(NoteMenu, { accountId: "acc1", note, pureRenoteOf, onclose });
    // NoteCard と同じく、閉じる指示を受けたらメニューを外す。
    onclose.mockImplementation(() => unmount());
    await tick();
    await fireEvent.click(getByText(item));
    await tick();
    await fireEvent.click(getByText(confirm));
    await settle();

    expect(calls("delete_note_cmd")).toEqual([["delete_note_cmd", { accountId: "acc1", noteId: deletedId }]]);
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(history.state).toBeNull();
  });

  it("PC の画面では履歴を積まない", async () => {
    app.ui = { ...app.ui, uiMode: "desktop" };
    const push = vi.spyOn(history, "pushState");
    render(NoteMenu, { accountId: "acc1", note, onclose: vi.fn() });
    await tick();
    expect(push).not.toHaveBeenCalled();
  });
});
