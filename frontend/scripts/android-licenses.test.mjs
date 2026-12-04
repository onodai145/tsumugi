import { describe, expect, it } from "vitest";
import { convert } from "./android-licenses.mjs";

const art = (groupId, artifactId, ids, url = "https://example.test") => ({
  groupId, artifactId, version: "1.0", scm: { url },
  ...(ids.length ? { spdxLicenses: ids.map((identifier) => ({ identifier })) } : {}),
});

describe("convert", () => {
  it("名前の順に並べ、バージョンを持たない", () => {
    expect(convert([art("b", "y", ["Apache-2.0"]), art("a", "x", ["Apache-2.0"])])).toEqual([
      { name: "a:x", license: "Apache-2.0", url: "https://example.test" },
      { name: "b:y", license: "Apache-2.0", url: "https://example.test" },
    ]);
  });
  it("POM に記載がない rustls-platform-verifier は、本体のライセンスを使う", () => {
    expect(convert([art("org.rustls", "rustls-platform-verifier", [], "")])[0].license).toBe("Apache-2.0 OR MIT");
  });
  it("ライセンスが分からない部品があれば失敗する", () => {
    expect(() => convert([art("x", "y", [])])).toThrow(/x:y/);
  });
  it("成果物に付属する NOTICE を、該当する項目に入れる", () => {
    const list = convert([art("a", "x", ["Apache-2.0"]), art("b", "y", ["Apache-2.0"])], { "b:y": "NOTICE-BODY" });
    expect(list[0]).not.toHaveProperty("notice");
    expect(list[1].notice).toBe("NOTICE-BODY");
  });
  it("一覧にない部品の NOTICE があれば失敗する", () => {
    expect(() => convert([art("a", "x", ["Apache-2.0"])], { "c:z": "N" })).toThrow(/c:z/);
  });
});
