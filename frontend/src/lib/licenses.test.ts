import { describe, expect, it, vi } from "vitest";
import { loadLicenses } from "./licenses";

const respond = (body: string, status = 200) => vi.fn().mockResolvedValue(new Response(body, { status }));

describe("loadLicenses", () => {
  it("通知を返す", async () => {
    expect(await loadLicenses(respond('{"components":[],"texts":[]}'))).toEqual({ components: [], texts: [] });
  });
  it("ファイルがなくて index.html が返る場合は null", async () => {
    expect(await loadLicenses(respond("<!doctype html><html></html>"))).toBeNull();
  });
  it("404 は null", async () => {
    expect(await loadLicenses(respond("", 404))).toBeNull();
  });
  it("ほかの失敗は例外", async () => {
    await expect(loadLicenses(respond("", 500))).rejects.toThrow("500");
  });
});
