// Rust が渡すコードと引数を、画面の言語の文にする(Issue #782)。
import type {
  HeaderProblem,
  ImportTarget,
  MmlReason,
  OutputProblem,
  PluginLimit,
  SpeechBadResponse,
  UiMessage,
  UrlField,
  UrlProblem,
} from "../bindings/tauri.gen";
import { t } from "./i18n";

/// プラグインのヘッダーを受け付けない理由の文。
export function pluginHeaderText(problem: HeaderProblem): string {
  switch (problem.code) {
    case "tooLarge":
      return t("error_plugin_header_too_large");
    case "missing":
      return t("error_plugin_header_missing");
    case "json":
      return t("error_plugin_header_json", { detail: problem.detail });
    case "apiVersion":
      return t("error_plugin_header_api_version");
    case "id":
      return t("error_plugin_header_id");
    case "text":
      return t("error_plugin_header_text", { field: problem.field });
    case "permission":
      return t("error_plugin_header_permission", { name: problem.name });
    case "tooManyApi":
      return t("error_plugin_header_too_many_api", { max: problem.max });
    case "api":
      return t("error_plugin_header_api", { name: problem.name });
    case "tooManyActions":
      return t("error_plugin_header_too_many_actions", { max: problem.max });
    case "action":
      return t("error_plugin_header_action");
  }
}

function pluginLimitText(name: string, limit: PluginLimit): string {
  switch (limit) {
    case "scriptTime":
      return t("error_plugin_limit_script_time", { name });
    case "totalTime":
      return t("error_plugin_limit_total_time", { name });
    case "memory":
      return t("error_plugin_limit_memory", { name });
    case "apiCalls":
      return t("error_plugin_limit_api_calls", { name });
  }
}

function pluginResultText(name: string, problem: OutputProblem): string {
  switch (problem.code) {
    case "invalid":
      return t("error_plugin_result_invalid", { name });
    case "permission":
      return t("error_plugin_result_permission", { name, field: problem.field });
    case "tooLong":
      return t("error_plugin_result_too_long", { name, field: problem.field });
    case "url":
      return t("error_plugin_result_url", { name });
    case "notCompose":
      return t("error_plugin_result_not_compose", { name });
  }
}

/// MML が不正な理由の文。
export function mmlReasonText(reason: MmlReason): string {
  switch (reason.code) {
    case "tooManyNotes":
      return t("error_mml_too_many_notes", { max: reason.max });
    case "tieNeedsNote":
      return t("error_mml_tie_needs_note");
    case "tempoOnce":
      return t("error_mml_tempo_once");
    case "unclosedComment":
      return t("error_mml_unclosed_comment");
    case "macroRedefined":
      return t("error_mml_macro_redefined", { name: reason.name });
    case "macroSemicolon":
      return t("error_mml_macro_semicolon");
    case "macroNestedDefinition":
      return t("error_mml_macro_nested_definition");
    case "macroUnclosedBody":
      return t("error_mml_macro_unclosed_body");
    case "macroNameRequired":
      return t("error_mml_macro_name_required");
    case "macroUndefinedPrefix":
      return t("error_mml_macro_undefined_prefix", {
        name: reason.name,
        known: reason.known,
        // 定義済みの名前を除いた残り(`$ab` なら `b`)
        rest: reason.name.slice(reason.known.length),
      });
    case "macroUndefined":
      return t("error_mml_macro_undefined", { name: reason.name });
    case "macroRecursion":
      return t("error_mml_macro_recursion", { name: reason.name });
    case "macroTooManyExpansions":
      return t("error_mml_macro_too_many_expansions", { max: reason.max });
    case "macroExpandedTooLong":
      return t("error_mml_macro_expanded_too_long", { max: reason.max });
    case "textTooLong":
      return t("error_mml_text_too_long", { max: reason.max });
    case "tooManyTracks":
      return t("error_mml_too_many_tracks");
    case "noNotes":
      return t("error_mml_no_notes");
    case "numberRequired":
      return t("error_mml_number_required", { command: reason.command });
    case "invalidLength":
      return t("error_mml_invalid_length");
    case "tooManyDots":
      return t("error_mml_too_many_dots");
    case "tooManyRepeatedOps":
      return t("error_mml_too_many_repeated_ops", { max: reason.max });
    case "octaveRange":
      return t("error_mml_octave_range");
    case "tempoInsideRepeat":
      return t("error_mml_tempo_inside_repeat");
    case "tempoAfterNote":
      return t("error_mml_tempo_after_note");
    case "tempoNumberRequired":
      return t("error_mml_tempo_number_required");
    case "tempoRange":
      return t("error_mml_tempo_range");
    case "relativeVolumeRange":
      return t("error_mml_relative_volume_range");
    case "volumeRange":
      return t("error_mml_volume_range");
    case "gateRange":
      return t("error_mml_gate_range", { max: reason.max });
    case "envelopeUsage":
      return t("error_mml_envelope_usage");
    case "attackRange":
      return t("error_mml_attack_range");
    case "decayRange":
      return t("error_mml_decay_range");
    case "sustainRange":
      return t("error_mml_sustain_range");
    case "releaseRange":
      return t("error_mml_release_range");
    case "vibratoUsage":
      return t("error_mml_vibrato_usage");
    case "vibratoSpeedRange":
      return t("error_mml_vibrato_speed_range");
    case "vibratoDepthRange":
      return t("error_mml_vibrato_depth_range");
    case "detuneNumberRequired":
      return t("error_mml_detune_number_required");
    case "detuneRange":
      return t("error_mml_detune_range");
    case "portamentoRange":
      return t("error_mml_portamento_range", { max: reason.max });
    case "reverbUsage":
      return t("error_mml_reverb_usage");
    case "reverbAmountRange":
      return t("error_mml_reverb_amount_range");
    case "reverbLengthRange":
      return t("error_mml_reverb_length_range");
    case "reverbKinds":
      return t("error_mml_reverb_kinds");
    case "delayUsage":
      return t("error_mml_delay_usage");
    case "delayAmountRange":
      return t("error_mml_delay_amount_range");
    case "delayIntervalRange":
      return t("error_mml_delay_interval_range");
    case "delayRepeatRange":
      return t("error_mml_delay_repeat_range");
    case "delayKinds":
      return t("error_mml_delay_kinds");
    case "timbreRequired":
      return t("error_mml_timbre_required");
    case "timbreRange":
      return t("error_mml_timbre_range", { max: reason.max });
    case "unknownTimbre":
      return t("error_mml_unknown_timbre");
    case "unclosedQuote":
      return t("error_mml_unclosed_quote");
    case "chordLengthPosition":
      return t("error_mml_chord_length_position");
    case "chordForbiddenCommand":
      return t("error_mml_chord_forbidden_command");
    case "chordOnlyNotes":
      return t("error_mml_chord_only_notes");
    case "chordNeedsNote":
      return t("error_mml_chord_needs_note");
    case "colonOnce":
      return t("error_mml_colon_once");
    case "colonPosition":
      return t("error_mml_colon_position");
    case "unclosedBrace":
      return t("error_mml_unclosed_brace");
    case "unmatchedRepeatEnd":
      return t("error_mml_unmatched_repeat_end");
    case "repeatCountRange":
      return t("error_mml_repeat_count_range");
    case "nestedTuplet":
      return t("error_mml_nested_tuplet");
    case "unclosedBracket":
      return t("error_mml_unclosed_bracket");
    case "unmatchedTupletEnd":
      return t("error_mml_unmatched_tuplet_end");
    case "emptyTuplet":
      return t("error_mml_empty_tuplet");
    case "unknownCharacter":
      return t("error_mml_unknown_character", { character: reason.character });
    case "totalDuration":
      return t("error_mml_total_duration", { max: reason.max });
    case "tieWithChord":
      return t("error_mml_tie_with_chord");
    case "tieBeforeRequired":
      return t("error_mml_tie_before_required");
    case "tieThenCaret":
      return t("error_mml_tie_then_caret");
    case "caretNeedsNote":
      return t("error_mml_caret_needs_note");
    case "tiePitchMismatch":
      return t("error_mml_tie_pitch_mismatch");
    default: {
      const never: never = reason;
      return JSON.stringify(never);
    }
  }
}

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
  // IPC 自体の失敗は、型が UiMessage でも実体は文字列などで届く(生成された typedError はそのまま渡す)。
  if (typeof msg !== "object" || msg === null) return String(msg);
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
    case "speechOsUnavailable":
      return msg.detail ? t("error_speech_os_unavailable_detail", { detail: msg.detail }) : t("error_speech_os_unavailable");
    case "speechOsFailed":
      return msg.detail ? t("error_speech_os_failed_detail", { detail: msg.detail }) : t("error_speech_os_failed");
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
    case "mmlInvalid":
      return t("error_mml_invalid", { position: msg.position, reason: mmlReasonText(msg.reason) });
    case "pluginHeader":
      return pluginHeaderText(msg.problem);
    case "pluginFile":
      return t("error_plugin_file");
    case "pluginDisabled":
      return t("error_plugin_disabled");
    case "pluginBusy":
      return t("error_plugin_busy");
    case "pluginCancelled":
      return t("error_plugin_cancelled");
    case "pluginPanicked":
      return t("error_plugin_panicked", { name: msg.name });
    case "pluginScript":
      return t("error_plugin_script", { name: msg.name, detail: msg.detail });
    case "pluginLimit":
      return pluginLimitText(msg.name, msg.limit);
    case "pluginResult":
      return pluginResultText(msg.name, msg.problem);
    case "detail":
      return msg.detail;
    default: {
      // 文言を足し忘れると、ここで型チェックが失敗する。
      const unknown: never = msg;
      return (unknown as { code: string }).code;
    }
  }
}
