//! 投稿・リアクション系 command（Phase 3）。

use crate::api::drive::{
    list_files as api_list_files, list_folders as api_list_folders, show_file as api_show_file,
    upload_bytes as api_upload_bytes,
};
use crate::api::hashtags::search_hashtags as api_search_hashtags;
use crate::api::meta::{fetch_translator_available, list_emojis};
use crate::api::notes::{
    create_favorite, create_note, create_reaction, delete_favorite, delete_note, delete_reaction,
    get_reactions, get_renotes, renote as api_renote, translate_note as api_translate_note,
    vote_poll as api_vote_poll, NoteDraft, VisibilityInput,
};
use crate::api::url_preview::fetch_url_preview as fetch_url_preview_api;
use crate::api::users::search_users as api_search_users;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::commands::app::current_ui_locale;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::domain::UiLocale;
use crate::domain::UiMessage;
use crate::domain::{
    DriveFile, EmojiDef, Note, ReactionUser, SourceItem, Translation, UiPrefs, UrlPreview, User,
};
use crate::error::{Error, Result};
use crate::file_grants::GrantedFile;
use crate::state::AppState;
use futures_util::StreamExt;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// 投稿する（本文・CW・可視性・添付・投票・返信/引用/Renote）。作成された Note を返す。
#[tauri::command]
#[specta::specta]
pub async fn post_note(
    state: State<'_, AppState>,
    account_id: String,
    draft: NoteDraft,
) -> Result<Note> {
    let client = state.client_for(&account_id)?;
    create_note(&client, &draft).await
}

/// 純粋 Renote。
#[tauri::command]
#[specta::specta]
pub async fn renote(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
    visibility: VisibilityInput,
) -> Result<Note> {
    let client = state.client_for(&account_id)?;
    api_renote(&client, &note_id, visibility).await
}

/// ノート削除。
#[tauri::command]
#[specta::specta]
pub async fn delete_note_cmd(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    delete_note(&client, &note_id).await
}

/// リアクション付与（カスタム絵文字は `:name:` / `:name@host:`、Unicode は生文字）。
#[tauri::command]
#[specta::specta]
pub async fn react(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
    reaction: String,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    create_reaction(&client, &note_id, &reaction).await?;
    // キャッシュへ反映しないと、再起動後に load_cached が取得直後の古い payload を返し、
    // ここまでのセッション中に付けたリアクションが消えて見える(Issue #89)。
    if let Ok(Some(mut note)) = state.cache.get_note(&note_id).await {
        note.apply_my_reaction(&reaction);
        let _ = state.cache.update_note(&note).await;
    }
    Ok(())
}

/// リアクション解除。
///
/// サーバが `NOT_REACTED` を返した場合（Mastodon等ActivityPub連合先のノートではリアクション付与が
/// サーバ側で失敗/変換され、ローカルの楽観的状態とズレたまま残ることがある。Issue #182）も成功扱いにする。
/// `notes/reactions/delete` は削除対象の絵文字を問わないため、「無い」と言われた時点で望む終状態
/// （リアクション無し）そのもの。ここでキャッシュの `my_reaction` を確実にクリアしないと、
/// 次回起動時に `load_cached` が古い値を出し直し同じ症状がぶり返す。
#[tauri::command]
#[specta::specta]
pub async fn unreact(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    unreact_core(&state, &note_id, &client).await
}

/// `unreact` の中核ロジック。`tauri::State`(テストから構築不可)を経由せず単体テスト可能にする
/// (`commands/mute.rs::sync_server_mutes_core` と同じ狙い)。
async fn unreact_core(
    state: &AppState,
    note_id: &str,
    client: &crate::api::MisskeyClient,
) -> Result<()> {
    match delete_reaction(client, note_id).await {
        Ok(()) => {}
        Err(Error::Api(detail)) if detail.contains("NOT_REACTED") => {}
        Err(e) => return Err(e),
    }
    if let Ok(Some(mut note)) = state.cache.get_note(note_id).await {
        note.clear_my_reaction();
        let _ = state.cache.update_note(&note).await;
    }
    Ok(())
}

/// リアクション付与ユーザー一覧取得（絵文字ごと、最大100件）。
#[tauri::command]
#[specta::specta]
pub async fn get_note_reactions(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
    reaction_type: Option<String>,
) -> Result<Vec<ReactionUser>> {
    let client = state.client_for(&account_id)?;
    get_reactions(&client, &note_id, reaction_type.as_deref()).await
}

/// Renoteしたユーザー一覧取得（最大100件）。
#[tauri::command]
#[specta::specta]
pub async fn get_note_renotes(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
) -> Result<Vec<User>> {
    let client = state.client_for(&account_id)?;
    get_renotes(&client, &note_id).await
}

/// お気に入り登録。
#[tauri::command]
#[specta::specta]
pub async fn favorite_note(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    create_favorite(&client, &note_id).await
}

/// お気に入り解除。
#[tauri::command]
#[specta::specta]
pub async fn unfavorite_note(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    delete_favorite(&client, &note_id).await
}

/// 翻訳先言語。未設定・空白のみのときは既定の `ja`（Issue #440）。
pub(crate) fn effective_translate_lang(prefs: &UiPrefs) -> String {
    let lang = prefs.translate_target_lang.trim();
    if lang.is_empty() {
        "ja".to_string()
    } else {
        lang.to_string()
    }
}

/// アカウントの接続先サーバーでノート翻訳が使えるか。値は `AppState` にキャッシュし、未取得なら
/// `/api/meta` から取得する。取得失敗は「使えない」扱いで、失敗はキャッシュしない（次回また取りに行く）。
/// 未登録アカウントだけはエラーを返す。
async fn translator_available_for(state: &AppState, account_id: &str) -> Result<bool> {
    if let Some(v) = state.translator_available(account_id) {
        return Ok(v);
    }
    let client = state.client_for(account_id)?;
    match fetch_translator_available(&client).await {
        Ok(v) => {
            state.set_translator_available(account_id, v);
            Ok(v)
        }
        Err(_) => Ok(false),
    }
}

/// 翻訳エンジン（Issue #603）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranslateEngine {
    Server,
    Local,
}

/// 設定の翻訳エンジン。未知の値・空は `Server`（設定を文字列で持つのは、将来の値の追加やダウングレードで
/// `UiPrefs` 全体が読めなくならないようにするため）。
pub(crate) fn effective_translate_engine(prefs: &UiPrefs) -> TranslateEngine {
    if prefs.translate_engine.trim().eq_ignore_ascii_case("local") {
        TranslateEngine::Local
    } else {
        TranslateEngine::Server
    }
}

/// NoteMenu の「翻訳」項目を出すか（Issue #440、#603）。サーバー翻訳のときは、接続先サーバーで翻訳が使えるとき
/// だけ true。ローカル翻訳のときは、このビルド・プラットフォームが対応しているとき true（モデル未取得でも true:
/// 押したときに「モデルを取得してください」と案内するほうが、項目が消えるより分かりやすい）。
pub(crate) async fn get_translator_available_core(
    state: &AppState,
    account_id: &str,
) -> Result<bool> {
    match effective_translate_engine(&state.settings.load_ui()?) {
        TranslateEngine::Server => translator_available_for(state, account_id).await,
        TranslateEngine::Local => Ok(crate::translate::is_supported()),
    }
}

/// NoteMenu の「翻訳」項目を出すか（Issue #440、#603）。サーバー翻訳のときは接続先サーバーで翻訳が使えるとき、
/// ローカル翻訳のときはこのビルド・プラットフォームが対応しているときに true（詳細は `get_translator_available_core`）。
#[tauri::command]
#[specta::specta]
pub async fn get_translator_available(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<bool> {
    get_translator_available_core(&state, &account_id).await
}

/// ノートを `UiPrefs.translate_target_lang` へ翻訳する（Issue #440、#603）。結果なしは `None`。
/// - サーバー翻訳: `notes/translate`。`text` は使わない。サーバーで翻訳が未設定なら `Error::Api`
///   （message に `UNAVAILABLE` を含む）。
/// - ローカル翻訳: `text` を端末内のモデルで翻訳する。サーバーへは何も送らない。`text` が空白のみなら `None`。
///   失敗は `UiMessage` の `TranslateModelNotReady` / `TranslateTextTooLong` / `TranslateLangUnsupported` /
///   `TranslateUnsupported`。
pub(crate) async fn translate_note_core(
    state: &AppState,
    account_id: &str,
    note_id: &str,
    text: &str,
) -> Result<Option<Translation>> {
    let prefs = state.settings.load_ui()?;
    let lang = effective_translate_lang(&prefs);
    match effective_translate_engine(&prefs) {
        TranslateEngine::Server => {
            let client = state.client_for(account_id)?;
            api_translate_note(&client, note_id, &lang).await
        }
        TranslateEngine::Local => {
            if text.trim().is_empty() {
                return Ok(None);
            }
            let plamo_lang = crate::translate::lang::to_plamo_lang(&lang)
                .ok_or_else(|| Error::from(crate::domain::UiMessage::TranslateLangUnsupported))?;
            let out = state.local_translate.translate(text, plamo_lang).await?;
            Ok(Some(Translation {
                source_lang: None,
                text: out,
            }))
        }
    }
}

/// ノートを `UiPrefs.translate_target_lang` へ翻訳する（Issue #440、#603）。結果なしは `None`。
/// 翻訳エンジン（`UiPrefs.translate_engine`）が server なら Misskey サーバーの `notes/translate`（`text` は使わない。
/// 未設定のサーバーは `Error::Api` の `UNAVAILABLE`）、local なら `text` を端末内のモデルで翻訳する
/// （失敗は `UiMessage` の `TranslateModelNotReady` / `TranslateTextTooLong` / `TranslateLangUnsupported` /
/// `TranslateUnsupported`）。詳細は `translate_note_core`。
#[tauri::command]
#[specta::specta]
pub async fn translate_note(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
    text: String,
) -> Result<Option<Translation>> {
    translate_note_core(&state, &account_id, &note_id, &text).await
}

/// アンケートに投票する（choice は 0-based index）。
#[tauri::command]
#[specta::specta]
pub async fn vote_poll(
    state: State<'_, AppState>,
    account_id: String,
    note_id: String,
    choice: u32,
) -> Result<()> {
    let client = state.client_for(&account_id)?;
    api_vote_poll(&client, &note_id, choice).await
}

/// ローカルファイルをドライブへアップロードし、DriveFile を返す（投稿添付用）。
///
/// Android の SAF ファイルピッカーは `content://` URI を返し `tokio::fs::read` では
/// 開けないため（Issue #137）、`read_file_bytes` の ContentResolver ブリッジ経由で読み、
/// バイト列としてアップロードする。ファイル名も `content://` からは `Path::file_name` で
/// 取れない（末尾セグメントが `100006972` のような拡張子無しの内部IDになる）ため、
/// `app.path().file_name()`（Tauri core が Android では ContentResolver 経由で本来の
/// 表示名を解決する、デスクトップでは `Path::file_name` と同じ）を使う。
#[tauri::command]
#[specta::specta]
pub async fn upload_file(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    file_id: String,
) -> Result<DriveFile> {
    let (host, token) = state.host_token(&account_id)?;
    let path = state.file_grants.resolve(&file_id)?;
    let filename = state.file_grants.name_of(&file_id)?;
    let bytes = crate::commands::mute::read_file_bytes(&app, &path).await?;
    let filename = ensure_extension(filename, &bytes);
    api_upload_bytes(&state.http, &host, &token, bytes, filename).await
}

/// 添付するファイルを、Rust 側のダイアログで選ばせる(Issue #612)。画面はパスを持たず、識別子と表示名だけを受け取る。
/// フィルターは付けない: Misskey のドライブは任意のファイル種別を添付できる。加えて Android では、画像/動画の
/// MIME タイプに絞ると OS が自動的にフォトピッカーへリダイレクトし、選択後の content:// URI から
/// 本来のファイル名を復元できなくなる(Google Issue Tracker #268079113, #330118234)。
#[tauri::command]
#[specta::specta]
pub async fn pick_attachments(
    window: tauri::Window,
    state: State<'_, AppState>,
) -> Result<Vec<GrantedFile>> {
    let picked = crate::file_dialogs::pick_many(&window, &[]);
    Ok(picked
        .iter()
        .map(|fp| crate::file_dialogs::grant_picked(window.app_handle(), &state.file_grants, fp))
        .collect())
}

/// ファイル名に拡張子が無ければ、内容の先頭バイト列から `infer` クレートで種別を推定して補う。
///
/// 通常は `app.path().file_name()` が本来の拡張子付きファイル名を返すが、ContentResolver が
/// 表示名を解決できなかった場合のフォールバック（アップロード自体は失敗しない ― Misskey
/// サーバ側も実バイト列を sniff して種別判定するため機能上は拡張子が無くても問題ない）。
fn ensure_extension(filename: String, bytes: &[u8]) -> String {
    if std::path::Path::new(&filename).extension().is_some() {
        return filename;
    }
    match infer::get(bytes) {
        Some(kind) => format!("{filename}.{}", kind.extension()),
        None => filename,
    }
}

/// ドライブのファイル一覧（添付ピッカー用）。folder_id: None はルート直下、
/// until_id は直前に取得した最後のファイルIDを渡してページングする。
#[tauri::command]
#[specta::specta]
pub async fn list_drive_files(
    state: State<'_, AppState>,
    account_id: String,
    folder_id: Option<String>,
    until_id: Option<String>,
) -> Result<Vec<DriveFile>> {
    let client = state.client_for(&account_id)?;
    api_list_files(&client, folder_id.as_deref(), until_id.as_deref()).await
}

/// 単一ドライブファイルのメタ情報取得(下書き復元時の添付再構成用)。
#[tauri::command]
#[specta::specta]
pub async fn get_drive_file(
    state: State<'_, AppState>,
    account_id: String,
    file_id: String,
) -> Result<DriveFile> {
    let client = state.client_for(&account_id)?;
    api_show_file(&client, &file_id).await
}

/// ドライブのフォルダ一覧（添付ピッカーのフォルダナビゲーション用）。
/// folder_id: None はルート直下のフォルダ一覧。
#[tauri::command]
#[specta::specta]
pub async fn list_drive_folders(
    state: State<'_, AppState>,
    account_id: String,
    folder_id: Option<String>,
) -> Result<Vec<SourceItem>> {
    let client = state.client_for(&account_id)?;
    api_list_folders(&client, folder_id.as_deref()).await
}

/// クリップボードから貼り付けたバイト列をドライブへアップロードし、DriveFile を返す。
#[tauri::command]
#[specta::specta]
pub async fn upload_bytes(
    state: State<'_, AppState>,
    account_id: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<DriveFile> {
    let (host, token) = state.host_token(&account_id)?;
    api_upload_bytes(&state.http, &host, &token, bytes, filename).await
}

/// `read_clipboard_image` の戻り値。アップロードはせず、フロントは投稿時まで保持してから
/// `upload_bytes` へ渡す(Issue #66 の「投稿時アップロード」原則を踏襲するため)。
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardImage {
    pub filename: String,
    pub bytes: Vec<u8>,
}

/// クリップボードの画像を読み、PNGへエンコードして返す(アップロードはしない)。
/// クリップボードに画像が無い場合や PNG エンコードに失敗した場合は `UiMessage`(`ClipboardNoImage` / `Png*`)のエラーを返す
/// (画面は、このコマンドのコードつきエラーを「実質画像が無い/内部処理異常」として扱う)。
#[tauri::command]
#[specta::specta]
pub async fn read_clipboard_image(app: AppHandle) -> Result<ClipboardImage> {
    let (rgba, width, height) = tauri::async_runtime::spawn_blocking(move || {
        let image = app.clipboard().read_image().map_err(|e| {
            Error::from(UiMessage::ClipboardNoImage {
                detail: e.to_string(),
            })
        })?;
        let width = image.width();
        let height = image.height();
        let rgba = image.rgba().to_vec();
        Ok::<(Vec<u8>, u32, u32), Error>((rgba, width, height))
    })
    .await
    .map_err(|e| {
        Error::from(UiMessage::ClipboardReadFailed {
            detail: e.to_string(),
        })
    })??;

    let png_bytes = encode_png_rgba(&rgba, width, height)?;

    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let filename = clipboard_filename(millis);

    Ok(ClipboardImage {
        filename,
        bytes: png_bytes,
    })
}

/// ファイルマネージャでコピーしたファイルを、許可の表に登録して返す(アップロードはしない。Issue #117)。
/// 画面にはパスを返さず、識別子と表示名だけを返す(Issue #612)。投稿時に `upload_file` が識別子で読む。
///
/// このアプリ自身が書いたファイル参照(画面の JavaScript が書いたものなど)は、拒否して空を返す。
/// 持ち主を、読む前と読んだあとの 2 回確認する(`clipboard_owner::judge`)。macOS は持ち主を調べられない
/// ので、確認ダイアログを出す。ファイル参照が無い・読み取りに失敗した・モバイルの場合も空を返す
/// (「ファイルが無い」は通常の分岐であり、`read_clipboard_image` のコードつきエラーのような
/// エラーシグナルにはしない)。
#[tauri::command]
#[specta::specta]
pub async fn read_clipboard_files(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<GrantedFile>> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use crate::clipboard_owner::{judge, observe, Verdict};
        let before = observe(&app);
        if before.is_own() {
            log::info!("クリップボードのファイル参照を拒否しました(持ち主がこのアプリです)");
            return Ok(Vec::new());
        }
        let read =
            tauri::async_runtime::spawn_blocking(|| -> std::result::Result<Vec<String>, String> {
                use clipboard_rs::Clipboard;
                let ctx = clipboard_rs::ClipboardContext::new().map_err(|e| e.to_string())?;
                ctx.get_files().map_err(|e| e.to_string())
            })
            .await;
        let paths = match read {
            Ok(Ok(uris)) => file_uris_to_paths(&uris),
            // 「クリップボードにファイル参照が無い」だけでも Err になりうる(画像貼り付けのたびに
            // 起きる日常的な状況)ため warn にはしない。
            Ok(Err(e)) => {
                log::debug!("クリップボードのファイル参照を読めませんでした: {e}");
                Vec::new()
            }
            Err(e) => {
                log::debug!("クリップボード読み取りタスクが失敗しました: {e}");
                Vec::new()
            }
        };
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        // 確認ダイアログに、実際に添付する分だけを出すため、先に上限で切る。
        let paths = limit_pasted(paths);
        let after = observe(&app);
        match judge(&before, &after) {
            Verdict::Reject => {
                log::info!(
                    "クリップボードのファイル参照を拒否しました(読み取り中に書き換えられました)"
                );
                return Ok(Vec::new());
            }
            Verdict::Confirm => {
                if !confirm_paste(&app, &paths, current_ui_locale(&state)) {
                    return Ok(Vec::new());
                }
            }
            Verdict::Accept => {}
        }
        Ok(paths
            .into_iter()
            .map(|p| crate::file_dialogs::grant_path(&app, &state.file_grants, p))
            .collect())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (&app, &state);
        Ok(Vec::new())
    }
}

/// macOS: 持ち主を調べられないので、貼り付けるファイルの場所を見せて確認する。
#[cfg(target_os = "macos")]
fn confirm_paste(app: &AppHandle, paths: &[String], locale: UiLocale) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    let text = crate::native_text::native_text(locale);
    app.dialog()
        .message(format!("{}\n\n{}", text.paste_question, paths.join("\n")))
        .title(text.paste_title)
        .buttons(MessageDialogButtons::OkCancelCustom(
            text.paste_ok.into(),
            text.paste_cancel.into(),
        ))
        .blocking_show()
}

/// macOS 以外では `Verdict::Confirm` は返らない。返ったときは、安全側に倒して拒否する。
#[cfg(all(not(target_os = "macos"), desktop))]
fn confirm_paste(_app: &AppHandle, _paths: &[String], _locale: UiLocale) -> bool {
    false
}

/// クリップボードのテキストを返す。無い・読み取りに失敗した場合は空文字列(エラーにしない)。
/// `text/uri-list` が付いたコピーでは WebKitGTK が DOM に `text/plain` を見せないため、
/// `handlePaste` が止めたテキストを復元するときにだけ使う(Issue #117)。
#[tauri::command]
#[specta::specta]
pub async fn read_clipboard_text(app: AppHandle) -> Result<String> {
    let text = tauri::async_runtime::spawn_blocking(move || {
        app.clipboard().read_text().unwrap_or_default()
    })
    .await
    .unwrap_or_default();
    Ok(text)
}

/// 添付ファイル(画像/動画等)を上限サイズまで超えていないか調べつつダウンロードし、
/// 指定パスへ保存する（メディアビューワーの「保存」ボタン用）。
/// ドライブの添付URLは公開直リンクのため、認証トークンは不要。
const MAX_SAVE_FILE_BYTES: u64 = 200 * 1024 * 1024;

/// 添付ファイルのURLを `fetch_http` でダウンロードする(`save_url_to_file` / `fetch_url_bytes` 共通)。
/// 取得先は `net_guard` が検証する: スキームとIPリテラルは送信前に、ホスト名は接続時(DNS解決後)と
/// リダイレクトの各ホップで拒否する(Issue #377)。上限サイズを超えるファイルは拒否する。
async fn fetch_guarded_bytes(
    http: &reqwest::Client,
    allow: &crate::net_guard::FetchAllowlist,
    url: &str,
) -> Result<Vec<u8>> {
    let blocked = || Error::from(UiMessage::FetchDestinationBlocked);
    let parsed = url::Url::parse(url).map_err(|e| Error::Invalid(format!("invalid url: {e}")))?;
    if let Err(b) = crate::net_guard::validate_url(&parsed, allow) {
        log::warn!("fetch blocked before request: {b}");
        return Err(blocked());
    }
    let resp = http.get(parsed).send().await.map_err(|e| {
        if crate::net_guard::is_blocked_error(&e) {
            blocked()
        } else {
            Error::from(e)
        }
    })?;
    if !resp.status().is_success() {
        return Err(Error::Api(format!(
            "failed to fetch file: {}",
            resp.status()
        )));
    }
    read_body_limited(resp, MAX_SAVE_FILE_BYTES).await
}

/// 応答の本文を `max` バイトまで読む。`Content-Length` があれば読む前に拒否し、無い(chunked 等の)応答や
/// 嘘のヘッダでも、累計が `max` を超えた時点で読むのをやめる(全量をバッファしてから比べない。Issue #607)。
async fn read_body_limited(resp: reqwest::Response, max: u64) -> Result<Vec<u8>> {
    let too_large = || {
        Error::from(UiMessage::FileTooLarge {
            max_mb: u32::try_from(max / 1024 / 1024).unwrap_or(u32::MAX),
        })
    };
    if resp.content_length().is_some_and(|len| len > max) {
        return Err(too_large());
    }
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if buf.len() as u64 + chunk.len() as u64 > max {
            return Err(too_large());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// 添付ファイルのURLを取得し、Rust 側の保存ダイアログで選ばれた場所へ書く(Issue #612)。画面は保存先のパスを持たない。
/// `suggested_name` は画面が提案する名前で、ファイル名だけに整える。保存したら `true`、キャンセルなら `false`。
#[tauri::command]
#[specta::specta]
pub async fn save_url_to_file(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    suggested_name: String,
) -> Result<bool> {
    // 順番は「保存先を選ぶ → 取得する → 書く」。キャンセルなら通信しない。取得に失敗したらファイルを作らない。
    let name = crate::file_grants::sanitize_suggested_name(&suggested_name);
    let Some(dest) = crate::file_dialogs::pick_save(&window, &name, &[]) else {
        return Ok(false);
    };
    let bytes = fetch_guarded_bytes(&state.fetch_http, &state.fetch_allowlist, &url).await?;
    // Android の保存ダイアログは `content://` URI を返すため、`tokio::fs` ではなく共通処理で書く(Issue #551)。
    crate::commands::mute::write_file_bytes(&app, &dest.to_string(), &bytes).await?;
    Ok(true)
}

/// 添付ファイルの生バイト列を取得する（音声波形のデコード用）。
/// 戻り値が `tauri::ipc::Response` で specta が型を扱えないため、`specta_builder()` には
/// 載せず `lib.rs` の `invoke_handler` で個別に振り分ける(フロントは `invoke` を直接呼ぶ)。
/// ドライブの添付URLはMisskey側がCORSヘッダを返さないため、フロントエンドの
/// fetch()で直接バイト列を読めない（<audio>再生自体はCORS制約を受けないため
/// 別問題）。Rust側でCORSに縛られずダウンロードし、ArrayBufferとしてそのまま渡す。
#[tauri::command]
pub async fn fetch_url_bytes(
    state: State<'_, AppState>,
    url: String,
) -> Result<tauri::ipc::Response> {
    let bytes = fetch_guarded_bytes(&state.fetch_http, &state.fetch_allowlist, &url).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// プレビュー用途に許容する最大サイズ(base64化してフロントに保持するため、実アップロード上限より小さく抑える)。
const MAX_ATTACHMENT_PREVIEW_BYTES: usize = 20 * 1024 * 1024;

/// 投稿添付の未アップロードローカル画像を data URL(base64) に変換する(投稿前プレビュー用)。
/// 動画や未知拡張子は `application/octet-stream` を返す(呼び出し側でバッジ表示にフォールバックする想定)。
#[tauri::command]
#[specta::specta]
pub async fn read_attachment_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    file_id: String,
) -> Result<String> {
    let path = state.file_grants.resolve(&file_id)?;
    crate::commands::mute::read_file_as_data_url(
        &app,
        &path,
        MAX_ATTACHMENT_PREVIEW_BYTES,
        guess_attachment_image_mime,
    )
    .await
}

/// 拡張子から画像 MIME を推定する。動画・未知拡張子は octet-stream(呼び出し側でバッジ表示にフォールバック)。
fn guess_attachment_image_mime(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

/// RGBA8 のピクセル配列を PNG バイト列にエンコードする(クリップボード貼り付け画像用)。
fn encode_png_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut encoder = png::Encoder::new(&mut buf, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| {
        Error::from(UiMessage::PngHeaderFailed {
            detail: e.to_string(),
        })
    })?;
    writer.write_image_data(rgba).map_err(|e| {
        Error::from(UiMessage::PngEncodeFailed {
            detail: e.to_string(),
        })
    })?;
    writer.finish().map_err(|e| {
        Error::from(UiMessage::PngFinishFailed {
            detail: e.to_string(),
        })
    })?;
    Ok(buf)
}

/// ミリ秒Unix時刻から `clipboard-YYYYMMDD-HHMMSS-mmm.png` 形式のファイル名を生成する(UTC基準)。
fn clipboard_filename(millis: i64) -> String {
    let dt = chrono::DateTime::from_timestamp_millis(millis).unwrap_or_else(|| {
        chrono::DateTime::from_timestamp_millis(0).expect("timestamp 0 is valid")
    });
    format!("clipboard-{}.png", dt.format("%Y%m%d-%H%M%S-%3f"))
}

/// `clipboard-rs` の `get_files()` が返す一覧を、実在する通常ファイルの絶対パスへ変換する(Issue #117)。
///
/// 戻り値の形式は OS で異なる: Linux(Wayland/X11)は `file://` URI、macOS(`NSURL.path()`)と
/// Windows(`CF_HDROP`)は生の絶対パス(`/Users/me/a.png` / `C:\Users\me\a.png`)。両方を受け付ける。
/// それ以外・ホスト付き(リモート)・UNC・変換できないもの・存在しないパス・ディレクトリは
/// 黙って除外する(Misskey のドライブにフォルダはアップロードできないため)。
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
fn file_uris_to_paths(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| {
            let entry = entry.trim();
            let path = if entry
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
            {
                let url = url::Url::parse(entry).ok()?;
                // 空ホストと localhost は許可。それ以外(file://host/... や Windows の UNC)は除外する。
                if !matches!(url.host_str(), None | Some("") | Some("localhost")) {
                    return None;
                }
                url.to_file_path().ok()?
            } else {
                // 生パス。`C:\...` は URL としては scheme `c` と解釈されてしまうため、URI 判定は
                // 上の `file:` 接頭辞だけで行い、それ以外は絶対パスかどうかだけを見る。
                // UNC(`\\host\share\...`)はリモートへの SMB 接続を誘発しうるため除外する。
                if entry.starts_with("\\\\") {
                    return None;
                }
                let p = std::path::PathBuf::from(entry);
                if !p.is_absolute() {
                    return None;
                }
                p
            };
            if !path.is_file() || is_pseudo_fs_path(&path) {
                return None;
            }
            path.into_os_string().into_string().ok()
        })
        .collect()
}

/// 1 回の貼り付けで登録するファイルの数の上限。
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
const MAX_PASTED_FILES: usize = 16;

#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
fn limit_pasted(mut paths: Vec<String>) -> Vec<String> {
    paths.truncate(MAX_PASTED_FILES);
    paths
}

/// `/proc`、`/sys`、`/dev` の下か(通常のファイルとして存在しても、貼り付けの対象にしない)。
/// シンボリックリンクをたどった先で判定する。Linux 以外では常に偽。
#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
fn is_pseudo_fs_path(path: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        ["/proc", "/sys", "/dev"]
            .iter()
            .any(|root| resolved.starts_with(root))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}

/// カスタム絵文字一覧（リアクションピッカー用）。host 単位でキャッシュする。
#[tauri::command]
#[specta::specta]
pub async fn list_custom_emojis(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<EmojiDef>> {
    let (host, _) = state.host_token(&account_id)?;
    if let Some(cached) = state.emoji_cache.lock().unwrap().get(&host).cloned() {
        return Ok(cached);
    }
    let client = state.client_for(&account_id)?;
    let emojis = list_emojis(&client).await?;
    state
        .emoji_cache
        .lock()
        .unwrap()
        .insert(host, emojis.clone());
    Ok(emojis)
}

/// メンション補完用のユーザー検索。
#[tauri::command]
#[specta::specta]
pub async fn search_users(
    state: State<'_, AppState>,
    account_id: String,
    query: String,
) -> Result<Vec<User>> {
    let client = state.client_for(&account_id)?;
    api_search_users(&client, &query, 10).await
}

/// ハッシュタグ補完用のハッシュタグ検索。
#[tauri::command]
#[specta::specta]
pub async fn search_hashtags(
    state: State<'_, AppState>,
    account_id: String,
    query: String,
) -> Result<Vec<String>> {
    let client = state.client_for(&account_id)?;
    api_search_hashtags(&client, &query, 10).await
}

/// 投稿本文中のURLのリンクプレビュー(OGP相当)を取得する（Issue #9）。
/// `UiPrefs.summaly_proxy_url` が設定されていればそれを、空ならアカウントの接続先インスタンスの
/// `/url` を使う。いずれも認証不要（トークンは送らない）。
/// 取得は `preview_http`(`net_guard` 付き)で行い、利用者が設定画面で保存した取得先のホストだけが
/// `preview_allowlist` に入る。メディア取得の許可リスト(`fetch_allowlist`)には入らない(Issue #549)。
#[tauri::command]
#[specta::specta]
pub async fn fetch_url_preview(
    state: State<'_, AppState>,
    account_id: String,
    url: String,
) -> Result<UrlPreview> {
    fetch_url_preview_core(&state, &account_id, &url).await
}

pub(crate) async fn fetch_url_preview_core(
    state: &AppState,
    account_id: &str,
    url: &str,
) -> Result<UrlPreview> {
    let prefs = state.settings.load_ui()?;
    let configured = prefs.summaly_proxy_url.trim();
    let proxy_base = if configured.is_empty() {
        let client = state.client_for(account_id)?;
        format!("https://{}/url", client.host())
    } else {
        configured.to_string()
    };
    let result = fetch_url_preview_api(
        &state.preview_http,
        &state.preview_allowlist,
        &proxy_base,
        url,
    )
    .await;
    match result {
        // インポート由来の取得先だけ、保存し直すと使えることを案内する(手入力の取得先は直らない)。
        Err(Error::Localized(UiMessage::FetchDestinationBlocked))
            if state.settings.summaly_proxy_imported() =>
        {
            Err(UiMessage::FetchDestinationBlockedByImportedProxy.into())
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// `localhost:{サーバーのポート}` だけを許可するリスト(`MockServer` はランダムポートで待ち受ける)。
    fn allow_localhost(server: &MockServer) -> crate::net_guard::FetchAllowlist {
        let allow = crate::net_guard::FetchAllowlist::default();
        allow.replace([format!("localhost:{}", server.address().port())]);
        allow
    }

    fn fetch_client(allow: &crate::net_guard::FetchAllowlist) -> reqwest::Client {
        crate::net_guard::build_fetch_client("tsumugi-test", allow.clone()).unwrap()
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_returns_body_for_allowed_host() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/f"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1u8, 2, 3]))
            .mount(&server)
            .await;
        let allow = allow_localhost(&server);
        let url = format!("http://localhost:{}/f", server.address().port());
        let bytes = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap();
        assert_eq!(bytes, vec![1u8, 2, 3]);
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_rejects_ip_literal_without_connecting() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let allow = crate::net_guard::FetchAllowlist::default();
        let url = format!("http://127.0.0.1:{}/f", server.address().port());
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "unexpected: {err:?}"
        );
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_rejects_hostname_resolving_to_loopback() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let allow = crate::net_guard::FetchAllowlist::default();
        let url = format!("http://localhost:{}/f", server.address().port());
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "unexpected: {err:?}"
        );
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_rejects_other_port_of_allowlisted_host() {
        let allowed = MockServer::start().await;
        let other = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&other)
            .await;
        let allow = allow_localhost(&allowed);
        let url = format!("http://localhost:{}/f", other.address().port());
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "unexpected: {err:?}"
        );
        assert!(other.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_rejects_unparsable_url() {
        let allow = crate::net_guard::FetchAllowlist::default();
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, "not a url")
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Invalid(_)), "unexpected: {err:?}");
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_maps_http_error_status() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let allow = allow_localhost(&server);
        let url = format!("http://localhost:{}/missing", server.address().port());
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Api(_)), "unexpected: {err:?}");
    }

    #[tokio::test]
    async fn fetch_guarded_bytes_rejects_oversize_content_length() {
        let server = MockServer::start().await;
        let big = vec![0u8; (MAX_SAVE_FILE_BYTES as usize) + 1];
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(big))
            .mount(&server)
            .await;
        let allow = allow_localhost(&server);
        let url = format!("http://localhost:{}/big", server.address().port());
        let err = fetch_guarded_bytes(&fetch_client(&allow), &allow, &url)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FileTooLarge { .. })),
            "unexpected: {err:?}"
        );
    }

    /// `Content-Length` 無しの chunked 応答を返す生 TCP サーバー(wiremock は常に `Content-Length` を付けるため)。
    /// `total` が `None` なら、クライアントが切断するまで書き続ける。
    async fn chunked_server(total: Option<usize>) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = [0u8; 1024];
            let _ = sock.read(&mut req).await;
            if sock
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .await
                .is_err()
            {
                return;
            }
            let chunk = format!("400\r\n{}\r\n", "a".repeat(1024));
            let mut sent = 0usize;
            while total.is_none_or(|t| sent < t) {
                if sock.write_all(chunk.as_bytes()).await.is_err() {
                    return;
                }
                sent += 1024;
            }
            let _ = sock.write_all(b"0\r\n\r\n").await;
        });
        port
    }

    #[tokio::test]
    async fn read_body_limited_aborts_chunked_body_without_content_length_over_limit() {
        let port = chunked_server(None).await;
        let resp = reqwest::get(format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap();
        assert!(resp.content_length().is_none());
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            read_body_limited(resp, 64 * 1024),
        )
        .await;
        let err = result.expect("上限を超えても読み続けている").unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FileTooLarge { .. })),
            "unexpected: {err:?}"
        );
    }

    #[tokio::test]
    async fn read_body_limited_accepts_chunked_body_within_limit() {
        let port = chunked_server(Some(8 * 1024)).await;
        let resp = reqwest::get(format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap();
        let bytes = read_body_limited(resp, 64 * 1024).await.unwrap();
        assert_eq!(bytes.len(), 8 * 1024);
    }

    #[tokio::test]
    async fn read_body_limited_accepts_chunked_body_exactly_at_limit() {
        let port = chunked_server(Some(4 * 1024)).await;
        let resp = reqwest::get(format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap();
        let bytes = read_body_limited(resp, 4 * 1024).await.unwrap();
        assert_eq!(bytes.len(), 4 * 1024);
    }

    fn state_with_summaly(url: &str, imported: bool) -> AppState {
        let settings = crate::store::settings::SettingsStore::new_in_memory();
        let mut data = crate::store::settings::SettingsData::default();
        data.ui.summaly_proxy_url = url.into();
        data.summaly_proxy_imported = imported;
        settings.replace(data).unwrap();
        AppState::new_for_test(settings)
    }

    async fn preview_server() -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/url"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "title": "T" })),
            )
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn fetch_url_preview_reaches_a_user_saved_loopback_proxy() {
        let server = preview_server().await;
        let state = state_with_summaly(
            &format!("http://127.0.0.1:{}/url", server.address().port()),
            false,
        );
        let preview = fetch_url_preview_core(&state, "acc", "https://example.com/")
            .await
            .unwrap();
        assert_eq!(preview.title.as_deref(), Some("T"));
    }

    #[tokio::test]
    async fn a_user_saved_proxy_host_is_not_reachable_by_the_media_fetch() {
        let server = preview_server().await;
        let proxy = format!("http://127.0.0.1:{}/url", server.address().port());
        let state = state_with_summaly(&proxy, false);

        // URLプレビューでは届く
        assert!(
            fetch_url_preview_core(&state, "acc", "https://example.com/")
                .await
                .is_ok()
        );

        // メディア取得(`save_url_to_file` / `fetch_url_bytes` が使うクライアントと許可リスト)では、同じホストでも拒否される
        let before = server.received_requests().await.unwrap().len();
        let err = fetch_guarded_bytes(&state.fetch_http, &state.fetch_allowlist, &proxy)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "unexpected: {err:?}"
        );
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            before,
            "メディア取得ではリクエストが出ない"
        );
    }

    #[tokio::test]
    async fn fetch_url_preview_rejects_an_imported_ip_literal_without_connecting() {
        let server = preview_server().await;
        let state = state_with_summaly(
            &format!("http://127.0.0.1:{}/url", server.address().port()),
            true,
        );
        let err = fetch_url_preview_core(&state, "acc", "https://example.com/")
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::Localized(UiMessage::FetchDestinationBlockedByImportedProxy)
            ),
            "インポート由来の取得先には、保存し直す案内を付ける: {err:?}"
        );
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_url_preview_rejects_an_imported_hostname_resolving_to_loopback() {
        let server = preview_server().await;
        let state = state_with_summaly(
            &format!("http://localhost:{}/url", server.address().port()),
            true,
        );
        let err = fetch_url_preview_core(&state, "acc", "https://example.com/")
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::Localized(UiMessage::FetchDestinationBlockedByImportedProxy)
            ),
            "unexpected: {err:?}"
        );
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_url_preview_rejects_a_redirect_from_a_saved_proxy_to_another_private_host() {
        let target = preview_server().await;
        let proxy = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/url"))
            .respond_with(ResponseTemplate::new(302).insert_header(
                "location",
                format!("http://127.0.0.1:{}/url", target.address().port()),
            ))
            .mount(&proxy)
            .await;
        let state = state_with_summaly(
            &format!("http://127.0.0.1:{}/url", proxy.address().port()),
            false,
        );
        let err = fetch_url_preview_core(&state, "acc", "https://example.com/")
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "unexpected: {err:?}"
        );
        assert!(
            matches!(err, Error::Localized(UiMessage::FetchDestinationBlocked)),
            "手入力の取得先では、保存し直しても直らないので案内しない: {err:?}"
        );
        assert!(target.received_requests().await.unwrap().is_empty());
    }

    #[test]
    fn effective_translate_lang_falls_back_to_ja_when_blank() {
        let mut prefs = crate::domain::UiPrefs::default();
        assert_eq!(effective_translate_lang(&prefs), "ja");

        prefs.translate_target_lang = "".into();
        assert_eq!(effective_translate_lang(&prefs), "ja");

        prefs.translate_target_lang = "   ".into();
        assert_eq!(effective_translate_lang(&prefs), "ja");

        prefs.translate_target_lang = " en ".into();
        assert_eq!(effective_translate_lang(&prefs), "en");
    }

    #[test]
    fn effective_translate_engine_defaults_to_server() {
        let mut prefs = crate::domain::UiPrefs::default();
        assert_eq!(effective_translate_engine(&prefs), TranslateEngine::Server);
        for (v, want) in [
            ("server", TranslateEngine::Server),
            ("local", TranslateEngine::Local),
            (" LOCAL ", TranslateEngine::Local),
            ("", TranslateEngine::Server),
            ("bogus", TranslateEngine::Server),
        ] {
            prefs.translate_engine = v.into();
            assert_eq!(effective_translate_engine(&prefs), want, "{v:?}");
        }
    }

    /// `"[{lang}] {text}"` を返す偽のローカル翻訳器。
    struct Echo;
    impl crate::translate::engine::LocalTranslator for Echo {
        fn translate(&self, text: &str, plamo_lang: &str) -> Result<String> {
            Ok(format!("[{plamo_lang}] {text}"))
        }
    }

    fn state_with_translate_engine(engine: &str, target_lang: &str) -> AppState {
        let state = AppState::new_for_test(crate::store::SettingsStore::new_in_memory())
            .with_local_translate(std::sync::Arc::new(crate::translate::LocalTranslate::new(
                std::sync::Arc::new(|| {
                    Ok(std::sync::Arc::new(Echo)
                        as std::sync::Arc<
                            dyn crate::translate::engine::LocalTranslator,
                        >)
                }),
            )));
        let mut prefs = crate::domain::UiPrefs::default();
        prefs.translate_engine = engine.into();
        prefs.translate_target_lang = target_lang.into();
        state.settings.save_ui(&prefs).unwrap();
        state
    }

    #[tokio::test]
    async fn local_engine_translates_the_given_text_without_an_account() {
        let state = state_with_translate_engine("local", "ja");
        let t = translate_note_core(&state, "no-such-account", "n1", "hello")
            .await
            .unwrap();
        assert_eq!(
            t,
            Some(Translation {
                source_lang: None,
                text: "[ja] hello".into()
            })
        );
    }

    #[tokio::test]
    async fn local_engine_maps_the_target_language_to_plamo() {
        let state = state_with_translate_engine("local", "zh");
        let t = translate_note_core(&state, "a", "n1", "hello")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(t.text, "[zh-hans] hello");
        let state = state_with_translate_engine("local", "en-US");
        let t = translate_note_core(&state, "a", "n1", "こんにちは")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(t.text, "[en] こんにちは");
    }

    #[tokio::test]
    async fn local_engine_rejects_unsupported_target_languages() {
        let state = state_with_translate_engine("local", "pt");
        match translate_note_core(&state, "a", "n1", "hello").await {
            Err(Error::Localized(crate::domain::UiMessage::TranslateLangUnsupported)) => {}
            other => panic!("expected TranslateLangUnsupported, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn local_engine_returns_none_for_blank_text() {
        let state = state_with_translate_engine("local", "ja");
        for blank in ["", "   ", "\n\t"] {
            assert_eq!(
                translate_note_core(&state, "a", "n1", blank).await.unwrap(),
                None,
                "{blank:?}"
            );
        }
    }

    #[tokio::test]
    async fn server_engine_uses_notes_translate_and_never_the_local_model() {
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/translate"))
            .and(body_partial_json(
                serde_json::json!({ "noteId": "n1", "targetLang": "ja" }),
            ))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "sourceLang": "EN", "text": "こんにちは" })),
            )
            .mount(&mock)
            .await;
        // 未知の値("bogus")はサーバー翻訳として扱う。ローカルの偽翻訳器は呼ばれないはず。
        let state = state_with_translate_engine("bogus", "ja");
        state.register_test_account("acc1");
        state.set_test_api_base(mock.uri());

        let t = translate_note_core(&state, "acc1", "n1", "hello")
            .await
            .unwrap();
        assert_eq!(
            t,
            Some(Translation {
                source_lang: Some("EN".into()),
                text: "こんにちは".into()
            })
        );
    }

    #[tokio::test]
    async fn translator_available_follows_the_engine() {
        // ローカル: アカウントやサーバーに関係なく、このビルドの対応状況。
        let state = state_with_translate_engine("local", "ja");
        assert_eq!(
            get_translator_available_core(&state, "none").await.unwrap(),
            crate::translate::is_supported()
        );
        // サーバー: 従来どおり、サーバーごとにキャッシュした値。
        let state = state_with_translate_engine("server", "ja");
        state.set_translator_available("acc1", true);
        assert!(get_translator_available_core(&state, "acc1").await.unwrap());
        state.set_translator_available("acc2", false);
        assert!(!get_translator_available_core(&state, "acc2").await.unwrap());
    }

    fn test_note(id: &str, my_reaction: Option<&str>) -> Note {
        use crate::domain::{User, Visibility};
        Note {
            id: id.into(),
            created_at: 0,
            text: Some("hi".into()),
            cw: None,
            visibility: Visibility::Public,
            local_only: false,
            user: User {
                id: "u1".into(),
                username: "alice".into(),
                host: None,
                name: None,
                avatar_url: None,
                is_bot: false,
                is_cat: false,
                followers_count: 0,
                following_count: 0,
                notes_count: 0,
                emojis: std::collections::HashMap::new(),
                bio: None,
                banner_url: None,
                avatar_blurhash: None,
                instance: None,
            },
            reply_id: None,
            reply_user_id: None,
            renote_id: None,
            reply: None,
            renote: None,
            files: vec![],
            poll: None,
            tags: vec![],
            mentions: vec![],
            emojis: std::collections::HashMap::new(),
            channel_id: None,
            via: None,
            lang: None,
            reactions: my_reaction
                .map(|r| std::collections::HashMap::from([(r.to_string(), 1)]))
                .unwrap_or_default(),
            reaction_count: my_reaction.is_some() as u32,
            renote_count: 0,
            reply_count: 0,
            my_reaction: my_reaction.map(|r| r.to_string()),
            is_renoted_by_me: false,
            is_favorited_by_me: false,
            is_pinned: false,
        }
    }

    /// Issue #182: サーバが NOT_REACTED を返しても unreact は成功として扱い、
    /// キャッシュの my_reaction を確実にクリアする(再起動後に古い値がぶり返さないため)。
    #[tokio::test(flavor = "multi_thread")]
    async fn unreact_core_treats_not_reacted_as_success_and_clears_cache() {
        use crate::api::MisskeyClient;
        use crate::store::SettingsStore;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/reactions/delete"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": { "code": "NOT_REACTED", "message": "You are not reacting to that note." }
            })))
            .mount(&mock)
            .await;

        let client = MisskeyClient::new_with_api_base(reqwest::Client::new(), mock.uri(), None);
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state
            .cache
            .update_note(&test_note("n1", Some("👍")))
            .await
            .unwrap();

        unreact_core(&state, "n1", &client).await.unwrap();

        let cached = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(cached.my_reaction, None);
    }

    /// NOT_REACTED以外のAPIエラーはそのまま伝播し、キャッシュも変更しない。
    #[tokio::test(flavor = "multi_thread")]
    async fn unreact_core_propagates_other_errors_without_touching_cache() {
        use crate::api::MisskeyClient;
        use crate::store::SettingsStore;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/reactions/delete"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({
                "error": { "code": "SOMETHING_ELSE", "message": "unexpected." }
            })))
            .mount(&mock)
            .await;

        let client = MisskeyClient::new_with_api_base(reqwest::Client::new(), mock.uri(), None);
        let state = AppState::new_for_test(SettingsStore::new_in_memory());
        state
            .cache
            .update_note(&test_note("n1", Some("👍")))
            .await
            .unwrap();

        let err = unreact_core(&state, "n1", &client).await.unwrap_err();
        assert!(matches!(err, Error::Api(_)));

        let cached = state.cache.get_note("n1").await.unwrap().unwrap();
        assert_eq!(cached.my_reaction.as_deref(), Some("👍"));
    }

    #[test]
    fn guess_attachment_image_mime_maps_known_extensions() {
        assert_eq!(guess_attachment_image_mime("photo.png"), "image/png");
        assert_eq!(guess_attachment_image_mime("photo.JPG"), "image/jpeg");
        assert_eq!(guess_attachment_image_mime("photo.jpeg"), "image/jpeg");
        assert_eq!(guess_attachment_image_mime("photo.gif"), "image/gif");
        assert_eq!(guess_attachment_image_mime("photo.webp"), "image/webp");
    }

    #[test]
    fn guess_attachment_image_mime_falls_back_for_unknown_or_video_extensions() {
        assert_eq!(
            guess_attachment_image_mime("clip.mp4"),
            "application/octet-stream"
        );
        assert_eq!(
            guess_attachment_image_mime("clip.webm"),
            "application/octet-stream"
        );
        assert_eq!(
            guess_attachment_image_mime("noext"),
            "application/octet-stream"
        );
    }

    #[test]
    fn encode_png_rgba_produces_valid_png_signature() {
        // 2x1 の赤・青ピクセル(RGBA)
        let rgba = [255u8, 0, 0, 255, 0, 0, 255, 255];
        let png_bytes = encode_png_rgba(&rgba, 2, 1).expect("encode should succeed");
        // PNG シグネチャ: 89 50 4E 47 0D 0A 1A 0A
        assert_eq!(
            &png_bytes[0..8],
            &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        );
    }

    #[test]
    fn clipboard_filename_formats_utc_datetime_with_millis() {
        // 2026-07-25T15:30:45.123Z の Unix ミリ秒
        let millis = 1784993445123;
        assert_eq!(
            clipboard_filename(millis),
            "clipboard-20260725-153045-123.png"
        );
    }

    #[test]
    fn ensure_extension_appends_sniffed_extension_when_filename_has_none() {
        // content:// URI 由来のファイル名は "100006972" のように拡張子を持たない
        let png_bytes = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert_eq!(
            ensure_extension("100006972".to_string(), &png_bytes),
            "100006972.png"
        );
    }

    #[test]
    fn ensure_extension_leaves_filename_with_existing_extension_untouched() {
        let png_bytes = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert_eq!(
            ensure_extension("photo.jpg".to_string(), &png_bytes),
            "photo.jpg"
        );
    }

    #[test]
    fn ensure_extension_leaves_filename_unchanged_when_type_undetectable() {
        assert_eq!(
            ensure_extension("100006972".to_string(), &[0, 1, 2, 3]),
            "100006972"
        );
    }

    /// `file_uris_to_paths` 用に、テストごとに一意な一時ディレクトリを作る。
    fn clipboard_files_tmp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tsumugi-clipboard-files-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_uri(path: &std::path::Path) -> String {
        url::Url::from_file_path(path).unwrap().to_string()
    }

    #[test]
    fn file_uris_to_paths_decodes_space_japanese_and_percent_names() {
        let dir = clipboard_files_tmp_dir();
        let names = ["a b.txt", "日本語の動画.mp4", "100%.png"];
        let mut uris = Vec::new();
        let mut expected = Vec::new();
        for n in names {
            let p = dir.join(n);
            std::fs::write(&p, b"x").unwrap();
            uris.push(file_uri(&p));
            expected.push(p.to_str().unwrap().to_string());
        }
        assert_eq!(file_uris_to_paths(&uris), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_uris_to_paths_accepts_absolute_path_of_current_exe() {
        // Windows のドライブレター付きパス(`file:///C:/...`)も含め、どの OS でも
        // 「実在する絶対パス → URI → パス」の往復が一致することを確かめる。
        let exe = std::env::current_exe().unwrap();
        let got = file_uris_to_paths(&[file_uri(&exe)]);
        assert_eq!(got, vec![exe.to_str().unwrap().to_string()]);
    }

    #[test]
    fn file_uris_to_paths_accepts_localhost_host() {
        let dir = clipboard_files_tmp_dir();
        let p = dir.join("a.txt");
        std::fs::write(&p, b"x").unwrap();
        // `file:///tmp/a.txt` を `file://localhost/tmp/a.txt` に書き換える(Unix のみ意味がある形)。
        #[cfg(unix)]
        {
            let uri = file_uri(&p).replacen("file://", "file://localhost", 1);
            assert_eq!(
                file_uris_to_paths(&[uri]),
                vec![p.to_str().unwrap().to_string()]
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_uris_to_paths_skips_non_file_remote_missing_directory_and_garbage() {
        let dir = clipboard_files_tmp_dir();
        let ok = dir.join("ok.txt");
        std::fs::write(&ok, b"x").unwrap();
        let subdir = dir.join("sub");
        std::fs::create_dir_all(&subdir).unwrap();
        let missing = dir.join("missing.txt");

        let uris = vec![
            "https://example.com/a.png".to_string(),
            "ftp://example.com/a.png".to_string(),
            "file://example.com/tmp/remote.txt".to_string(),
            file_uri(&missing),
            file_uri(&subdir),
            "".to_string(),
            "   ".to_string(),
            "not a uri".to_string(),
            file_uri(&ok),
        ];
        assert_eq!(
            file_uris_to_paths(&uris),
            vec![ok.to_str().unwrap().to_string()]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_uris_to_paths_accepts_raw_absolute_paths_from_windows_and_macos() {
        // clipboard-rs の get_files() は、macOS では NSURL.path()、Windows では CF_HDROP 由来の
        // 生パス(`/Users/me/a.png` / `C:\Users\me\a.png`)を返し、file:// URI ではない。
        // Linux(Wayland/X11)だけが file:// URI を返す。
        let dir = clipboard_files_tmp_dir();
        let ok = dir.join("日本語 a.png");
        std::fs::write(&ok, b"x").unwrap();
        let subdir = dir.join("sub");
        std::fs::create_dir_all(&subdir).unwrap();
        let missing = dir.join("missing.png");

        let uris = vec![
            ok.to_str().unwrap().to_string(),
            subdir.to_str().unwrap().to_string(),
            missing.to_str().unwrap().to_string(),
            "relative/path/a.png".to_string(),
            "a.png".to_string(),
        ];
        assert_eq!(
            file_uris_to_paths(&uris),
            vec![ok.to_str().unwrap().to_string()]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_uris_to_paths_empty_input_returns_empty() {
        assert!(file_uris_to_paths(&[]).is_empty());
    }

    #[test]
    fn limit_pasted_keeps_at_most_sixteen() {
        let paths: Vec<String> = (0..20).map(|i| format!("/tmp/{i}")).collect();
        let limited = limit_pasted(paths);
        assert_eq!(limited.len(), MAX_PASTED_FILES);
        assert_eq!(limited.last().unwrap(), "/tmp/15");
        assert!(limit_pasted(Vec::new()).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn file_uris_to_paths_skips_pseudo_filesystems() {
        // /proc/self/environ は通常のファイルとして存在する(is_file が真)が、貼り付けの対象にしない。
        let entries = vec![
            "file:///proc/self/environ".to_string(),
            "/proc/self/status".to_string(),
        ];
        assert!(file_uris_to_paths(&entries).is_empty());
    }
}
