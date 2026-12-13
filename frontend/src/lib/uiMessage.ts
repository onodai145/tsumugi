// Rust が渡すコードと引数を、画面の言語の文にする(Issue #782)。
import type { ImportTarget, SpeechBadResponse, UiMessage, UrlField, UrlProblem } from "../bindings/tauri.gen";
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

function externalUrlProblemText(problem: UrlProblem): string {
  switch (problem) {
    case "tooLong":
      return t("error_url_too_long");
    case "whitespace":
      return t("error_url_whitespace");
    case "invalid":
      return t("error_url_invalid");
    case "scheme":
      return t("error_url_scheme");
    case "noHost":
      return t("error_url_no_host");
    case "credentials":
      return t("error_url_credentials");
    case "needsQuery":
      return t("error_url_needs_query");
    case "queryInHost":
      return t("error_url_query_in_host");
  }
}

function externalUrlText(field: UrlField | null, problem: UrlProblem): string {
  const text = externalUrlProblemText(problem);
  if (field === null) return text;
  const name = field === "searchEngine" ? t("error_url_field_search_engine") : t("error_url_field_summaly_proxy");
  return t("error_url_with_field", { field: name, problem: text });
}

function importTargetText(target: ImportTarget): string {
  switch (target) {
    case "account":
      return t("error_import_target_account");
    case "group":
      return t("error_import_target_group");
    case "column":
      return t("error_import_target_column");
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
    case "externalUrl":
      return externalUrlText(msg.field, msg.problem);
    case "proxyUrlChanged":
      return t("error_proxy_url_changed");
    case "speechUrlEmpty":
      return t("error_speech_url_empty");
    case "speechUrlInvalid":
      return t("error_speech_url_invalid");
    case "speechUrlScheme":
      return t("error_speech_url_scheme");
    case "speechUrlNoHost":
      return t("error_speech_url_no_host");
    case "speechUrlCredentials":
      return t("error_speech_url_credentials");
    case "speechUrlQueryFragment":
      return t("error_speech_url_query_fragment");
    case "speechVoiceIdTooLong":
      return t("error_speech_voice_id_too_long");
    case "speechSpeedRange":
      return t("error_speech_speed_range", { min: msg.min, max: msg.max });
    case "speechVolumeRange":
      return t("error_speech_volume_range", { min: msg.min, max: msg.max });
    case "importFileTooLarge":
      return t("error_import_file_too_large");
    case "importNotSettingsFile":
      return t("error_import_not_settings_file");
    case "importDuplicateAccount":
      return t("error_import_duplicate_account");
    case "importAccountIdConflict":
      return t("error_import_account_id_conflict");
    case "importAccountIdTokenConflict":
      return t("error_import_account_id_token_conflict");
    case "importColumnUnknownAccount":
      return t("error_import_column_unknown_account");
    case "importColumnUnknownGroup":
      return t("error_import_column_unknown_group");
    case "importPaneUnknownGroup":
      return t("error_import_pane_unknown_group");
    case "importNotJson":
      return t("error_import_not_json", { detail: msg.detail });
    case "importInvalidContent":
      return t("error_import_invalid_content", { detail: msg.detail });
    case "importInvalidTql":
      return t("error_import_invalid_tql", { detail: msg.detail });
    case "importNewerVersion":
      return t("error_import_newer_version", { version: msg.version });
    case "importUnsupportedVersion":
      return t("error_import_unsupported_version", { version: msg.version });
    case "importInvalidHost":
      return t("error_import_invalid_host", { host: msg.host });
    case "importDuplicateId":
      return t("error_import_duplicate_id", { target: importTargetText(msg.target) });
    case "keyringUnreadableForImport":
      return t("error_keyring_unreadable_for_import");
    case "mcpUnsupported":
      return t("error_mcp_unsupported");
    case "mcpAccountNotFound":
      return t("error_mcp_account_not_found");
    case "mcpListenFailed":
      return t("error_mcp_listen_failed", { port: msg.port, detail: msg.detail });
    case "mcpTokenFailed":
      return t("error_mcp_token_failed", { detail: msg.detail });
    case "mcpPortTooLow":
      return t("error_mcp_port_too_low", { min: msg.min });
    case "scheduledExpired":
      return t("error_scheduled_expired");
    case "scheduledUnknownResult":
      return t("error_scheduled_unknown_result");
    case "scheduledRetryFailed":
      return t("error_scheduled_retry_failed", { detail: msg.detail });
    case "scheduledTimeout":
      return t("error_scheduled_timeout");
    case "scheduledNetworkUnknown":
      return t("error_scheduled_network_unknown");
    case "scheduledPosting":
      return t("error_scheduled_posting");
    case "scheduledNotYetDue":
      return t("error_scheduled_not_yet_due");
    case "scheduledInPast":
      return t("error_scheduled_in_past");
    case "scheduledCancelWhilePosting":
      return t("error_scheduled_cancel_while_posting");
    case "fetchDestinationBlocked":
      return t("error_fetch_destination_blocked");
    case "fetchDestinationBlockedByImportedProxy":
      return t("error_fetch_destination_blocked_by_imported_proxy");
    case "fileTooLarge":
      return t("error_file_too_large", { maxMb: msg.maxMb });
    case "fileTooLargeChooseSmaller":
      return t("error_file_too_large_choose_smaller", { maxMb: msg.maxMb });
    case "unsupportedFileType":
      return t("error_unsupported_file_type");
    case "clipboardNoImage":
      return t("error_clipboard_no_image", { detail: msg.detail });
    case "clipboardReadFailed":
      return t("error_clipboard_read_failed", { detail: msg.detail });
    case "pngHeaderFailed":
      return t("error_png_header_failed", { detail: msg.detail });
    case "pngEncodeFailed":
      return t("error_png_encode_failed", { detail: msg.detail });
    case "pngFinishFailed":
      return t("error_png_finish_failed", { detail: msg.detail });
    case "detail":
      return msg.detail;
    default: {
      // 文言を足し忘れると、ここで型チェックが失敗する。
      const unknown: never = msg;
      return (unknown as { code: string }).code;
    }
  }
}
