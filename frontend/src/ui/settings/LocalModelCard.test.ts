import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import { commands, events } from "../../lib/ipc";
import type { LocalModelInfo, LocalModelStatus } from "../../lib/ipc";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
const openUrl = vi.fn();
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (u: string) => openUrl(u) }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { default: LocalModelCard } = await import("./LocalModelCard.svelte");

const ok = <T,>(data: T) => ({ status: "ok" as const, data });
const LICENSE_URL = "https://example.com/license-ja";
const info = (over: Partial<LocalModelInfo> = {}): LocalModelInfo => ({
  status: { type: "notInstalled" },
  sizeBytes: 573_126_848,
  licenseVersion: "2026-11-09",
  licenseUrl: LICENSE_URL,
  licenseAccepted: false,
  partialBytes: 0,
  supported: true,
  ...over,
});

let emit: (s: LocalModelStatus) => void = () => {};
const unlisten = vi.fn();
type Net = { transport: "wifi" | "ethernet" | "cellular" | "other" | "unknown"; metered: "metered" | "unmetered" | "unknown" };
let network: ReturnType<typeof vi.spyOn>;
const setNetwork = (n: Net) => network.mockResolvedValue(n as never);

beforeEach(() => {
  openUrl.mockReset();
  unlisten.mockReset();
  // 既定は非従量制の Wi-Fi（確認なしで始まる）。回線ごとの挙動は各テストで setNetwork で切り替える。
  network = vi.spyOn(commands, "getNetworkStatus");
  setNetwork({ transport: "wifi", metered: "unmetered" });
  vi.spyOn(events.localModelStatusChanged, "listen").mockImplementation((async (cb: (e: { payload: { status: LocalModelStatus } }) => void) => {
    emit = (status) => cb({ payload: { status } });
    return unlisten;
  }) as never);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("LocalModelCard", () => {
  it("未取得: サイズと Built with PLaMo を出し、ダウンロードだけが押せる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    const { findByTestId, getByTestId, queryByTestId } = render(LocalModelCard);
    expect((await findByTestId("local-model-status")).textContent).toContain("未取得");
    expect(getByTestId("local-model-card").textContent).toContain("573.1 MB");
    expect(getByTestId("local-model-card").textContent).toContain("Built with PLaMo");
    expect(getByTestId("local-model-download")).toBeTruthy();
    expect(queryByTestId("local-model-cancel")).toBeNull();
    expect(queryByTestId("local-model-delete")).toBeNull();
  });

  it("未同意でダウンロードを押すと同意ダイアログが出て、同意するまで開始しない。キャンセルでも開始しない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId, queryByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect(getByTestId("license-dialog").textContent).toContain("商用");
    expect(getByTestId("license-dialog").textContent).toContain("573.1 MB");
    expect(start).not.toHaveBeenCalled();
    await fireEvent.click(getByTestId("license-cancel"));
    expect(queryByTestId("license-dialog")).toBeNull();
    expect(start).not.toHaveBeenCalled();
  });

  it("同意ダイアログのリンクとカードのリンクは、Rust が返したライセンス全文の URL を開く", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    const { findByTestId, getByText } = render(LocalModelCard);
    const download = await findByTestId("local-model-download");
    await fireEvent.click(getByText("PLaMo Community License", { selector: "button" }));
    expect(openUrl).toHaveBeenCalledWith(LICENSE_URL);
    openUrl.mockReset();
    await fireEvent.click(download);
    await fireEvent.click(getByText("ライセンス全文（日本語）を開く"));
    expect(openUrl).toHaveBeenCalledWith(LICENSE_URL);
  });

  it("同意してダウンロード: 現行のライセンス版を渡して開始し、同意済みを再取得する", async () => {
    const get = vi
      .spyOn(commands, "getLocalModelStatus")
      .mockResolvedValueOnce(ok(info()))
      .mockResolvedValue(ok(info({ status: { type: "downloading", downloaded: 0, total: 573_126_848 }, licenseAccepted: true })));
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId, queryByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    await fireEvent.click(getByTestId("license-accept"));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(2));
    await vi.waitFor(() => expect(queryByTestId("license-dialog")).toBeNull());
  });

  it("同意済みなら、ダイアログを出さずに開始する", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, queryByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
    expect(queryByTestId("license-dialog")).toBeNull();
  });

  it("開始に失敗したら、理由を出す（ダイアログは閉じる）", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue({
      status: "error",
      error: { kind: "localized", message: { code: "translateUnsupported" } },
    } as never);
    const { findByTestId, getByTestId, queryByTestId, findByRole } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    await fireEvent.click(getByTestId("license-accept"));
    expect((await findByRole("alert")).textContent).toContain("この環境では PLaMo による翻訳は使えません");
    expect(queryByTestId("license-dialog")).toBeNull();
  });

  it("進行中のダウンロード: 開き直しても進捗が見え、イベントで更新され、キャンセルできる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(
      ok(info({ status: { type: "downloading", downloaded: 100_000_000, total: 573_126_848 }, licenseAccepted: true })),
    );
    const cancel = vi.spyOn(commands, "cancelLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId, queryByTestId } = render(LocalModelCard);
    const bar = await findByTestId("local-model-progress");
    expect(bar.getAttribute("aria-valuenow")).toBe("17");
    emit({ type: "downloading", downloaded: 286_563_424, total: 573_126_848 });
    await vi.waitFor(() => expect(getByTestId("local-model-progress").getAttribute("aria-valuenow")).toBe("50"));
    expect(queryByTestId("local-model-download")).toBeNull();
    await fireEvent.click(getByTestId("local-model-cancel"));
    expect(cancel).toHaveBeenCalled();
  });

  it("検証中はボタンを押せない。完了イベントで取得済みになり、削除が出る", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(
      ok(info({ status: { type: "verifying" }, licenseAccepted: true })),
    );
    const { findByTestId, getByTestId, queryByTestId } = render(LocalModelCard);
    expect((await findByTestId("local-model-status")).textContent).toContain("検証中");
    expect(queryByTestId("local-model-download")).toBeNull();
    expect(queryByTestId("local-model-cancel")).toBeNull();
    expect(queryByTestId("local-model-delete")).toBeNull();
    emit({ type: "ready" });
    await vi.waitFor(() => expect(getByTestId("local-model-status").textContent).toContain("取得済み"));
    expect(getByTestId("local-model-delete")).toBeTruthy();
  });

  it("失敗: 理由を出し、もう一度ダウンロードできる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(
      ok(info({ status: { type: "failed", reason: { code: "detail", detail: "通信が途切れました" } }, licenseAccepted: true })),
    );
    const { findByTestId, getByTestId } = render(LocalModelCard);
    expect((await findByTestId("local-model-status")).textContent).toContain("通信が途切れました");
    expect(getByTestId("local-model-download")).toBeTruthy();
  });

  it("削除は確認を挟む。確認してから deleteLocalModel を呼び、状態を取り直す", async () => {
    const get = vi
      .spyOn(commands, "getLocalModelStatus")
      .mockResolvedValue(ok(info({ status: { type: "ready" }, licenseAccepted: true })));
    const del = vi.spyOn(commands, "deleteLocalModel").mockResolvedValue(ok(null));
    const { findByTestId, getByRole } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-delete"));
    expect(del).not.toHaveBeenCalled();
    await fireEvent.click(within(getByRole("dialog")).getByText("削除"));
    await vi.waitFor(() => expect(del).toHaveBeenCalled());
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(2));
  });

  it("削除の確認をキャンセルしたら、削除しない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ status: { type: "ready" }, licenseAccepted: true })));
    const del = vi.spyOn(commands, "deleteLocalModel").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, queryByRole } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-delete"));
    await fireEvent.click(within(getByRole("dialog")).getByText("キャンセル"));
    expect(queryByRole("dialog")).toBeNull();
    expect(del).not.toHaveBeenCalled();
  });

  it("非対応の環境では、カードの代わりに非対応の文を出す", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ supported: false })));
    const { findByText, queryByTestId } = render(LocalModelCard);
    expect(await findByText("この環境では PLaMo による翻訳は使えません。")).toBeTruthy();
    expect(queryByTestId("local-model-download")).toBeNull();
  });

  it("状態の取得より先にイベントを購読する（取得中に届いた終了イベントを取りこぼさない）", async () => {
    const order: string[] = [];
    vi.spyOn(commands, "getLocalModelStatus").mockImplementation(async () => {
      order.push("get");
      return ok(info());
    });
    vi.spyOn(events.localModelStatusChanged, "listen").mockImplementation((async () => {
      order.push("listen");
      return unlisten;
    }) as never);
    const { findByTestId } = render(LocalModelCard);
    await findByTestId("local-model-status");
    expect(order).toEqual(["listen", "get"]);
  });

  it("取得の応答より先に終了イベントが届いたら、古いスナップショットで上書きしない", async () => {
    let resolveSnapshot: (v: ReturnType<typeof ok<LocalModelInfo>>) => void = () => {};
    vi.spyOn(commands, "getLocalModelStatus").mockReturnValue(
      new Promise((r) => (resolveSnapshot = r)) as never,
    );
    const { findByTestId } = render(LocalModelCard);
    // 取得が走り出してから（購読は済んでいる）、応答の前に「取得済み」のイベントが届く。
    await vi.waitFor(() => expect(commands.getLocalModelStatus).toHaveBeenCalled());
    emit({ type: "ready" });
    // その後に、イベントより古い「検証中」のスナップショットが返る。
    resolveSnapshot(ok(info({ status: { type: "verifying" }, licenseAccepted: true })));
    const status = await findByTestId("local-model-status");
    expect(status.textContent).toContain("取得済み");
    expect(status.textContent).not.toContain("検証中");
  });

  it("ダウンロードの連打は1回だけ開始する（2回目の拒否を赤字で出さない）", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    let release: (v: ReturnType<typeof ok<null>>) => void = () => {};
    const start = vi
      .spyOn(commands, "startLocalModelDownload")
      .mockReturnValue(new Promise((r) => (release = r)) as never);
    const { findByTestId, queryByRole } = render(LocalModelCard);
    const button = await findByTestId("local-model-download");
    await fireEvent.click(button);
    await fireEvent.click(button);
    await vi.waitFor(() => expect(start).toHaveBeenCalledTimes(1));
    expect((button as HTMLButtonElement).disabled).toBe(true);
    release(ok(null));
    await vi.waitFor(() => expect(queryByRole("alert")).toBeNull());
  });

  it("「同意してダウンロード」の連打も1回だけ開始する", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    let release: (v: ReturnType<typeof ok<null>>) => void = () => {};
    const start = vi
      .spyOn(commands, "startLocalModelDownload")
      .mockReturnValue(new Promise((r) => (release = r)) as never);
    const { findByTestId, getByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    const accept = getByTestId("license-accept");
    await fireEvent.click(accept);
    await fireEvent.click(accept);
    expect(start).toHaveBeenCalledTimes(1);
    expect((accept as HTMLButtonElement).disabled).toBe(true);
    release(ok(null));
  });

  it("同意済み・モバイル通信: 警告つきの確認を出し、続けるまで開始しない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    setNetwork({ transport: "cellular", metered: "metered" });
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, findByText } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect(await findByText(/モバイル通信を使用中です/)).toBeTruthy();
    expect(start).not.toHaveBeenCalled();
    await fireEvent.click(await findByText("ダウンロード", { selector: "[role=dialog] button" }));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("同意済み・モバイル通信: キャンセルすると開始しない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    setNetwork({ transport: "cellular", metered: "metered" });
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, findByText, queryByText } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    await fireEvent.click(await findByText("キャンセル", { selector: "[role=dialog] button" }));
    expect(queryByText(/モバイル通信を使用中です/)).toBeNull();
    expect(start).not.toHaveBeenCalled();
  });

  it("同意済み・従量制の Wi-Fi: 従量制の確認を出す", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    setNetwork({ transport: "wifi", metered: "metered" });
    const { findByTestId, findByText } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect(await findByText(/従量制の接続です/)).toBeTruthy();
  });

  it("未同意・従量制: 同意ダイアログの中に警告を出す（別の確認は重ねない）", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: false })));
    setNetwork({ transport: "wifi", metered: "metered" });
    const { findByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect((await findByTestId("license-network-warning")).textContent).toContain("従量制の接続です");
    expect(document.body.querySelectorAll("[role=dialog]").length).toBe(1);
  });

  it("回線が不明（回線なし・VPN・デスクトップ）なら、安全側に倒して注記つきの確認を出し、続ければ開始できる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    setNetwork({ transport: "unknown", metered: "unknown" });
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, findByText } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect(await findByText(/回線の種類を判定できませんでした/)).toBeTruthy();
    expect(start).not.toHaveBeenCalled();
    await fireEvent.click(await findByText("ダウンロード", { selector: "[role=dialog] button" }));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("通信種別の取得に失敗したら、不明として注記つきの確認を出し、続ければ開始できる（取得の失敗がダウンロードを妨げない）", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    network.mockRejectedValue(new Error("ipc down"));
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, findByText } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect(await findByText(/回線の種類を判定できませんでした/)).toBeTruthy();
    expect(start).not.toHaveBeenCalled();
    await fireEvent.click(await findByText("ダウンロード", { selector: "[role=dialog] button" }));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("未同意・モバイル通信: 同意ダイアログの中の警告を見たうえで同意すると開始する", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: false })));
    setNetwork({ transport: "cellular", metered: "metered" });
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect((await findByTestId("license-network-warning")).textContent).toContain("モバイル通信を使用中です");
    expect(start).not.toHaveBeenCalled();
    await fireEvent.click(getByTestId("license-accept"));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("未同意・回線が不明: 同意ダイアログに注記つきの警告を出し、同意すれば開始できる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: false })));
    setNetwork({ transport: "unknown", metered: "unknown" });
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect((await findByTestId("license-network-warning")).textContent).toContain("回線の種類を判定できませんでした");
    await fireEvent.click(getByTestId("license-accept"));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("未同意で、通信種別の取得にも失敗: 不明として同意ダイアログに注記を出し、同意すれば開始できる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: false })));
    network.mockRejectedValue(new Error("ipc down"));
    const start = vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue(ok(null));
    const { findByTestId, getByTestId } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    expect((await findByTestId("license-network-warning")).textContent).toContain("回線の種類を判定できませんでした");
    await fireEvent.click(getByTestId("license-accept"));
    await vi.waitFor(() => expect(start).toHaveBeenCalledWith("2026-11-09"));
  });

  it("回線の状態を読んでいる間の連打は、読むのも確認を出すのも1回だけ", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    let release: (n: Net) => void = () => {};
    network.mockReturnValue(new Promise<Net>((r) => (release = r)) as never);
    const { findByTestId, queryAllByRole } = render(LocalModelCard);
    const button = await findByTestId("local-model-download");
    await fireEvent.click(button);
    await fireEvent.click(button);
    expect(network).toHaveBeenCalledTimes(1);
    expect((button as HTMLButtonElement).disabled).toBe(true);
    release({ transport: "cellular", metered: "metered" });
    await vi.waitFor(() => expect(queryAllByRole("dialog").length).toBe(1));
  });

  it("同意済み・モバイル通信で続けたあと開始に失敗したら、理由を出して確認を閉じる", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ licenseAccepted: true })));
    setNetwork({ transport: "cellular", metered: "metered" });
    vi.spyOn(commands, "startLocalModelDownload").mockResolvedValue({
      status: "error",
      error: { kind: "localized", message: { code: "translateUnsupported" } },
    } as never);
    const { findByTestId, findByText, findByRole, queryByRole } = render(LocalModelCard);
    await fireEvent.click(await findByTestId("local-model-download"));
    await fireEvent.click(await findByText("ダウンロード", { selector: "[role=dialog] button" }));
    expect((await findByRole("alert")).textContent).toContain("この環境では PLaMo による翻訳は使えません");
    expect(queryByRole("dialog")).toBeNull();
  });

  it("途中まで取得済みのファイルがあれば、再開できることを出す", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ partialBytes: 366_000_000, licenseAccepted: true })));
    const { findByTestId } = render(LocalModelCard);
    const card = await findByTestId("local-model-card");
    await vi.waitFor(() => expect(card.textContent).toContain("途中まで取得済み（366.0 MB）"));
    expect(card.textContent).toContain("再開");
  });

  it("途中のファイルが無ければ、その表示は出さない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info({ partialBytes: 0 })));
    const { findByTestId } = render(LocalModelCard);
    expect((await findByTestId("local-model-card")).textContent).not.toContain("途中まで");
  });

  it("キャンセルで未取得に戻ったら、残った分を取り直して表示する", async () => {
    const get = vi
      .spyOn(commands, "getLocalModelStatus")
      .mockResolvedValueOnce(
        ok(info({ status: { type: "downloading", downloaded: 100, total: 573_126_848 }, licenseAccepted: true })),
      )
      .mockResolvedValue(ok(info({ partialBytes: 120_000_000, licenseAccepted: true })));
    const { findByTestId } = render(LocalModelCard);
    const card = await findByTestId("local-model-card");
    expect(card.textContent).not.toContain("途中まで");
    emit({ type: "notInstalled" });
    await vi.waitFor(() => expect(card.textContent).toContain("途中まで取得済み（120.0 MB）"));
    expect(get).toHaveBeenCalledTimes(2);
  });

  it("ダウンロード中や取得済みのときは、途中のファイルの表示を出さない", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(
      ok(info({ status: { type: "ready" }, partialBytes: 5_000_000, licenseAccepted: true })),
    );
    const { findByTestId } = render(LocalModelCard);
    expect((await findByTestId("local-model-card")).textContent).not.toContain("途中まで");
  });

  it("アンマウントでイベントの購読を解除する", async () => {
    vi.spyOn(commands, "getLocalModelStatus").mockResolvedValue(ok(info()));
    const { findByTestId, unmount } = render(LocalModelCard);
    await findByTestId("local-model-status");
    unmount();
    expect(unlisten).toHaveBeenCalled();
  });
});
