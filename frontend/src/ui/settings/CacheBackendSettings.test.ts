import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { commands } from "../../bindings/tauri.gen";
import type { CacheBackendConfig } from "../../bindings/tauri.gen";

// platform.ts は import 時に plugin-os の platform() を呼ぶので、`uiScale.test.ts` と同じ作法で、
// isMobilePlatform を差し替え可能にしてスタブする。
const platformMock = vi.hoisted(() => ({ isMobilePlatform: false }));
vi.mock("../../lib/platform", () => platformMock);
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const { default: CacheBackendSettings } = await import("./CacheBackendSettings.svelte");

const ok = <T,>(data: T) => ({ status: "ok" as const, data });

function load(config: CacheBackendConfig) {
  vi.spyOn(commands, "getCacheBackend").mockResolvedValue(ok(config));
}

beforeEach(() => {
  platformMock.isMobilePlatform = false;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("CacheBackendSettings の TLS", () => {
  it("SQLite のときは TLS の選択を出さない", async () => {
    load({ type: "sqlite" });
    const { findByText, queryByTestId } = render(CacheBackendSettings);
    await findByText("SQLite(ローカル、既定)");
    expect(queryByTestId("db-tls-mode-prefer")).toBeNull();
  });

  it("tls を持たない既存の設定は「検証なし」を選んだ状態で、PEM 欄は出ない", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const { findByTestId, queryByTestId } = render(CacheBackendSettings);
    const prefer = (await findByTestId("db-tls-mode-prefer")) as HTMLInputElement;
    expect(prefer.checked).toBe(true);
    expect(queryByTestId("db-tls-ca-pem")).toBeNull();
  });

  it("検証系を選ぶと PEM 欄が出て、保存すると tls が渡る", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, getByLabelText } = render(CacheBackendSettings);

    await fireEvent.click(await findByTestId("db-tls-mode-verifyFull"));
    const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
    await fireEvent.input(pem, { target: { value: "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----" } });
    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));

    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set).toHaveBeenCalledWith(
      {
        type: "postgres",
        host: "db",
        port: 5432,
        database: "t",
        user: "u",
        tls: {
          mode: "verifyFull",
          caPem: "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        },
      },
      "pw",
    );
  });

  it("検証なし・TLS 必須のときは、入力済みの PEM があっても caPem を渡さない", async () => {
    load({
      type: "mySql",
      host: "db",
      port: 3306,
      database: "t",
      user: "u",
      tls: { mode: "verifyCa", caPem: "OLD-PEM" },
    });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, getByLabelText } = render(CacheBackendSettings);

    const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
    expect(pem.value).toBe("OLD-PEM");
    await fireEvent.click(await findByTestId("db-tls-mode-require"));
    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));

    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set.mock.calls[0][0]).toMatchObject({ type: "mySql", tls: { mode: "require", caPem: null } });
  });

  it("TLS の失敗は「TLS の接続に失敗しました」、入力の誤りは「入力内容を確認してください」、それ以外は「接続に失敗しました」と出す", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const set = vi.spyOn(commands, "setCacheBackend");
    const { findByTestId, getByRole, findByRole } = render(CacheBackendSettings);
    await findByTestId("db-tls-mode-prefer");

    set.mockResolvedValueOnce({
      status: "error",
      error: "failed to connect to Postgres: db error: TLS error: bad certificate",
    });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));
    expect((await findByRole("alert")).textContent).toContain("TLS の接続に失敗しました");

    set.mockResolvedValueOnce({
      status: "error",
      error: "invalid: invalid CA certificate (PEM): section end missing",
    });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));
    await vi.waitFor(async () =>
      expect((await findByRole("alert")).textContent).toContain("入力内容を確認してください"),
    );

    set.mockResolvedValueOnce({
      status: "error",
      error: "failed to connect to Postgres: db error: database error: pool timed out",
    });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));
    await vi.waitFor(async () =>
      expect((await findByRole("alert")).textContent).toContain("接続に失敗しました"),
    );
  });

  it("スマホでも、検証系のモードで PEM が空のまま保存できる(OS の CA を使う)。ヒントは出さない", async () => {
    platformMock.isMobilePlatform = true;
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyFull", caPem: null },
    });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, queryByTestId, getByLabelText } = render(CacheBackendSettings);
    await findByTestId("db-tls-ca-pem");

    expect(queryByTestId("db-tls-android-hint")).toBeNull();
    const save = getByRole("button", { name: "保存して切り替え" }) as HTMLButtonElement;
    expect(save.disabled).toBe(false);

    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(save);
    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set.mock.calls[0][0]).toMatchObject({ type: "postgres", tls: { mode: "verifyFull", caPem: null } });
  });

  it("ファイルから読み込むと、PEM 欄にその内容が入る", async () => {
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyCa", caPem: null },
    });
    const { findByTestId } = render(CacheBackendSettings);
    const input = (await findByTestId("db-tls-ca-file")) as HTMLInputElement;
    const file = new File(["-----BEGIN CERTIFICATE-----\nBBBB\n-----END CERTIFICATE-----"], "ca.pem", {
      type: "application/x-pem-file",
    });
    await fireEvent.change(input, { target: { files: [file] } });
    await vi.waitFor(async () => {
      const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
      expect(pem.value).toContain("BBBB");
    });
  });

  it("ファイルが読めなかったときは、接続の失敗ではなく、ファイルの欄の下に理由を出す", async () => {
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyCa", caPem: null },
    });
    const { findByTestId, queryByRole } = render(CacheBackendSettings);
    const input = (await findByTestId("db-tls-ca-file")) as HTMLInputElement;
    const file = new File(["x"], "ca.pem");
    Object.defineProperty(file, "text", { value: () => Promise.reject(new Error("boom")) });
    await fireEvent.change(input, { target: { files: [file] } });

    const msg = await findByTestId("db-tls-ca-file-error");
    expect(msg.textContent).toContain("ファイルを読めませんでした");
    expect(queryByRole("alert")?.textContent ?? "").not.toContain("接続に失敗しました");
  });
});
