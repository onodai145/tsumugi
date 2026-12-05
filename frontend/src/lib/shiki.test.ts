import { describe, expect, it } from "vitest";
import { BUNDLED_LANGS, highlightCode } from "./shiki";
import { BUNDLED_SHIKI_THEMES } from "./shikiThemeList";

describe("highlightCode", () => {
  // 言語未指定・非対応言語は shiki 組み込みの特殊言語 "text" にフォールバックし、
  // 独自の plainHtml() （shiki-plain）ではなく shiki 経由のテーマ付き出力になる（Issue #229）。
  it("言語未指定でも shiki-plain ではなく shiki のテーマ付き出力になる", async () => {
    const html = await highlightCode("no lang here", null, "auto", []);
    expect(html).not.toContain("shiki-plain");
    expect(html).toContain("shiki");
  });

  it("BUNDLED_LANGS に無い言語でも shiki-plain ではなく shiki のテーマ付き出力になる", async () => {
    const html = await highlightCode("some code", "brainfuck", "auto", []);
    expect(html).not.toContain("shiki-plain");
    expect(html).toContain("shiki");
  });

  it("対応言語では引き続きシンタックスハイライトされる", async () => {
    const html = await highlightCode("const x = 1;", "javascript", "auto", []);
    expect(html).not.toContain("shiki-plain");
    expect(html).toContain("shiki");
  });
});

// 読み込み方(全部入りか個別か)を変えても、対応する言語とテーマが変わらないことを固定する(Issue #747)。
const SNIPPETS: Record<string, string> = {
  typescript: 'const a: string = "x"; // c', tsx: 'const a = <div id="x">{1}</div>; // c',
  javascript: 'const a = "x"; // c', jsx: 'const a = <div id="x">{1}</div>; // c',
  rust: 'fn main() { let a = "x"; } // c', bash: 'if [ -n "$a" ]; then echo "x"; fi # c',
  json: '{"a": 1, "b": "x"}', yaml: 'a: "x" # c', toml: 'a = "x" # c', python: 'def f(): return "x"  # c',
  go: 'func main() { a := "x" } // c', sql: "SELECT a FROM t WHERE b = 'x' -- c", markdown: "# title\n\n`code` **bold**",
  html: '<a href="x">t</a><!-- c -->', css: 'a { color: red; } /* c */',
};
const ALIASES: Record<string, string> = { ts: "typescript", js: "javascript", py: "python", rs: "rust", sh: "bash", md: "markdown", yml: "yaml" };

describe("対応する言語とテーマ", () => {
  it.each([...BUNDLED_LANGS])("%s は構文で色分けされる", async (lang) => {
    const html = await highlightCode(SNIPPETS[ALIASES[lang] ?? lang], lang, "auto", []);
    expect(new Set(html.match(/--shiki-light:#[0-9A-Fa-f]+/g)).size).toBeGreaterThan(1);
  });

  it.each(BUNDLED_SHIKI_THEMES.map((t) => t.id))("テーマ %s を適用できる", async (id) => {
    const html = await highlightCode("const a = 1;", "javascript", `shiki:${id}`, []);
    expect(html).toContain(`class="shiki ${id}"`);
  });
});
