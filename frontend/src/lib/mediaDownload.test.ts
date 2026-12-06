import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const { saveMediaToDisk } = await import("./mediaDownload");

beforeEach(() => {
  invokeMock.mockReset();
});

describe("saveMediaToDisk(Issue #612)", () => {
  it("URLと提案する名前だけをRustに渡す(保存先はRust側のダイアログで選ぶ)", async () => {
    invokeMock.mockResolvedValue(true);
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(invokeMock).toHaveBeenCalledWith("save_url_to_file", { url: "https://example.com/a.png", suggestedName: "a.png" });
    expect(onError).not.toHaveBeenCalled();
  });

  it("キャンセル(false)はエラーにしない", async () => {
    invokeMock.mockResolvedValue(false);
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(onError).not.toHaveBeenCalled();
  });

  it("失敗したらonErrorに渡す", async () => {
    invokeMock.mockRejectedValue({ kind: "invalid", message: "too large" });
    const onError = vi.fn();
    await saveMediaToDisk("https://example.com/a.png", "a.png", onError);
    expect(onError).toHaveBeenCalledTimes(1);
  });
});
