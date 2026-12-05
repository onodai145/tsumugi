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
  const cargo = (args) => {
    const status = io.cargo(args);
    if (status === "no-cargo") throw new Error("cargo が見つかりません。Rust のツールチェーンを入れて、PATH を確認してください。");
    return status;
  };
  for (const step of steps) {
    if (step === "remove") io.remove();
    else if (step === "check-tool") {
      if (cargo(["about", "--version"]) !== 0) throw new Error(INSTALL_HINT);
    } else if (step === "fetch") {
      if (cargo(["fetch", "--locked", "--manifest-path", manifest]) !== 0) throw new Error("cargo fetch に失敗しました");
    } else if (step === "generate") {
      const args = ["about", "generate", "--offline", "--locked", "--fail", "--format", "json",
        "-c", config, "-m", manifest, "-o", OUTPUT];
      if (cargo(args) !== 0) throw new Error("cargo about generate に失敗しました");
    }
  }
}

const realIo = {
  remove() {
    rmSync(OUTPUT, { force: true });
    mkdirSync(path.dirname(OUTPUT), { recursive: true });
  },
  cargo(args) {
    const result = spawnSync("cargo", args, { stdio: "inherit" });
    return result.error?.code === "ENOENT" ? "no-cargo" : (result.status ?? 1);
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
