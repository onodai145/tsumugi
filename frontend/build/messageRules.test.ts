import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const SRC = join(ROOT, "src");
const MESSAGES = JSON.parse(readFileSync(join(ROOT, "messages", "ja.json"), "utf-8")) as Record<string, string>;

/// i18next がオプションとして扱う名前。埋め込む値の名前には使えない。
const RESERVED = ["lng", "lngs", "ns", "context", "defaultValue", "replace", "returnObjects", "returnDetails", "ordinal", "interpolation", "keySeparator", "nsSeparator", "fallbackLng", "keyPrefix"];
const usesReservedName = (message: string) => [...message.matchAll(/\{\{-?\s*(\w+)/g)].some((x) => RESERVED.includes(x[1]));
const hasPluralSuffix = (key: string) => /_(zero|one|two|few|many|other)$/.test(key);
/// HTML として解釈される書き込み。`t()` はエスケープしないので、使ってよいファイルを限る。
const writesHtml = (source: string) => /\{@html\b|\.(inner|outer)HTML\s*\+?=|\binsertAdjacentHTML\b|\bcreateContextualFragment\b|\bdocument\.write\b/.test(source);
/// 文言を含まない HTML だけを書くファイル(理由を書く)。
const HTML_SINKS: Record<string, string> = {
  "render/CodeBlock.svelte": "Shiki がエスケープして作るコードの HTML",
};

const sourceFiles = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.isDirectory()) return e.name === "node_modules" ? [] : sourceFiles(join(dir, e.name));
    return /\.(ts|svelte)$/.test(e.name) && !/\.(test|d)\.ts$/.test(e.name) ? [join(dir, e.name)] : [];
  });

describe("文言の決まり", () => {
  it("検査そのものが違反を見つける", () => {
    expect(usesReservedName("{{context}}件")).toBe(true);
    expect(hasPluralSuffix("settings_section_other")).toBe(true);
    expect(writesHtml('<p>{@html t("a")}</p>')).toBe(true);
    expect(writesHtml("{@html\n  message}")).toBe(true);
    expect(writesHtml('el.innerHTML = t("a")')).toBe(true);
    expect(writesHtml('el.insertAdjacentHTML("beforeend", s)')).toBe(true);
    expect(writesHtml("const s = el.innerHTML;")).toBe(false);
  });

  it("キーと埋め込む値の名前", () => {
    expect(Object.keys(MESSAGES).filter(hasPluralSuffix)).toEqual([]);
    expect(Object.entries(MESSAGES).filter(([, v]) => usesReservedName(v)).map(([k]) => k)).toEqual([]);
  });

  it("HTML を書き込むのは、許可したファイルだけ", () => {
    const found = sourceFiles(SRC)
      .filter((f) => writesHtml(readFileSync(f, "utf-8")))
      .map((f) => relative(SRC, f).split(sep).join("/"));
    expect(found).toEqual(Object.keys(HTML_SINKS));
  });
});
