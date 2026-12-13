// Rust が渡すコードと引数を、画面の言語の文にする(Issue #782)。
import type { UiMessage } from "../bindings/tauri.gen";
import { t } from "./i18n";

export function uiMessageText(msg: UiMessage): string {
  switch (msg.code) {
    case "columnSourceUnsupported":
      return t("error_column_source_unsupported");
    case "columnTqlNeedsFrom":
      return t("error_column_tql_needs_from");
    case "columnNeedsSource":
      return t("error_column_needs_source");
    case "columnMentionsUnsupported":
      return t("error_column_mentions_unsupported");
    case "columnNoValidSource":
      return t("error_column_no_valid_source");
    case "reportEmpty":
      return t("error_report_empty");
    case "reportTooLong":
      return t("error_report_too_long", { max: msg.max });
    default: {
      // 文言を足し忘れると、ここで型チェックが失敗する。
      const unknown: never = msg;
      return (unknown as { code: string }).code;
    }
  }
}
