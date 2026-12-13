import { describe, expect, it } from "vitest";
import type { SearchEntry } from "./searchIndex";
import { normalizeQuery, searchSettings } from "./search";

const INDEX: readonly SearchEntry[] = [
  { section: "layout", fieldLabel: () => "UIモード", anchorId: "field-layout-ui-mode" },
  { section: "appearance", fieldLabel: () => "UIスケール(%)", anchorId: "field-appearance-ui-scale", desktopOnly: true },
  { section: "appearance", fieldLabel: () => "プリセットテーマ", anchorId: "field-appearance-presets" },
  { section: "background", fieldLabel: () => "背景メディア（画像/動画）", anchorId: "field-background-media" },
  { section: "background", fieldLabel: () => "基準点", anchorId: "field-background-media" },
  { section: "mute", fieldLabel: () => "NGワード", anchorId: "field-mute-words" },
  { section: "mcp", fieldLabel: () => "ポート(1024〜65535)", anchorId: "field-mcp-port" },
];
const all = () => true;

describe("normalizeQuery", () => {
  it("全角英数を半角にし、大文字小文字と前後の空白を無視する", () => {
    expect(normalizeQuery("  ＮＧ ")).toBe("ng");
    expect(normalizeQuery("UI")).toBe("ui");
  });
});

describe("searchSettings", () => {
  it("空・空白だけの入力は結果なし(通常のナビのまま)", () => {
    expect(searchSettings(INDEX, "", all)).toEqual([]);
    expect(searchSettings(INDEX, "   　 ", all)).toEqual([]);
  });

  it("項目名の部分一致で、インデックス順に返す", () => {
    expect(searchSettings(INDEX, "テーマ", all).map((e) => e.fieldLabel())).toEqual(["プリセットテーマ"]);
  });

  it("セクション名にも一致する(背景 → 背景セクションの全項目)", () => {
    expect(searchSettings(INDEX, "背景", all).map((e) => e.fieldLabel())).toEqual(["背景メディア（画像/動画）", "基準点"]);
  });

  it("大文字小文字・全角半角を区別しない", () => {
    expect(searchSettings(INDEX, "ui", all).map((e) => e.fieldLabel())).toEqual(["UIモード", "UIスケール(%)"]);
    expect(searchSettings(INDEX, "ＮＧ", all).map((e) => e.fieldLabel())).toEqual(["NGワード"]);
  });

  it("空白で区切った複数語は AND(セクション名 + 項目名)", () => {
    expect(searchSettings(INDEX, "外観 UI", all).map((e) => e.fieldLabel())).toEqual(["UIスケール(%)"]);
    expect(searchSettings(INDEX, "レイアウト 基準点", all)).toEqual([]);
  });

  it("正規表現の記号を含む入力でも例外を出さず、文字どおりに一致する", () => {
    // NFKC で全角括弧も半角になるので、全角括弧を含む項目名・セクション名(NG（ミュート）)にも一致する。
    expect(searchSettings(INDEX, "(", all).map((e) => e.fieldLabel())).toEqual([
      "UIスケール(%)",
      "背景メディア（画像/動画）",
      "NGワード",
      "ポート(1024〜65535)",
    ]);
    for (const q of ["[", "\\", ".*", "(?", "+"]) {
      expect(() => searchSettings(INDEX, q, all)).not.toThrow();
    }
    expect(searchSettings(INDEX, ".*", all)).toEqual([]);
  });

  it("isVisible が false の項目は結果に出さない", () => {
    const visible = (e: SearchEntry) => e.section !== "mcp" && !e.desktopOnly;
    expect(searchSettings(INDEX, "ポート", visible)).toEqual([]);
    expect(searchSettings(INDEX, "スケール", visible)).toEqual([]);
  });

  it("一致しなければ空配列", () => {
    expect(searchSettings(INDEX, "存在しない項目", all)).toEqual([]);
  });
});
