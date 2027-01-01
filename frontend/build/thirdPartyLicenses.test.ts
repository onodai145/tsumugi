import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  checkShikiNoticeVersions, fromAndroid, fromCargo, fromNpm, fromPackageDir, mergeBundle, packageDirs, readLicenseFiles,
  shikiModules, shikiNotices,
} from "./thirdPartyLicenses.ts";

const allowed = new Set(["MIT"]);
const frontendRoot = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

/** ファイル名と中身から、一時のパッケージのディレクトリを作る。 */
function packageDir(files: Record<string, string>): string {
  const dir = mkdtempSync(path.join(os.tmpdir(), "pkg-"));
  for (const [name, body] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
    writeFileSync(path.join(dir, name), body);
  }
  return dir;
}

describe("readLicenseFiles", () => {
  it("ライセンス・通知・著作権のファイルを、名前順に全部読む", () => {
    const dir = packageDir({
      "LICENSE-MIT": "mit", "LICENSE-APACHE": "apache", NOTICE: "notice", "COPYING": "copying",
      "COPYRIGHT-RUST.txt": "copyright", "UNLICENSE": "unlicense", "MIT-License.txt": "mit2", "LICENCE.md": "licence",
      "LICENSES/BSD.txt": "bsd",
      "README.md": "x", "license.rs": "x", "copyright.json": "x", "src/LICENSE": "x",
    });
    expect(readLicenseFiles(dir).sort()).toEqual(
      ["apache", "bsd", "copying", "copyright", "licence", "mit", "mit2", "notice", "unlicense"],
    );
    rmSync(dir, { recursive: true });
  });
  it("SPDX のメタ情報は本文として数えない", () => {
    const dir = packageDir({ "LICENSE.spdx": "SPDXVersion: SPDX-2.1" });
    expect(readLicenseFiles(dir)).toEqual([]);
    rmSync(dir, { recursive: true });
  });
  it("THIRDPARTYNOTICES のような名前の表示も読む", () => {
    const dir = packageDir({ THIRDPARTYNOTICES: "t", "third-party-notices.txt": "u" });
    expect(readLicenseFiles(dir).sort()).toEqual(["t", "u"]);
    rmSync(dir, { recursive: true });
  });
  it("LICENSES/ 以外の、名前が当てはまるディレクトリの中は読まない", () => {
    const dir = packageDir({ "license-checker/data.txt": "x", "LICENSES/MIT.txt": "mit", "LICENSES/gen.js": "x", "LICENSES/sub/deep.txt": "x" });
    expect(readLicenseFiles(dir)).toEqual(["mit"]);
    rmSync(dir, { recursive: true });
  });
  it("壊れたシンボリックリンクは読み飛ばす", () => {
    const dir = packageDir({ LICENSE: "main" });
    symlinkSync(path.join(dir, "missing"), path.join(dir, "LICENSE-MIT"));
    expect(readLicenseFiles(dir)).toEqual(["main"]);
    rmSync(dir, { recursive: true });
  });
  it("Cargo の license-file が指すファイルも含め、重ねては読まない", () => {
    const dir = packageDir({ "docs/terms.txt": "terms", LICENSE: "main" });
    expect(readLicenseFiles(dir, "docs/terms.txt")).toEqual(["main", "terms"]);
    expect(readLicenseFiles(dir, "LICENSE")).toEqual(["main"]);
    rmSync(dir, { recursive: true });
  });
});

describe("fromNpm", () => {
  const entry = { name: "a", version: "1", identifier: "MIT", text: "VITE-TEXT" };
  it("本文はパッケージのファイル全部で、差し替えより優先する", () => {
    expect(fromNpm([entry], allowed, () => ["F1", "F2"], { a: "OVERRIDE" })[0].texts).toEqual(["F1", "F2"]);
  });
  it("ファイルがなければ差し替えを使う", () => {
    expect(fromNpm([entry], allowed, () => [], { a: "OVERRIDE" })[0].texts).toEqual(["OVERRIDE"]);
  });
  it("ファイルも差し替えもなければ、名前を出して失敗する", () => {
    expect(() => fromNpm([entry], allowed, () => [], {})).toThrow(/a@1.*npmTextOverrides/);
  });
  it("許可していない識別子と、識別子がないものは失敗する", () => {
    expect(() => fromNpm([{ ...entry, identifier: "GPL-3.0" }], allowed, () => ["x"], {})).toThrow(/GPL-3\.0/);
    expect(() => fromNpm([{ name: "n", version: "1" }], allowed, () => ["x"], {})).toThrow(/n@1/);
  });
});

describe("packageDirs", () => {
  // pnpm のディレクトリ名の付け方に頼らず、バンドルに入ったモジュールの実パスから求める。
  it("モジュールの上にある、名前を持つ package.json のディレクトリを返す", () => {
    const root = packageDir({
      "node_modules/.store/xx-hash/node_modules/@a/b/package.json": '{"name":"@a/b","version":"1.2.3"}',
      "node_modules/.store/xx-hash/node_modules/@a/b/dist/esm/package.json": '{"type":"module"}',
      "node_modules/.store/xx-hash/node_modules/@a/b/dist/esm/index.js": "",
      "node_modules/c/package.json": '{"name":"c"}',
      "node_modules/c/index.js": "",
      "src/main.ts": "",
    });
    const at = (p: string) => path.join(root, p);
    const dirs = packageDirs([
      at("node_modules/.store/xx-hash/node_modules/@a/b/dist/esm/index.js") + "?v=1",
      at("node_modules/c/index.js"),
      at("src/main.ts"),
      "\0virtual:x",
    ]);
    expect([...dirs]).toEqual([
      ["@a/b@1.2.3", at("node_modules/.store/xx-hash/node_modules/@a/b")],
      ["c@0.0.0", at("node_modules/c")],
    ]);
    rmSync(root, { recursive: true });
  });
});

describe("fromPackageDir", () => {
  it("CSS だけで取り込むパッケージも、許可していないライセンスなら失敗する", () => {
    expect(() => fromPackageDir(frontendRoot, "tailwindcss", new Set())).toThrow(/tailwindcss/);
    expect(fromPackageDir(frontendRoot, "tailwindcss").license).toBe("MIT");
  });
});

describe("fromCargo", () => {
  const crate = (name: string, license: string, repository = "https://r.test/" + name) => ({
    crate: { name, version: "1.0.0", license, authors: ["A"], repository, manifest_path: `/crates/${name}/Cargo.toml` },
  });
  const json = {
    licenses: [
      { id: "Apache-2.0", text: "GENERIC", used_by: [crate("ring", "Apache-2.0 AND ISC"), crate("tsumugi", "MIT"), crate("tauri-plugin-haptics", "MIT"), crate("tauri-plugin-os-tts", "MIT")] },
      { id: "ISC", text: "GENERIC", used_by: [crate("ring", "Apache-2.0 AND ISC")] },
      { id: "MPL-2.0", text: "GENERIC", used_by: [crate("symphonia", "MPL-2.0")] },
    ],
  };
  const files = (dir: string) => (dir.endsWith("ring") ? ["R1", "R2"] : []);
  const overrides = { "https://r.test/symphonia": ["MPL-FROM-REPO"] };

  it("本文はパッケージのファイルで、cargo-about の本文は使わない", () => {
    const ring = fromCargo(json, overrides, files).find((c) => c.name === "ring")!;
    expect(ring.license).toBe("Apache-2.0 AND ISC");
    expect(ring.texts).toEqual(["R1", "R2"]);
    expect(ring.sourceUrl).toBeUndefined();
  });
  it("ファイルがなければ、リポジトリ単位の差し替えを使う。MPL のソースの入手先を付ける", () => {
    const symphonia = fromCargo(json, overrides, files).find((c) => c.name === "symphonia")!;
    expect(symphonia.texts).toEqual(["MPL-FROM-REPO"]);
    expect(symphonia.sourceUrl).toBe("https://static.crates.io/crates/symphonia/symphonia-1.0.0.crate");
  });
  it("ファイルも差し替えもなければ、クレートとリポジトリを出して失敗する", () => {
    expect(() => fromCargo(json, {}, files)).toThrow(/symphonia@1\.0\.0.*https:\/\/r\.test\/symphonia.*rustTextOverrides/);
  });
  it("このプロジェクトのクレートは載せない", () => {
    expect(fromCargo(json, overrides, files).map((c) => c.name)).toEqual(["ring", "symphonia"]);
  });
});

describe("fromAndroid", () => {
  it("NOTICE があれば、ライセンスの本文に続けて載せる", () => {
    const [c] = fromAndroid([{ name: "a:b", license: "Apache-2.0", url: "", notice: "N" }], { "Apache-2.0": "AP" });
    expect(c.texts).toEqual(["AP", "N"]);
  });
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
    rustTextOverrides: Record<string, string[]>;
  };
  it("Rust の差し替えのファイルが全部ある", () => {
    const files = Object.values(supplement.rustTextOverrides).flat();
    expect(files.length).toBeGreaterThan(0);
    for (const f of files) expect(existsSync(path.join(repoRoot, f)), f).toBe(true);
  });
  it.each([
    "fiat-crypto (ring)", "once_cell polyfill (ring)", "Unicode data tables (regex-syntax)", "Wayland protocol definitions",
  ])("クレートの下位ディレクトリの表示 %s を載せる", (name) => {
    const c = supplement.components.find((x) => x.name === name);
    expect(c).toBeDefined();
    for (const f of c!.files) expect(existsSync(path.join(repoRoot, f)), f).toBe(true);
  });
  // クレートの直下にない取り込みの本文は、パッケージのファイルからは読めない。
  it("llama.cpp 本体(ggml authors)の表示を載せる", () => {
    const c = supplement.components.find((x) => x.name === "llama.cpp and ggml");
    expect(c).toBeDefined();
    expect(c!.files.map((f) => readFileSync(path.join(repoRoot, f), "utf8")).join("")).toContain("The ggml authors");
  });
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
  it("バンドルされるのは直接の依存なので、shiki の隣ではなく直接の依存の版と比べる", () => {
    const root = frontend("1.32.22");
    // shiki の実体を別の場所に置き、その隣に古い版を宣言する @shikijs を置く。
    const store = path.join(root, "store", "node_modules");
    for (const [name, json] of [
      ["shiki", { version: "4.0.0" }],
      ["@shikijs/langs", { devDependencies: { "tm-grammars": "^1.0.0" } }],
      ["@shikijs/themes", { devDependencies: { "tm-themes": "^1.0.0" } }],
    ] as const) {
      mkdirSync(path.join(store, name), { recursive: true });
      writeFileSync(path.join(store, name, "package.json"), JSON.stringify(json));
    }
    rmSync(path.join(root, "node_modules", "shiki"), { recursive: true });
    symlinkSync(path.join(store, "shiki"), path.join(root, "node_modules", "shiki"), "dir");
    expect(() => checkShikiNoticeVersions(root)).not.toThrow();
    rmSync(root, { recursive: true });
  });
  it("ずれていたら、合わせるコマンドを示して失敗する", () => {
    const root = frontend("1.33.0");
    expect(() => checkShikiNoticeVersions(root)).toThrow(/pnpm add -D --save-exact tm-grammars@1\.32\.22/);
    rmSync(root, { recursive: true });
  });
});

describe("shikiModules", () => {
  it("バンドルに入った文法とテーマの名前を、モジュール ID から集める", () => {
    expect(shikiModules([
      "/x/node_modules/.pnpm/@shikijs+langs@4.6.0/node_modules/@shikijs/langs/dist/rust.mjs",
      "C:\\x\\node_modules\\@shikijs\\themes\\dist\\nord.mjs",
      "/x/node_modules/@shikijs/langs/dist/rust.mjs",
      "/x/node_modules/@shikijs/core/dist/index.mjs",
    ])).toEqual({ langs: ["rust"], themes: ["nord"] });
  });
});

describe("shikiNotices", () => {
  const block = (files: string, spdx: string, body: string) =>
    `Files:   ${files}\nLicense: https://l.test/LICENSE\nSPDX:    ${spdx}\n${"-".repeat(105)}\n${body}`;
  const notice = ["preamble", block("a.json, b.json", "MIT", "MIT-BODY"), block("g.json", "GPL-3.0", "GPL-BODY")]
    .join(`\n${"=".repeat(105)}\n`);

  it("入る分の表示だけを返す(まとめて書かれた項目も読む)", () => {
    expect(shikiNotices("grammar", ["b"], notice, {})).toEqual([
      { ecosystem: "other", name: "Shiki grammar: b", version: "", license: "MIT", texts: ["MIT-BODY"], url: "https://l.test/LICENSE" },
    ]);
  });
  it("許可していないライセンスの文法が入ったら、名前を出して失敗する", () => {
    expect(() => shikiNotices("grammar", ["a", "g"], notice, {})).toThrow(/g.*GPL-3\.0/);
  });
  it("差し替えのライセンスも、許可したものでなければ失敗する", () => {
    expect(() => shikiNotices("grammar", ["z"], notice, { z: { license: "GPL-3.0", text: "T" } })).toThrow(/z.*GPL-3\.0/);
    expect(shikiNotices("grammar", ["z"], notice, { z: { license: "TextMate bundle license", text: "T" } })).toHaveLength(1);
  });
  it("表示がないものは、差し替えがなければ失敗する", () => {
    expect(() => shikiNotices("theme", ["z"], notice, {})).toThrow(/z.*shikiNoticeOverrides/);
    expect(shikiNotices("theme", ["z"], notice, { z: { license: "MIT", text: "T" } })).toEqual([
      { ecosystem: "other", name: "Shiki theme: z", version: "", license: "MIT", texts: ["T"] },
    ]);
  });
});
