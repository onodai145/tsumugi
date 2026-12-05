// shiki によるコードブロックのシンタックスハイライト（Issue #118）。
// ハイライタはモジュールスカラーのシングルトンとして遅延生成する
// （マルチカラムで多数のノートが同時描画されるため、1インスタンスを使い回す）。
// `shiki`(全部入り)は読み込まない。使わない文法とテーマ(GPL のものを含む)まで成果物に入るため、
// 使うものだけを個別に読み込む(Issue #747)。足すときは、ライセンスの検査(build/thirdPartyLicenses.ts)を通す。
import { createHighlighterCore, createCssVariablesTheme } from "shiki/core";
import type { HighlighterCore, LanguageInput, ThemeInput } from "shiki/core";
import { createJavaScriptRegexEngine } from "@shikijs/engine-javascript";
import type { CustomSyntaxTheme } from "../bindings/tauri.gen";

export const BUNDLED_LANGS = [
  "typescript",
  "tsx",
  "javascript",
  "jsx",
  "rust",
  "bash",
  "json",
  "yaml",
  "toml",
  "python",
  "go",
  "sql",
  "markdown",
  "html",
  "css",
  "ts",
  "js",
  "py",
  "rs",
  "sh",
  "md",
  "yml",
] as const;

type LangLoader = Extract<LanguageInput, () => unknown>;

const typescript: LangLoader = () => import("@shikijs/langs/typescript");
const javascript: LangLoader = () => import("@shikijs/langs/javascript");
const rust: LangLoader = () => import("@shikijs/langs/rust");
const bash: LangLoader = () => import("@shikijs/langs/shellscript");
const yaml: LangLoader = () => import("@shikijs/langs/yaml");
const python: LangLoader = () => import("@shikijs/langs/python");
const markdown: LangLoader = () => import("@shikijs/langs/markdown");

// 別名は、本体の文法を読み込むと登録される。
const LANG_LOADERS: Record<(typeof BUNDLED_LANGS)[number], LangLoader> = {
  typescript,
  tsx: () => import("@shikijs/langs/tsx"),
  javascript,
  jsx: () => import("@shikijs/langs/jsx"),
  rust,
  bash,
  json: () => import("@shikijs/langs/json"),
  yaml,
  toml: () => import("@shikijs/langs/toml"),
  python,
  go: () => import("@shikijs/langs/go"),
  sql: () => import("@shikijs/langs/sql"),
  markdown,
  html: () => import("@shikijs/langs/html"),
  css: () => import("@shikijs/langs/css"),
  ts: typescript,
  js: javascript,
  py: python,
  rs: rust,
  sh: bash,
  md: markdown,
  yml: yaml,
};

// 設定で選べるテーマ(shikiThemeList.ts)。キーがそろっていることは、テストで確かめる。
const THEME_LOADERS: Record<string, ThemeInput> = {
  "github-dark": () => import("@shikijs/themes/github-dark"),
  "github-light": () => import("@shikijs/themes/github-light"),
  dracula: () => import("@shikijs/themes/dracula"),
  nord: () => import("@shikijs/themes/nord"),
  "one-dark-pro": () => import("@shikijs/themes/one-dark-pro"),
  monokai: () => import("@shikijs/themes/monokai"),
  "solarized-dark": () => import("@shikijs/themes/solarized-dark"),
  "solarized-light": () => import("@shikijs/themes/solarized-light"),
  "tokyo-night": () => import("@shikijs/themes/tokyo-night"),
  "catppuccin-mocha": () => import("@shikijs/themes/catppuccin-mocha"),
  "catppuccin-latte": () => import("@shikijs/themes/catppuccin-latte"),
  "min-dark": () => import("@shikijs/themes/min-dark"),
  "min-light": () => import("@shikijs/themes/min-light"),
};


const AUTO_LIGHT_THEME = "github-light";
const AUTO_DARK_THEME = "github-dark";
// shikiに "css-variables" という同梱テーマは存在しない（shiki 4.3.1で確認済み、Task 1参照）。
// createCssVariablesTheme() で --shiki-token-* を出力するテーマオブジェクトを1つ作り、
// codeToHtml() の theme に登録名ではなく直接渡す（値はユーザーごとに変わらず、
// 実際の色は lib/theme.ts が <html> に設定する --shiki-token-* 側で決まるため使い回せる）。
const CSS_VARIABLES_THEME = createCssVariablesTheme({ name: "css-variables", variablePrefix: "--shiki-" });

let highlighterPromise: Promise<HighlighterCore> | null = null;

function getHighlighter() {
  if (!highlighterPromise) {
    highlighterPromise = createHighlighterCore({
      themes: [THEME_LOADERS[AUTO_LIGHT_THEME], THEME_LOADERS[AUTO_DARK_THEME]],
      langs: [],
      engine: createJavaScriptRegexEngine(),
    });
  }
  return highlighterPromise;
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function plainHtml(code: string): string {
  return `<pre class="shiki-plain"><code>${escapeHtml(code)}</code></pre>`;
}

/// customSyntaxThemes から id を引いて --shiki-token-* を <html> に反映するのは
/// lib/theme.ts の applySyntaxTheme() の責務。ここではハイライト結果HTMLの生成のみ行う。
export async function highlightCode(
  code: string,
  lang: string | null,
  themeSelection: string,
  _customSyntaxThemes: CustomSyntaxTheme[],
): Promise<string> {
  const normalizedLang = (lang ?? "").toLowerCase();
  const isBundled = BUNDLED_LANGS.includes(normalizedLang as (typeof BUNDLED_LANGS)[number]);
  // 言語未指定・非対応言語は shiki 組み込みの特殊言語 "text"（isPlainLang、文法ロード不要）に
  // フォールバックする（Issue #229）。構文強調はされないが、独自の plainHtml() と違い
  // shiki の codeToHtml() を通るためテーマの背景色等は他のコードブロックと統一される。
  const effectiveLang = isBundled ? normalizedLang : "text";
  try {
    const highlighter = await getHighlighter();
    if (isBundled) {
      const loadedLangs = highlighter.getLoadedLanguages();
      if (!loadedLangs.includes(normalizedLang)) {
        await highlighter.loadLanguage(LANG_LOADERS[normalizedLang as (typeof BUNDLED_LANGS)[number]]);
      }
    }

    if (themeSelection === "auto") {
      return highlighter.codeToHtml(code, {
        lang: effectiveLang,
        themes: { light: AUTO_LIGHT_THEME, dark: AUTO_DARK_THEME },
        defaultColor: false,
      });
    }
    if (themeSelection.startsWith("custom:")) {
      return highlighter.codeToHtml(code, { lang: effectiveLang, theme: CSS_VARIABLES_THEME });
    }
    if (themeSelection.startsWith("shiki:")) {
      const themeId = themeSelection.slice("shiki:".length);
      const loadedThemes = highlighter.getLoadedThemes();
      if (!loadedThemes.includes(themeId)) {
        const loader = THEME_LOADERS[themeId];
        // 一覧にないテーマ(古い設定など)は、下の catch で素の表示にする(全部入りでも、存在しない名前は同じ扱い)。
        if (!loader) throw new Error(`unknown theme: ${themeId}`);
        await highlighter.loadTheme(loader);
      }
      return highlighter.codeToHtml(code, { lang: effectiveLang, theme: themeId });
    }
    // 未知の themeSelection 値（旧データ等）は auto 相当にフォールバック
    return highlighter.codeToHtml(code, {
      lang: effectiveLang,
      themes: { light: AUTO_LIGHT_THEME, dark: AUTO_DARK_THEME },
      defaultColor: false,
    });
  } catch {
    return plainHtml(code);
  }
}
