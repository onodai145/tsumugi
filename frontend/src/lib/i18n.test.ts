import { describe, expect, it } from "vitest";
import { i18n, t, type MessageKey } from "./i18n";

// 出荷する ja.json に試験用のキーを入れないよう、テストの中で足す。
i18n.addResourceBundle("ja", "translation", { test_probe: "{{value}} と {query}" }, true, true);

describe("t", () => {
  it("初期化を待たずに引ける", () => {
    expect(t("app_name")).toBe("tsumugi");
  });

  it("count を渡しても、複数形のキーがなければ元のキーを使う", () => {
    i18n.addResourceBundle("ja", "translation", { test_count: "{{shown}}件" }, true, true);
    expect(t("test_count" as string as MessageKey, { count: 1, shown: "1" })).toBe("1件");
  });

  it("埋め込む値の HTML・波括弧・$t( は解釈しない", () => {
    const value = "<b>&$t(app_name) {{x}}";
    expect(t("test_probe" as string as MessageKey, { value })).toBe("<b>&$t(app_name) {{x}} と {query}");
  });
});
