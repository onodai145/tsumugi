// licensee の artifacts.json を、コミットする Android の依存の一覧に変換する(Issue #747)。
//   node scripts/android-licenses.mjs <artifacts.json>          一覧を書き換える
//   node scripts/android-licenses.mjs <artifacts.json> --check  一覧が最新でなければ失敗する(CI)
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const LIST = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "licenses", "android-dependencies.json");
// POM にライセンスの記載がないもの。
const OVERRIDES = { "org.rustls:rustls-platform-verifier": "Apache-2.0 OR MIT" };

export function convert(artifacts) {
  return artifacts
    .map((a) => {
      const name = `${a.groupId}:${a.artifactId}`;
      const license = OVERRIDES[name] ?? (a.spdxLicenses ?? []).map((l) => l.identifier).join(" OR ");
      if (!license) throw new Error(`ライセンスが分からない Android の依存: ${name}`);
      return { name, license, url: a.scm?.url ?? "" };
    })
    .sort((x, y) => (x.name < y.name ? -1 : x.name > y.name ? 1 : 0));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [input, flag] = process.argv.slice(2);
  const next = `${JSON.stringify(convert(JSON.parse(readFileSync(input, "utf8"))), null, 2)}\n`;
  if (flag === "--check") {
    if (readFileSync(LIST, "utf8").replaceAll("\r\n", "\n") !== next) {
      console.error(`licenses/android-dependencies.json が最新ではありません。node scripts/android-licenses.mjs ${input} で作り直してください。`);
      process.exit(1);
    }
  } else writeFileSync(LIST, next);
}
