import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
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
  it("cargo 自体がなければ、cargo-about ではなく cargo がないと伝える", () => {
    const t = io({ "check-tool": "no-cargo" });
    expect(() => runSteps(["remove", "check-tool", "generate"], t)).toThrow(/^cargo が見つかりません/);
  });
  it("cargo-about がなければ、入れ方を示して失敗する", () => {
    const t = io({ "check-tool": 101 });
    expect(() => runSteps(["remove", "check-tool", "generate"], t)).toThrow(/cargo install cargo-about --version 0\.8\.4/);
    expect(t.calls).not.toContain("generate");
  });
});

describe("tauri の beforeBuildCommand", () => {
  // プラットフォーム別の設定は beforeBuildCommand を上書きする。1 つでも漏れると、その配布物に通知が入らない。
  it("すべての設定が、通知を生成するスクリプトを通る", () => {
    const dir = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "src-tauri");
    const commands = readdirSync(dir)
      .filter((f) => /^tauri(\..+)?\.conf\.json$/.test(f))
      .map((f) => [f, JSON.parse(readFileSync(path.join(dir, f), "utf8")).build?.beforeBuildCommand])
      .filter(([, command]) => command !== undefined);
    expect(commands.map(([f]) => f)).toContain("tauri.android.conf.json");
    for (const [f, command] of commands) expect(command, f).toMatch(/ build:tauri$/);
  });
});
