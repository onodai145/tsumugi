import { describe, expect, it } from "vitest";
import type { UiMessage } from "../bindings/tauri.gen";
import { formatError } from "./ipc";

describe("formatError", () => {
  // 移行前に Rust が返していた文面のまま(Issue #782)。
  it.each<[UiMessage, string]>([
    [{ code: "columnSourceUnsupported" }, "このソースはまだ未対応です"],
    [{ code: "columnTqlNeedsFrom" }, "TQLカラムには from 節を含むクエリが必要です"],
    [{ code: "columnNeedsSource" }, "from 節に1つ以上ソースが必要です"],
    [{ code: "columnMentionsUnsupported" }, "mentions ソースは現在未対応です"],
    [{ code: "columnNoValidSource" }, "有効なソースがありません"],
    [{ code: "reportEmpty" }, "通報の内容を入力してください"],
    [{ code: "reportTooLong", max: 2048 }, "通報の内容は2048文字以内にしてください"],
  ])("コードと引数を文言にする: %o", (message, text) => {
    expect(formatError({ kind: "localized", message })).toBe(text);
  });

  // ダウンロード・読み上げ・翻訳(Task 11)。日本語の文面は移行前と同じ。日本語の無かった
  // 読み上げのコードは、これまでどおりコードのまま出す。
  it.each<[UiMessage, string]>([
    [{ code: "translateModelNotReady" }, "PLaMo のモデルが未取得か、読み込めません。設定の「外部連携」の「翻訳エンジン」からモデルをダウンロードしてください"],
    [{ code: "translateTextTooLong" }, "ノートが長すぎるため翻訳できません"],
    [{ code: "translateLangUnsupported" }, "翻訳先の言語に PLaMo は対応していません"],
    [{ code: "translateUnsupported" }, "この環境では PLaMo による翻訳は使えません"],
    [{ code: "speechNotConfigured" }, "SPEECH_ENGINE_NOT_CONFIGURED"],
    [{ code: "speechUnreachable", detail: "" }, "SPEECH_ENGINE_UNREACHABLE"],
    [{ code: "speechUnreachable", detail: "connect" }, "SPEECH_ENGINE_UNREACHABLE: connect"],
    [{ code: "speechBadResponse", reason: "other", detail: "" }, "SPEECH_ENGINE_BAD_RESPONSE"],
    [{ code: "speechBadResponse", reason: "other", detail: "HTTP 500" }, "SPEECH_ENGINE_BAD_RESPONSE: HTTP 500"],
    [{ code: "speechBadResponse", reason: "notJsonObject", detail: "" }, "SPEECH_ENGINE_BAD_RESPONSE: audio_query の応答が JSON のオブジェクトではありません"],
    [{ code: "speechBadResponse", reason: "notWav", detail: "" }, "SPEECH_ENGINE_BAD_RESPONSE: synthesis の応答が WAV ではありません"],
    [{ code: "speechBadResponse", reason: "tooLarge", detail: "" }, "SPEECH_ENGINE_BAD_RESPONSE: 応答が大きすぎます"],
    [{ code: "speechNoVoice" }, "声が選ばれていません"],
    [{ code: "speechTextTooLong" }, "SPEECH_TEXT_TOO_LONG"],
    [{ code: "speechCoreNotReady" }, "内蔵エンジンまたは選んだ声が未取得です。設定 → 読み上げ で取得してください"],
    [{ code: "speechCoreLoadFailed" }, "内蔵エンジンを起動できません。エンジン一式を取得し直してください"],
    [{ code: "speechCoreUnsupported" }, "この環境では内蔵エンジンを使えません"],
    [{ code: "speechHttpClientFailed", detail: "boom" }, "HTTP クライアントを作れません: boom"],
    [{ code: "licenseConsentRequired" }, "ライセンスへの同意が必要です（版が一致しません）"],
    [{ code: "termsConsentRequired" }, "規約への同意が必要です(版が一致しません)"],
    [{ code: "downloadCancelled" }, "キャンセルしました"],
    [{ code: "downloadHttp", status: 503 }, "サーバーがエラーを返しました（HTTP 503）。時間をおいて再度お試しください"],
    [{ code: "downloadNetwork" }, "通信が途切れました。再度ダウンロードすると途中から再開します"],
    [{ code: "downloadHashMismatch" }, "ダウンロードしたファイルの検証に失敗しました。もう一度お試しください"],
    [{ code: "downloadSizeMismatch" }, "ダウンロードしたファイルのサイズが想定と違います。もう一度お試しください"],
    [{ code: "downloadNoSpace" }, "ディスクの空き容量が足りません"],
    [{ code: "downloadBadResponse" }, "サーバーの応答が想定と違います。時間をおいて再度お試しください"],
    [{ code: "downloadIo" }, "ファイルの書き込みに失敗しました（ディスクの空き容量を確認してください）"],
    [{ code: "archiveUnsafe" }, "ダウンロードしたファイルの内容が安全でないため、展開をやめました"],
    [{ code: "archiveTooLarge" }, "ダウンロードしたファイルの展開後のサイズが想定を超えています"],
    [{ code: "archiveMissingFile" }, "ダウンロードしたファイルに必要なファイルが含まれていません"],
    [{ code: "archiveBadFormat" }, "ダウンロードしたファイルを展開できませんでした"],
    [{ code: "archiveIo" }, "ファイルの書き込みに失敗しました(ディスクの空き容量を確認してください)"],
    [{ code: "alreadyDownloading" }, "すでにダウンロード中です"],
    [{ code: "deleteInProgress" }, "削除中です。完了してからやり直してください"],
    [{ code: "modelAlreadyInstalled" }, "モデルは取得済みです"],
    [{ code: "alreadyInstalled" }, "取得済みです"],
    [{ code: "unknownPackTarget" }, "不明な取得対象です"],
    [{ code: "cannotDeleteWhileDownloading" }, "ダウンロード中は削除できません"],
    [{ code: "modelDeleteFailed" }, "モデルのファイルを削除できませんでした。他のアプリが使っていないか確認してください"],
    [{ code: "packDeleteFailed" }, "ファイルを削除できませんでした。アプリを再起動してから、もう一度お試しください"],
    [{ code: "detail", detail: "network error: boom" }, "network error: boom"],
  ])("ダウンロード・読み上げ・翻訳: %o", (message, text) => {
    expect(formatError({ kind: "localized", message })).toBe(text);
  });

  it("ほかの種類は今までどおり", () => {
    expect(formatError({ kind: "api", message: "boom" })).toBe("boom");
  });
});
