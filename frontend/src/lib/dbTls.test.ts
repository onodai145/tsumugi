import { describe, expect, it } from "vitest";
import { DB_TLS_MODES, dbErrorLabel, isTlsError, isVerifyMode, withDbTlsDefaults } from "./dbTls";

describe("withDbTlsDefaults", () => {
  it("tls が無い・空なら、検証なし(prefer)+ CA なし", () => {
    expect(withDbTlsDefaults(undefined)).toEqual({ mode: "prefer", caPem: "" });
    expect(withDbTlsDefaults({})).toEqual({ mode: "prefer", caPem: "" });
    expect(withDbTlsDefaults({ mode: "require", caPem: null })).toEqual({ mode: "require", caPem: "" });
  });

  it("指定された値はそのまま使う", () => {
    expect(withDbTlsDefaults({ mode: "verifyFull", caPem: "PEM" })).toEqual({
      mode: "verifyFull",
      caPem: "PEM",
    });
  });
});

describe("isVerifyMode", () => {
  it("検証系の 2 つだけ true", () => {
    expect(isVerifyMode("prefer")).toBe(false);
    expect(isVerifyMode("require")).toBe(false);
    expect(isVerifyMode("verifyCa")).toBe(true);
    expect(isVerifyMode("verifyFull")).toBe(true);
  });
});

describe("isTlsError", () => {
  it("Rust が付ける印 `TLS error:` を含むときだけ true", () => {
    expect(isTlsError("failed to connect to Postgres: db error: TLS error: bad certificate")).toBe(true);
    expect(isTlsError("failed to connect to Postgres: db error: database error: pool timed out")).toBe(false);
    expect(isTlsError("")).toBe(false);
  });
});

describe("DB_TLS_MODES", () => {
  it("4 つのモードが、既定(prefer)を先頭にして並ぶ", () => {
    expect(DB_TLS_MODES.map((m) => m.value)).toEqual(["prefer", "require", "verifyCa", "verifyFull"]);
    for (const m of DB_TLS_MODES) {
      expect(m.label().length).toBeGreaterThan(0);
      expect(m.description().length).toBeGreaterThan(0);
    }
  });
});

describe("dbErrorLabel", () => {
  it("TLS の失敗は、検証以外(サーバーが TLS を断った場合など)も含めて「TLS の接続に失敗しました」", () => {
    expect(
      dbErrorLabel("failed to connect to Postgres: db error: TLS error: invalid peer certificate: UnknownIssuer"),
    ).toBe("TLS の接続に失敗しました");
    expect(
      dbErrorLabel("failed to connect to Postgres: db error: TLS error: server does not support TLS"),
    ).toBe("TLS の接続に失敗しました");
  });

  it("接続を試す前に弾いた入力の誤り(CA の PEM など)は「入力内容を確認してください」", () => {
    expect(dbErrorLabel("invalid: invalid CA certificate (PEM): section end missing")).toBe(
      "入力内容を確認してください",
    );
    expect(dbErrorLabel("invalid: CA certificate (PEM) must not contain a private key")).toBe(
      "入力内容を確認してください",
    );
  });

  it("それ以外は「接続に失敗しました」", () => {
    expect(dbErrorLabel("failed to connect to Postgres: db error: database error: pool timed out")).toBe(
      "接続に失敗しました",
    );
    expect(dbErrorLabel("password is required for Postgres backend")).toBe("接続に失敗しました");
  });
});
