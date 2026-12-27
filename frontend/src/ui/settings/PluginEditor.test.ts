import { cleanup, fireEvent, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EditorView } from "@codemirror/view";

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


const { default: PluginEditor } = await import("./PluginEditor.svelte");
const { app } = await import("../../lib/store.svelte");

const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd);

function type(text: string) {
  const view = EditorView.findFromDOM(document.querySelector<HTMLElement>(".cm-editor")!)!;
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
}

function open(onclose = vi.fn()) {
  const r = render(PluginEditor, { originalId: null, initial: "start", onclose });
  return { ...r, onclose };
}

// 波括弧が要る: `mockReset` はモック自体を返し、Vitest はそれを後片付けとして呼ぶ。
beforeEach(() => {
  invokeMock.mockReset();
});
afterEach(() => cleanup());

describe("PluginEditor", () => {
  it("行番号があり、保存すると入力したコードを送って閉じる", async () => {
    invokeMock.mockResolvedValue({ enabled: true, plugins: [] });
    const { getByTestId, onclose } = open();
    expect(document.querySelector(".cm-lineNumbers")).not.toBeNull();
    type("new code");
    await fireEvent.click(getByTestId("plugin-save"));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(calls("save_plugin")[0][1]).toEqual({ originalId: null, source: "new code" });
  });

  it("承認されなければ開いたまま、ヘッダーの誤りは下に出す", async () => {
    invokeMock.mockResolvedValueOnce(null);
    const { getByTestId, findByRole, onclose } = open();
    await fireEvent.click(getByTestId("plugin-save"));
    await waitFor(() => expect(calls("save_plugin")).toHaveLength(1));
    expect(onclose).not.toHaveBeenCalled();

    invokeMock.mockRejectedValue({
      kind: "localized",
      message: { code: "pluginHeader", problem: { code: "missing" } },
    });
    await fireEvent.click(getByTestId("plugin-save"));
    expect((await findByRole("alert")).textContent).toContain("@tsumugi");
    expect(onclose).not.toHaveBeenCalled();
  });

  it("変更が無ければすぐ閉じ、あれば破棄を確認する", async () => {
    const first = open();
    await fireEvent.click(first.getByText("キャンセル"));
    expect(first.onclose).toHaveBeenCalled();
    cleanup();

    const second = open();
    type("changed");
    await fireEvent.click(second.getByText("キャンセル"));
    expect(second.onclose).not.toHaveBeenCalled();
    await fireEvent.click(second.getByText("破棄する"));
    expect(second.onclose).toHaveBeenCalled();
  });

  /// モバイルの戻る操作は、履歴を 1 つ消費する。確認で残った後の次の戻るでも、
  /// 下の設定画面が閉じて書きかけが消えないようにする。
  it("モバイルで、戻る操作を 2 回しても確認が出る", async () => {
    const before = app.ui.uiMode;
    app.ui.uiMode = "mobile";
    try {
      const { findByText, queryByText, getAllByRole, onclose } = open();
      type("changed");
      history.back();
      await findByText("破棄する");
      const confirm = getAllByRole("dialog").at(-1)!;
      // 今の履歴は確認ダイアログが積んだもの。残ると決めると、これを戻してから次の戻る用を積む。
      const dialogEntry = history.state.tsumugiModal as number;
      await fireEvent.click(within(confirm).getByText("キャンセル"));
      await waitFor(() => expect(queryByText("破棄する")).toBeNull());
      // 時間で待つと、履歴の移動が終わる前に次の戻るを出してしまうことがある。
      await waitFor(() => expect(history.state?.tsumugiModal).toBeGreaterThan(dialogEntry));
      history.back();
      await findByText("破棄する");
      expect(onclose).not.toHaveBeenCalled();
    } finally {
      app.ui.uiMode = before;
    }
  });
});
