import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";

const openUrl = vi.fn();
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
const loadLicenses = vi.fn();
vi.mock("../../lib/licenses", () => ({ loadLicenses }));

const { default: LicensesDialog } = await import("./LicensesDialog.svelte");
// 本物の openUrl は常に Promise を返す。代役も同じにする(返さないと、クリックの処理で例外になる)。
beforeEach(() => {
  openUrl.mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  loadLicenses.mockReset();
  openUrl.mockReset();
});

const bundle = {
  components: [
    { ecosystem: "rust", name: "ring", version: "0.17.14", license: "Apache-2.0 AND ISC", texts: [0, 1] },
    { ecosystem: "rust", name: "symphonia", version: "0.5.5", license: "MPL-2.0", texts: [2], sourceUrl: "https://s.test/x.crate" },
  ],
  texts: ["APACHE-BODY", "ISC-BODY", "MPL-BODY"],
};

describe("LicensesDialog", () => {
  it("部品を選ぶと、すべての本文を出す。選ぶ前は本文を描画しない", async () => {
    loadLicenses.mockResolvedValue(bundle);
    const { findByRole, queryByText, getByText } = render(LicensesDialog, { onclose: () => {} });
    const row = await findByRole("button", { name: /ring/ });
    expect(queryByText("APACHE-BODY")).toBeNull();
    await fireEvent.click(row);
    expect(getByText("APACHE-BODY")).toBeTruthy();
    expect(getByText("ISC-BODY")).toBeTruthy();
  });
  it("MPL の部品は、ソースの入手先を開ける", async () => {
    loadLicenses.mockResolvedValue(bundle);
    const { findByRole, getByRole } = render(LicensesDialog, { onclose: () => {} });
    await fireEvent.click(await findByRole("button", { name: /symphonia/ }));
    await fireEvent.click(getByRole("button", { name: "ソースコード" }));
    expect(openUrl).toHaveBeenCalledWith("https://s.test/x.crate");
  });
  it("通知がないビルドでは、その旨を出す", async () => {
    loadLicenses.mockResolvedValue(null);
    const { findByText } = render(LicensesDialog, { onclose: () => {} });
    expect(await findByText(/リリースビルドで生成されます/)).toBeTruthy();
  });
  it("読み込みの失敗を画面に出す", async () => {
    loadLicenses.mockRejectedValue(new Error("HTTP 500"));
    const { findByText } = render(LicensesDialog, { onclose: () => {} });
    expect(await findByText(/HTTP 500/)).toBeTruthy();
  });
  it("本文は先頭から表示し、一覧に戻ると元の位置に戻る", async () => {
    loadLicenses.mockResolvedValue(bundle);
    const { findByRole, getByRole, getByTestId } = render(LicensesDialog, { onclose: () => {} });
    const row = await findByRole("button", { name: /symphonia/ });
    const scroller = getByTestId("licenses-scroll");
    scroller.scrollTop = 500;
    await fireEvent.click(row);
    await tick();
    expect(scroller.scrollTop).toBe(0);
    await fireEvent.click(getByRole("button", { name: "一覧に戻る" }));
    await tick();
    expect(scroller.scrollTop).toBe(500);
  });
  it("同じ名前とバージョンの部品が重なっても表示できる", async () => {
    const dup = { ecosystem: "npm", name: "twin", version: "1", license: "MIT", texts: [0] };
    loadLicenses.mockResolvedValue({ components: [dup, { ...dup }], texts: ["T"] });
    const { findAllByRole } = render(LicensesDialog, { onclose: () => {} });
    expect(await findAllByRole("button", { name: /twin/ })).toHaveLength(2);
  });
  it("リンクを開けなければ、画面に出す", async () => {
    loadLicenses.mockResolvedValue(bundle);
    openUrl.mockRejectedValue(new Error("not allowed"));
    const { findByRole, getByRole, findByText } = render(LicensesDialog, { onclose: () => {} });
    await fireEvent.click(await findByRole("button", { name: /symphonia/ }));
    await fireEvent.click(getByRole("button", { name: "ソースコード" }));
    expect(await findByText(/not allowed/)).toBeTruthy();
    // 本文は消さない。
    expect(await findByText("MPL-BODY")).toBeTruthy();
  });
  it("長い本文は分けて描画し、内容は変えない", async () => {
    const body = Array.from({ length: 1000 }, (_, i) => `line ${i}`).join("\n");
    loadLicenses.mockResolvedValue({
      components: [{ ecosystem: "other", name: "big", version: "", license: "MIT", texts: [0] }],
      texts: [body],
    });
    const { findByRole, getByTestId } = render(LicensesDialog, { onclose: () => {} });
    await fireEvent.click(await findByRole("button", { name: /big/ }));
    const blocks = getByTestId("licenses-scroll").querySelectorAll("pre");
    expect(blocks.length).toBeGreaterThan(1);
    expect([...blocks].map((b) => b.textContent).join("\n")).toBe(body);
  });
});
