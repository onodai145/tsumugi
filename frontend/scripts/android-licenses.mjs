// licensee の artifacts.json を、コミットする Android の依存の一覧に変換する(Issue #747)。
//   node scripts/android-licenses.mjs <artifacts.json> <notices.json>          一覧を書き換える
//   node scripts/android-licenses.mjs <artifacts.json> <notices.json> --check  一覧が最新でなければ失敗する(CI)
// notices.json は、Gradle の collectDependencyNotices が出す { "group:artifact": "NOTICE の中身" }。
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const LIST = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "licenses", "android-dependencies.json");
// POM にライセンスの記載がないもの。
const OVERRIDES = { "org.rustls:rustls-platform-verifier": "Apache-2.0 OR MIT" };

export function convert(artifacts, notices = {}) {
  const names = new Set(artifacts.map((a) => `${a.groupId}:${a.artifactId}`));
  const unknown = Object.keys(notices).filter((n) => !names.has(n));
  if (unknown.length) throw new Error(`一覧にない部品の NOTICE があります: ${unknown.join(", ")}`);
  return artifacts
    .map((a) => {
      const name = `${a.groupId}:${a.artifactId}`;
      const license = OVERRIDES[name] ?? (a.spdxLicenses ?? []).map((l) => l.identifier).join(" OR ");
      if (!license) throw new Error(`ライセンスが分からない Android の依存: ${name}`);
      const notice = notices[name]?.replaceAll("\r\n", "\n");
      return { name, license, url: a.scm?.url ?? "", ...(notice ? { notice } : {}) };
    })
    .sort((x, y) => (x.name < y.name ? -1 : x.name > y.name ? 1 : 0));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [artifacts, notices, flag] = process.argv.slice(2);
  const json = (p) => JSON.parse(readFileSync(p, "utf8"));
  const next = `${JSON.stringify(convert(json(artifacts), json(notices)), null, 2)}\n`;
  if (flag === "--check") {
    if (readFileSync(LIST, "utf8").replaceAll("\r\n", "\n") !== next) {
      console.error(`licenses/android-dependencies.json が最新ではありません。node scripts/android-licenses.mjs ${artifacts} ${notices} で作り直してください。`);
      process.exit(1);
    }
  } else writeFileSync(LIST, next);
}
