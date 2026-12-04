import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { checkShikiNoticeVersions, fromAndroid, fromCargo, fromNpm, fromPackageDir, mergeBundle } from "./thirdPartyLicenses.ts";

const allowed = new Set(["MIT"]);

describe("fromNpm", () => {
  it("本文がないパッケージは、差し替えがなければ名前を出して失敗する", () => {
    expect(() => fromNpm([{ name: "a", version: "1", identifier: "MIT" }], allowed, {})).toThrow(/a@1/);
  });
  it("差し替えの本文があれば通る", () => {
    expect(fromNpm([{ name: "a", version: "1", identifier: "MIT" }], allowed, { a: "T" })[0].texts).toEqual(["T"]);
  });
  it("許可していない識別子と、識別子がないものは失敗する", () => {
    expect(() => fromNpm([{ name: "g", version: "1", identifier: "GPL-3.0", text: "x" }], allowed, {})).toThrow(/GPL-3\.0/);
    expect(() => fromNpm([{ name: "n", version: "1", text: "x" }], allowed, {})).toThrow(/n@1/);
  });
});

describe("fromPackageDir", () => {
  it("CSS だけで取り込むパッケージも、許可していないライセンスなら失敗する", () => {
    const frontendRoot = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
    expect(() => fromPackageDir(frontendRoot, "tailwindcss", new Set())).toThrow(/tailwindcss/);
    expect(fromPackageDir(frontendRoot, "tailwindcss").license).toBe("MIT");
  });
});

describe("fromCargo", () => {
  const crate = (name: string) => ({ crate: { name, version: "1.0.0", authors: ["A"], repository: "https://r.test" } });
  const json = {
    licenses: [
      { id: "Apache-2.0", text: "AP", used_by: [crate("ring"), crate("tsumugi"), crate("tauri-plugin-haptics")] },
      { id: "ISC", text: "ISC-TEXT", used_by: [crate("ring")] },
      { id: "MPL-2.0", text: "MPL", used_by: [crate("symphonia")] },
    ],
  };
  it("複数のライセンスを持つクレートは、1 件にまとめて全部の本文を持つ", () => {
    const ring = fromCargo(json).find((c) => c.name === "ring")!;
    expect(ring.license).toBe("Apache-2.0 AND ISC");
    expect(ring.texts).toEqual(["AP", "ISC-TEXT"]);
    expect(ring.sourceUrl).toBeUndefined();
  });
  it("MPL-2.0 のクレートには、そのクレート自身のソースの入手先を付ける", () => {
    expect(fromCargo(json).find((c) => c.name === "symphonia")!.sourceUrl).toBe(
      "https://static.crates.io/crates/symphonia/symphonia-1.0.0.crate",
    );
  });
  it("このプロジェクトのクレートは載せない", () => {
    expect(fromCargo(json).map((c) => c.name)).toEqual(["ring", "symphonia"]);
  });
});

describe("fromAndroid", () => {
  it("本文を用意していないライセンスは失敗する", () => {
    expect(() => fromAndroid([{ name: "a:b", license: "EPL-1.0", url: "" }], {})).toThrow(/EPL-1\.0/);
  });
});

describe("mergeBundle", () => {
  it("同じ本文は 1 回だけ持つ", () => {
    const b = mergeBundle([
      { ecosystem: "npm", name: "b", version: "1", license: "MIT", texts: ["SAME\n"] },
      { ecosystem: "npm", name: "a", version: "1", license: "MIT", texts: ["SAME"] },
      { ecosystem: "app", name: "tsumugi", version: "", license: "MIT", texts: ["APP"] },
    ]);
    expect(b.components.map((c) => c.name)).toEqual(["tsumugi", "a", "b"]);
    expect(b.texts).toEqual(["APP", "SAME"]);
    expect(b.components[1].texts).toEqual(b.components[2].texts);
  });
});

describe("licenses/supplement.json", () => {
  const repoRoot = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
  const supplement = JSON.parse(readFileSync(path.join(repoRoot, "licenses", "supplement.json"), "utf8")) as {
    components: { name: string; files: string[] }[];
  };
  // どの収集にも出ないが、配布物に静的にリンクされるもの。
  it.each(["Rust standard library", "Microsoft Edge WebView2 Loader (Windows)"])("%s を載せる", (name) => {
    const c = supplement.components.find((x) => x.name === name);
    expect(c).toBeDefined();
    for (const f of c!.files) expect(existsSync(path.join(repoRoot, f)), f).toBe(true);
  });
});

describe("checkShikiNoticeVersions", () => {
  function frontend(installed: string) {
    const root = mkdtempSync(path.join(os.tmpdir(), "shiki-"));
    const pkg = (name: string, json: object) => {
      mkdirSync(path.join(root, "node_modules", name), { recursive: true });
      writeFileSync(path.join(root, "node_modules", name, "package.json"), JSON.stringify(json));
    };
    pkg("shiki", { version: "4.6.0" });
    pkg("@shikijs/langs", { devDependencies: { "tm-grammars": "^1.32.22" } });
    pkg("@shikijs/themes", { devDependencies: { "tm-themes": "^1.12.12" } });
    pkg("tm-grammars", { version: installed });
    pkg("tm-themes", { version: "1.12.12" });
    return root;
  }
  it("shiki が宣言する版と同じなら通る", () => {
    const root = frontend("1.32.22");
    expect(() => checkShikiNoticeVersions(root)).not.toThrow();
    rmSync(root, { recursive: true });
  });
  it("ずれていたら、合わせるコマンドを示して失敗する", () => {
    const root = frontend("1.33.0");
    expect(() => checkShikiNoticeVersions(root)).toThrow(/pnpm add -D --save-exact tm-grammars@1\.32\.22/);
    rmSync(root, { recursive: true });
  });
});
