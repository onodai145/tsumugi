import { describe, expect, it } from "vitest";
import type { MmlReason, UiMessage } from "../bindings/tauri.gen";
import { formatError } from "./ipc";
import { mmlReasonText } from "./uiMessage";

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
    [{ code: "speechOsUnavailable", detail: "" }, "OS の音声合成を使えません"],
    [{ code: "speechOsUnavailable", detail: "connect" }, "OS の音声合成を使えません: connect"],
    [{ code: "speechOsFailed", detail: "" }, "OS の音声合成に失敗しました"],
    [{ code: "speechOsFailed", detail: "timeout" }, "OS の音声合成に失敗しました: timeout"],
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

  it.each<[UiMessage, string]>([
    [
      { code: "externalUrl", field: "searchEngine", problem: "scheme" },
      "検索エンジンのURL: URLのスキームはhttpまたはhttpsにしてください",
    ],
    [{ code: "externalUrl", field: "summalyProxy", problem: "noHost" }, "URLプレビューの取得先: URLにホストがありません"],
    [{ code: "externalUrl", field: null, problem: "tooLong" }, "URLが長すぎます(2048文字まで)"],
    [{ code: "externalUrl", field: null, problem: "whitespace" }, "URLの前後の空白や制御文字(改行・タブなど)は含められません"],
    [{ code: "externalUrl", field: null, problem: "invalid" }, "URLの形式が正しくありません"],
    [{ code: "externalUrl", field: null, problem: "credentials" }, "URLにユーザー名やパスワードは含められません"],
    [{ code: "externalUrl", field: null, problem: "needsQuery" }, "検索URLには{query}を含めてください"],
    [{ code: "externalUrl", field: null, problem: "queryInHost" }, "{query}はホストやポートの位置には置けません"],
    [{ code: "proxyUrlChanged" }, "取得先が変更されています。設定画面を開き直してください"],
    [{ code: "speechUrlEmpty" }, "URL が空です"],
    [{ code: "speechUrlInvalid" }, "URL の形式が正しくありません"],
    [{ code: "speechUrlScheme" }, "URL は http:// か https:// で始めてください"],
    [{ code: "speechUrlNoHost" }, "URL にホストがありません"],
    [{ code: "speechUrlCredentials" }, "URL にユーザー名・パスワードは含められません"],
    [{ code: "speechUrlQueryFragment" }, "URL に ? や # は含められません"],
    [{ code: "speechSpeedRange", min: 0.5, max: 2 }, "話速は 0.5〜2 の範囲で指定してください"],
    [{ code: "speechVolumeRange", min: 0.1, max: 2 }, "音量は 0.1〜2 の範囲で指定してください"],
    [{ code: "speechVoiceIdTooLong" }, "声の ID が長すぎます"],
    [{ code: "importFileTooLarge" }, "ファイルが大きすぎます(上限8MiB)"],
    [{ code: "importNotJson", detail: "eof" }, "JSONとして読み込めません: eof"],
    [{ code: "importNotSettingsFile" }, "tsumugiの設定ファイルではありません"],
    [{ code: "importNewerVersion", version: 2 }, "より新しいバージョン(v2)で書き出されたファイルです"],
    [{ code: "importUnsupportedVersion", version: 0 }, "未対応のバージョン(v0)です"],
    [{ code: "importInvalidContent", detail: "missing field" }, "設定ファイルの内容が不正です: missing field"],
    [{ code: "importDuplicateId", target: "account" }, "アカウントのIDが重複しています"],
    [{ code: "importDuplicateId", target: "group" }, "グループのIDが重複しています"],
    [{ code: "importDuplicateId", target: "column" }, "カラムのIDが重複しています"],
    [{ code: "importInvalidTql", detail: "unexpected <token>" }, "カラムのTQLが不正です: unexpected <token>"],
    [{ code: "importInvalidHost", host: "a/b&c" }, "アカウントのホスト名が不正です: a/b&c"],
    [{ code: "importDuplicateAccount" }, "同じアカウントが複数含まれています"],
    [{ code: "importAccountIdConflict" }, "アカウントのIDがこの端末の別のアカウントと衝突しています"],
    [{ code: "importAccountIdTokenConflict" }, "アカウントのIDがこの端末の保存済みトークンと衝突しています"],
    [{ code: "importColumnUnknownAccount" }, "カラムが存在しないアカウントを参照しています"],
    [{ code: "importColumnUnknownGroup" }, "カラムが存在しないグループを参照しています"],
    [{ code: "importPaneUnknownGroup" }, "ペイン配置が存在しないグループを参照しています"],
    [{ code: "keyringUnreadableForImport" }, "キーリングを読み取れないため取り込めません"],
    [{ code: "mcpUnsupported" }, "MCPサーバーはこのプラットフォームでは使えません"],
    [{ code: "mcpAccountNotFound" }, "アカウントが見つかりません"],
    [{ code: "mcpListenFailed", port: 49731, detail: "in use" }, "127.0.0.1:49731 で待ち受けできません: in use"],
    [{ code: "mcpTokenFailed", detail: "no keyring" }, "トークンを用意できません: no keyring"],
    [{ code: "mcpPortTooLow", min: 1024 }, "ポートは1024以上を指定してください"],
  ])("検証・取り込み・MCP: %o", (message, text) => {
    expect(formatError({ kind: "localized", message })).toBe(text);
  });

  it.each<[UiMessage, string]>([
    [{ code: "scheduledExpired" }, "予約時刻を過ぎたため投稿しませんでした(期限切れ)"],
    [{ code: "scheduledUnknownResult" }, "投稿結果が不明です。投稿されたか確認してください"],
    [{ code: "scheduledRetryFailed", detail: "rate limited" }, "再試行しても投稿できませんでした: rate limited"],
    [{ code: "scheduledTimeout" }, "通信がタイムアウトしました。投稿されたか確認してください"],
    [{ code: "scheduledNetworkUnknown" }, "通信エラーのため投稿結果が不明です。投稿されたか確認してください"],
    [{ code: "scheduledPosting" }, "投稿処理中です"],
    [{ code: "scheduledNotYetDue" }, "予約時刻前の予約は「今すぐ投稿」できません。取り消して通常の投稿にしてください"],
    [{ code: "scheduledInPast" }, "予約日時は現在より後にしてください"],
    [{ code: "scheduledCancelWhilePosting" }, "投稿処理中のため取り消せません"],
    [{ code: "fetchDestinationBlocked" }, "取得先が許可されていません(ローカル/社内ネットワークのアドレス)"],
    [
      { code: "fetchDestinationBlockedByImportedProxy" },
      "取得先が許可されていません(ローカル/社内ネットワークのアドレス)。インポートした設定の取得先は、設定の外部連携で保存し直すと使えます",
    ],
    [{ code: "fileTooLarge", maxMb: 32 }, "ファイルが大きすぎます（32MB超）"],
    [{ code: "fileTooLargeChooseSmaller", maxMb: 5 }, "ファイルが大きすぎます（5MB超）。5MB以下のファイルを選んでください"],
    [{ code: "unsupportedFileType" }, "対応していないファイル形式です"],
    [{ code: "clipboardNoImage", detail: "empty" }, "クリップボードに画像がありません: empty"],
    [{ code: "clipboardReadFailed", detail: "join" }, "クリップボード読み取りに失敗しました: join"],
    [{ code: "pngHeaderFailed", detail: "a" }, "PNGヘッダ書き込みに失敗しました: a"],
    [{ code: "pngEncodeFailed", detail: "b" }, "PNGエンコードに失敗しました: b"],
    [{ code: "pngFinishFailed", detail: "c" }, "PNG書き込みの完了に失敗しました: c"],
  ])("ノート操作・予約投稿: %o", (message, text) => {
    expect(formatError({ kind: "localized", message })).toBe(text);
  });

  it("ほかの種類は今までどおり", () => {
    expect(formatError({ kind: "api", message: "boom" })).toBe("boom");
  });
});

describe("MML の理由の文言(Task 15)", () => {
  // 移行前に Rust が返していた文面のまま(Issue #782)。
  it.each<[MmlReason, string]>([
    [{ code: "tooManyNotes", max: 3000 }, "音符は 3000 個までです"],
    [{ code: "tieNeedsNote" }, "`&` の後に音符が必要です"],
    [{ code: "tempoOnce" }, "`t=` は 1 回だけ書けます"],
    [{ code: "unclosedComment" }, "`/*` が閉じていません"],
    [{ code: "macroRedefined", name: "a" }, "マクロ `$a` は既に定義されています"],
    [{ code: "macroSemicolon" }, "マクロの中には `;` を書けません"],
    [{ code: "macroNestedDefinition" }, "マクロの中には定義を書けません"],
    [{ code: "macroUnclosedBody" }, "マクロの本体の `{` が閉じていません"],
    [{ code: "macroNameRequired" }, "`$` の後にマクロの名前が必要です"],
    [{ code: "macroUndefinedPrefix", name: "ab", known: "a" }, "未定義のマクロ `$ab` です(`$a` を使うなら、後ろの `b` を空白で区切ってください)"],
    [{ code: "macroUndefined", name: "a" }, "未定義のマクロ `$a` です(定義は `$名前={…}` の形で書きます)"],
    [{ code: "macroRecursion", name: "a" }, "マクロ `$a` が自分自身を呼んでいます"],
    [{ code: "macroTooManyExpansions", max: 100000 }, "マクロの展開が 100000 回を超えました"],
    [{ code: "macroExpandedTooLong", max: 100000 }, "マクロを展開した文字数が 100000 を超えました"],
    [{ code: "textTooLong", max: 5000 }, "MML は 5000 文字以下にしてください"],
    [{ code: "tooManyTracks" }, "トラックは 4 つまでです"],
    [{ code: "noNotes" }, "音符がありません"],
    [{ code: "numberRequired", command: "y" }, "`y` の後に数値が必要です"],
    [{ code: "invalidLength" }, "長さは 1, 2, 4, 8, 16, 32, 64 のいずれかです"],
    [{ code: "tooManyDots" }, "付点は 2 個までです"],
    [{ code: "tooManyRepeatedOps", max: 500000 }, "繰り返しを展開した命令が 500000 個を超えました"],
    [{ code: "octaveRange" }, "オクターブは 1〜8 です"],
    [{ code: "tempoInsideRepeat" }, "`t=` は繰り返し・連符の外に書いてください"],
    [{ code: "tempoAfterNote" }, "`t=` はトラックの最初の音符・休符・和音より前に書いてください"],
    [{ code: "tempoNumberRequired" }, "`t=` の後に数値が必要です"],
    [{ code: "tempoRange" }, "テンポは 32〜255 です"],
    [{ code: "relativeVolumeRange" }, "相対音量は 1〜15 です"],
    [{ code: "volumeRange" }, "音量は 0〜15 です"],
    [{ code: "gateRange", max: 100 }, "ゲートタイムは 1〜100 です"],
    [{ code: "envelopeUsage" }, "`y` は `y0`(解除)か `y a,d,s,r`(4 つの数)です"],
    [{ code: "attackRange" }, "アタックは 0〜2000 ミリ秒です"],
    [{ code: "decayRange" }, "ディケイは 0〜2000 ミリ秒です"],
    [{ code: "sustainRange" }, "サステインは 0〜100 です"],
    [{ code: "releaseRange" }, "リリースは 0〜600 ミリ秒です"],
    [{ code: "vibratoUsage" }, "`m` は `m0`(解除)か `m 速さ,深さ`(2 つの数)です"],
    [{ code: "vibratoSpeedRange" }, "ビブラートの速さは 1〜20 Hz です"],
    [{ code: "vibratoDepthRange" }, "ビブラートの深さは 1〜100 です"],
    [{ code: "detuneNumberRequired" }, "`k` の後に数値が必要です"],
    [{ code: "detuneRange" }, "デチューンは −100〜100 セントです"],
    [{ code: "portamentoRange", max: 1000 }, "ポルタメントの時間は 1〜1000 ミリ秒です(`p0` で解除)"],
    [{ code: "reverbUsage" }, "`x` は `x0`(解除)か `x 量,長さ`(2 つの数)です"],
    [{ code: "reverbAmountRange" }, "リバーブの量は 1〜100 です"],
    [{ code: "reverbLengthRange" }, "残響の長さは 100〜5000 ミリ秒です"],
    [{ code: "reverbKinds" }, "1 トラックに書けるリバーブは 4 種類までです(長さが違うものを数えます)"],
    [{ code: "delayUsage" }, "`z` は `z0`(解除)か `z 量,間隔,繰り返し`(3 つの数)です"],
    [{ code: "delayAmountRange" }, "ディレイの量は 1〜100 です"],
    [{ code: "delayIntervalRange" }, "ディレイの間隔は 50〜1000 ミリ秒です"],
    [{ code: "delayRepeatRange" }, "ディレイの繰り返しは 0〜90 です"],
    [{ code: "delayKinds" }, "1 トラックに書けるディレイは 4 種類までです(間隔・繰り返しが違うものを数えます)"],
    [{ code: "timbreRequired" }, "`@` の後に音色の番号か名前が必要です"],
    [{ code: "timbreRange", max: 14 }, "音色は 0〜14 です"],
    [{ code: "unknownTimbre" }, "不明な音色です"],
    [{ code: "unclosedQuote" }, "閉じていない `'` があります"],
    [{ code: "chordLengthPosition" }, "和音の長さは、閉じの `'` の後ろに書いてください"],
    [{ code: "chordForbiddenCommand" }, "`y` `m` `k` `p` `x` `z` は和音の中には書けません(和音の前に書いてください)"],
    [{ code: "chordOnlyNotes" }, "和音の中には音符と `<` `>` だけ書けます"],
    [{ code: "chordNeedsNote" }, "和音の中に音符が必要です"],
    [{ code: "colonOnce" }, "`:` は繰り返し 1 つにつき 1 個までです"],
    [{ code: "colonPosition" }, "`:` は繰り返し `[ ]` の直下にだけ置けます"],
    [{ code: "unclosedBrace" }, "閉じていない `{` があります"],
    [{ code: "unmatchedRepeatEnd" }, "対応する `[` がありません"],
    [{ code: "repeatCountRange" }, "繰り返し回数は 2〜99 です"],
    [{ code: "nestedTuplet" }, "連符はネストできません"],
    [{ code: "unclosedBracket" }, "閉じていない `[` があります"],
    [{ code: "unmatchedTupletEnd" }, "対応する `{` がありません"],
    [{ code: "emptyTuplet" }, "連符の中に音符か休符が必要です"],
    [{ code: "unknownCharacter", character: "j" }, "不明な文字 `j` です"],
    [{ code: "totalDuration", max: 90 }, "再生時間は 90 秒以下にしてください"],
    [{ code: "tieWithChord" }, "`&` は和音とは組み合わせられません(長くしたいときは `^` を使ってください)"],
    [{ code: "tieBeforeRequired" }, "`&` の前に音符が必要です"],
    [{ code: "tieThenCaret" }, "`&` の直後には `^` を置けません"],
    [{ code: "caretNeedsNote" }, "`^` の前に音符が必要です"],
    [{ code: "tiePitchMismatch" }, "`&` は同じ高さの音符どうしだけをつなげます"],
  ])("%o", (reason, text) => {
    expect(mmlReasonText(reason)).toBe(text);
  });

  it("保存を拒否するエラーは、位置(1 始まり)と理由を文にする", () => {
    const message: UiMessage = { code: "mmlInvalid", position: 1, reason: { code: "noNotes" } };
    expect(formatError({ kind: "localized", message })).toBe("MML が不正です (1 文字目): 音符がありません");
  });
});
