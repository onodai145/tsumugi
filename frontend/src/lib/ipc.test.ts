import { describe, expect, it } from "vitest";
import { ForbiddenError, unwrap, unwrapAcc } from "./ipc";

describe("コマンドのエラー", () => {
  const localized = () =>
    Promise.resolve({
      status: "error" as const,
      error: { kind: "localized" as const, message: { code: "translateModelNotReady" as const } },
    });

  it("コードで届くエラーは、翻訳した文言とコードの両方を持つ", async () => {
    const expected = { code: "translateModelNotReady", message: expect.stringContaining("PLaMo のモデル") };
    await expect(unwrap(localized())).rejects.toMatchObject(expected);
    await expect(unwrapAcc("acc1", localized())).rejects.toMatchObject(expected);
  });

  it("コードを持たないエラーは code が無い", async () => {
    const forbidden = Promise.resolve({ status: "error" as const, error: { kind: "forbidden" as const, message: "nope" } });
    const e = await unwrapAcc("acc1", forbidden).catch((x: unknown) => x);
    expect(e).toBeInstanceOf(ForbiddenError);
    expect((e as ForbiddenError).code).toBeUndefined();
  });
});
