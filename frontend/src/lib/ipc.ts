// Tauri command のラッパ。生成された bindings の Result を unwrap し、
// 失敗時は型付き Error を Error オブジェクトに変換して throw する。
import { invoke } from "@tauri-apps/api/core";
import { commands, type Error as ApiError, type HapticPattern, type UiMessage } from "../bindings/tauri.gen";
import { resolveSoundChoice } from "./soundChoice";
import { t } from "./i18n";
import { uiMessageText } from "./uiMessage";

export { commands };
export * from "../bindings/tauri.gen";

type Result<T> = { status: "ok"; data: T } | { status: "error"; error: ApiError };

/// IPC(Rust 側の型付きエラー)から作るエラー。`String(e)` が `Error: ` を付けず、message だけを返す
/// (各画面は `String(e)` をそのまま表示するため。Issue #553)。
/// IPC を経由しない通常の JS 例外は従来どおり `Error: …` で出るので、バグと見分けられる。
export class AppError extends Error {
  /// Rust がコードで返したエラーのコード。画面はこれで分岐する(文言は翻訳で変わる)。
  code?: UiMessage["code"];
  constructor(message: string, code?: UiMessage["code"]) {
    super(message);
    this.name = "AppError";
    this.code = code;
  }
  override toString(): string {
    return this.message;
  }
}

function appError(e: ApiError): AppError {
  return new AppError(formatError(e), e.kind === "localized" ? e.message.code : undefined);
}

export async function unwrap<T>(p: Promise<Result<T>>): Promise<T> {
  const r = await p;
  if (r.status === "ok") return r.data;
  throw appError(r.error);
}

/// 403 (kind: "forbidden") を ForbiddenError として throw する unwrap。
/// 呼び出し元は accountId を渡し、store 側で「再認証」アクションをログに出せるようにする。
export class ForbiddenError extends AppError {
  accountId: string;
  constructor(accountId: string, message: string) {
    super(message); // forbidden はコードを持たない
    this.name = "ForbiddenError";
    this.accountId = accountId;
  }
}

export async function unwrapAcc<T>(accountId: string, p: Promise<Result<T>>): Promise<T> {
  const r = await p;
  if (r.status === "ok") return r.data;
  if (r.error.kind === "forbidden") throw new ForbiddenError(accountId, formatError(r.error));
  throw appError(r.error);
}

/// 利用者に見せるエラー文。`kind` の接頭辞は付けず、message だけを返す。
/// message を持たない種別は日本語の文にする。
export function formatError(e: ApiError): string {
  if (e.kind === "localized") return uiMessageText(e.message);
  if ("message" in e) return e.message;
  switch (e.kind) {
    case "rateLimited":
      return t("lib_rate_limited");
  }
}

export interface PlayNotifySoundOptions {
  /// 生成が終わった時点で true を返したら、鳴らさずに捨てる(「待たない」・編集された、など)。
  /// 捨てた生成の失敗は、beep も onError も出さない。
  isStale?: () => boolean;
  /// 鳴らした・捨てた・失敗した、のどれでも 1 回呼ぶ(MML の試聴の「生成中」表示を戻す)。
  onSettled?: () => void;
}

/// 通知音を鳴らす(Issue #12: 実際の再生は Rust 側の play_notify_sound コマンドで行う)。
/// 呼び出し側は結果を待つ必要がないため fire-and-forget。IPC 層自体の失敗(コマンド未登録等の
/// 開発時ミスなど)で unhandled promise rejection にならないよう、ここで一括して握りつぶす
/// (play_notify_sound コマンド自体は常に Ok を返す設計で、失敗は Rust 側で warn ログのみ)。
/// mml: は再生前に data: URL へ解決し、失敗したら beep で代替する(理由は onError に渡す)。
export function playNotifySound(choice: string, onError?: (e: unknown) => void, opts?: PlayNotifySoundOptions): void {
  void (async () => {
    try {
      let resolved = choice;
      try {
        resolved = await resolveSoundChoice(choice);
      } catch (e) {
        if (opts?.isStale?.()) return;
        onError?.(e);
        resolved = "beep"; // 解決できなくても通知は止めない
      }
      if (opts?.isStale?.()) return;
      await unwrap(commands.playNotifySound(resolved));
    } finally {
      opts?.onSettled?.();
    }
  })().catch(() => {});
}

/// 読み上げを依頼する(Issue #625)。`text` は `speechText.ts` が整形した文。fire-and-forget で、
/// 失敗(エンジン未設定・キューの拒否・IPC 自体の失敗)はノートの表示を妨げないよう握りつぶし、理由だけ onError に渡す。
export function speakNote(columnId: string, noteId: string, text: string, onError?: (e: unknown) => void): void {
  void unwrap(commands.speakNote(columnId, noteId, text)).catch((e) => onError?.(e));
}

/// ハプティクス(振動)を発火する(Issue #26)。isMobilePlatform && 設定ONの場合のみ呼ぶこと
/// (このガードは呼び出し側の責務。ここでは行わない)。IPC自体の失敗(未対応デバイス等)は
/// UXに影響しないため握りつぶす(playNotifySoundと同じfire-and-forgetパターン)。
export function vibrate(pattern: HapticPattern): void {
  void unwrap(commands.vibrate(pattern)).catch(() => {});
}

/// `fetch_url_bytes`(生バイト列を返すので specta の型生成に載らず、invoke を直に呼ぶ。lib.rs の invoke_handler 参照)。
/// 失敗は Rust の型付きエラーがそのまま届くので、他のコマンドと同じく AppError にする。
/// そのままログに出すと `[object Object]` になる。
export async function fetchUrlBytes(url: string): Promise<ArrayBuffer> {
  try {
    return await invoke<ArrayBuffer>("fetch_url_bytes", { url });
  } catch (e) {
    if (typeof e === "object" && e !== null && "kind" in e) throw appError(e as ApiError);
    throw e;
  }
}

/// ファイルの許可が消えていた(`FILE_NOT_GRANTED`。上限で追い出された、など)ときは、選び直す案内にする。
/// それ以外のエラーは、そのまま文字列にする(Issue #612)。
export function fileErrorMessage(e: unknown): string {
  const text = String(e);
  return text.includes("FILE_NOT_GRANTED") ? t("lib_file_reselect") : text;
}
