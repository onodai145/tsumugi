// プラグイン(Issue #559)の画面側の状態。一覧はメニューの組み立てに使う。
// 有効かどうかと権限の確認は Rust 側が行うので、ここは表示のためだけに持つ。
import {
  commands,
  unwrap,
  type PluginInfo,
  type PluginList,
  type PluginRunResult,
  type PluginTarget,
} from "./ipc";
import { isReservedEditChord, pluginAction, type PluginKeyAction, type PluginKind } from "./keymap";

export interface PluginMenuItem {
  /// `プラグインID/操作ID`
  key: string;
  pluginId: string;
  actionId: string;
  label: string;
  pluginName: string;
}

export const plugins = $state<{
  enabled: boolean;
  list: PluginInfo[];
  notice: { id: number; text: string; error: boolean } | null;
  running: string[];
}>({ enabled: false, list: [], notice: null, running: [] });

let noticeId = 0;

export function applyPluginList(l: PluginList): void {
  plugins.enabled = l.enabled;
  plugins.list = l.plugins;
}

export async function loadPlugins(): Promise<void> {
  try {
    applyPluginList(await unwrap(commands.getPlugins()));
  } catch (e) {
    console.error("failed to load plugins", e);
  }
}

export function actionsFor(on: PluginTarget["type"]): PluginMenuItem[] {
  if (!plugins.enabled) return [];
  return plugins.list
    .filter((p) => p.enabled && !p.problem)
    .flatMap((p) =>
      p.actions
        .filter((a) => a.on === on)
        .map((a) => ({
          key: `${p.id}/${a.id}`,
          pluginId: p.id,
          actionId: a.id,
          label: a.label,
          pluginName: p.name,
        })),
    );
}

export type LivePluginItem = PluginMenuItem & { on: PluginKind };

const KINDS: PluginKind[] = ["note", "user", "compose"];

/// 今動かせるプラグインの操作(全体スイッチがオン、プラグインが有効で問題なし)。キーの割り当ての行とキーマップの元。
export function livePluginItems(): LivePluginItem[] {
  return KINDS.flatMap((on) => actionsFor(on).map((i) => ({ ...i, on })));
}

export function livePluginActions(): PluginKeyAction[] {
  return livePluginItems().map((i) => pluginAction(i.pluginId, i.actionId));
}

/// このキーが割り当てられている、`on` 種類の操作。
export function pluginKeyItem(
  chord: string,
  overrides: Record<string, string>,
  on: PluginKind,
): PluginMenuItem | null {
  if (isReservedEditChord(chord)) return null; // 保存されていても、文字の編集を奪わない
  return actionsFor(on).find((i) => overrides[pluginAction(i.pluginId, i.actionId)] === chord) ?? null;
}

export function findPluginAction(pluginId: string, actionId: string): LivePluginItem | null {
  return livePluginItems().find((i) => i.pluginId === pluginId && i.actionId === actionId) ?? null;
}

export function isRunning(key: string): boolean {
  return plugins.running.includes(key);
}

export function notify(text: string, error: boolean): void {
  plugins.notice = { id: ++noticeId, text, error };
}

/// プラグインの message を、どのプラグインのものか分かる形にする(エラーの通知は名前つき)。
export function pluginNotice(item: PluginMenuItem, message: string): string {
  return `${item.pluginName}: ${message}`;
}

export function dismissNotice(): void {
  plugins.notice = null;
}

export async function runPlugin(
  accountId: string,
  item: PluginMenuItem,
  target: PluginTarget,
): Promise<PluginRunResult | null> {
  if (isRunning(item.key)) return null;
  plugins.running.push(item.key);
  try {
    const result = await unwrap(
      commands.runPluginAction(accountId, item.pluginId, item.actionId, target),
    );
    if (result.message) notify(pluginNotice(item, result.message), false);
    return result;
  } catch (e) {
    notify(String(e), true);
    return null;
  } finally {
    plugins.running = plugins.running.filter((k) => k !== item.key);
  }
}
