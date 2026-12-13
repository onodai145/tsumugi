import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ImportPreview } from "../../bindings/tauri.gen";

vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const { commands } = await import("../../lib/ipc");
const { default: SettingsTransfer } = await import("./SettingsTransfer.svelte");

const preview: ImportPreview = {
  columnCount: 3,
  accountCount: 2,
  accountsNeedingLogin: 1,
  hasCustomCss: true,
  hasCustomThemes: false,
  hasCustomEndpoints: false,
};

const picked = (p: ImportPreview = preview) =>
  ({ status: "ok", data: { file: { id: "g1", name: "in.json" }, preview: p } }) as never;

let reload: Mock<() => void>;

beforeEach(() => {
  reload = vi.fn<() => void>();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("SettingsTransfer: エクスポート", () => {
  it("書き出すと、日付入りの名前を提案して完了を表示する", async () => {
    const spy = vi.spyOn(commands, "exportSettings").mockResolvedValue({ status: "ok", data: true } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(screen.getByText("書き出しました")).toBeTruthy());
    expect(spy.mock.calls[0][0]).toMatch(/^tsumugi-settings-\d{8}\.json$/);
  });

  it("保存先を選ばずに閉じたら、完了を表示しない", async () => {
    const spy = vi.spyOn(commands, "exportSettings").mockResolvedValue({ status: "ok", data: false } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(spy).toHaveBeenCalled());
    expect(screen.queryByText("書き出しました")).toBeNull();
  });

  it("書き出しに失敗したらエラーを表示する", async () => {
    vi.spyOn(commands, "exportSettings").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "cannot write file" },
    } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("エクスポート…"));

    await vi.waitFor(() => expect(screen.getByText(/cannot write file/)).toBeTruthy());
  });
});

describe("SettingsTransfer: インポート", () => {
  it("検証の概要を確認ダイアログに出し、承認すると識別子で取り込んでリロードする", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    const importSpy = vi
      .spyOn(commands, "importSettings")
      .mockResolvedValue({ status: "ok", data: { columnCount: 3, accountsNeedingLogin: ["a2"] } } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/カラム3件・アカウント2件/)).toBeTruthy());
    expect(screen.getByText(/1件のアカウントは、取り込み後に再認証が必要/)).toBeTruthy();
    expect(screen.getByText(/カスタムCSSを含みます/)).toBeTruthy();
    expect(screen.getByText(/現在の設定とカラムは置き換えられます/)).toBeTruthy();
    expect(importSpy).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(reload).toHaveBeenCalledTimes(1));
    expect(importSpy).toHaveBeenCalledWith("g1");
  });

  it("送信先URLが初期値から変えられているときは、確認ダイアログで知らせる", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked({ ...preview, hasCustomEndpoints: true }));
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() =>
      expect(screen.getByText(/検索エンジンまたはURLプレビューの送信先URLが、初期値から変更されています/)).toBeTruthy(),
    );
  });

  it("送信先URLが初期値のままなら、その注意書きは出さない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());
    expect(screen.queryByText(/送信先URL/)).toBeNull();
  });

  it("確認でキャンセルしたら、取り込まない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    const importSpy = vi.spyOn(commands, "importSettings");
    render(SettingsTransfer, { props: { reload } });
    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());

    await fireEvent.click(screen.getByText("キャンセル"));

    expect(importSpy).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
    expect(screen.queryByText(/カラム3件/)).toBeNull();
  });

  it("ファイルを選ばずに閉じたら、確認ダイアログを出さない", async () => {
    const pick = vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({ status: "ok", data: null } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(pick).toHaveBeenCalled());
    expect(screen.queryByText(/現在の設定とカラムは置き換えられます/)).toBeNull();
  });

  it("検証に落ちたらエラーを表示し、確認ダイアログは出さない", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue({
      status: "error",
      error: { kind: "localized", message: { code: "importNotSettingsFile" } },
    } as never);
    render(SettingsTransfer, { props: { reload } });

    await fireEvent.click(screen.getByText("インポート…"));

    await vi.waitFor(() => expect(screen.getByText(/tsumugiの設定ファイルではありません/)).toBeTruthy());
    expect(screen.queryByText(/現在の設定とカラムは置き換えられます/)).toBeNull();
  });

  it("許可が消えていたら(FILE_NOT_GRANTED)、生のコードではなくファイルを選び直す案内を出す", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    vi.spyOn(commands, "importSettings").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "FILE_NOT_GRANTED" },
    } as never);
    render(SettingsTransfer, { props: { reload } });
    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(screen.getByText(/ファイルを選び直してください/)).toBeTruthy());
    expect(screen.queryByText(/FILE_NOT_GRANTED/)).toBeNull();
    expect(reload).not.toHaveBeenCalled();
  });

  it("取り込みに失敗したらリロードせず、エラーを表示する", async () => {
    vi.spyOn(commands, "pickSettingsImport").mockResolvedValue(picked());
    vi.spyOn(commands, "importSettings").mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "disk full" },
    } as never);
    render(SettingsTransfer, { props: { reload } });
    await fireEvent.click(screen.getByText("インポート…"));
    await vi.waitFor(() => expect(screen.getByText(/カラム3件/)).toBeTruthy());

    await fireEvent.click(screen.getByText("インポート"));

    await vi.waitFor(() => expect(screen.getByText(/disk full/)).toBeTruthy());
    expect(reload).not.toHaveBeenCalled();
  });
});
