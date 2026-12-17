import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, fireEvent, waitFor, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { app } from "../lib/store.svelte";
import { t } from "../lib/i18n";
import { epochSecToLocalInput, localInputToEpochSec } from "../lib/schedule";

// store.svelte.ts が起動時に @tauri-apps/plugin-os の platform() を呼ぶため、
// Tauri ランタイム外(jsdom)で import が失敗しないようスタブする(NoteCard.test.tsと同じパターン)。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

// __TAURI_INVOKE(生成bindings内でのinvoke呼び出し)は素の値を返す(typedError()側で
// { status: "ok", data } に包まれる)。ここで { status, data } を返してしまうと二重に
// 包まれてしまい unwrapAcc() 側の判定が壊れるため、コマンドごとの「生の戻り値」を返す。
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const { default: ComposeBar } = await import("./ComposeBar.svelte");

function setupAccount() {
  app.accounts = [
    {
      id: "acc1",
      host: "misskey.io",
      username: "me",
      userId: "u1",
      displayName: "Me",
      avatarUrl: null,
      instance: null,
    },
  ];
}

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === "list_drafts") return Promise.resolve([]);
    if (cmd === "get_auto_draft") return Promise.resolve(null);
    return Promise.resolve(null);
  });
  setupAccount();
  // ComposeBarの自動復元effectはapp.booting===falseになるまで待つ(App.svelteの
  // app.boot()完了を模す)。ComposeBar単体テストではboot()自体は呼ばず、フラグだけ倒す。
  app.booting = false;
});

afterEach(() => {
  cleanup();
  app.accounts = [];
  app.booting = true;
});

describe("ComposeBar 下書き", () => {
  it("マウント時にget_auto_draftを呼ぶ", async () => {
    render(ComposeBar);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("get_auto_draft", { accountId: "acc1" });
    });
  });

  it("入力後2秒でsave_auto_draftを呼ぶ", async () => {
    vi.useFakeTimers();
    try {
      const { getByTestId } = render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "書きかけ" } });
      // 2000msのデバウンスであること自体を検証する: 直前(1900ms)ではまだ呼ばれておらず、
      // 2000msに達した時点で初めて呼ばれることを確認する(単に「いつかは呼ばれる」だけでは
      // デバウンスの有無を区別できないため)。
      await vi.advanceTimersByTimeAsync(1900);
      expect(invokeMock).not.toHaveBeenCalledWith("save_auto_draft", expect.anything());
      await vi.advanceTimersByTimeAsync(100);
      expect(invokeMock).toHaveBeenCalledWith(
        "save_auto_draft",
        expect.objectContaining({ accountId: "acc1" }),
      );
    } finally {
      vi.useRealTimers();
    }
  });

  it("空に戻すとclear_auto_draftを呼ぶ", async () => {
    const { getByTestId } = render(ComposeBar);
    // マウント直後(自動復元完了直後)の時点では、まだ何も入力していないので
    // clear_auto_draftが呼ばれてはならない(復元しようとしている自動下書きを誤って
    // 消してしまう回帰: 自動保存effectと自動復元effectの宣言順序に依存するハザードへの
    // リグレッションガード)。
    expect(invokeMock).not.toHaveBeenCalledWith("clear_auto_draft", expect.anything());
    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "a" } });
    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "" } });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("clear_auto_draft", { accountId: "acc1" });
    });
  });

  it("デバウンスが既に発火済みの場合、アンマウント時にsave_auto_draftを再送しない", async () => {
    vi.useFakeTimers();
    try {
      const { getByTestId, unmount } = render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "デバウンス完了済み" } });
      await vi.advanceTimersByTimeAsync(2000); // デバウンスを確定させる(save_auto_draftが1回発火)
      const saveCallsBeforeUnmount = invokeMock.mock.calls.filter((c) => c[0] === "save_auto_draft").length;
      expect(saveCallsBeforeUnmount).toBe(1);
      unmount();
      const saveCallsAfterUnmount = invokeMock.mock.calls.filter((c) => c[0] === "save_auto_draft").length;
      expect(saveCallsAfterUnmount).toBe(1); // 発火済みタイマーをonDestroyが誤って再送しない
    } finally {
      vi.useRealTimers();
    }
  });

  it("投稿処理中にデバウンスが発火してもsave_auto_draftを送らない(Issue #303: 投稿完了後のclear_auto_draftより後に反映され下書きが残留するのを防ぐ)", async () => {
    vi.useFakeTimers();
    let resolvePostNote!: (value: unknown) => void;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") return Promise.resolve(null);
      if (cmd === "post_note") {
        // モバイルの低速回線などでpost_noteの往復が2秒デバウンスより長くかかる状況を模す。
        return new Promise((resolve) => {
          resolvePostNote = resolve;
        });
      }
      return Promise.resolve(null);
    });
    try {
      const { getByTestId } = render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "投稿する本文" } });
      // デバウンスが確定する(2000ms)前に投稿を開始する
      await vi.advanceTimersByTimeAsync(500);
      await fireEvent.click(getByTestId("compose-submit"));
      // post_noteがまだ解決していない間にデバウンスの残り時間が経過しても、
      // save_auto_draftが発火してはならない(発火するとclear_auto_draftより後に
      // 届いて下書きが残留しうる)。
      await vi.advanceTimersByTimeAsync(2000);
      expect(invokeMock).not.toHaveBeenCalledWith("save_auto_draft", expect.anything());
      resolvePostNote({ id: "n1" });
      await vi.advanceTimersByTimeAsync(0);
      expect(invokeMock).toHaveBeenCalledWith("clear_auto_draft", { accountId: "acc1" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("添付アップロード完了で自動保存effectが再武装しても投稿処理中はsave_auto_draftを送らない(Issue #303)", async () => {
    vi.useFakeTimers();
    let resolvePostNote!: (value: unknown) => void;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") return Promise.resolve(null);
      if (cmd === "upload_file") {
        return Promise.resolve({
          id: "f1",
          name: "doc.txt",
          mimeType: "text/plain",
          size: 1,
          url: "https://misskey.io/files/f1",
          thumbnailUrl: null,
          isSensitive: false,
          comment: null,
        });
      }
      if (cmd === "post_note") {
        // 添付アップロード完了(=attachments更新)で自動保存effectが再武装した後、
        // post_note自体の往復がデバウンスより長くかかる状況を模す。
        return new Promise((resolve) => {
          resolvePostNote = resolve;
        });
      }
      return Promise.resolve(null);
    });
    try {
      render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      app.openCompose("acc1", { text: "写真の説明", files: [{ id: "g-doc", name: "doc.txt" }] });
      await vi.advanceTimersByTimeAsync(0); // addLocalAttachmentの非同期処理を消化する
      await waitFor(() => {
        expect(screen.getByDisplayValue("写真の説明")).toBeTruthy();
      });
      await fireEvent.click(screen.getByTestId("compose-submit"));
      await vi.advanceTimersByTimeAsync(0); // アップロード(upload_file)の解決とattachments更新を消化する
      // post_noteがまだ解決していない間に、再武装されたデバウンスの2000msが経過しても
      // save_auto_draftが発火してはならない(発火するとclear_auto_draftより後に届いて
      // 下書きが残留しうる)。
      await vi.advanceTimersByTimeAsync(2000);
      expect(invokeMock).not.toHaveBeenCalledWith("save_auto_draft", expect.anything());
      resolvePostNote({ id: "n1" });
      await vi.advanceTimersByTimeAsync(0);
      expect(invokeMock).toHaveBeenCalledWith("clear_auto_draft", { accountId: "acc1" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("投稿失敗後は自動保存が再武装され下書きが保持される(Issue #303のbusyガードが失敗時の復帰を妨げないことの確認)", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") return Promise.resolve(null);
      if (cmd === "post_note") return Promise.reject(new Error("network error"));
      return Promise.resolve(null);
    });
    try {
      const { getByTestId } = render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "失敗する投稿" } });
      await vi.advanceTimersByTimeAsync(500);
      await fireEvent.click(getByTestId("compose-submit"));
      await vi.advanceTimersByTimeAsync(0); // post_noteの拒否とcatch節を消化する
      await vi.advanceTimersByTimeAsync(2000);
      expect(invokeMock).toHaveBeenCalledWith(
        "save_auto_draft",
        expect.objectContaining({ accountId: "acc1" }),
      );
    } finally {
      vi.useRealTimers();
    }
  });

  it("デバウンス確定前にアンマウントされてもsave_auto_draftがflushされる", async () => {
    vi.useFakeTimers();
    try {
      const { getByTestId, unmount } = render(ComposeBar);
      await vi.advanceTimersByTimeAsync(0); // マウント時のget_auto_draft(非同期)を先に消化する
      await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "閉じる直前の入力" } });
      // 2000msのデバウンスが確定する前(モバイル投稿モーダルを閉じる操作を模す)にアンマウントする
      await vi.advanceTimersByTimeAsync(500);
      expect(invokeMock).not.toHaveBeenCalledWith("save_auto_draft", expect.anything());
      unmount();
      expect(invokeMock).toHaveBeenCalledWith(
        "save_auto_draft",
        expect.objectContaining({ accountId: "acc1" }),
      );
    } finally {
      vi.useRealTimers();
    }
  });

  it("手動下書きを呼び出すとtextが復元され、投稿成功後にdelete_draftが呼ばれる", async () => {
    const draft = {
      id: "d1",
      accountId: "acc1",
      kind: "manual",
      text: "保存済み本文",
      cw: null,
      visibility: "public",
      localOnly: false,
      reactionAcceptance: "all",
      channelId: null,
      poll: null,
      fileIds: [],
      replyNote: null,
      quoteNote: null,
      createdAt: 0,
      updatedAt: 0,
    };
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([draft]);
      if (cmd === "get_auto_draft") return Promise.resolve(null);
      if (cmd === "post_note") return Promise.resolve({ id: "n1" });
      if (cmd === "delete_draft") return Promise.resolve(null);
      if (cmd === "clear_auto_draft") return Promise.resolve(null);
      return Promise.resolve(null);
    });
    const { getByTitle, getByText, getByTestId } = render(ComposeBar);
    await fireEvent.click(getByTitle("下書き"));
    await waitFor(() => expect(getByText("保存済み本文")).toBeTruthy());
    await fireEvent.click(getByText("保存済み本文"));
    expect((getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("保存済み本文");

    await fireEvent.click(getByTestId("compose-submit"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_draft", { accountId: "acc1", draftId: "d1" });
    });
  });

  it("app.composeのtextとfilesをコンポーズ欄に反映する(Issue #116)", async () => {
    setupAccount();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "read_attachment_preview") return Promise.resolve("data:image/png;base64,xx");
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { text: "共有されたテキスト", files: [{ id: "g-photo", name: "photo.png" }] });
    await waitFor(() => {
      expect(screen.getByDisplayValue("共有されたテキスト")).toBeTruthy();
    });
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g-photo" }));
    });
  });

  it("app.composeのtextは既存の入力があれば上書きしない(Issue #116)", async () => {
    setupAccount();
    invokeMock.mockResolvedValue(null);
    const { container } = render(ComposeBar);
    const textarea = container.querySelector("textarea") as HTMLTextAreaElement;
    await fireEvent.input(textarea, { target: { value: "書きかけの本文" } });
    app.openCompose("acc1", { text: "共有されたテキスト" });
    await waitFor(() => {
      expect(screen.getByDisplayValue("書きかけの本文")).toBeTruthy();
    });
  });

  it("共有添付の追加中に自動下書き復元が解決しても添付を消さない(Issue #116)", async () => {
    setupAccount();
    let resolveAutoDraft!: (value: unknown) => void;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") {
        // マウント時の自動復元effectをこの時点では確定させず、共有添付の反映と
        // 競合させる(Task 4レビューで見つかったレース: Issue #116)。
        return new Promise((resolve) => {
          resolveAutoDraft = resolve;
        });
      }
      return Promise.resolve(null);
    });
    render(ComposeBar);
    // テキストを伴わない共有(例: キャプション無しの画像共有)を模す。
    app.openCompose("acc1", { files: [{ id: "g-shared", name: "shared.txt" }] });
    await waitFor(() => {
      expect(screen.getAllByTitle("削除")).toHaveLength(1);
    });
    // 添付の反映が終わった後に、保留中だった自動下書き復元が解決する。
    // ガードが無ければ loadDraft() が attachments = [] で上書きしてしまう。
    resolveAutoDraft({
      id: "d1",
      accountId: "acc1",
      kind: "auto",
      text: "自動保存されていた本文",
      cw: null,
      visibility: "public",
      localOnly: false,
      reactionAcceptance: "all",
      channelId: null,
      poll: null,
      fileIds: [],
      replyNote: null,
      quoteNote: null,
      createdAt: 0,
      updatedAt: 0,
    });
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.getAllByTitle("削除")).toHaveLength(1);
  });

  it("下書きのfileIds読み込み中に届いた共有添付をloadDraftが上書きしない(Issue #116 最終レビュー)", async () => {
    setupAccount();
    let resolveGetDriveFile!: (value: unknown) => void;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") {
        return Promise.resolve({
          id: "d1",
          accountId: "acc1",
          kind: "auto",
          text: "",
          cw: null,
          visibility: "public",
          localOnly: false,
          reactionAcceptance: "all",
          channelId: null,
          poll: null,
          fileIds: ["f1"],
          replyNote: null,
          quoteNote: null,
          createdAt: 0,
          updatedAt: 0,
        });
      }
      if (cmd === "get_drive_file") {
        // loadDraft()内のfileIds読み込みをここで足止めし、共有添付の追加(add_local_attachment
        // 相当のread_attachment_preview)と競合させる。
        return new Promise((resolve) => {
          resolveGetDriveFile = resolve;
        });
      }
      if (cmd === "read_attachment_preview") return Promise.resolve(null);
      return Promise.resolve(null);
    });
    render(ComposeBar);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "get_drive_file",
        expect.objectContaining({ fileId: "f1" }),
      );
    });
    // fileIds読み込みが宙ぶらりんの間に共有(キャプション無し画像)が届く。
    app.openCompose("acc1", { files: [{ id: "g-photo", name: "photo.png" }] });
    await waitFor(() => {
      expect(screen.getAllByTitle("削除")).toHaveLength(1);
    });
    // 保留中だったget_drive_fileが解決し、loadDraft()が添付一覧を確定させる。
    // ガードが無ければここで attachments = [下書きのファイルのみ] に上書きされ、
    // 共有添付が消える。
    resolveGetDriveFile({
      id: "f1",
      mimeType: "image/png",
      isSensitive: false,
      url: "https://example.com/f1.png",
      thumbnailUrl: null,
      name: "f1.png",
    });
    await waitFor(() => {
      expect(screen.getAllByTitle("削除")).toHaveLength(2);
    });
  });
});

describe("ComposeBar 貼り付け(Issue #117)", () => {
  function paste(textarea: HTMLElement, types: string[], plain = "") {
    return fireEvent.paste(textarea, { clipboardData: { types, getData: (t: string) => (t === "text/plain" ? plain : "") } });
  }

  // files に { kind, message } を渡すと IPC 失敗を模す。Tauri の実エラーはプレーンオブジェクトで
  // reject される(生成 bindings の typedError は Error インスタンスだけを再 throw するため、
  // new Error(...) を reject させると status: "error" にならない)。
  function mockClipboard(opts: {
    files?: { id: string; name: string }[] | { kind: string; message: string };
    text?: string;
  }) {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "read_clipboard_files") {
        return opts.files && !Array.isArray(opts.files) ? Promise.reject(opts.files) : Promise.resolve(opts.files ?? []);
      }
      if (cmd === "read_clipboard_image")
        return Promise.reject({ kind: "localized", message: { code: "clipboardNoImage", detail: "no image" } });
      if (cmd === "read_clipboard_text") return Promise.resolve(opts.text ?? "");
      if (cmd === "read_attachment_preview") return Promise.resolve("data:image/png;base64,xx");
      return Promise.resolve(null);
    });
  }

  const clipboardCalls = () =>
    invokeMock.mock.calls.map((c) => c[0] as string).filter((c) => c.startsWith("read_clipboard_"));

  it("ファイル参照を貼り付けると、複数ファイルが順序どおり添付される", async () => {
    mockClipboard({
      files: [
        { id: "g1", name: "a b.mp4" },
        { id: "g2", name: "日本語.png" },
      ],
    });
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), ["text/uri-list"]);
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(2));
    // 画像拡張子のファイルだけプレビューが読まれ、動画は拡張子バッジになる
    expect(invokeMock).toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g2" }));
    expect(invokeMock).not.toHaveBeenCalledWith("read_attachment_preview", expect.objectContaining({ fileId: "g1" }));
    expect(screen.getByText("MP4")).toBeTruthy();
    // ファイルが取れた場合は画像・テキストの読み取りに進まない
    expect(clipboardCalls()).toEqual(["read_clipboard_files"]);
  });

  it("通常のテキスト貼り付けは横取りせず、Rust への IPC も発生しない", async () => {
    mockClipboard({});
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), [], "hello");
    await Promise.resolve();
    expect(clipboardCalls()).toEqual([]);
  });

  it("ファイルが得られず text/uri-list だけ付いている場合(URL コピー等)はテキストを復元する", async () => {
    mockClipboard({ files: [], text: "https://example.com/" });
    // jsdom には execCommand("insertText") が無いため、呼び出し内容で検証する
    const exec = vi.fn().mockReturnValue(true);
    (document as unknown as { execCommand: unknown }).execCommand = exec;
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), ["text/uri-list"]);
    await waitFor(() => expect(exec).toHaveBeenCalledWith("insertText", false, "https://example.com/"));
    expect(clipboardCalls()).toEqual(["read_clipboard_files", "read_clipboard_image", "read_clipboard_text"]);
    expect(screen.queryAllByTitle("削除")).toHaveLength(0);
  });

  it("画像の読み取りと無関係なエラーは、「画像なし」にせず表示する", async () => {
    mockClipboard({ text: "復元される文" });
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args?: unknown) =>
      cmd === "read_clipboard_image"
        ? Promise.reject({ kind: "localized", message: { code: "fetchDestinationBlocked" } })
        : base(cmd, args),
    );
    const { getByTestId, findByText } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), ["text/uri-list"]);
    expect(await findByText(/取得先が許可されていません/)).toBeTruthy();
    expect(clipboardCalls()).not.toContain("read_clipboard_text");
  });

  it("read_clipboard_files の IPC が失敗してもエラー表示せず画像・テキストへ進む", async () => {
    mockClipboard({ files: { kind: "network", message: "boom" }, text: "" });
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), ["text/uri-list"]);
    await waitFor(() => expect(clipboardCalls()).toEqual(["read_clipboard_files", "read_clipboard_image", "read_clipboard_text"]));
    expect(screen.queryByText(/boom/)).toBeNull();
  });

  it("本文が空でファイルも無ければ従来どおり画像を試す(#57)", async () => {
    mockClipboard({ files: [] });
    const { getByTestId } = render(ComposeBar);
    await paste(getByTestId("compose-textarea"), []);
    await waitFor(() => expect(clipboardCalls()).toContain("read_clipboard_image"));
  });

  // Issue #617: モバイルの投稿モーダルは ComposeBar を都度マウント/アンマウントするため、
  // 貼り付けた画像を投稿せずに閉じると blob: URL がページの寿命まで残る。
  describe("貼り付け画像の blob URL(Issue #617)", () => {
    const g = URL as unknown as { createObjectURL?: unknown; revokeObjectURL?: unknown };
    const original = { create: g.createObjectURL, revoke: g.revokeObjectURL };
    let created: string[];
    let revoked: string[];

    beforeEach(() => {
      created = [];
      revoked = [];
      // jsdom には URL.createObjectURL / revokeObjectURL が無いため差し替える
      g.createObjectURL = () => {
        const url = `blob:test/${created.length}`;
        created.push(url);
        return url;
      };
      g.revokeObjectURL = (url: string) => {
        revoked.push(url);
      };
      invokeMock.mockImplementation((cmd: string) => {
        if (cmd === "list_drafts") return Promise.resolve([]);
        if (cmd === "read_clipboard_files") return Promise.resolve([]);
        if (cmd === "read_clipboard_image") return Promise.resolve({ bytes: [137, 80, 78, 71], filename: "image.png" });
        return Promise.resolve(null);
      });
    });

    afterEach(() => {
      g.createObjectURL = original.create;
      g.revokeObjectURL = original.revoke;
    });

    it("貼り付けた画像を投稿せずにアンマウントすると、保持している blob URL をすべて revoke する", async () => {
      const { getByTestId, unmount } = render(ComposeBar);
      await paste(getByTestId("compose-textarea"), []);
      await waitFor(() => expect(created).toHaveLength(1));
      await paste(getByTestId("compose-textarea"), []);
      await waitFor(() => expect(created).toHaveLength(2));
      expect(revoked).toEqual([]);

      unmount();

      expect([...revoked].sort()).toEqual([...created].sort());
    });

    it("削除済みの添付の blob URL は、アンマウント時に二重に revoke しない", async () => {
      const { getByTestId, unmount } = render(ComposeBar);
      await paste(getByTestId("compose-textarea"), []);
      await waitFor(() => expect(created).toHaveLength(1));
      await fireEvent.click(screen.getByTitle("削除"));
      expect(revoked).toEqual([created[0]]);

      unmount();

      expect(revoked).toEqual([created[0]]);
    });
  });
});

describe("ComposeBar 添付(Issue #612)", () => {
  it("添付ボタンはRust側のダイアログを開き、識別子と表示名だけを受け取る", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "pick_attachments") return Promise.resolve([{ id: "g1", name: "report.pdf" }]);
      return Promise.resolve(null);
    });
    render(ComposeBar);
    await fireEvent.click(screen.getByTitle("画像を添付"));
    await fireEvent.click(await screen.findByText("ローカルから選択"));
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    expect(invokeMock).toHaveBeenCalledWith("pick_attachments");
    expect(screen.getByText("PDF")).toBeTruthy();
  });

  it("投稿時は識別子でアップロードする(パスを渡さない)", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "upload_file") return Promise.reject({ kind: "invalid", message: "stop here" });
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { files: [{ id: "g9", name: "doc.txt" }] });
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    await fireEvent.click(screen.getByTestId("compose-submit"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("upload_file", { accountId: "acc1", fileId: "g9" });
    });
  });

  it("識別子が見つからないときは、ファイルを選び直すよう案内する", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "upload_file") return Promise.reject({ kind: "invalid", message: "FILE_NOT_GRANTED" });
      return Promise.resolve(null);
    });
    render(ComposeBar);
    app.openCompose("acc1", { files: [{ id: "gone", name: "doc.txt" }] });
    await waitFor(() => expect(screen.getAllByTitle("削除")).toHaveLength(1));
    await fireEvent.click(screen.getByTestId("compose-submit"));
    await waitFor(() => expect(screen.getByText(/ファイルを選び直してください/)).toBeTruthy());
    expect(screen.queryByText(/FILE_NOT_GRANTED/)).toBeNull();
  });
});

// 日時入力は flatpickr(読み取り専用のテキスト入力)なので、fireEvent.input ではなく
// flatpickr のインスタンスに日時を入れる。値は datetime-local 形式 "YYYY-MM-DDTHH:mm"。
type FlatpickrHost = { _flatpickr: { setDate(d: Date, triggerChange: boolean): void } };
async function setDateTime(el: HTMLElement, value: string) {
  (el as unknown as FlatpickrHost)._flatpickr.setDate(new Date(value), true);
  await tick();
}
// 入力欄の表示値は "YYYY-MM-DD HH:mm"(flatpickr の dateFormat)。
const toShown = (localInput: string) => localInput.replace("T", " ");

describe("ComposeBar 予約投稿", () => {
  function mockCaps(available: boolean) {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_drafts") return Promise.resolve([]);
      if (cmd === "get_auto_draft") return Promise.resolve(null);
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available });
      if (cmd === "schedule_note") return Promise.resolve({ id: "d1" });
      if (cmd === "schedule_note_local") return Promise.resolve({ note: { id: "l1" }, status: "pending", error: null });
      return Promise.resolve(null);
    });
  }
  const futureInput = () => epochSecToLocalInput(Math.floor((Date.now() + 86_400_000) / 1000));

  it("非対応サーバーでも予約ボタンが出て、ローカル予約の注意書きが出る", async () => {
    mockCaps(false);
    const { findByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    const hint = await findByTestId("compose-schedule-local-hint");
    expect(hint.textContent).toContain("アプリを起動している間だけ");
  });

  it("対応サーバーでは注意書きを出さない", async () => {
    mockCaps(true);
    const { findByTestId, queryByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_schedule_capabilities", { accountId: "acc1" }));
    expect(queryByTestId("compose-schedule-local-hint")).toBeNull();
  });

  it("非対応サーバーでは schedule_note_local を呼ぶ(schedule_note・post_note は呼ばない)", async () => {
    mockCaps(false);
    const { findByTestId, getByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    const value = futureInput();
    await setDateTime(getByTestId("compose-schedule-input"), value);
    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "ローカルで予約" } });
    await fireEvent.click(getByTestId("compose-submit"));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("schedule_note_local", {
        accountId: "acc1",
        input: expect.objectContaining({ text: "ローカルで予約", visibility: "public", fileIds: [] }),
        scheduledAt: localInputToEpochSec(value),
      }),
    );
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
    expect(invokeMock).not.toHaveBeenCalledWith("post_note", expect.anything());
    // 成功したら作成欄が空になり、投稿ボタンも元に戻る
    await waitFor(() => expect((getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe(""));
    expect(getByTestId("compose-submit").textContent).toContain("投稿");
  });

  it("対応サーバーで日時を設定すると投稿ボタンが「予約」になり、schedule_note を呼ぶ(post_note は呼ばない)", async () => {
    mockCaps(true);
    const { findByTestId, getByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    const value = futureInput();
    await setDateTime(getByTestId("compose-schedule-input"), value);
    expect(getByTestId("compose-submit").textContent).toContain("予約");

    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "あとで投稿" } });
    await fireEvent.click(getByTestId("compose-submit"));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("schedule_note", {
        accountId: "acc1",
        draft: expect.objectContaining({ text: "あとで投稿" }),
        scheduledAt: localInputToEpochSec(value),
      }),
    );
    expect(invokeMock).not.toHaveBeenCalledWith("post_note", expect.anything());
    // 成功したら作成欄と予約日時がクリアされ、投稿ボタンも元に戻る
    await waitFor(() => expect((getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe(""));
    expect(getByTestId("compose-submit").textContent).toContain("投稿");
  });

  // Review Focus 3: 入力後に時間が経って過去になった場合はサーバーに送らない
  it("過去の日時ではエラーを出し、schedule_note を呼ばない", async () => {
    mockCaps(true);
    const { findByTestId, getByTestId, findByText } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    const past = epochSecToLocalInput(Math.floor((Date.now() - 86_400_000) / 1000));
    await setDateTime(getByTestId("compose-schedule-input"), past);
    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "x" } });
    await fireEvent.click(getByTestId("compose-submit"));
    expect(await findByText("予約日時は現在より後にしてください")).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
  });

  it("予約日時を解除すると通常の投稿に戻る", async () => {
    mockCaps(true);
    const { findByTestId, getByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    await setDateTime(getByTestId("compose-schedule-input"), futureInput());
    await fireEvent.click(getByTestId("compose-schedule-clear"));
    expect(getByTestId("compose-submit").textContent).toContain("投稿");
  });

  it("「予約一覧」ボタンは枠付き(outline)でアイコンを持ち、クリックできると分かる見た目になっている", async () => {
    mockCaps(true);
    const { findByTestId, getByTestId } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    const btn = getByTestId("compose-scheduled-list");
    // ghost は枠も背景も無く、ホバーするまで文字に見える。outline の枠と背景を持つこと
    expect(btn.className).toContain("border-border");
    expect(btn.className).toContain("bg-background");
    expect(btn.querySelector("svg")).not.toBeNull();
    expect(btn.textContent).toContain("予約一覧");
  });

  it("サーバーの上限エラーは日本語で表示する", async () => {
    mockCaps(true);
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "schedule_note")
        return Promise.reject({ kind: "api", message: "notes/drafts/create: TOO_MANY_SCHEDULED_NOTES x" });
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const { findByTestId, getByTestId, findByText } = render(ComposeBar);
    await fireEvent.click(await findByTestId("compose-schedule-toggle"));
    await setDateTime(getByTestId("compose-schedule-input"), futureInput());
    await fireEvent.input(getByTestId("compose-textarea"), { target: { value: "x" } });
    await fireEvent.click(getByTestId("compose-submit"));
    expect(await findByText(/予約できる投稿数の上限/)).toBeTruthy();
    // 失敗したので作成欄は残る
    expect((getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("x");
  });
  // render() の戻り値型は render<Component> が絞り込まれていて関数引数に渡せないため、使う分だけ構造的に型付けする
  type UiQueries = {
    container: HTMLElement;
    findByTestId(id: string): Promise<HTMLElement>;
    getByTestId(id: string): HTMLElement;
    getByText(text: string): HTMLElement;
    getByPlaceholderText(text: string): HTMLElement;
  };

  const scheduledNote = (over: Record<string, unknown> = {}) => ({
    id: "s1",
    scheduledAt: Math.floor(Date.now() / 1000) + 3600,
    text: "戻したい本文",
    cw: null,
    visibility: "home",
    localOnly: false,
    reactionAcceptance: "all",
    channelId: null,
    poll: null,
    fileIds: [],
    replyNote: null,
    quoteNote: null,
    ...over,
  });

  const futureSec = Math.floor(Date.now() / 1000) + 7200;

  async function openScheduledList(ui: UiQueries) {
    await fireEvent.click(await ui.findByTestId("compose-schedule-toggle"));
    await fireEvent.click(ui.getByTestId("compose-scheduled-list"));
  }

  it("「作成欄に戻す」で内容を作成欄に読み込み、サーバー側の予約を削除する", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "list_scheduled_notes") return Promise.resolve([scheduledNote()]);
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-s1"));

    await waitFor(() =>
      expect((ui.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("戻したい本文"),
    );
    expect(invokeMock).toHaveBeenCalledWith("cancel_scheduled_note", { accountId: "acc1", draftId: "s1" });
    // モーダルは閉じる
    expect(ui.queryByTestId("scheduled-item-s1")).toBeNull();
  });

  // Review Focus 5: 削除だけ失敗しても作成欄の内容は残し、重複投稿の恐れを警告する
  it("戻した後にサーバー側の削除が失敗したら、内容は残して重複の警告を出す", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "list_scheduled_notes") return Promise.resolve([scheduledNote()]);
      if (cmd === "cancel_scheduled_note") return Promise.reject({ kind: "network", message: "offline" });
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-s1"));

    expect(await ui.findByText(/重複/)).toBeTruthy();
    expect((ui.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("戻したい本文");
  });

  const localScheduled = (over: Record<string, unknown> = {}) => ({
    note: scheduledNote(over),
    status: "pending",
    error: null,
  });

  it("ローカル予約の「作成欄に戻す」は、内容を読み込んで cancel_local_scheduled_note で削除する", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: false });
      if (cmd === "list_local_scheduled_notes") return Promise.resolve([localScheduled({ id: "l1" })]);
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-l1"));

    await waitFor(() =>
      expect((ui.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("戻したい本文"),
    );
    expect(invokeMock).toHaveBeenCalledWith("cancel_local_scheduled_note", { accountId: "acc1", id: "l1" });
    expect(invokeMock).not.toHaveBeenCalledWith("cancel_scheduled_note", expect.anything());
    // 未来の予約なので、予約日時も復元される
    expect(ui.getByTestId("compose-submit").textContent).toContain("予約");
  });

  it("ローカル予約を戻した後に削除が失敗したら、内容は残して重複の警告を出す", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: false });
      if (cmd === "list_local_scheduled_notes") return Promise.resolve([localScheduled({ id: "l1" })]);
      if (cmd === "cancel_local_scheduled_note") return Promise.reject({ kind: "network", message: "offline" });
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-l1"));
    expect(await ui.findByText(/重複/)).toBeTruthy();
    expect((ui.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("戻したい本文");
  });

  // Review Focus 4: 期間指定の投票は、投稿時刻ではなく予約日時を基準に締切を計算する
  async function setupPoll(ui: UiQueries, scheduleValue: string) {
    await fireEvent.click(await ui.findByTestId("compose-schedule-toggle"));
    await setDateTime(ui.getByTestId("compose-schedule-input"), scheduleValue);
    await fireEvent.input(ui.getByTestId("compose-textarea"), { target: { value: "投票つき" } });
    await fireEvent.click(ui.getByText("投票"));
    await fireEvent.input(ui.getByPlaceholderText("選択肢 1"), { target: { value: "A" } });
    await fireEvent.input(ui.getByPlaceholderText("選択肢 2"), { target: { value: "B" } });
  }

  it("期間指定の投票は予約日時を基準に締切を計算する", async () => {
    mockCaps(true);
    const ui = render(ComposeBar);
    const value = futureInput();
    await setupPoll(ui, value);
    await fireEvent.click(ui.getByText("期間を指定"));
    await fireEvent.input(ui.container.querySelector("input[type=number]") as HTMLInputElement, {
      target: { value: "2" },
    });
    // 単位は既定の「時間後」
    await fireEvent.click(ui.getByTestId("compose-submit"));

    const scheduledAt = localInputToEpochSec(value) as number;
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("schedule_note", {
        accountId: "acc1",
        draft: expect.objectContaining({
          poll: expect.objectContaining({ expiresAt: scheduledAt * 1000 + 2 * 3_600_000 }),
        }),
        scheduledAt,
      }),
    );
  });

  // Review Focus 5: ローカル予約でも、期間指定の投票は予約日時を基準にする
  it("ローカル予約でも、期間指定の投票は予約日時を基準に締切を計算する", async () => {
    mockCaps(false);
    const ui = render(ComposeBar);
    const value = futureInput();
    await setupPoll(ui, value);
    await fireEvent.click(ui.getByText("期間を指定"));
    await fireEvent.input(ui.container.querySelector("input[type=number]") as HTMLInputElement, {
      target: { value: "2" },
    });
    await fireEvent.click(ui.getByTestId("compose-submit"));

    const scheduledAt = localInputToEpochSec(value) as number;
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("schedule_note_local", {
        accountId: "acc1",
        input: expect.objectContaining({
          poll: expect.objectContaining({ expiresAt: scheduledAt * 1000 + 2 * 3_600_000 }),
        }),
        scheduledAt,
      }),
    );
  });

  it("日時指定の投票の締切が予約日時以前ならエラーを出し、schedule_note を呼ばない", async () => {
    mockCaps(true);
    const ui = render(ComposeBar);
    const value = futureInput();
    await setupPoll(ui, value);
    await fireEvent.click(ui.getByText("日時を指定"));
    // 予約日時の1時間前を締切にする
    const before = epochSecToLocalInput((localInputToEpochSec(value) as number) - 3600);
    await setDateTime(ui.getByTestId("compose-poll-expires-at"), before);
    await fireEvent.click(ui.getByTestId("compose-submit"));

    expect(await ui.findByText(/投票の締切/)).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
  });

  // ---- 最終レビュー指摘(アカウント切り替え・作成欄に戻す時の予約日時・モーダルの再読み込み) ----
  const acc2 = {
    id: "acc2",
    host: "example.com",
    username: "other",
    userId: "u2",
    displayName: "Other",
    avatarUrl: null,
    instance: null,
  };

  async function switchAccount(ui: UiQueries, id: string) {
    await fireEvent.click(ui.getByTestId("account-select-trigger"));
    await fireEvent.click(await ui.findByTestId(`account-select-option-${id}`));
  }

  it("予約日時はアカウントを切り替えても保たれ、経路は切り替え先の対応状況で決まる", async () => {
    app.accounts = [...app.accounts, acc2];
    invokeMock.mockImplementation((cmd: string, args?: { accountId?: string }) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: args?.accountId === "acc1" });
      if (cmd === "schedule_note_local") return Promise.resolve({ note: { id: "l1" }, status: "pending", error: null });
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await fireEvent.click(await ui.findByTestId("compose-schedule-toggle"));
    const value = futureInput();
    await setDateTime(ui.getByTestId("compose-schedule-input"), value);
    expect(ui.queryByTestId("compose-schedule-local-hint")).toBeNull(); // acc1 はサーバー予約

    await switchAccount(ui, "acc2");
    // 日時は消えず、acc2 は非対応なのでローカル予約の注意書きが出る
    expect(await ui.findByTestId("compose-schedule-local-hint")).toBeTruthy();
    expect(ui.getByTestId("compose-submit").textContent).toContain("予約");

    await fireEvent.input(ui.getByTestId("compose-textarea"), { target: { value: "acc2 で予約" } });
    await fireEvent.click(ui.getByTestId("compose-submit"));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("schedule_note_local", expect.objectContaining({ accountId: "acc2" })),
    );
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
    expect(invokeMock).not.toHaveBeenCalledWith("post_note", expect.anything());
  });

  // Review Focus 4: 方式が決まる前の予約日時つきの送信は、即時投稿にも予約にもしない
  it("切り替え先の予約方式を確認している間は、予約日時つきの送信を止める", async () => {
    app.accounts = [...app.accounts, acc2];
    invokeMock.mockImplementation((cmd: string, args?: { accountId?: string }) => {
      if (cmd === "get_schedule_capabilities")
        return args?.accountId === "acc1" ? Promise.resolve({ available: true }) : new Promise(() => {});
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await fireEvent.click(await ui.findByTestId("compose-schedule-toggle"));
    await setDateTime(ui.getByTestId("compose-schedule-input"), futureInput());
    await fireEvent.input(ui.getByTestId("compose-textarea"), { target: { value: "x" } });

    await switchAccount(ui, "acc2");
    await fireEvent.click(ui.getByTestId("compose-submit"));

    expect(await ui.findByText(/方式を確認中/)).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalledWith("post_note", expect.anything());
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note_local", expect.anything());
  });

  // 通常の投稿(予約日時なし)は、予約方式の確認が終わっていなくても止めない
  it("予約方式を確認している間でも、予約日時が無い通常の投稿は止めない", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return new Promise(() => {});
      if (cmd === "post_note") return Promise.resolve({ id: "n1" });
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_schedule_capabilities", { accountId: "acc1" }));
    await fireEvent.input(ui.getByTestId("compose-textarea"), { target: { value: "ふつうの投稿" } });
    await fireEvent.click(ui.getByTestId("compose-submit"));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("post_note", expect.objectContaining({ accountId: "acc1" })),
    );
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note", expect.anything());
    expect(invokeMock).not.toHaveBeenCalledWith("schedule_note_local", expect.anything());
  });

  it("未来の予約を作成欄に戻すと予約日時も復元され、投稿ボタンは「予約」のまま", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "list_scheduled_notes") return Promise.resolve([scheduledNote({ scheduledAt: futureSec })]);
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-s1"));
    await waitFor(() =>
      expect((ui.getByTestId("compose-schedule-input") as HTMLInputElement).value).toBe(
        toShown(epochSecToLocalInput(futureSec)),
      ),
    );
    expect(ui.getByTestId("compose-submit").textContent).toContain("予約");
  });

  it("過去(投稿に失敗した)予約を戻しても予約日時は復元しない", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "list_scheduled_notes")
        return Promise.resolve([scheduledNote({ scheduledAt: Math.floor(Date.now() / 1000) - 600 })]);
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await fireEvent.click(await ui.findByTestId("scheduled-restore-s1"));
    await waitFor(() =>
      expect((ui.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("戻したい本文"),
    );
    expect((ui.getByTestId("compose-schedule-input") as HTMLInputElement).value).toBe("");
    expect(ui.getByTestId("compose-submit").textContent).toContain("投稿");
  });

  it("予約一覧を開いたままアカウントを切り替えると、一覧を切り替え先で読み直す", async () => {
    app.accounts = [...app.accounts, acc2];
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_schedule_capabilities") return Promise.resolve({ available: true });
      if (cmd === "list_scheduled_notes") return Promise.resolve([]);
      return Promise.resolve(cmd === "list_drafts" ? [] : null);
    });
    const ui = render(ComposeBar);
    await openScheduledList(ui);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("list_scheduled_notes", { accountId: "acc1", untilId: null, limit: 30 }),
    );
    await switchAccount(ui, "acc2");
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("list_scheduled_notes", { accountId: "acc2", untilId: null, limit: 30 }),
    );
  });
});

describe("ComposeBar expanded のレイアウト(モバイル投稿画面で入力欄をキーボード上端まで広げる)", () => {
  function parts(textarea: HTMLElement) {
    const wrapper = textarea.parentElement as HTMLElement;
    const column = wrapper.parentElement as HTMLElement;
    return { wrapper, column };
  }

  it("expandedのとき、入力欄ラッパーが余り高さを取り(flex-1)、入力欄は伸びてサイズ変更できない", () => {
    const { getByTestId } = render(ComposeBar, { props: { expanded: true } });
    const textarea = getByTestId("compose-textarea");
    const { wrapper, column } = parts(textarea);
    expect(wrapper.className).toMatch(/(^|\s)flex-1(\s|$)/);
    expect(wrapper.className).toMatch(/(^|\s)flex(\s|$)/);
    expect(wrapper.className).toMatch(/min-h-24/);
    expect(column.className).toMatch(/self-stretch/);
    expect(textarea.className).toMatch(/resize-none/);
    expect(textarea.className).not.toMatch(/resize-y/);
    expect(textarea.className).toMatch(/min-h-24/);
  });

  it("expandedでないとき(PCの投稿バー)は従来のレイアウトのまま", () => {
    const { getByTestId } = render(ComposeBar);
    const textarea = getByTestId("compose-textarea");
    const { wrapper, column } = parts(textarea);
    expect(wrapper.className).toBe("relative");
    expect(column.className).not.toMatch(/self-stretch/);
    // 非expandedの入力欄は、未フォーカス時のコンパクト表示で resize-none になる(従来どおり)ため、
    // クラス全体ではなく「伸びる指定(flex-1)が無い」ことだけを確認する。
    expect(textarea.className).not.toMatch(/(^|\s)flex-1(\s|$)/);
  });
});

describe("ComposeBar のメニューは下に空きが無ければ上に出る(モバイル投稿画面でボタン群が下端にあるため)", () => {
  function bottomRect(): DOMRect {
    return { top: 730, bottom: 760, left: 20, right: 120, width: 100, height: 30, x: 20, y: 730, toJSON: () => ({}) } as DOMRect;
  }

  it("画像を添付メニューは画面下端のボタンでは上に出る", async () => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(bottomRect());
    const { getByTitle } = render(ComposeBar, { props: { expanded: true } });
    await fireEvent.click(getByTitle("画像を添付"));
    const menu = document.querySelector('[role="menu"]') as HTMLElement;
    expect(menu.getAttribute("style")).toMatch(/bottom:/);
    expect(menu.getAttribute("style")).not.toMatch(/top:/);
    vi.restoreAllMocks();
  });

  it("下書きメニューは画面下端のボタンでは上に出る", async () => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(bottomRect());
    const { getByTitle } = render(ComposeBar, { props: { expanded: true } });
    await fireEvent.click(getByTitle("下書き"));
    const menu = document.querySelector('[role="menu"]') as HTMLElement;
    expect(menu.getAttribute("style")).toMatch(/bottom:/);
    expect(menu.getAttribute("style")).not.toMatch(/top:/);
    vi.restoreAllMocks();
  });
});

describe("ComposeBar expanded: ツールバーのボタンでテキストエリアのフォーカスを奪わない(キーボードを閉じない)", () => {
  it("expandedでは、ツールバーのボタンのmousedownの既定動作を止める(フォーカス移動=キーボードが閉じるのを防ぐ)", async () => {
    const { getByTitle } = render(ComposeBar, { props: { expanded: true } });
    const attach = getByTitle("画像を添付");
    // fireEvent は defaultPrevented になった(= preventDefault された)とき false を返す。
    expect(await fireEvent.mouseDown(attach)).toBe(false);
    expect(await fireEvent.mouseDown(getByTitle("下書き"))).toBe(false);
  });

  it("expandedでは、入力欄のmousedownは止めない(キャレット移動・選択が効く)", async () => {
    const { getByTestId } = render(ComposeBar, { props: { expanded: true } });
    expect(await fireEvent.mouseDown(getByTestId("compose-textarea"))).toBe(true);
  });

  it("expandedでない投稿バー(PC)では従来どおりフォーカスが移る", async () => {
    const { getByTitle } = render(ComposeBar);
    expect(await fireEvent.mouseDown(getByTitle("画像を添付"))).toBe(true);
  });
});


describe("ComposeBar 絵文字ピッカーの位置", () => {
  it("幅の狭い画面(UIスケール200%相当の224px)でも、左端が画面外にならない", async () => {
    const original = window.innerWidth;
    Object.defineProperty(window, "innerWidth", { value: 224, configurable: true });
    // ピッカーは開くと絵文字の一覧を読む(配列が返る前提)。
    const loadEmojis = vi.spyOn(app, "loadEmojis").mockResolvedValue([]);
    try {
      const { getByTitle } = render(ComposeBar);
      await waitFor(() => expect((getByTitle("絵文字を挿入") as HTMLButtonElement).disabled).toBe(false));
      await fireEvent.click(getByTitle("絵文字を挿入"));
      const box = await waitFor(() => {
        const el = document.querySelector<HTMLElement>("div.fixed.inset-0 > div.fixed");
        if (!el) throw new Error("ピッカーがまだ出ていない");
        return el;
      });
      expect(Number.parseFloat(box.style.left)).toBeGreaterThanOrEqual(8);
    } finally {
      Object.defineProperty(window, "innerWidth", { value: original, configurable: true });
      loadEmojis.mockRestore();
    }
  });
});

describe("ComposeBar 絵文字ピッカーとキーボード", () => {
  it("開いた後にキーボードの高さが変わったら、その上に収まるように置き直す", async () => {
    const loadEmojis = vi.spyOn(app, "loadEmojis").mockResolvedValue([]);
    try {
      const { getByTitle } = render(ComposeBar);
      await waitFor(() => expect((getByTitle("絵文字を挿入") as HTMLButtonElement).disabled).toBe(false));
      await fireEvent.click(getByTitle("絵文字を挿入"));
      await waitFor(() => expect(document.querySelector("div.fixed.inset-0 > div.fixed")).not.toBeNull());
      const box = () => document.querySelector<HTMLElement>("div.fixed.inset-0 > div.fixed")!;
      const bottom = () =>
        Number.parseFloat(box().style.top) + Number.parseFloat(box().style.getPropertyValue("--picker-max-h"));
      // 開いた後にキーボードが出る(ピッカーの検索欄をタップしたときなど)。
      document.documentElement.style.setProperty("--keyboard-inset", "500px");
      await waitFor(() => expect(bottom()).toBeLessThanOrEqual(window.innerHeight - 500 - 8));
    } finally {
      document.documentElement.style.removeProperty("--keyboard-inset");
      loadEmojis.mockRestore();
    }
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
        actions: [{ id: "a", on: "compose", label: "Rewrite" }],
      },
    ];
  });
  afterEach(() => {
    plugins.enabled = false;
    plugins.list = [];
  });

  function mockRun(result: Promise<unknown>) {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "run_plugin_action") return result;
      if (cmd === "list_drafts") return Promise.resolve([]);
      return Promise.resolve(null);
    });
  }

  async function start() {
    const r = render(ComposeBar);
    const area = r.getByTestId("compose-textarea") as HTMLTextAreaElement;
    await fireEvent.input(area, { target: { value: "before" } });
    await fireEvent.click(r.getByTestId("compose-plugins"));
    await fireEvent.click(await waitFor(() => r.getByText("Rewrite")));
    return { ...r, area };
  }

  describe("キーでの実行", () => {
    beforeEach(() => {
      app.ui = { ...app.ui, keymap: { "plugin:p/a": "ctrl+k" } };
    });
    afterEach(() => {
      app.ui = { ...app.ui, keymap: {} };
    });

    it("入力中に、割り当てたキーで本文と CW を渡して実行する", async () => {
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.input(area, { target: { value: "before" } });
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
      await waitFor(() =>
        expect(invokeMock).toHaveBeenCalledWith("run_plugin_action", {
          accountId: "acc1",
          pluginId: "p",
          actionId: "a",
          target: { type: "compose", text: "before", cw: "" },
        }),
      );
    });

    it("結果の本文で置き換える", async () => {
      mockRun(Promise.resolve({ message: null, compose: { text: "after", cw: null } }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.input(area, { target: { value: "before" } });
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
      await waitFor(() => expect(area.value).toBe("after"));
    });

    it("処理したキーは、ウィンドウ側へ伝えない", async () => {
      mockRun(Promise.resolve({ message: null, compose: null }));
      const onWindow = vi.fn();
      window.addEventListener("keydown", onWindow);
      try {
        const { getByTestId } = render(ComposeBar);
        const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
        await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
        expect(onWindow).not.toHaveBeenCalled();
      } finally {
        window.removeEventListener("keydown", onWindow);
      }
    });

    it("押しっぱなし(repeat)では繰り返さない(キーは処理済みにする)", async () => {
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true });
      await fireEvent.keyDown(area, { key: "k", ctrlKey: true, repeat: true });
      await waitFor(() =>
        expect(invokeMock.mock.calls.filter((c) => c[0] === "run_plugin_action")).toHaveLength(1),
      );
    });

    it("アカウントが未選択なら、実行せずに通知する", async () => {
      app.accounts = [];
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      await fireEvent.keyDown(getByTestId("compose-textarea"), { key: "k", ctrlKey: true });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
      expect(plugins.notice?.error).toBe(true);
      expect(plugins.notice?.text).toBe(t("compose_plugin_no_account"));
    });

    it("割り当てていないキーや、修飾キーなしのキーでは実行しない", async () => {
      app.ui = { ...app.ui, keymap: { "plugin:p/a": "k" } }; // 修飾キーなしの割り当て(保存済みの不正な値)
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      const area = getByTestId("compose-textarea") as HTMLTextAreaElement;
      await fireEvent.keyDown(area, { key: "k" });
      await fireEvent.keyDown(area, { key: "j", ctrlKey: true });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });

    it("無効なプラグインのキーでは実行しない", async () => {
      plugins.list = [{ ...plugins.list[0], enabled: false }];
      mockRun(Promise.resolve({ message: null, compose: null }));
      const { getByTestId } = render(ComposeBar);
      await fireEvent.keyDown(getByTestId("compose-textarea"), { key: "k", ctrlKey: true });
      expect(invokeMock).not.toHaveBeenCalledWith("run_plugin_action", expect.anything());
    });
  });

  it("操作が無ければボタンを出さない", () => {
    plugins.list = [];
    const { queryByTestId } = render(ComposeBar);
    expect(queryByTestId("compose-plugins")).toBeNull();
  });

  it("本文と CW を置き換える", async () => {
    mockRun(Promise.resolve({ message: null, compose: { text: "after", cw: "note" } }));
    const { area, getByPlaceholderText } = await start();
    await waitFor(() => expect(area.value).toBe("after"));
    expect((getByPlaceholderText(t("compose_cw_placeholder")) as HTMLInputElement).value).toBe("note");
  });

  it("実行中に書き換えた内容は上書きしない", async () => {
    let finish!: (v: unknown) => void;
    mockRun(new Promise((r) => (finish = r)));
    const { area } = await start();
    await fireEvent.input(area, { target: { value: "typed meanwhile" } });
    finish({ message: null, compose: { text: "after", cw: null } });
    await waitFor(() => expect(plugins.notice?.error).toBe(true));
    expect(area.value).toBe("typed meanwhile");
  });

  it("結果を反映しないときも、プラグインの message は通知に残す", async () => {
    let finish!: (v: unknown) => void;
    mockRun(new Promise((r) => (finish = r)));
    const { area } = await start();
    await fireEvent.input(area, { target: { value: "typed meanwhile" } });
    finish({ message: "rewritten", compose: { text: "after", cw: null } });
    await waitFor(() => expect(plugins.notice?.error).toBe(true));
    expect(plugins.notice?.text).toContain("rewritten");
    expect(plugins.notice?.text).toContain(t("compose_plugin_changed"));
  });

  /// 本文が空の投稿(投票だけなど)は、投稿の前後で入力欄の内容が同じになる。
  it("実行中に投稿したら、空の投稿欄にも反映しない", async () => {
    let finish!: (v: unknown) => void;
    mockRun(new Promise((r) => (finish = r)));
    const post = vi.spyOn(app, "postNote").mockResolvedValue(undefined);
    const r = render(ComposeBar);
    await fireEvent.click(r.getByRole("button", { name: t("compose_poll") }));
    for (const n of [1, 2]) {
      const choice = r.getByPlaceholderText(t("compose_poll_choice", { number: n }));
      await fireEvent.input(choice, { target: { value: `c${n}` } });
    }
    await fireEvent.click(r.getByTestId("compose-plugins"));
    await fireEvent.click(await waitFor(() => r.getByText("Rewrite")));
    await fireEvent.click(r.getByTestId("compose-submit"));
    await waitFor(() => expect(post).toHaveBeenCalled());
    finish({ message: null, compose: { text: "after", cw: null } });
    await waitFor(() => expect(plugins.notice?.error).toBe(true));
    expect((r.getByTestId("compose-textarea") as HTMLTextAreaElement).value).toBe("");
    post.mockRestore();
  });
});
