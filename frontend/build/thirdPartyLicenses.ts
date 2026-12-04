// 第三者ライセンスの通知を結合する Vite プラグイン(Issue #747)。
// npm の収集は Vite の build.license に任せ、ここは検査と、ほかの通知との結合だけを行う。
import { existsSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { Plugin } from "vite";
import type { LicenseBundle, LicenseComponent, LicenseEcosystem } from "../src/lib/licenseTypes.ts";

export const NPM_LICENSE_FILE = "npm-licenses.json";
export const BUNDLE_FILE = "third-party-licenses.json";

/** 完全一致で比べる。依存を足して失敗したら、条件を確認してから列挙に足す。 */
export const ALLOWED_NPM_LICENSES: ReadonlySet<string> = new Set([
  "MIT", "ISC", "Apache-2.0", "BSD-3-Clause", "0BSD",
  "Apache-2.0 OR MIT", "MIT OR Apache-2.0", "MIT AND Unicode-3.0", "MIT AND CC-BY-4.0 AND Unicode-3.0",
]);

const OWN_CRATES = new Set(["tsumugi", "tauri-plugin-haptics"]);
const ORDER: LicenseEcosystem[] = ["app", "rust", "npm", "android", "other"];

export type RawComponent = Omit<LicenseComponent, "texts"> & { texts: string[] };
export interface ViteLicenseEntry { name: string; version: string; identifier?: string; text?: string }
export interface CargoAboutJson {
  licenses: {
    id: string;
    text: string;
    used_by: { crate: { name: string; version: string; authors?: string[]; repository?: string | null } }[];
  }[];
}
export interface AndroidDependency { name: string; license: string; url: string }

interface Supplement {
  components: { name: string; version?: string; license: string; url?: string; notice?: string; files: string[] }[];
  npmTextOverrides: Record<string, string>;
  extraNpmPackages: string[];
  androidTexts: Record<string, string>;
}

export function fromNpm(
  entries: ViteLicenseEntry[],
  allowed: ReadonlySet<string>,
  overrides: Record<string, string>,
): RawComponent[] {
  return entries.map((e) => {
    const id = `${e.name}@${e.version}`;
    if (!e.identifier) throw new Error(`ライセンスの識別子がない npm パッケージ: ${id}`);
    if (!allowed.has(e.identifier)) throw new Error(`許可していないライセンス ${e.identifier}: ${id}`);
    const text = overrides[e.name] ?? e.text;
    if (!text) throw new Error(`ライセンスの本文がない npm パッケージ: ${id}(licenses/supplement.json の npmTextOverrides に足す)`);
    return { ecosystem: "npm", name: e.name, version: e.version, license: e.identifier, texts: [text] };
  });
}

export function fromCargo(json: CargoAboutJson): RawComponent[] {
  const byCrate = new Map<string, { c: RawComponent; ids: Set<string> }>();
  for (const license of json.licenses) {
    for (const { crate } of license.used_by) {
      if (OWN_CRATES.has(crate.name)) continue;
      const key = `${crate.name}@${crate.version}`;
      let entry = byCrate.get(key);
      if (!entry) {
        entry = {
          ids: new Set(),
          c: {
            ecosystem: "rust", name: crate.name, version: crate.version, license: "", texts: [],
            ...(crate.authors?.length ? { authors: crate.authors } : {}),
            ...(crate.repository ? { url: crate.repository } : {}),
          },
        };
        byCrate.set(key, entry);
      }
      entry.ids.add(license.id);
      entry.c.texts.push(license.text);
    }
  }
  return [...byCrate.values()].map(({ c, ids }) => ({
    ...c,
    license: [...ids].sort().join(" AND "),
    // cargo-about の source_path は同じ本文をまとめるので、リンクはクレート自身の名前から作る。
    ...(ids.has("MPL-2.0") ? { sourceUrl: `https://static.crates.io/crates/${c.name}/${c.name}-${c.version}.crate` } : {}),
  }));
}

export function fromAndroid(list: AndroidDependency[], texts: Record<string, string>): RawComponent[] {
  return list.map((d) => {
    const text = texts[d.license];
    if (!text) throw new Error(`本文を用意していないライセンス ${d.license}: ${d.name}`);
    return { ecosystem: "android", name: d.name, version: "", license: d.license, texts: [text], ...(d.url ? { url: d.url } : {}) };
  });
}

export function mergeBundle(raw: RawComponent[]): LicenseBundle {
  const sorted = [...raw].sort(
    (a, b) =>
      ORDER.indexOf(a.ecosystem) - ORDER.indexOf(b.ecosystem) ||
      a.name.localeCompare(b.name, "en") ||
      a.version.localeCompare(b.version, "en"),
  );
  const texts: string[] = [];
  const index = new Map<string, number>();
  const components = sorted.map((c) => ({
    ...c,
    texts: [...new Set(c.texts.map((t) => {
      const text = t.replaceAll("\r\n", "\n").trim();
      let i = index.get(text);
      if (i === undefined) {
        i = texts.push(text) - 1;
        index.set(text, i);
      }
      return i;
    }))],
  }));
  return { components, texts };
}

const read = (p: string) => readFileSync(p, "utf8");

/** Vite の出力に出ないパッケージ(CSS の @import だけで取り込むもの)を、node_modules から読む。 */
export function fromPackageDir(
  frontendRoot: string,
  name: string,
  allowed: ReadonlySet<string> = ALLOWED_NPM_LICENSES,
): RawComponent {
  const dir = path.join(frontendRoot, "node_modules", name);
  const pkg = JSON.parse(read(path.join(dir, "package.json"))) as { version: string; license?: string };
  const file = readdirSync(dir).find((f) => /^(license|licence|copying)|license\.(txt|md)$/i.test(f));
  if (!pkg.license || !file) throw new Error(`ライセンスの本文がない npm パッケージ: ${name}`);
  if (!allowed.has(pkg.license)) throw new Error(`許可していないライセンス ${pkg.license}: ${name}`);
  return { ecosystem: "npm", name, version: pkg.version, license: pkg.license, texts: [read(path.join(dir, file))] };
}

/**
 * Shiki の文法とテーマの表示は `tm-grammars` / `tm-themes` の NOTICE から取る。
 * 成果物に入る `@shikijs/*` が作られた版とずれると、古い表示のまま配布されるので失敗させる。
 */
export function checkShikiNoticeVersions(frontendRoot: string): void {
  // pnpm の配置では、@shikijs/* は shiki の実体の隣にある。
  const shikiDeps = path.join(realpathSync(path.join(frontendRoot, "node_modules", "shiki")), "..", "@shikijs");
  const json = (p: string) => JSON.parse(read(p)) as { version?: string; devDependencies?: Record<string, string> };
  for (const [owner, notice] of [["langs", "tm-grammars"], ["themes", "tm-themes"]] as const) {
    const wanted = json(path.join(shikiDeps, owner, "package.json")).devDependencies?.[notice]?.replace(/^[\^~]/, "");
    const installed = json(path.join(frontendRoot, "node_modules", notice, "package.json")).version;
    if (!wanted || wanted !== installed) {
      throw new Error(
        `${notice} ${installed} が @shikijs/${owner} の ${wanted ?? "(宣言なし)"} とずれています。` +
          (wanted ? `pnpm add -D --save-exact ${notice}@${wanted} で合わせてください。` : ""),
      );
    }
  }
}

/** `outDir` の Vite の出力を検査し、Rust の中間出力があれば通知を書き出す。 */
export function assemble(outDir: string, frontendRoot: string): void {
  const repoRoot = path.join(frontendRoot, "..");
  const fromRepo = (p: string) => read(path.join(repoRoot, p));
  const npmPath = path.join(outDir, NPM_LICENSE_FILE);
  const npm = JSON.parse(read(npmPath)) as ViteLicenseEntry[];
  rmSync(npmPath);
  rmSync(path.join(outDir, BUNDLE_FILE), { force: true });
  checkShikiNoticeVersions(frontendRoot);

  const supplement = JSON.parse(fromRepo("licenses/supplement.json")) as Supplement;
  const android = JSON.parse(fromRepo("licenses/android-dependencies.json")) as AndroidDependency[];
  const mapValues = (m: Record<string, string>) =>
    Object.fromEntries(Object.entries(m).map(([k, p]) => [k, fromRepo(p)]));

  const components: RawComponent[] = [
    { ecosystem: "app", name: "tsumugi", version: "", license: "MIT", texts: [fromRepo("LICENSE")], url: "https://github.com/onodai145/tsumugi" },
    ...fromNpm(npm, ALLOWED_NPM_LICENSES, mapValues(supplement.npmTextOverrides)),
    ...supplement.extraNpmPackages.map((name) => fromPackageDir(frontendRoot, name)),
    ...fromAndroid(android, mapValues(supplement.androidTexts)),
    ...supplement.components.map((c): RawComponent => ({
      ecosystem: "other",
      name: c.name,
      version: c.version ?? "",
      license: c.license,
      texts: [...(c.notice ? [c.notice] : []), ...c.files.map(fromRepo)],
      ...(c.url ? { url: c.url } : {}),
    })),
  ];

  const rustPath = path.join(frontendRoot, ".licenses", "rust.json");
  if (!existsSync(rustPath)) return; // dev・デバッグ・tauri を経由しないビルド。検査だけ行う。
  components.push(...fromCargo(JSON.parse(read(rustPath)) as CargoAboutJson));
  const bundle = mergeBundle(components);
  writeFileSync(path.join(outDir, BUNDLE_FILE), JSON.stringify(bundle));
  console.log(`${BUNDLE_FILE}: ${bundle.components.length} components, ${bundle.texts.length} texts`);
}

export function thirdPartyLicenses(frontendRoot: string): Plugin {
  let outDir = "";
  return {
    name: "tsumugi:third-party-licenses",
    apply: "build",
    configResolved(config) {
      outDir = path.resolve(config.root, config.build.outDir);
    },
    writeBundle() {
      assemble(outDir, frontendRoot);
    },
  };
}
