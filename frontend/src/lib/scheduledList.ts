// 予約一覧(ScheduledModal)の行の型と、ローカル予約の表示用ヘルパ。Svelte に依存しない。
import type { LocalScheduleStatus, ScheduledNote } from "../bindings/tauri.gen";
import { t } from "./i18n";

/// 予約一覧の 1 行。サーバー予約(notes/drafts)とローカル予約(tsumugi が保持して投稿する)を同じ形で扱う。
export type ScheduledListItem =
  | { origin: "server"; note: ScheduledNote }
  | { origin: "local"; note: ScheduledNote; status: LocalScheduleStatus; error: string | null };

/// ローカル予約は、tsumugi が起動している間しか投稿できない。予約時と一覧で伝える。
export const localScheduleNotice = (): string => t("lib_schedule_local_notice");

/// ローカル予約の状態の表示名。待機中(pending)は予約日時だけで足りるので表示しない。
export function localStatusLabel(status: LocalScheduleStatus): string | null {
  switch (status) {
    case "posting":
      return t("lib_scheduled_posting");
    case "expired":
      return t("lib_scheduled_expired");
    case "failed":
      return t("scheduled_failed");
    default:
      return null;
  }
}
