// Rust が渡すコードと引数を、画面の言語の文にする(Issue #782)。
import type { SpeechBadResponse, UiMessage } from "../bindings/tauri.gen";
import { t } from "./i18n";

function speechBadResponseText(reason: SpeechBadResponse, detail: string): string {
  switch (reason) {
    case "other":
      return detail ? t("error_speech_bad_response_detail", { detail }) : t("error_speech_bad_response");
    case "notJsonObject":
      return t("error_speech_bad_response_not_json_object");
    case "notWav":
      return t("error_speech_bad_response_not_wav");
    case "tooLarge":
      return t("error_speech_bad_response_too_large");
  }
}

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
    case "translateModelNotReady":
      return t("note_translate_model_not_ready");
    case "translateTextTooLong":
      return t("note_translate_too_long");
    case "translateLangUnsupported":
      return t("note_translate_lang_unsupported");
    case "translateUnsupported":
      return t("note_translate_local_unsupported");
    case "speechNotConfigured":
      return t("error_speech_not_configured");
    case "speechNoVoice":
      return t("lib_speech_no_voice");
    case "speechTextTooLong":
      return t("error_speech_text_too_long");
    case "speechCoreNotReady":
      return t("lib_speech_not_ready");
    case "speechCoreLoadFailed":
      return t("lib_speech_load_failed");
    case "speechCoreUnsupported":
      return t("lib_speech_unsupported");
    case "speechUnreachable":
      return msg.detail ? t("error_speech_unreachable_detail", { detail: msg.detail }) : t("error_speech_unreachable");
    case "speechBadResponse":
      return speechBadResponseText(msg.reason, msg.detail);
    case "speechHttpClientFailed":
      return t("error_speech_http_client", { detail: msg.detail });
    case "downloadHttp":
      return t("error_download_http", { status: msg.status });
    case "downloadCancelled":
      return t("error_download_cancelled");
    case "downloadNetwork":
      return t("error_download_network");
    case "downloadHashMismatch":
      return t("error_download_hash_mismatch");
    case "downloadSizeMismatch":
      return t("error_download_size_mismatch");
    case "downloadNoSpace":
      return t("error_download_no_space");
    case "downloadBadResponse":
      return t("error_download_bad_response");
    case "downloadIo":
      return t("error_download_io");
    case "archiveUnsafe":
      return t("error_archive_unsafe");
    case "archiveTooLarge":
      return t("error_archive_too_large");
    case "archiveMissingFile":
      return t("error_archive_missing_file");
    case "archiveBadFormat":
      return t("error_archive_bad_format");
    case "archiveIo":
      return t("error_archive_io");
    case "alreadyDownloading":
      return t("error_already_downloading");
    case "deleteInProgress":
      return t("error_delete_in_progress");
    case "modelAlreadyInstalled":
      return t("error_model_already_installed");
    case "alreadyInstalled":
      return t("error_already_installed");
    case "unknownPackTarget":
      return t("error_unknown_pack_target");
    case "cannotDeleteWhileDownloading":
      return t("error_cannot_delete_while_downloading");
    case "modelDeleteFailed":
      return t("error_model_delete_failed");
    case "packDeleteFailed":
      return t("error_pack_delete_failed");
    case "licenseConsentRequired":
      return t("error_license_consent_required");
    case "termsConsentRequired":
      return t("error_terms_consent_required");
    case "detail":
      return msg.detail;
    default: {
      // 文言を足し忘れると、ここで型チェックが失敗する。
      const unknown: never = msg;
      return (unknown as { code: string }).code;
    }
  }
}
