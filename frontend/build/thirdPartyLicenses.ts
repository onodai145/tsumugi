// 第三者ライセンスの通知を結合する Vite プラグイン(Issue #747)。
// npm の収集は Vite の build.license に任せ、ここは検査と、ほかの通知との結合だけを行う。
import { existsSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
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

const OWN_CRATES = new Set(["tsumugi", "tauri-plugin-haptics", "tauri-plugin-os-tts"]);
const ORDER: LicenseEcosystem[] = ["app", "rust", "npm", "android", "other"];

export type RawComponent = Omit<LicenseComponent, "texts"> & { texts: string[] };
export interface ViteLicenseEntry { name: string; version: string; identifier?: string; text?: string }
export interface CargoCrate {
  name: string;
  version: string;
  license?: string | null;
  license_file?: string | null;
  authors?: string[];
  repository?: string | null;
  manifest_path: string;
}
export interface CargoAboutJson {
  licenses: { id: string; used_by: { crate: CargoCrate }[] }[];
}
export interface AndroidDependency { name: string; license: string; url: string; notice?: string }

interface Supplement {
  shikiNoticeOverrides: Record<string, { license: string; url?: string; file: string }>;
  components: { name: string; version?: string; license: string; url?: string; notice?: string; files: string[] }[];
  npmTextOverrides: Record<string, string>;
  rustTextOverrides: Record<string, string[]>;
  extraNpmPackages: string[];
  androidTexts: Record<string, string>;
}

const LICENSE_FILE = /(^(licen[cs]es?|copying|copyright|notice|unlicense)([-_.].*)?$)|([-_]licen[cs]e(\.(txt|md))?$)|third[-_]?party[-_]?notices?/i;
// `.spdx` はメタ情報で、本文ではない。
const NOT_A_TEXT = /\.(rs|[cm]?js|[cm]?ts|json|toml|ya?ml|spdx)$/i;
const read = (p: string) => readFileSync(p, "utf8");

/**
 * パッケージのディレクトリにある、ライセンス・通知・著作権のファイルの中身(名前順)。
 * `extra` は Cargo の `license-file`。直下と `LICENSES/` だけを見る。
 */
export function readLicenseFiles(dir: string, extra?: string | null): string[] {
  const paths = readdirSync(dir)
    .filter((name) => LICENSE_FILE.test(name))
    .flatMap((name) => {
      const p = path.join(dir, name);
      if (!existsSync(p)) return []; // 壊れたシンボリックリンク
      if (statSync(p).isDirectory()) {
        // 名前が当てはまるだけのディレクトリ(`license-checker/` など)の中は読まない。
        if (!/^licen[cs]es?$/i.test(name)) return [];
        return readdirSync(p).filter((child) => !NOT_A_TEXT.test(child)).map((child) => path.join(p, child));
      }
      return NOT_A_TEXT.test(name) ? [] : [p];
    });
  if (extra) paths.push(path.join(dir, extra));
  return [...new Set(paths.map((p) => path.normalize(p)))]
    .filter((p) => existsSync(p) && statSync(p).isFile())
    .sort()
    .map(read);
}

/**
 * バンドルに入った npm パッケージのディレクトリ(`名前@バージョン` → 場所)。
 * パッケージマネージャーの配置の決まりに頼らず、モジュールの上にある、名前を持つ package.json を探す
 * (Vite の build.license がパッケージを決めるのと同じ探し方)。
 */
export function packageDirs(moduleIds: Iterable<string>): Map<string, string> {
  const dirs = new Map<string, string>();
  for (const id of moduleIds) {
    if (id.startsWith("\0") || !/[\\/]node_modules[\\/]/.test(id)) continue;
    for (let dir = path.dirname(id.split("?")[0]); path.dirname(dir) !== dir; dir = path.dirname(dir)) {
      const manifest = path.join(dir, "package.json");
      if (!existsSync(manifest)) continue;
      const pkg = JSON.parse(read(manifest)) as { name?: string; version?: string };
      if (!pkg.name) continue;
      const key = `${pkg.name}@${pkg.version ?? "0.0.0"}`;
      if (!dirs.has(key)) dirs.set(key, dir);
      break;
    }
  }
  return dirs;
}

export function fromNpm(
  entries: ViteLicenseEntry[],
  allowed: ReadonlySet<string>,
  readTexts: (name: string, version: string) => string[],
  overrides: Record<string, string>,
): RawComponent[] {
  return entries.map((e) => {
    const id = `${e.name}@${e.version}`;
    if (!e.identifier) throw new Error(`ライセンスの識別子がない npm パッケージ: ${id}`);
    if (!allowed.has(e.identifier)) throw new Error(`許可していないライセンス ${e.identifier}: ${id}`);
    let texts = readTexts(e.name, e.version);
    if (!texts.length && overrides[e.name]) texts = [overrides[e.name]];
    if (!texts.length) throw new Error(`ライセンスの本文がない npm パッケージ: ${id}(licenses/supplement.json の npmTextOverrides に足す)`);
    return { ecosystem: "npm", name: e.name, version: e.version, license: e.identifier, texts };
  });
}

/**
 * `cargo-about` の出力は、クレートの一覧として使う。本文はクレートのファイルから読む
 * (cargo-about の本文は、ファイルを拾えないと権利者名が空欄の標準の文面になる)。
 * `overrides` のキーはリポジトリの URL(なければクレート名)。
 */
export function fromCargo(
  json: CargoAboutJson,
  overrides: Record<string, string[]>,
  readFiles: (dir: string, extra?: string | null) => string[] = readLicenseFiles,
): RawComponent[] {
  const crates = new Map<string, { crate: CargoCrate; ids: Set<string> }>();
  for (const license of json.licenses) {
    for (const { crate } of license.used_by) {
      if (OWN_CRATES.has(crate.name)) continue;
      const key = `${crate.name}@${crate.version}`;
      const entry = crates.get(key) ?? { crate, ids: new Set<string>() };
      entry.ids.add(license.id);
      crates.set(key, entry);
    }
  }
  return [...crates].map(([key, { crate, ids }]) => {
    let texts = readFiles(path.dirname(crate.manifest_path), crate.license_file);
    if (!texts.length) texts = overrides[crate.repository ?? crate.name] ?? [];
    if (!texts.length) {
      throw new Error(
        `ライセンスの本文がないクレート: ${key}(${crate.repository ?? "リポジトリの記載なし"})。` +
          "リポジトリの本文を licenses/overrides/ に置き、licenses/supplement.json の rustTextOverrides に足す。",
      );
    }
    const license = crate.license ?? [...ids].sort().join(" AND ");
    return {
      ecosystem: "rust",
      name: crate.name,
      version: crate.version,
      license,
      texts,
      ...(crate.authors?.length ? { authors: crate.authors } : {}),
      ...(crate.repository ? { url: crate.repository } : {}),
      // ソースの入手先はクレート自身の名前から作る。
      ...(/MPL-2\.0/.test(license) ? { sourceUrl: `https://static.crates.io/crates/${crate.name}/${crate.name}-${crate.version}.crate` } : {}),
    };
  });
}

export function fromAndroid(list: AndroidDependency[], texts: Record<string, string>): RawComponent[] {
  return list.map((d) => {
    const text = texts[d.license];
    if (!text) throw new Error(`本文を用意していないライセンス ${d.license}: ${d.name}`);
    const bodies = d.notice ? [text, d.notice] : [text];
    return { ecosystem: "android", name: d.name, version: "", license: d.license, texts: bodies, ...(d.url ? { url: d.url } : {}) };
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

/** Vite の出力に出ないパッケージ(CSS の @import だけで取り込むもの)を、node_modules から読む。 */
export function fromPackageDir(
  frontendRoot: string,
  name: string,
  allowed: ReadonlySet<string> = ALLOWED_NPM_LICENSES,
): RawComponent {
  const dir = path.join(frontendRoot, "node_modules", name);
  const pkg = JSON.parse(read(path.join(dir, "package.json"))) as { version: string; license?: string };
  const texts = readLicenseFiles(dir);
  if (!pkg.license || !texts.length) throw new Error(`ライセンスの本文がない npm パッケージ: ${name}`);
  if (!allowed.has(pkg.license)) throw new Error(`許可していないライセンス ${pkg.license}: ${name}`);
  return { ecosystem: "npm", name, version: pkg.version, license: pkg.license, texts };
}

/**
 * Shiki の文法とテーマの表示は `tm-grammars` / `tm-themes` の NOTICE から取る。
 * 成果物に入る `@shikijs/*` が作られた版とずれると、古い表示のまま配布されるので失敗させる。
 */
export function checkShikiNoticeVersions(frontendRoot: string): void {
  // lib/shiki.ts が直接の依存の @shikijs/* を読み込むので、バンドルされるのはこちら。
  const shikiDeps = path.join(frontendRoot, "node_modules", "@shikijs");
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

/** Shiki の文法とテーマに許すライセンス。ほかのもの(GPL など)が入ったら、ビルドを失敗させる。 */
const ALLOWED_SHIKI_LICENSES: ReadonlySet<string> = new Set(["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC"]);
/** `shikiNoticeOverrides` に書けるライセンス。NOTICE にないものを手で足すときも、同じ検査を通す。 */
const ALLOWED_SHIKI_OVERRIDE_LICENSES: ReadonlySet<string> = new Set([...ALLOWED_SHIKI_LICENSES, "TextMate bundle license"]);

/** バンドルに入った Shiki の文法とテーマの名前。 */
export function shikiModules(moduleIds: Iterable<string>): { langs: string[]; themes: string[] } {
  const found = { langs: new Set<string>(), themes: new Set<string>() };
  for (const id of moduleIds) {
    const m = /[\\/]@shikijs[\\/](langs|themes)[\\/]dist[\\/]([^\\/]+)\.mjs$/.exec(id);
    if (m) found[m[1] as "langs" | "themes"].add(m[2]);
  }
  return { langs: [...found.langs].sort(), themes: [...found.themes].sort() };
}

/** `tm-grammars` / `tm-themes` の NOTICE から、入る分の表示を取り出す。 */
export function shikiNotices(
  kind: "grammar" | "theme",
  names: string[],
  notice: string,
  overrides: Record<string, { license: string; url?: string; text: string }>,
): RawComponent[] {
  const entries = new Map<string, { license: string; url?: string; text: string }>();
  for (const block of notice.replaceAll("\r\n", "\n").split(/\n={20,}\n/)) {
    const m = /^\s*Files:([\s\S]*?)\nLicense:\s*(\S+)\s*\nSPDX:\s*(\S+)[^\n]*\n-{20,}\n([\s\S]*)$/.exec(block);
    if (!m) continue;
    for (const file of m[1].split(/[,\s]+/)) {
      if (file.endsWith(".json")) entries.set(file.slice(0, -".json".length), { url: m[2], license: m[3], text: m[4].trim() });
    }
  }
  return names.map((name) => {
    const fromNotice = entries.get(name);
    const entry = fromNotice ?? overrides[name];
    if (!entry) {
      throw new Error(`Shiki の ${kind} の表示がありません: ${name}(ライセンスを確認して licenses/supplement.json の shikiNoticeOverrides に足す)`);
    }
    if (!(fromNotice ? ALLOWED_SHIKI_LICENSES : ALLOWED_SHIKI_OVERRIDE_LICENSES).has(entry.license)) {
      throw new Error(`許可していないライセンスの Shiki の ${kind} が入っています: ${name} (${entry.license})`);
    }
    return {
      ecosystem: "other", name: `Shiki ${kind}: ${name}`, version: "", license: entry.license, texts: [entry.text],
      ...(entry.url ? { url: entry.url } : {}),
    };
  });
}

/** `outDir` の Vite の出力を検査し、Rust の中間出力があれば通知を書き出す。 */
export function assemble(outDir: string, frontendRoot: string, moduleIds: ReadonlySet<string>): void {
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

  const shiki = shikiModules(moduleIds);
  const dirs = packageDirs(moduleIds);
  const bundledTexts = (name: string, version: string) => {
    const dir = dirs.get(`${name}@${version}`);
    if (!dir) throw new Error(`パッケージのディレクトリが見つかりません: ${name}@${version}`);
    return readLicenseFiles(dir);
  };
  const shikiOverrides = Object.fromEntries(
    Object.entries(supplement.shikiNoticeOverrides).map(([name, o]) => [name, { license: o.license, url: o.url, text: fromRepo(o.file) }]),
  );
  const notice = (pkg: string) => read(path.join(frontendRoot, "node_modules", pkg, "NOTICE"));

  const components: RawComponent[] = [
    ...shikiNotices("grammar", shiki.langs, notice("tm-grammars"), shikiOverrides),
    ...shikiNotices("theme", shiki.themes, notice("tm-themes"), shikiOverrides),
    { ecosystem: "app", name: "tsumugi", version: "", license: "MIT", texts: [fromRepo("LICENSE")], url: "https://github.com/onodai145/tsumugi" },
    ...fromNpm(
      npm,
      ALLOWED_NPM_LICENSES,
      bundledTexts,
      mapValues(supplement.npmTextOverrides),
    ),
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
  const rustOverrides = Object.fromEntries(
    Object.entries(supplement.rustTextOverrides).map(([repository, files]) => [repository, files.map(fromRepo)]),
  );
  components.push(...fromCargo(JSON.parse(read(rustPath)) as CargoAboutJson, rustOverrides));
  const bundle = mergeBundle(components);
  writeFileSync(path.join(outDir, BUNDLE_FILE), JSON.stringify(bundle));
  console.log(`${BUNDLE_FILE}: ${bundle.components.length} components, ${bundle.texts.length} texts`);
}

export function thirdPartyLicenses(frontendRoot: string): Plugin {
  let outDir = "";
  const moduleIds = new Set<string>();
  return {
    name: "tsumugi:third-party-licenses",
    apply: "build",
    configResolved(config) {
      outDir = path.resolve(config.root, config.build.outDir);
    },
    generateBundle(_options, bundle) {
      for (const chunk of Object.values(bundle)) {
        if (chunk.type === "chunk") for (const id of chunk.moduleIds) moduleIds.add(id);
      }
    },
    writeBundle() {
      assemble(outDir, frontendRoot, moduleIds);
    },
  };
}
