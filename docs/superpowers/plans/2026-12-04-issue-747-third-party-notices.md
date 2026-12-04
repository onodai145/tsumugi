# 第三者ライセンスの通知を配布物に含める Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** どの配布物でも、About の画面から第三者のライセンス通知と tsumugi の `LICENSE` を読めるようにする(Issue #747)。

**Architecture:** `cargo tauri build` の `beforeBuildCommand` で `cargo-about` を実行して Rust の中間出力を作り、`vite build` の自作プラグインが、それと Vite の `build.license`(npm)、手書きの補足、コミット済みの Android の一覧を結合して `dist/third-party-licenses.json` を出す。About のボタンを押したときに読み込んで表示する。

**Tech Stack:** cargo-about 0.8.4、Vite 7(`build.license`)、cashapp/licensee 1.14.1、Svelte 5、Vitest。

**Spec:** `docs/superpowers/specs/2026-12-04-issue-747-third-party-notices-design.md`

## Global Constraints

- 通知の生成物はコミットしない。例外は `licenses/android-dependencies.json`。
- `cargo-about` は 0.8.4 に固定する(Arch の `extra` と同じ)。`--offline --locked --fail` で実行し、clearlydefined は使わない。
- 対象ターゲット: `x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu`、`x86_64-pc-windows-msvc`、`x86_64-apple-darwin`、`aarch64-apple-darwin`、`aarch64-linux-android`、`armv7-linux-androideabi`、`i686-linux-android`、`x86_64-linux-android`。
- リリースビルドで通知を作れないときは、ビルドを失敗させる。黙って通知なしの配布物を作らない。
- デバッグビルド(`TAURI_ENV_DEBUG=true`)と、`tauri` を経由しないビルドは、`cargo-about` を必要としない。
- アプリの実行時の依存(Rust、npm、Gradle)を増やさない。足すのは開発用の `tm-grammars` 1.32.22 と `tm-themes` 1.12.12、Gradle のプラグインだけ。
- コミットは件名 1 行(Conventional Commits)+ `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`。`--no-verify` は使わない。失敗したら再試行せず報告する。
- ビルドの並列度は 4 まで。`CARGO_TARGET_DIR` を `/tmp` に置かない。
- 一時ファイルは `~/.cache/tsumugi-747`(検証済みの `cargo-about` が `tool/bin` にある)。全タスクの完了後に削除する。

## Review Focus

- 通知ファイルがないビルドで、Tauri や Vite が代わりに `index.html` を返す → 「リリースビルドで生成されます」を表示し、エラーや HTML の中身を出さない(Task 4)。
- `cargo-about` の生成が失敗した → 前回の中間出力が残って、古い通知がそのまま配布されない(Task 1)。
- ライセンスの識別子はあるが、本文のファイルがない npm パッケージ → パッケージ名を出してビルドを失敗させる(Task 3)。
- 1 つの部品に複数のライセンス本文がある(`ring` の `Apache-2.0 AND ISC`) → すべて表示する(Task 3、Task 4)。
- AUR の `build()`(`CARGO_NET_OFFLINE=true`) → ネットワークを使う `cargo fetch` をしない(Task 1)。

## File Structure

| パス | 役割 |
|---|---|
| `src-tauri/about.toml` | `cargo-about` の設定(新規) |
| `frontend/scripts/generate-rust-licenses.mjs` | Rust の中間出力 `frontend/.licenses/rust.json` を作る(新規) |
| `frontend/scripts/android-licenses.mjs` | licensee の出力を、コミットする一覧に変換・比較する(新規) |
| `licenses/android-dependencies.json` | Android の依存の一覧(生成してコミット) |
| `licenses/supplement.json`、`licenses/texts/` | 手書きの補足(新規) |
| `frontend/src/lib/licenseTypes.ts` | 通知の型(ビルドと画面で共有、新規) |
| `frontend/build/thirdPartyLicenses.ts` | 結合と検査を行う Vite プラグイン(新規) |
| `frontend/src/lib/licenses.ts` | 画面側の読み込み(新規) |
| `frontend/src/ui/settings/LicensesDialog.svelte` | 一覧と本文の表示(新規) |

---

### Task 1: Rust の通知を生成する

**Files:**
- Create: `src-tauri/about.toml`, `frontend/scripts/generate-rust-licenses.mjs`
- Modify: `src-tauri/plugins/tauri-plugin-haptics/Cargo.toml`, `src-tauri/tauri.conf.json`(`beforeBuildCommand`), `frontend/package.json`(scripts), `.gitignore`
- Test: `frontend/scripts/generate-rust-licenses.test.mjs`

**Interfaces:**
- Produces: `frontend/.licenses/rust.json`(`cargo about generate --format json` の出力そのまま: `{ licenses: [{ id, name, text, used_by: [{ crate: { name, version, authors, repository } }] }] }`)。リリースビルドでは必ず存在し、それ以外では作らない。
- Produces: `planSteps(env): string[]`、`runSteps(steps, io): void`(失敗は `Error` を投げる)。

- [ ] **Step 1: 失敗するテストを書く**

`frontend/scripts/generate-rust-licenses.test.mjs`:

```js
// @vitest-environment node
import { describe, expect, it, vi } from "vitest";
import { planSteps, runSteps } from "./generate-rust-licenses.mjs";

function io(statuses = {}) {
  const calls = [];
  return {
    calls,
    remove: vi.fn(() => calls.push("remove")),
    cargo: vi.fn((args) => {
      const name = args[0] === "fetch" ? "fetch" : args[1] === "--version" ? "check-tool" : "generate";
      calls.push(name);
      return statuses[name] ?? 0;
    }),
  };
}

describe("planSteps", () => {
  it("リリースビルドは、消してから、道具の確認・取得・生成", () => {
    expect(planSteps({ TAURI_ENV_DEBUG: "false" })).toEqual(["remove", "check-tool", "fetch", "generate"]);
  });
  it("CARGO_NET_OFFLINE=true(AUR の build)では取得しない", () => {
    expect(planSteps({ CARGO_NET_OFFLINE: "true" })).toEqual(["remove", "check-tool", "generate"]);
  });
  it("デバッグビルドは、以前の出力を消すだけ", () => {
    expect(planSteps({ TAURI_ENV_DEBUG: "true" })).toEqual(["remove"]);
  });
});

describe("runSteps", () => {
  it("生成が失敗しても、先に消してあるので古い出力は残らない", () => {
    const t = io({ generate: 1 });
    expect(() => runSteps(["remove", "check-tool", "generate"], t)).toThrow(/cargo about generate/);
    expect(t.calls[0]).toBe("remove");
  });
  it("cargo-about がなければ、入れ方を示して失敗する", () => {
    const t = io({ "check-tool": 101 });
    expect(() => runSteps(["remove", "check-tool", "generate"], t)).toThrow(/cargo install cargo-about --version 0\.8\.4/);
    expect(t.calls).not.toContain("generate");
  });
});
```

- [ ] **Step 2: 失敗を確認する**

Run: `cd frontend && npx vitest run scripts/generate-rust-licenses.test.mjs`
Expected: FAIL(モジュールがない)

- [ ] **Step 3: スクリプトを書く**

`frontend/scripts/generate-rust-licenses.mjs`:

```js
// Rust クレートのライセンス通知(中間出力)を作る。tauri の beforeBuildCommand から呼ぶ(Issue #747)。
// 全配布物のターゲットをまとめて 1 つ作る(対象は src-tauri/about.toml の targets)。
import { spawnSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const manifest = path.join(here, "..", "..", "src-tauri", "Cargo.toml");
const config = path.join(here, "..", "..", "src-tauri", "about.toml");
export const OUTPUT = path.join(here, "..", ".licenses", "rust.json");

const INSTALL_HINT = "cargo-about が見つかりません。`cargo install cargo-about --version 0.8.4 --locked` で入れてください。";

export function planSteps(env) {
  // 以前の中間出力は、どの場合も最初に消す(失敗したときに古い通知が配布されないように)。
  if (env.TAURI_ENV_DEBUG === "true") return ["remove"];
  const steps = ["remove", "check-tool"];
  // cargo metadata は全ターゲットのクレートを要求する。オフライン指定(AUR)では、先に取得されている。
  if (env.CARGO_NET_OFFLINE !== "true") steps.push("fetch");
  steps.push("generate");
  return steps;
}

export function runSteps(steps, io) {
  for (const step of steps) {
    if (step === "remove") io.remove();
    else if (step === "check-tool") {
      if (io.cargo(["about", "--version"]) !== 0) throw new Error(INSTALL_HINT);
    } else if (step === "fetch") {
      if (io.cargo(["fetch", "--locked", "--manifest-path", manifest]) !== 0) throw new Error("cargo fetch に失敗しました");
    } else if (step === "generate") {
      const args = ["about", "generate", "--offline", "--locked", "--fail", "--format", "json",
        "-c", config, "-m", manifest, "-o", OUTPUT];
      if (io.cargo(args) !== 0) throw new Error("cargo about generate に失敗しました");
    }
  }
}

const realIo = {
  remove() {
    rmSync(OUTPUT, { force: true });
    mkdirSync(path.dirname(OUTPUT), { recursive: true });
  },
  cargo(args) {
    return spawnSync("cargo", args, { stdio: "inherit" }).status ?? 1;
  },
};

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const steps = planSteps(process.env);
  if (steps.length === 1) console.warn("デバッグビルドなので、Rust のライセンス通知は生成しません。");
  try {
    runSteps(steps, realIo);
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
```

- [ ] **Step 4: テストが通ることを確認する**

Run: `cd frontend && npx vitest run scripts/generate-rust-licenses.test.mjs`
Expected: PASS(5 件)

- [ ] **Step 5: 設定を書く**

`src-tauri/about.toml`:

```toml
# 配布物に含める Rust クレートのライセンス通知の設定(Issue #747)。
# 列挙にないライセンスの依存が入ると、リリースビルドが失敗する。足すときは条件を確認する。
accepted = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "MPL-2.0", "Zlib", "Unicode-3.0", "CDLA-Permissive-2.0", "BSL-1.0"]
targets = [
  "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
  "x86_64-pc-windows-msvc",
  "x86_64-apple-darwin", "aarch64-apple-darwin",
  "aarch64-linux-android", "armv7-linux-androideabi", "i686-linux-android", "x86_64-linux-android",
]
no-clearly-defined = true
ignore-build-dependencies = true
ignore-dev-dependencies = true

# clarification は、クレート内のファイルを SHA-256 で固定する。クレートを更新してファイルが変わると失敗するので、
# 内容を確認してから値を更新する。

# 指定がないと、同梱の vendor/dbus の文面を非推奨の識別子 GPL-2.0 と読み取る。
# vendored feature は無効で、そのソースはコンパイルされない(システムの libdbus を使う)。
[libdbus-sys.clarify]
license = "Apache-2.0 OR MIT"

[[libdbus-sys.clarify.files]]
path = "LICENSE-APACHE"
license = "Apache-2.0"
checksum = "453745410e3be8cf25d56872ea2aec975a78e6c9f217443d0bf908a5bce7c8ff"

[[libdbus-sys.clarify.files]]
path = "LICENSE-MIT"
license = "MIT"
checksum = "de3911c2d98c8bd2d701ee721347053d9b55995a11f9a8c955e44d3ca1b376bf"

# 指定がないと、LICENSE-BoringSSL が出力に入らない。
[ring.clarify]
license = "Apache-2.0 AND ISC"

[[ring.clarify.files]]
path = "LICENSE-BoringSSL"
license = "Apache-2.0"
checksum = "005fc765ddc5115da796cca915baa9557abae13ff35e0a47c47affc56f6c414d"

[[ring.clarify.files]]
path = "LICENSE-other-bits"
license = "ISC"
checksum = "f025ccfb7dfb6bdfedc75ca0f67acc69e6fb4998143d834f7c2f38a29989680f"
```

`src-tauri/plugins/tauri-plugin-haptics/Cargo.toml` の `version = "0.1.0"` の次の行に `license = "MIT"` を足す。

`frontend/package.json` の `scripts` に足す:

```json
"licenses:rust": "node scripts/generate-rust-licenses.mjs",
"build:tauri": "node scripts/generate-rust-licenses.mjs && pnpm build",
```

`src-tauri/tauri.conf.json`: `"beforeBuildCommand": "pnpm --dir ../frontend build:tauri"`

`.gitignore` の「Node / frontend」に `/frontend/.licenses/` を足す。

- [ ] **Step 6: 実際の生成を確認する**

Run: `PATH="$HOME/.cache/tsumugi-747/tool/bin:$PATH" pnpm --dir frontend licenses:rust && ls -l frontend/.licenses/rust.json && cd src-tauri && cargo test --lib generates_frontend_bindings`
Expected: `ERROR` の行がなく終了し、`rust.json` ができる。テストは PASS(`Cargo.lock` が変わらない)。`git status` に `.licenses` が出ない。

- [ ] **Step 7: `TAURI_ENV_DEBUG` の値を確認する**

`tauri.conf.json` の `beforeBuildCommand` を一時的に `node -e \"console.log('DEBUG=' + process.env.TAURI_ENV_DEBUG)\" && exit 1` にして、リポジトリのルートで `cargo tauri build --debug --no-bundle` と `cargo tauri build --no-bundle` を、`src-tauri` で `cargo tauri android build --debug --target aarch64`(`ANDROID_HOME`、`ANDROID_NDK_ROOT` = r27c、`JAVA_HOME` = JDK 21 を指定)を実行する(どれもコンパイル前に止まる)。Android のデバッグビルドで `true` にならなければ、`android-build` の CI が `cargo-about` を要求してしまうので、止めて判定方法を相談する。
Expected: `DEBUG=true` と `DEBUG=false`(または未定義)。違う値なら `planSteps` の判定を直す。確認後、`beforeBuildCommand` を戻す。

- [ ] **Step 8: コミット**

```bash
git add src-tauri/about.toml src-tauri/tauri.conf.json src-tauri/plugins/tauri-plugin-haptics/Cargo.toml src-tauri/Cargo.lock frontend/scripts/generate-rust-licenses.mjs frontend/scripts/generate-rust-licenses.test.mjs frontend/package.json .gitignore
git commit -m "feat(licenses): リリースビルドでRustクレートのライセンス通知を生成する(Issue #747)"
```

---

### Task 2: Android の依存の一覧

**Files:**
- Create: `frontend/scripts/android-licenses.mjs`, `licenses/android-dependencies.json`
- Modify: `src-tauri/gen/android/build.gradle.kts`, `src-tauri/gen/android/app/build.gradle.kts`, `.github/workflows/test.yml`(`android-build`)
- Test: `frontend/scripts/android-licenses.test.mjs`

**Interfaces:**
- Produces: `licenses/android-dependencies.json` = `[{ "name": "group:artifact", "license": "Apache-2.0", "url": "https://…" }]`(名前の順。バージョンは持たない)。

- [ ] **Step 1: 失敗するテストを書く**

```js
// @vitest-environment node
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
});
```

Run: `cd frontend && npx vitest run scripts/android-licenses.test.mjs` → FAIL

- [ ] **Step 2: 変換スクリプトを書く**

```js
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
```

Run: 同じテスト → PASS(3 件)

- [ ] **Step 3: Gradle の設定を足す**

`src-tauri/gen/android/build.gradle.kts` の `classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:1.9.25")` の次の行:

```kotlin
        classpath("app.cash.licensee:licensee-gradle-plugin:1.14.1")
```

`src-tauri/gen/android/app/build.gradle.kts` の末尾(`rustlsPlatformVerifierVersion` の定義より後):

```kotlin
// 依存のライセンスの一覧(Issue #747)。実行時の依存は増えない。
// `./gradlew :app:licenseeAndroidUniversalRelease` の出力を frontend/scripts/android-licenses.mjs で変換する。
apply(plugin = "app.cash.licensee")
configure<app.cash.licensee.LicenseeExtension> {
    allow("Apache-2.0")
    // POM にライセンスの記載がない(本体は Apache-2.0 OR MIT)。
    allowDependency("org.rustls", "rustls-platform-verifier", rustlsPlatformVerifierVersion.get()) {
        because("Apache-2.0 OR MIT")
    }
}
```

- [ ] **Step 4: 一覧を生成する**

先に `free -h` で空きを確認する。

```bash
cd src-tauri/gen/android
JAVA_HOME=/usr/lib/jvm/java-21-openjdk ANDROID_HOME=$HOME/Android/Sdk \
  systemd-run --user --scope -q -p MemoryMax=5G -- ./gradlew --no-daemon :app:licenseeAndroidUniversalRelease
cd ../../../frontend
mkdir -p ../licenses
node scripts/android-licenses.mjs ../src-tauri/gen/android/app/build/reports/licensee/androidUniversalRelease/artifacts.json
node scripts/android-licenses.mjs ../src-tauri/gen/android/app/build/reports/licensee/androidUniversalRelease/artifacts.json --check
```

Expected: 約 77 件。`org.rustls:rustls-platform-verifier` が `Apache-2.0 OR MIT`、それ以外は `Apache-2.0`。`--check` は何も出さず成功。

- [ ] **Step 5: CI に確認を足す**

`.github/workflows/test.yml` の `android-build` で、`cargo tauri android build (debug, 全ABI, ビルド検証のみ)` の直後:

```yaml
      # 依存を変えたら licenses/android-dependencies.json の作り直しが要る(Issue #747)。
      - name: Android の依存の一覧が最新であること
        if: needs.changes.outputs.code == 'true'
        working-directory: src-tauri/gen/android
        env:
          ANDROID_NDK_ROOT: ${{ steps.setup-ndk.outputs.ndk-path }}
        run: |
          ./gradlew :app:licenseeAndroidUniversalRelease
          cd ../../../frontend
          node scripts/android-licenses.mjs ../src-tauri/gen/android/app/build/reports/licensee/androidUniversalRelease/artifacts.json --check
```

- [ ] **Step 6: コミット**

```bash
git add licenses/android-dependencies.json frontend/scripts/android-licenses.mjs frontend/scripts/android-licenses.test.mjs src-tauri/gen/android/build.gradle.kts src-tauri/gen/android/app/build.gradle.kts .github/workflows/test.yml
git commit -m "feat(licenses): Androidの依存の一覧をlicenseeで作り、CIで確認する(Issue #747)"
```

---

### Task 3: 通知を結合する Vite プラグインと手書きの補足

**Files:**
- Create: `frontend/src/lib/licenseTypes.ts`, `frontend/build/thirdPartyLicenses.ts`, `licenses/supplement.json`, `licenses/texts/{Apache-2.0.txt,Apache-2.0-with-LLVM-exception.txt,sqlite.txt,nlohmann-json-LICENSE.txt,cpp-httplib-LICENSE.txt,sheredom-subprocess-LICENSE.txt}`
- Modify: `frontend/vite.config.ts`, `frontend/tsconfig.node.json`, `frontend/package.json`, `frontend/pnpm-lock.yaml`, `frontend/index.html`, spec
- Delete: `frontend/public/icons.svg`, `frontend/public/favicon.svg`
- Test: `frontend/build/thirdPartyLicenses.test.ts`

**Interfaces:**
- Consumes: `frontend/.licenses/rust.json`(Task 1)、`licenses/android-dependencies.json`(Task 2)。
- Produces: `dist/third-party-licenses.json`(型は下の `LicenseBundle`)。`rust.json` がないビルドでは出力しない。

- [ ] **Step 1: 型を書く**

`frontend/src/lib/licenseTypes.ts`:

```ts
// 第三者ライセンスの通知(dist/third-party-licenses.json)の形。ビルドのプラグインと画面で共有する(Issue #747)。
export type LicenseEcosystem = "app" | "rust" | "npm" | "android" | "other";

export interface LicenseComponent {
  ecosystem: LicenseEcosystem;
  name: string;
  /** 分からないものは空文字。 */
  version: string;
  license: string;
  /** `LicenseBundle.texts` の添字。 */
  texts: number[];
  authors?: string[];
  url?: string;
  /** MPL-2.0 の部品の、ソースの入手先。 */
  sourceUrl?: string;
}

export interface LicenseBundle {
  components: LicenseComponent[];
  texts: string[];
}
```

- [ ] **Step 2: 失敗するテストを書く**

`frontend/build/thirdPartyLicenses.test.ts`:

```ts
// @vitest-environment node
import { describe, expect, it } from "vitest";
import path from "node:path";
import { fromAndroid, fromCargo, fromNpm, fromPackageDir, mergeBundle } from "./thirdPartyLicenses.ts";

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
    const frontendRoot = path.join(import.meta.dirname, "..");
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
```

Run: `cd frontend && npx vitest run build/thirdPartyLicenses.test.ts` → FAIL

- [ ] **Step 3: プラグインを書く**

`frontend/build/thirdPartyLicenses.ts`:

```ts
// 第三者ライセンスの通知を結合する Vite プラグイン(Issue #747)。
// npm の収集は Vite の build.license に任せ、ここは検査と、ほかの通知との結合だけを行う。
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

/** `outDir` の Vite の出力を検査し、Rust の中間出力があれば通知を書き出す。 */
export function assemble(outDir: string, frontendRoot: string): void {
  const repoRoot = path.join(frontendRoot, "..");
  const fromRepo = (p: string) => read(path.join(repoRoot, p));
  const npmPath = path.join(outDir, NPM_LICENSE_FILE);
  const npm = JSON.parse(read(npmPath)) as ViteLicenseEntry[];
  rmSync(npmPath);
  rmSync(path.join(outDir, BUNDLE_FILE), { force: true });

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
```

Run: 同じテスト → PASS

- [ ] **Step 4: 補足と本文を用意する**

```bash
cd frontend && pnpm add -D --save-exact tm-grammars@1.32.22 tm-themes@1.12.12 && cd ..
mkdir -p licenses/texts
curl -fsSL https://www.apache.org/licenses/LICENSE-2.0.txt -o licenses/texts/Apache-2.0.txt
curl -fsSL https://llvm.org/LICENSE.txt -o licenses/texts/Apache-2.0-with-LLVM-exception.txt
head -3 licenses/texts/Apache-2.0*.txt
```

Expected: 1 つ目は `Apache License / Version 2.0`、2 つ目は LLVM の `Apache License v2.0 with LLVM Exceptions`。違う内容(HTML など)なら止めて報告する。

`llama.cpp` が取り込む部品のうち、実際にコンパイルされるものを確認する。リリースビルドの出力で:

```bash
grep -rhoE 'vendor/[a-z_-]+/[A-Za-z0-9_.-]+\.(c|cpp|h|hpp)' src-tauri/target/release/build/llama-cpp-sys-2-*/out/build/{common,vendor}/**/*.d 2>/dev/null | sort -u
```

(ビルド出力がなければ、先に `cd src-tauri && CARGO_BUILD_JOBS=4 cargo build --release` を実行する。)
Expected: `vendor/nlohmann/`、`vendor/sheredom/`、`vendor/cpp-httplib/` のうち出たものだけを残す。出なかったものは下の `supplement.json` から削除し、出た別の部品があれば足す。本文は、`~/.cargo/git/checkouts/llama-cpp-rs-*/*/llama-cpp-sys-2/llama.cpp/` の `licenses/LICENSE-jsonhpp`、`vendor/cpp-httplib/LICENSE`、`vendor/sheredom/subprocess.h` の末尾の宣言を、上の 3 ファイル名でコピーする。

`licenses/texts/sqlite.txt`:

```
SQLite is in the public domain.
https://www.sqlite.org/copyright.html

tsumugi statically links the SQLite source that is bundled with the libsqlite3-sys crate.
```

`licenses/supplement.json`:

```json
{
  "npmTextOverrides": { "@panzoom/panzoom": "frontend/node_modules/@panzoom/panzoom/MIT-License.txt" },
  "extraNpmPackages": ["tailwindcss", "tw-animate-css", "shadcn-svelte"],
  "androidTexts": {
    "Apache-2.0": "licenses/texts/Apache-2.0.txt",
    "Apache-2.0 OR MIT": "licenses/texts/Apache-2.0.txt"
  },
  "components": [
    { "name": "@misskey-dev/emoji-assets", "license": "MIT", "url": "https://github.com/misskey-dev/emoji-assets", "files": ["frontend/node_modules/@misskey-dev/emoji-assets/LICENSE-CODE"] },
    { "name": "Twemoji (graphics)", "license": "CC-BY-4.0", "url": "https://github.com/twitter/twemoji", "notice": "Twemoji graphics by Twitter, Inc. and other contributors, licensed under CC-BY 4.0: https://creativecommons.org/licenses/by/4.0/", "files": ["frontend/node_modules/@misskey-dev/emoji-assets/LICENSE-TWEMOJI"] },
    { "name": "Fluent Emoji (graphics)", "license": "MIT", "url": "https://github.com/microsoft/fluentui-emoji", "files": ["frontend/node_modules/@misskey-dev/emoji-assets/LICENSE-FLUENT-EMOJI"] },
    { "name": "Emoji data (CLDR, emojilib)", "license": "Unicode-3.0 AND MIT", "files": ["frontend/node_modules/@misskey-dev/emoji-data/LICENSE-CLDR", "frontend/node_modules/@misskey-dev/emoji-data/LICENSE-EMOJILIB"] },
    { "name": "Shiki grammars (tm-grammars)", "license": "各文法のライセンス", "url": "https://github.com/shikijs/textmate-grammars-themes", "files": ["frontend/node_modules/tm-grammars/NOTICE"] },
    { "name": "Shiki themes (tm-themes)", "license": "各テーマのライセンス", "url": "https://github.com/shikijs/textmate-grammars-themes", "files": ["frontend/node_modules/tm-themes/NOTICE"] },
    { "name": "JSON for Modern C++ (llama.cpp)", "license": "MIT", "url": "https://github.com/nlohmann/json", "files": ["licenses/texts/nlohmann-json-LICENSE.txt"] },
    { "name": "cpp-httplib (llama.cpp)", "license": "MIT", "url": "https://github.com/yhirose/cpp-httplib", "files": ["licenses/texts/cpp-httplib-LICENSE.txt"] },
    { "name": "subprocess.h (llama.cpp)", "license": "Unlicense", "url": "https://github.com/sheredom/subprocess.h", "files": ["licenses/texts/sheredom-subprocess-LICENSE.txt"] },
    { "name": "SQLite", "license": "Public Domain", "url": "https://www.sqlite.org/", "files": ["licenses/texts/sqlite.txt"] },
    { "name": "libc++ (Android)", "license": "Apache-2.0 WITH LLVM-exception", "url": "https://libcxx.llvm.org/", "files": ["licenses/texts/Apache-2.0-with-LLVM-exception.txt"] }
  ]
}
```

Twemoji の `notice` の権利者の表記は、`LICENSE-TWEMOJI` と `@misskey-dev/emoji-assets` の `README.md` を読んで合わせる。

- [ ] **Step 5: Vite に組み込み、テンプレートの残りを消す**

`frontend/vite.config.ts`: `import { NPM_LICENSE_FILE, thirdPartyLicenses } from "./build/thirdPartyLicenses.ts";` を足し、

```ts
  plugins: [tailwindcss(), svelte(), thirdPartyLicenses(__dirname)],
  build: { license: { fileName: NPM_LICENSE_FILE } },
```

`frontend/tsconfig.node.json`: `"include": ["vite.config.ts", "build/**/*.ts", "src/lib/licenseTypes.ts"]`

`frontend/index.html` の `<link rel="icon" …favicon.svg…>` の行を削除し、`git rm frontend/public/icons.svg frontend/public/favicon.svg`。

spec の「### 2. npm の通知」の「識別子も本文もないパッケージがあれば、ビルドを失敗させる。」を「識別子がないか、本文がない(`licenses/supplement.json` の差し替えもない)パッケージがあれば、ビルドを失敗させる。」に直す(本文なしの通知を作らないため、厳しくする)。

- [ ] **Step 6: ビルドで確認する**

```bash
cd frontend && pnpm check && pnpm lint
rm -rf .licenses && pnpm build && ls dist/third-party-licenses.json dist/npm-licenses.json 2>&1
PATH="$HOME/.cache/tsumugi-747/tool/bin:$PATH" pnpm build:tauri
python3 -I -c 'import json; d=json.load(open("dist/third-party-licenses.json")); n={c["name"] for c in d["components"]}; print(len(d["components"]), len(d["texts"])); print([x for x in ["tsumugi","svelte","tailwindcss","symphonia","ring","Twemoji (graphics)","androidx.webkit:webkit"] if x not in n])'
du -h dist/third-party-licenses.json
```

Expected: 1 回目のビルドは成功し、2 つのファイルはどちらも「ない」。2 回目は `third-party-licenses.json: … components` と出る。欠けている名前の一覧は `[]`。サイズは数 MB 以内(10MB を超えたら止めて報告する)。

`pnpm build` がライセンスの検査で失敗した場合は、そのパッケージを確認し、`ALLOWED_NPM_LICENSES` か `npmTextOverrides` に足す。GPL 系の識別子が出たら足さずに報告する。

- [ ] **Step 7: コミット**

Run: `git check-ignore -v frontend/build/thirdPartyLicenses.ts licenses/supplement.json` → 何も出ない(無視されていると、コミットから黙って抜ける)

```bash
git add frontend/build frontend/src/lib/licenseTypes.ts frontend/vite.config.ts frontend/tsconfig.node.json frontend/package.json frontend/pnpm-lock.yaml frontend/index.html licenses docs/superpowers/specs/2026-12-04-issue-747-third-party-notices-design.md
git commit -m "feat(licenses): 通知を結合してthird-party-licenses.jsonに出力する(Issue #747)"
```

---

### Task 4: About からの表示

**Files:**
- Create: `frontend/src/lib/licenses.ts`, `frontend/src/ui/settings/LicensesDialog.svelte`
- Modify: `frontend/src/ui/settings/AboutSection.svelte`
- Test: `frontend/src/lib/licenses.test.ts`, `frontend/src/ui/settings/LicensesDialog.test.ts`, `frontend/src/ui/settings/AboutSection.test.ts`

**Interfaces:**
- Consumes: `LicenseBundle` / `LicenseComponent`(`lib/licenseTypes.ts`)、`/third-party-licenses.json`。
- Produces: `loadLicenses(fetchImpl?): Promise<LicenseBundle | null>`(`null` = このビルドには通知がない)。

- [ ] **Step 1: 読み込みの失敗するテストを書く**

`frontend/src/lib/licenses.test.ts`:

```ts
import { describe, expect, it, vi } from "vitest";
import { loadLicenses } from "./licenses";

const respond = (body: string, status = 200) => vi.fn().mockResolvedValue(new Response(body, { status }));

describe("loadLicenses", () => {
  it("通知を返す", async () => {
    expect(await loadLicenses(respond('{"components":[],"texts":[]}'))).toEqual({ components: [], texts: [] });
  });
  it("ファイルがなくて index.html が返る場合は null", async () => {
    expect(await loadLicenses(respond("<!doctype html><html></html>"))).toBeNull();
  });
  it("404 は null", async () => {
    expect(await loadLicenses(respond("", 404))).toBeNull();
  });
  it("ほかの失敗は例外", async () => {
    await expect(loadLicenses(respond("", 500))).rejects.toThrow("500");
  });
});
```

- [ ] **Step 2: 失敗を確認して、実装する**

`frontend/src/lib/licenses.ts`:

```ts
import type { LicenseBundle } from "./licenseTypes";

/** 第三者ライセンスの通知を読む(Issue #747)。このビルドに通知がなければ null。 */
export async function loadLicenses(fetchImpl: typeof fetch = fetch): Promise<LicenseBundle | null> {
  const res = await fetchImpl("/third-party-licenses.json");
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`ライセンスの読み込みに失敗しました(HTTP ${res.status})`);
  const body = await res.text();
  // 存在しないアセットには、Vite も Tauri も index.html を返す。
  if (body.trimStart().startsWith("<")) return null;
  return JSON.parse(body) as LicenseBundle;
}
```

Run: `cd frontend && npx vitest run src/lib/licenses.test.ts` → PASS

- [ ] **Step 3: 画面の失敗するテストを書く**

`frontend/src/ui/settings/LicensesDialog.test.ts`:

```ts
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";

const openUrl = vi.fn();
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
const loadLicenses = vi.fn();
vi.mock("../../lib/licenses", () => ({ loadLicenses }));

const { default: LicensesDialog } = await import("./LicensesDialog.svelte");
afterEach(() => {
  cleanup();
  loadLicenses.mockReset();
  openUrl.mockReset();
});

const bundle = {
  components: [
    { ecosystem: "rust", name: "ring", version: "0.17.14", license: "Apache-2.0 AND ISC", texts: [0, 1] },
    { ecosystem: "rust", name: "symphonia", version: "0.5.5", license: "MPL-2.0", texts: [2], sourceUrl: "https://s.test/x.crate" },
  ],
  texts: ["APACHE-BODY", "ISC-BODY", "MPL-BODY"],
};

describe("LicensesDialog", () => {
  it("部品を選ぶと、すべての本文を出す。選ぶ前は本文を描画しない", async () => {
    loadLicenses.mockResolvedValue(bundle);
    const { findByRole, queryByText, getByText } = render(LicensesDialog, { onclose: () => {} });
    const row = await findByRole("button", { name: /ring/ });
    expect(queryByText("APACHE-BODY")).toBeNull();
    await fireEvent.click(row);
    expect(getByText("APACHE-BODY")).toBeTruthy();
    expect(getByText("ISC-BODY")).toBeTruthy();
  });
  it("MPL の部品は、ソースの入手先を開ける", async () => {
    loadLicenses.mockResolvedValue(bundle);
    const { findByRole, getByRole } = render(LicensesDialog, { onclose: () => {} });
    await fireEvent.click(await findByRole("button", { name: /symphonia/ }));
    await fireEvent.click(getByRole("button", { name: "ソースコード" }));
    expect(openUrl).toHaveBeenCalledWith("https://s.test/x.crate");
  });
  it("通知がないビルドでは、その旨を出す", async () => {
    loadLicenses.mockResolvedValue(null);
    const { findByText } = render(LicensesDialog, { onclose: () => {} });
    expect(await findByText(/リリースビルドで生成されます/)).toBeTruthy();
  });
  it("読み込みの失敗を画面に出す", async () => {
    loadLicenses.mockRejectedValue(new Error("HTTP 500"));
    const { findByText } = render(LicensesDialog, { onclose: () => {} });
    expect(await findByText(/HTTP 500/)).toBeTruthy();
  });
});
```

Run: `cd frontend && npx vitest run src/ui/settings/LicensesDialog.test.ts` → FAIL

- [ ] **Step 4: 画面を書く**

`frontend/src/ui/settings/LicensesDialog.svelte`(寸法と文字サイズは `docs/design/style-guide.md` の段階を使う):

```svelte
<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Modal from "../Modal.svelte";
  import { loadLicenses } from "../../lib/licenses";
  import type { LicenseBundle, LicenseComponent, LicenseEcosystem } from "../../lib/licenseTypes";

  // 第三者ライセンスの通知の一覧と本文(Issue #747)。本文は大きいので、選んだ部品の分だけ描画する。
  let { onclose }: { onclose: () => void } = $props();

  const LABELS: Record<LicenseEcosystem, string> = {
    app: "このアプリ", rust: "Rust クレート", npm: "npm パッケージ", android: "Android の依存", other: "その他",
  };

  let bundle = $state.raw<LicenseBundle | null | undefined>(undefined);
  let err = $state<string | null>(null);
  let selected = $state.raw<LicenseComponent | null>(null);

  $effect(() => {
    loadLicenses().then(
      (b) => (bundle = b),
      (e) => (err = String(e)),
    );
  });
</script>

<Modal title="オープンソースライセンス" {onclose} width="640px" maxHeight="80vh">
  <div class="min-h-0 flex-1 overflow-y-auto">
    {#if err}
      <p class="m-0 text-sm text-destructive">{err}</p>
    {:else if bundle === undefined}
      <p class="m-0 text-sm text-muted-foreground">読み込み中…</p>
    {:else if bundle === null}
      <p class="m-0 text-sm text-muted-foreground">このビルドにはライセンスの通知がありません。通知はリリースビルドで生成されます。</p>
    {:else if selected}
      <button type="button" class="mb-2 border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => (selected = null)}>一覧に戻る</button>
      <h3 class="m-0 break-all text-sm font-bold">{selected.name} {selected.version}</h3>
      <p class="mt-0 mb-2 text-sm text-muted-foreground">{selected.license}</p>
      {#if selected.authors?.length}<p class="mt-0 mb-2 break-all text-sm">{selected.authors.join(", ")}</p>{/if}
      <div class="mb-2 flex gap-3">
        {#if selected.url}
          <button type="button" class="border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => openUrl(selected!.url!)}>プロジェクト</button>
        {/if}
        {#if selected.sourceUrl}
          <button type="button" class="border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => openUrl(selected!.sourceUrl!)}>ソースコード</button>
        {/if}
      </div>
      {#each selected.texts as i (i)}
        <pre class="m-0 mb-3 whitespace-pre-wrap break-words rounded-lg border border-border p-2 text-xs">{bundle.texts[i]}</pre>
      {/each}
    {:else}
      {#each Object.entries(LABELS) as [ecosystem, label] (ecosystem)}
        {@const items = bundle.components.filter((c) => c.ecosystem === ecosystem)}
        {#if items.length}
          <h3 class="mb-1 mt-2 text-sm font-bold">{label}</h3>
          <ul class="m-0 list-none p-0">
            {#each items as c (c.name + c.version)}
              <li>
                <button type="button" class="flex w-full justify-between gap-3 border-0 bg-transparent px-0 py-1 text-left text-sm text-foreground hover:underline" onclick={() => (selected = c)}>
                  <span class="min-w-0 break-all">{c.name} {c.version}</span>
                  <span class="flex-none text-muted-foreground">{c.license}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {/each}
    {/if}
  </div>
</Modal>
```

Run: 同じテスト → PASS

- [ ] **Step 5: About にボタンを足す(テストが先)**

`AboutSection.test.ts` の、ほかの `vi.mock` の並びに `vi.mock("../../lib/licenses", () => ({ loadLicenses: vi.fn().mockResolvedValue(null) }));` を足し(jsdom で相対 URL の `fetch` を実行しないため)、次のテストを足す:

```ts
describe("AboutSection ライセンス(Issue #747)", () => {
  it("ボタンでオープンソースライセンスを開く", async () => {
    const { getByTestId } = render(AboutSection);
    await fireEvent.click(getByTestId("settings-open-licenses"));
    expect(document.body.textContent).toContain("オープンソースライセンス");
    expect(document.querySelector('[role="dialog"]')).toBeTruthy();
  });
});
```

`AboutSection.svelte`: `import LicensesDialog from "./LicensesDialog.svelte";` と `let showLicenses = $state(false);` を足し、ライセンスの `dd` を次にする。

```svelte
    <dd class="m-0 break-all text-sm">
      MIT
      <button type="button" class="ml-2 border-0 bg-transparent p-0 text-sm text-primary hover:underline" data-testid="settings-open-licenses" onclick={() => (showLicenses = true)}>オープンソースライセンス</button>
    </dd>
```

末尾の `</div>` の前に:

```svelte
  {#if showLicenses}<LicensesDialog onclose={() => (showLicenses = false)} />{/if}
```

spec の「### 5. 出力と表示」の「外部リンクは、既存の `lib/externalLinks.ts` の経路で開く。」を「外部リンクは、About の画面と同じく `openUrl` を呼ぶボタンで開く。」に直し、このコミットに含める。

Run: `cd frontend && pnpm test && pnpm check && pnpm lint` → すべて成功

- [ ] **Step 6: コミット**

```bash
git add docs/superpowers/specs/2026-12-04-issue-747-third-party-notices-design.md frontend/src/lib/licenses.ts frontend/src/lib/licenses.test.ts frontend/src/ui/settings/LicensesDialog.svelte frontend/src/ui/settings/LicensesDialog.test.ts frontend/src/ui/settings/AboutSection.svelte frontend/src/ui/settings/AboutSection.test.ts
git commit -m "feat(licenses): Aboutからオープンソースライセンスを表示する(Issue #747)"
```

---

### Task 5: CI、AUR、ドキュメント

**Files:**
- Modify: `.github/workflows/test.yml`, `release.yml`, `nightly.yml`, `packaging/aur/tsumugi/PKGBUILD`, `packaging/aur/tsumugi-git/PKGBUILD`, `README.md`, `CLAUDE.md`, `docs/guide/user-guide.md`

**Interfaces:**
- Consumes: `pnpm --dir frontend build:tauri`(Task 1、Task 3)。

- [ ] **Step 1: `test.yml` に検出のジョブを足す**(`android-build` の前)

```yaml
  # 許可していないライセンスの依存は、リリースビルドが失敗する。PR の時点で気付くためのジョブ(Issue #747)。
  licenses:
    needs: changes
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v4
      - uses: dtolnay/rust-toolchain@stable
        if: needs.changes.outputs.code == 'true'
      - uses: taiki-e/install-action@26e9283f268b880168bdbd2c545dfcd60ec2c6ab # v2.87.13
        if: needs.changes.outputs.code == 'true'
        with:
          tool: cargo-about@0.8.4
      - uses: pnpm/action-setup@f40ffcd9367d9f12939873eb1018b921a783ffaa # v4
        if: needs.changes.outputs.code == 'true'
        with:
          version: 11.3.0
      - uses: actions/setup-node@820762786026740c76f36085b0efc47a31fe5020 # v7.0.0
        if: needs.changes.outputs.code == 'true'
        with:
          node-version: 22
          cache: pnpm
          cache-dependency-path: frontend/pnpm-lock.yaml
      - name: pnpm install
        if: needs.changes.outputs.code == 'true'
        working-directory: frontend
        run: pnpm install --frozen-lockfile
      # 生成だけでなく結合まで通す(結合の失敗が、タグを打つまで分からないことを防ぐ)。
      - name: ライセンス通知を生成して結合できること
        if: needs.changes.outputs.code == 'true'
        run: |
          pnpm --dir frontend build:tauri
          test -s frontend/dist/third-party-licenses.json
```

- [ ] **Step 2: `release.yml` と `nightly.yml` の、デスクトップと Android の 4 ジョブに足す**(各ジョブの `pnpm install` の直後)

```yaml
      - uses: taiki-e/install-action@26e9283f268b880168bdbd2c545dfcd60ec2c6ab # v2.87.13
        with:
          tool: cargo-about@0.8.4
```

Run: `grep -c 'cargo-about@0.8.4' .github/workflows/{release,nightly,test}.yml` → `2` `2` `1`

- [ ] **Step 3: AUR の 2 つの PKGBUILD を直す**

`packaging/aur/tsumugi/PKGBUILD` と `packaging/aur/tsumugi-git/PKGBUILD`:
- `makedepends` に `'cargo-about'` を足す。
- `prepare()` の `cargo fetch --locked --target "$(rustc -vV | sed -n 's/host: //p')"` を次にする。

```bash
  # All targets: the license notices (cargo-about) resolve the whole dependency graph.
  cargo fetch --locked
```

Run: 各ディレクトリの PKGBUILD を一時ディレクトリにコピーして `makepkg --printsrcinfo | grep cargo-about` → `makedepends = cargo-about`

注意: `tsumugi` が取得する v0.13.1 のソースにはこの仕組みがなく、次のリリースから有効になる。

- [ ] **Step 4: ドキュメント**

`README.md` の「必要環境」に足す:

```markdown
- リリースビルド(`cargo tauri build`)には `cargo-about` 0.8.4(`cargo install cargo-about --version 0.8.4 --locked`)。配布物に含めるライセンス通知を生成する
```

`CLAUDE.md` の「Commands」のコードブロックの後に段落を足す:

```markdown
Third-party license notices (Issue #747): a release `cargo tauri build` needs `cargo-about` 0.8.4 — `beforeBuildCommand` runs `frontend/scripts/generate-rust-licenses.mjs` (skipped when `TAURI_ENV_DEBUG=true`, so dev/debug builds and plain `cargo build` don't need it), and the Vite plugin `frontend/build/thirdPartyLicenses.ts` merges that with Vite's `build.license`, `licenses/supplement.json` and `licenses/android-dependencies.json` into `dist/third-party-licenses.json` (shown from About). A new dependency with a license not listed in `src-tauri/about.toml` / `ALLOWED_NPM_LICENSES` fails the build: check the terms before adding it. Anything that is not a package dependency (bundled assets, vendored C/C++) goes into `licenses/supplement.json` by hand. After changing Android dependencies run `./gradlew :app:licenseeAndroidUniversalRelease` in `src-tauri/gen/android` and `node scripts/android-licenses.mjs <artifacts.json>` in `frontend` (CI checks it).
```

`docs/guide/user-guide.md` の「## 設定画面」の箇条書きの最後に足す:

```markdown
- **Tsumugiについて**: バージョンとリポジトリ。「オープンソースライセンス」から、このアプリが含む第三者の部品のライセンスを読めます(リリースされた配布物と、`cargo tauri build` で作ったビルドで表示されます)。
```

- [ ] **Step 5: コミット**

```bash
git add .github/workflows packaging/aur/tsumugi/PKGBUILD packaging/aur/tsumugi-git/PKGBUILD README.md CLAUDE.md docs/guide/user-guide.md
git commit -m "ci(licenses): リリースとAURのビルドにcargo-aboutを足し、PRで検出する(Issue #747)"
```

---

### Task 6: 配布物での確認

**Files:** 変更なし(問題が見つかった場合は、原因のタスクに戻る)

- [ ] **Step 1: テスト一式**

Run: `cd frontend && pnpm test && pnpm check && pnpm lint` と `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test` → 成功

- [ ] **Step 2: ネットワークなしで生成できる**

```bash
cd src-tauri && cargo fetch --locked && cd ..
PATH="$HOME/.cache/tsumugi-747/tool/bin:$PATH" CARGO_NET_OFFLINE=true unshare -rn node frontend/scripts/generate-rust-licenses.mjs
```

Expected: 成功

- [ ] **Step 3: 埋め込みのリリースビルドで、画面を確認する(CSP が有効)**

`PATH="$HOME/.cache/tsumugi-747/tool/bin:$PATH" CARGO_BUILD_JOBS=4 cargo tauri build --no-bundle` を実行し(`free -h` を先に確認、`systemd-run --user --scope -p MemoryMax=10G` を付ける)、ログに `third-party-licenses.json: … components` が出ることを確認する。
できた `src-tauri/target/release/tsumugi` を、`e2e/scripts/run-app.sh`(`TSUMUGI_E2E_BINARY`)+ `tauri-driver` で隔離して起動し、設定 → 「Tsumugiについて」→ 「オープンソースライセンス」を開いて、次を確認する: 一覧が出る、`ring` を選ぶと本文が 2 つ出る、`symphonia` に「ソースコード」がある、`window.__cspViolations` が空。実行後、`TSUMUGI_E2E_RUN_TOKEN` を持つプロセスが残っていないことを確認する(残っていれば、起動元の `run-app.sh` を PID 指定で終了する)。

- [ ] **Step 4: クリーンな Arch で `tsumugi-git` をビルドする**

`archlinux:base-devel` のコンテナ(`--memory=9g --cpuset-cpus=0-3`)で、このブランチをソースにして `makepkg -s` する。PKGBUILD は一時ディレクトリにコピーし、`source=("tsumugi::git+file:///repo#branch=feat/issue-747-third-party-notices")` に書き換え、リポジトリを `/repo` に読み取り専用でマウントする(`git config --global --add safe.directory /repo/.git` をビルドユーザーで実行する)。
Expected: ビルドが成功し、ログに `third-party-licenses.json: … components` が出る。終了後、イメージとビルドディレクトリを削除する。

- [ ] **Step 5: 後片付け**

`rm -rf ~/.cache/tsumugi-747` と `git status`(意図しない変更がないこと)。

- [ ] **Step 6: 結果をまとめて報告する**

確認できたことと、できなかったこと(Windows、macOS、Android の実際の配布物の画面)を分けて報告する。push と PR の作成は、指示を受けてから行う(PR 本文は `Fixes #747`、`licenses` ジョブはブランチ保護の必須チェックに含まれていないことを書く)。

---

## 追記(2026-12-04): 本文の規則の統一

最初の実装のあと、`cargo-about` の本文が 93 クレートで権利者名の空欄の標準文面になっていた(うち 49 は、パッケージにファイルがあるのに拾えていない)ことが分かった。spec の「本文の規則」に合わせて直す。Task 1〜6 の本文の読み方の記述は、この追記が優先する。各タスクは、失敗するテストを先に書く。

### Task 7: パッケージのファイルを本文にする
- Modify: `frontend/build/thirdPartyLicenses.ts`(+ test)、`licenses/supplement.json`、`src-tauri/about.toml`(`ring` の clarification を削除)
- Create: `licenses/overrides/`(本文と `README.md`)
- Interfaces: `readLicenseFiles(dir: string, extra?: string): string[]`(名前順。`extra` は `license-file`)。`fromCargo(json, overrides: Record<string, string[]>, readFiles?)`、`fromNpm(entries, allowed, readTexts: (name, version) => string[], overrides: Record<string, string>)`。本文がなければ、部品名と直し方を含む `Error`。
- テスト: 対象と対象外のファイル名、`LICENSES/`、`license-file`、差し替えの優先順位(ファイルがあれば使わない)、リポジトリ単位の差し替え、本文なしで失敗、実際の `supplement.json` の差し替えのファイルが全部ある。
- 確認: `pnpm build:tauri` が通り、通知に `<copyright holders>` が 1 件もない。
- 差し替えは、`gh api` でリポジトリの直下のライセンスファイルを取得して作る。中身がライセンス文であることを読んで確かめる。取得できないものがあれば止めて報告する。

### Task 8: Android の `NOTICE`
- Modify: `src-tauri/gen/android/app/build.gradle.kts`(`collectDependencyNotices` タスク)、`frontend/scripts/android-licenses.mjs`(+ test)、`licenses/android-dependencies.json`、`fromAndroid`、`.github/workflows/test.yml`
- 一覧の項目に `notice?: string` を足す。`convert(artifacts, notices: Record<string, string>)`。
- 確認: `jackson` の 4 件に `notice` が入る。`--check` が通る。

### Task 9: ログイン前の導線と仕上げ
- Modify: アカウント追加の画面(+ test)、`CLAUDE.md`、`docs/guide/user-guide.md`
- 確認: `pnpm test` / `check` / `lint`、リリースビルドで、アカウントのない状態から通知が開けること、空欄の本文がないこと。

