import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const SRC = join(ROOT, "src");
const MESSAGES = JSON.parse(readFileSync(join(ROOT, "messages", "ja.json"), "utf-8")) as Record<string, string>;

/// i18next がオプションとして扱う名前。埋め込む値の名前には使えない。
const RESERVED = ["lng", "lngs", "ns", "context", "defaultValue", "replace", "returnObjects", "returnDetails", "ordinal", "interpolation", "keySeparator", "nsSeparator", "fallbackLng", "keyPrefix"];
const usesReservedName = (message: string) => [...message.matchAll(/\{\{-?\s*(\w+)/g)].some((x) => RESERVED.includes(x[1]));
const hasPluralSuffix = (key: string) => /_(zero|one|two|few|many|other)$/.test(key);
const passesMessageToHtml = (source: string) => /\{@html[^\n]*\bt\(/.test(source);

const svelteFiles = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? svelteFiles(join(dir, e.name)) : e.name.endsWith(".svelte") ? [join(dir, e.name)] : [],
  );

describe("文言の決まり", () => {
  it("検査そのものが違反を見つける", () => {
    expect(usesReservedName("{{context}}件")).toBe(true);
    expect(hasPluralSuffix("settings_section_other")).toBe(true);
    expect(passesMessageToHtml('<p>{@html t("a")}</p>')).toBe(true);
  });

  it("キーと埋め込む値の名前", () => {
    expect(Object.keys(MESSAGES).filter(hasPluralSuffix)).toEqual([]);
    expect(Object.entries(MESSAGES).filter(([, v]) => usesReservedName(v)).map(([k]) => k)).toEqual([]);
  });

  it("文言を {@html} に渡さない", () => {
    expect(svelteFiles(SRC).filter((f) => passesMessageToHtml(readFileSync(f, "utf-8")))).toEqual([]);
  });
});
