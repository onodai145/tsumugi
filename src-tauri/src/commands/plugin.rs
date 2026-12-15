//! プラグインのコマンド(Issue #559)。全体スイッチと権限は、ここと `plugin/` で確かめる。
//! クリップボードと URL は Rust 側で扱い、画面には `message` と `compose` だけを返す。

use crate::commands::app::current_ui_locale;
use crate::domain::{PluginLimit, UiMessage};
use crate::error::{Error, Result};
use crate::plugin::approval::{self, ApprovalRequest};
use crate::plugin::engine::{Limits, RunError};
use crate::plugin::host::{PluginHost, MAX_RESPONSE_BYTES};
use crate::plugin::install::{self, InstallError};
use crate::plugin::manifest::{
    self, ActionTarget, PluginAction, PluginPermission, MAX_SOURCE_BYTES,
};
use crate::plugin::output::{self, ComposeText, Output};
use crate::plugin::{dto, endpoints};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, Window};

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub enabled: bool,
    pub permissions: Vec<PluginPermission>,
    pub api_read: Vec<String>,
    pub api_write: Vec<String>,
    pub actions: Vec<PluginAction>,
    /// 読めない、ヘッダーが今は通らない、などの理由。あるときは実行できない。
    pub problem: Option<UiMessage>,
}

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginList {
    pub enabled: bool,
    pub plugins: Vec<PluginInfo>,
}

#[derive(Debug, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PluginTarget {
    Note { note_id: String },
    User { user_id: String },
    Compose { text: String, cw: String },
}

#[derive(Debug, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginRunResult {
    pub message: Option<String>,
    pub compose: Option<ComposeText>,
}

pub(crate) fn list(state: &AppState) -> PluginList {
    let settings = state.settings.load_plugins();
    let plugins = settings
        .installed
        .iter()
        .map(|(id, installed)| {
            let mut info = PluginInfo {
                id: id.clone(),
                name: id.clone(),
                version: String::new(),
                author: String::new(),
                description: String::new(),
                enabled: installed.enabled,
                permissions: vec![],
                api_read: vec![],
                api_write: vec![],
                actions: vec![],
                problem: None,
            };
            let parsed = state
                .plugin_files
                .read_source(id)
                .map_err(|_| UiMessage::PluginFile)
                .and_then(|s| {
                    manifest::parse(&s).map_err(|problem| UiMessage::PluginHeader { problem })
                });
            match parsed {
                Ok(m) if m.id == *id => {
                    let (read, write): (Vec<_>, Vec<_>) = m.api.into_iter().partition(|a| {
                        endpoints::lookup(a).is_some_and(|e| e.access == endpoints::Access::Read)
                    });
                    info.name = m.name;
                    info.version = m.version;
                    info.author = m.author;
                    info.description = m.description;
                    info.permissions = m.permissions;
                    info.api_read = read;
                    info.api_write = write;
                    info.actions = m.actions;
                }
                Ok(_) => info.problem = Some(UiMessage::PluginFile),
                Err(problem) => info.problem = Some(problem),
            }
            info
        })
        .collect();
    PluginList {
        enabled: settings.enabled,
        plugins,
    }
}

fn run_error(name: &str, e: RunError) -> Error {
    let name = name.to_string();
    let limit = |limit| UiMessage::PluginLimit {
        name: name.clone(),
        limit,
    };
    match e {
        RunError::Script(detail) => UiMessage::PluginScript {
            name,
            detail: detail.chars().take(500).collect(),
        },
        RunError::ScriptTimeout => limit(PluginLimit::ScriptTime),
        RunError::TotalTimeout => limit(PluginLimit::TotalTime),
        RunError::Memory => limit(PluginLimit::Memory),
        RunError::ApiLimit => limit(PluginLimit::ApiCalls),
        RunError::Cancelled => UiMessage::PluginCancelled,
        RunError::Busy => UiMessage::PluginBusy,
        RunError::Panicked => UiMessage::PluginPanicked { name },
    }
    .into()
}

/// 操作を 1 回実行し、検証した戻り値を返す。戻り値は `(プラグイン名, Output)`。
pub(crate) async fn run_action(
    state: &AppState,
    io: tokio::runtime::Handle,
    account_id: &str,
    plugin_id: &str,
    action_id: &str,
    target: PluginTarget,
) -> Result<(String, Output)> {
    // 先に登録してから設定を読む。無効化は「設定を書いてから中断」なので、取りこぼさない。
    let ticket = state.plugin_runtime.register(plugin_id);
    let settings = state.settings.load_plugins();
    let disabled = || Error::from(UiMessage::PluginDisabled);
    let installed = settings
        .installed
        .get(plugin_id)
        .filter(|p| settings.enabled && p.enabled)
        .ok_or_else(disabled)?;
    let source = state
        .plugin_files
        .read_source(plugin_id)
        .map_err(|_| Error::from(UiMessage::PluginFile))?;
    let m = manifest::parse(&source)
        .map_err(|problem| Error::from(UiMessage::PluginHeader { problem }))?;
    let on = match target {
        PluginTarget::Note { .. } => ActionTarget::Note,
        PluginTarget::User { .. } => ActionTarget::User,
        PluginTarget::Compose { .. } => ActionTarget::Compose,
    };
    if m.id != plugin_id || !m.actions.iter().any(|a| a.id == action_id && a.on == on) {
        return Err(disabled());
    }

    let client = state.client_for(account_id)?;
    let (host_name, _) = state.host_token(account_id)?;
    let fetch = |endpoint: &'static str, body: Value| {
        let client = client.clone();
        async move {
            client
                .post_limited(endpoint, &body, MAX_RESPONSE_BYTES)
                .await
        }
    };
    let input = match target {
        PluginTarget::Note { note_id } => {
            let raw = fetch("notes/show", json!({ "noteId": note_id })).await?;
            json!({ "note": dto::note_input(raw, &host_name)? })
        }
        PluginTarget::User { user_id } => {
            let raw = fetch("users/show", json!({ "userId": user_id })).await?;
            json!({ "user": dto::user_input(raw, &host_name)? })
        }
        PluginTarget::Compose { text, cw } => json!({ "compose": { "text": text, "cw": cw } }),
    };

    // ヘッダーにあり、かつ利用者が承認したものだけ。
    let allowed = m
        .api
        .iter()
        .filter(|a| installed.api.contains(a))
        .cloned()
        .collect();
    let permissions: Vec<PluginPermission> = m
        .permissions
        .iter()
        .filter(|p| installed.permissions.contains(p))
        .copied()
        .collect();
    let host = Arc::new(PluginHost::new(
        client,
        io,
        state.plugin_files.clone(),
        plugin_id.to_string(),
        allowed,
        ticket.cancel.clone(),
    ));
    let result = state
        .plugin_runtime
        .run(
            &ticket,
            source,
            action_id.to_string(),
            input.to_string(),
            host,
            Limits::default(),
        )
        .await
        .map_err(|e| run_error(&m.name, e))?;
    // 実行中に無効にされていたら、結果も適用しない。
    if ticket.cancel.is_cancelled() {
        return Err(UiMessage::PluginCancelled.into());
    }
    let output = output::parse(&result, &permissions, on).map_err(|problem| {
        Error::from(UiMessage::PluginResult {
            name: m.name.clone(),
            problem,
        })
    })?;
    Ok((m.name, output))
}

/// Linux の `rfd`(GTK)は、本文を printf の書式文字列として渡す(rfd 0.17.2 の
/// `gtk_message_dialog_format_secondary_text`)。本文にはプラグインの名前と URL が入るので、
/// `%` を二重にする。他の OS は本文をそのまま表示するので、変えない。
fn dialog_body(body: String) -> String {
    if cfg!(target_os = "linux") {
        body.replace('%', "%%")
    } else {
        body
    }
}

/// 確認ダイアログの 1 行に出す URL の文字数。
const URL_LINE_CHARS: usize = 80;

/// URL を開く確認の本文。URL は全部見せるが、区切りのない長い文字列は GTK が折り返せず、
/// ダイアログが画面より広くなってボタンが押せなくなるので、表示だけ一定の長さで改行する。
fn url_confirm_body(plugin: &str, question: &str, url: &str) -> String {
    let chars: Vec<char> = url.chars().collect();
    let lines: Vec<String> = chars
        .chunks(URL_LINE_CHARS)
        .map(|c| c.iter().collect())
        .collect();
    format!("{plugin}\n{question}\n\n{}", lines.join("\n"))
}

/// Rust 側の OS ダイアログで確認する。画面の中の確認では、画面が乗っ取られると偽れる。
fn confirm(app: &AppHandle, title: &str, body: String, ok: &str, cancel: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    #[allow(unused_mut)]
    let mut dialog = app
        .dialog()
        .message(dialog_body(body))
        .title(title)
        .buttons(MessageDialogButtons::OkCancelCustom(
            ok.into(),
            cancel.into(),
        ));
    // 親のウィンドウを付けないと、Windows と macOS でアプリの背後に出ることがある。
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    dialog.blocking_show()
}

fn install_error(e: InstallError) -> Error {
    match e {
        InstallError::Header(problem) => UiMessage::PluginHeader { problem }.into(),
        InstallError::File => UiMessage::PluginFile.into(),
        InstallError::Settings(e) => e,
    }
}

/// 承認を取って保存する。承認されなければ `None`。ダイアログが待つので、ブロッキングスレッドで動かす。
async fn install_with_dialog(
    app: AppHandle,
    source: String,
    original: Option<String>,
) -> Result<Option<PluginList>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let locale = current_ui_locale(&state);
        let approve = |req: &ApprovalRequest| {
            let t = approval::dialog_text(req, locale);
            confirm(&app, t.title, t.body, t.ok, t.cancel)
        };
        let id = install::install(
            &state.plugin_files,
            &state.settings,
            &source,
            original.as_deref(),
            approve,
        )
        .map_err(install_error)?;
        Ok(id.map(|id| {
            // 古いコードの実行を止める。
            state.plugin_runtime.cancel_plugin(&id);
            list(&state)
        }))
    })
    .await
    .map_err(|e| Error::Invalid(format!("plugin install task failed: {e}")))?
}

#[tauri::command]
#[specta::specta]
pub async fn get_plugins(state: State<'_, AppState>) -> Result<PluginList> {
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn set_plugins_enabled(state: State<'_, AppState>, enabled: bool) -> Result<PluginList> {
    state.settings.set_plugins_enabled(enabled)?;
    if !enabled {
        state.plugin_runtime.cancel_all();
    }
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn add_plugin_from_file(app: AppHandle, window: Window) -> Result<Option<PluginList>> {
    use crate::file_dialogs::{pick_one, Filter};
    let filters = [Filter {
        name: "JavaScript",
        extensions: &["js"],
    }];
    let Some(picked) = pick_one(&window, &filters) else {
        return Ok(None);
    };
    let bytes = crate::commands::mute::read_file_bytes(&app, &picked.to_string()).await?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(UiMessage::PluginHeader {
            problem: manifest::HeaderProblem::TooLarge,
        }
        .into());
    }
    let source = String::from_utf8(bytes).map_err(|_| Error::from(UiMessage::PluginFile))?;
    install_with_dialog(app, source, None).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_plugin(
    app: AppHandle,
    original_id: Option<String>,
    source: String,
) -> Result<Option<PluginList>> {
    install_with_dialog(app, source, original_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_plugin_source(state: State<'_, AppState>, id: String) -> Result<String> {
    if !state.settings.load_plugins().installed.contains_key(&id) {
        return Err(UiMessage::PluginDisabled.into());
    }
    state
        .plugin_files
        .read_source(&id)
        .map_err(|_| UiMessage::PluginFile.into())
}

#[tauri::command]
#[specta::specta]
pub async fn remove_plugin(state: State<'_, AppState>, id: String) -> Result<PluginList> {
    install::uninstall(&state.plugin_files, &state.settings, &id, || {
        state.plugin_runtime.cancel_plugin(&id)
    })
    .map_err(install_error)?;
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn set_plugin_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<PluginList> {
    state.settings.set_plugin_enabled(&id, enabled)?;
    if !enabled {
        state.plugin_runtime.cancel_plugin(&id);
    }
    Ok(list(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn run_plugin_action(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    plugin_id: String,
    action_id: String,
    target: PluginTarget,
) -> Result<PluginRunResult> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    use tauri_plugin_opener::OpenerExt;
    let (name, out) = run_action(
        &state,
        tokio::runtime::Handle::current(),
        &account_id,
        &plugin_id,
        &action_id,
        target,
    )
    .await?;
    let failed = |e: String| {
        Error::from(UiMessage::PluginScript {
            name: name.clone(),
            detail: e,
        })
    };
    if let Some(text) = out.clipboard {
        app.clipboard()
            .write_text(text)
            .map_err(|e| failed(e.to_string()))?;
    }
    if let Some(url) = out.open_url {
        let locale = current_ui_locale(&state);
        let ask = app.clone();
        let shown = url.clone();
        let plugin = name.clone();
        let ok = tauri::async_runtime::spawn_blocking(move || {
            let t = crate::native_text::native_text(locale);
            confirm(
                &ask,
                t.plugin_url_title,
                url_confirm_body(&plugin, t.plugin_url_question, &shown),
                t.plugin_url_ok,
                t.plugin_cancel,
            )
        })
        .await
        .map_err(|e| failed(e.to_string()))?;
        if ok {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| failed(e.to_string()))?;
        }
    }
    Ok(PluginRunResult {
        message: out.message,
        compose: out.compose,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SettingsStore;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn state() -> AppState {
        let dir =
            std::env::temp_dir().join(format!("tsumugi-plugin-test-{}", uuid::Uuid::new_v4()));
        let s = AppState::new_for_test(SettingsStore::new_in_memory()).with_plugins_dir(dir);
        s.register_test_account("a1");
        s
    }

    fn source(api: &str, on: &str, body: &str) -> String {
        format!(
            "/* @tsumugi {{\"apiVersion\":1,\"id\":\"p\",\"name\":\"P\",\"version\":\"1\",\"api\":[{api}],\"actions\":[{{\"id\":\"go\",\"on\":\"{on}\",\"label\":\"Go\"}}]}} */\ntsumugi.action('go', async (input) => {{ {body} }});"
        )
    }

    fn add(s: &AppState, src: &str) {
        s.settings.set_plugins_enabled(true).unwrap();
        install::install(&s.plugin_files, &s.settings, src, None, |_| true)
            .unwrap()
            .unwrap();
    }

    async fn run(s: &AppState, target: PluginTarget) -> Result<Output> {
        run_action(
            s,
            tokio::runtime::Handle::current(),
            "a1",
            "p",
            "go",
            target,
        )
        .await
        .map(|(_, output)| output)
    }

    fn code(r: Result<Output>) -> UiMessage {
        match r {
            Err(Error::Localized(m)) => m,
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetches_the_note_and_passes_the_listed_fields() {
        let mock = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/notes/show"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "n1", "createdAt": "2026-12-14T00:00:00.000Z", "text": "hello",
                "visibility": "public", "user": { "id": "u", "username": "a" }
            })))
            .mount(&mock)
            .await;
        let s = state();
        s.set_test_api_base(mock.uri());
        add(
            &s,
            &source("", "note", "return { message: input.note.text }"),
        );
        let out = run(
            &s,
            PluginTarget::Note {
                note_id: "n1".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(out.message.as_deref(), Some("hello"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_when_the_switch_or_the_plugin_is_off() {
        let s = state();
        add(&s, &source("", "compose", "return {}"));
        let compose = || PluginTarget::Compose {
            text: String::new(),
            cw: String::new(),
        };
        assert!(run(&s, compose()).await.is_ok());
        s.settings.set_plugin_enabled("p", false).unwrap();
        assert_eq!(code(run(&s, compose()).await), UiMessage::PluginDisabled);
        s.settings.set_plugin_enabled("p", true).unwrap();
        s.settings.set_plugins_enabled(false).unwrap();
        assert_eq!(code(run(&s, compose()).await), UiMessage::PluginDisabled);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_a_target_that_does_not_match_the_action() {
        let s = state();
        add(&s, &source("", "compose", "return {}"));
        assert_eq!(
            code(
                run(
                    &s,
                    PluginTarget::User {
                        user_id: "u".into()
                    }
                )
                .await
            ),
            UiMessage::PluginDisabled
        );
    }

    /// ディスク上のコードが書き換わっても、承認した範囲を超えない。
    #[tokio::test(flavor = "multi_thread")]
    async fn api_outside_the_approved_scope_is_refused() {
        let mock = MockServer::start().await;
        let s = state();
        s.set_test_api_base(mock.uri());
        add(&s, &source("", "compose", "return {}"));
        s.plugin_files
            .write_source(
                "p",
                &source(
                    "\"notes/create\"",
                    "compose",
                    "await tsumugi.api('notes/create', { visibility: 'public', text: 'x' })",
                ),
            )
            .unwrap();
        let r = run(
            &s,
            PluginTarget::Compose {
                text: String::new(),
                cw: String::new(),
            },
        )
        .await;
        assert!(matches!(code(r), UiMessage::PluginScript { .. }));
        assert!(mock.received_requests().await.unwrap().is_empty());
    }

    /// 更新で呼べる API が減っても、一覧は出て、理由が分かり、削除できる。
    #[test]
    fn a_plugin_that_no_longer_validates_is_listed_with_the_reason() {
        let s = state();
        add(&s, &source("", "note", "return {}"));
        s.plugin_files
            .write_source("p", &source("\"gone/endpoint\"", "note", "return {}"))
            .unwrap();
        let l = list(&s);
        assert_eq!(l.plugins.len(), 1);
        assert_eq!(l.plugins[0].id, "p");
        assert!(l.plugins[0].actions.is_empty());
        assert!(matches!(
            l.plugins[0].problem,
            Some(UiMessage::PluginHeader { .. })
        ));
        install::uninstall(&s.plugin_files, &s.settings, "p", || {}).unwrap();
        assert!(list(&s).plugins.is_empty());
    }

    /// 区切りのない長い URL は、GTK が折り返せず、ダイアログが画面より広くなってボタンが押せなくなる。
    #[test]
    fn a_long_url_is_broken_into_lines_without_losing_characters() {
        let url = format!("https://example.com/?q={}", "a".repeat(2000));
        let body = url_confirm_body("Name", "open?", &url);
        let shown = body.strip_prefix("Name\nopen?\n\n").unwrap();
        assert!(shown.lines().all(|l| l.chars().count() <= 80));
        assert_eq!(shown.replace('\n', ""), url);
    }

    /// Linux の GTK の実装は、本文を書式文字列として読む。プラグイン名や URL の `%` を渡さない。
    #[test]
    fn dialog_body_is_not_a_format_string_on_linux() {
        let out = dialog_body("a%s%n https://e.com/%E2%80%AE 100%".into());
        if cfg!(target_os = "linux") {
            assert_eq!(out, "a%%s%%n https://e.com/%%E2%%80%%AE 100%%");
        } else {
            assert_eq!(out, "a%s%n https://e.com/%E2%80%AE 100%");
        }
    }
}
