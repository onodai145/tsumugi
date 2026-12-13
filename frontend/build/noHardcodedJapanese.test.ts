import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { parse } from "svelte/compiler";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import { PENDING, PERMANENT } from "./japaneseAllowlist.ts";

const SRC = join(dirname(fileURLToPath(import.meta.url)), "..", "src");
/// かな、漢字に加えて、句読点・括弧などの記号と全角の英数も数える。
const JAPANESE = /[\u3000-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uff00-\uffef]/;
const SKIP_DIRS = ["bindings", "i18n", "node_modules"];

function sourceFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.isDirectory()) return SKIP_DIRS.includes(e.name) ? [] : sourceFiles(join(dir, e.name));
    return /\.(ts|svelte|json)$/.test(e.name) && !/\.(test|d)\.ts$/.test(e.name) ? [join(dir, e.name)] : [];
  });
}

/// TypeScript の文字列・テンプレート・正規表現(コメントは含まない)。
function tsLiterals(source: string): string[] {
  const out: string[] = [];
  const visit = (node: ts.Node) => {
    if (ts.isStringLiteralLike(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node) || ts.isRegularExpressionLiteral(node))
      out.push(node.text);
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile("a.ts", source, ts.ScriptTarget.Latest, true));
  return out;
}

/// Svelte の地の文と、式の中の文字列(コメントは含まない)。
function svelteLiterals(source: string): string[] {
  const out: string[] = [];
  const visit = (node: unknown): void => {
    if (Array.isArray(node)) return node.forEach(visit);
    if (!node || typeof node !== "object") return;
    const n = node as Record<string, unknown>;
    if (n.type === "Text") out.push(String(n.data));
    if (n.type === "Literal" && typeof n.value === "string") out.push(n.value);
    if (n.type === "Literal" && n.regex) out.push((n.regex as { pattern: string }).pattern);
    if (n.type === "TemplateElement") out.push((n.value as { raw: string }).raw);
    for (const [key, value] of Object.entries(n)) {
      if (!["leadingComments", "trailingComments", "comments", "parent"].includes(key)) visit(value);
    }
  };
  visit(parse(source, { modern: true }));
  return out;
}

/// JSON の文字列(キーと値)。
function jsonLiterals(source: string): string[] {
  const out: string[] = [];
  const visit = (node: unknown): void => {
    if (typeof node === "string") out.push(node);
    else if (node && typeof node === "object") {
      for (const [key, value] of Object.entries(node)) {
        out.push(key);
        visit(value);
      }
    }
  };
  visit(JSON.parse(source));
  return out;
}

function hasJapanese(path: string): boolean {
  const source = readFileSync(path, "utf-8");
  const read = path.endsWith(".svelte") ? svelteLiterals : path.endsWith(".json") ? jsonLiterals : tsLiterals;
  const literals = read(source);
  return literals.some((s) => JAPANESE.test(s));
}

describe("日本語の直書き", () => {
  const found = sourceFiles(SRC)
    .filter(hasJapanese)
    .map((p) => relative(SRC, p).split(sep).join("/"))
    .sort();
  const allowed = [...Object.keys(PERMANENT), ...PENDING];

  it("許可リストにないファイルには日本語がない", () => {
    expect(found.filter((f) => !allowed.includes(f))).toEqual([]);
  });

  it("許可リストに、もう日本語がないファイルが残っていない", () => {
    expect(allowed.filter((f) => !found.includes(f))).toEqual([]);
  });

  it("句読点と全角の記号も数える", () => {
    for (const s of ["、", "。", "（", "）", "：", "！", "〜", "㐂"]) expect(JAPANESE.test(s), s).toBe(true);
    expect(JAPANESE.test("a, b (c) … —")).toBe(false);
  });

  it("JSON の文字列も数える", () => {
    expect(jsonLiterals('{"a":[{"label":"ジングル","n":1}]}').some((s) => JAPANESE.test(s))).toBe(true);
  });

  it("コメントは数えない", () => {
    expect(tsLiterals("// 日本語\n/* 日本語 */ const a = 'x';").some((s) => JAPANESE.test(s))).toBe(false);
    expect(svelteLiterals("<!-- 日本語 -->\n<p>x</p>").some((s) => JAPANESE.test(s))).toBe(false);
    expect(svelteLiterals("<p>日本語</p>").some((s) => JAPANESE.test(s))).toBe(true);
  });
});
