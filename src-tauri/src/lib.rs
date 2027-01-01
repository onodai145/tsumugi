// テストでは `let mut p = T::default(); p.field = ..;` の形を使う(Issue #707)。本番コードでは有効のまま。
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

mod api;
mod attribution;
#[cfg(test)]
mod capability_config;
#[cfg(desktop)]
mod clipboard_owner;
mod commands;
#[cfg(test)]
mod csp_config;
#[cfg(all(debug_assertions, desktop))]
mod debug_bridge;
mod domain;
mod error;
mod events;
mod fence;
mod file_dialogs;
mod file_grants;
mod filter;
#[cfg(test)]
mod i18n_guard;
mod main_window;
mod mcp;
mod mml;
mod mobile_intent;
mod native_text;
mod nav_guard;
mod net_guard;
mod network_status;
mod os_ca;
mod plugin;
mod scheduler;
mod session;
mod sound;
mod speech_lane;
mod speech_source;
mod speech_stretch;
mod state;
mod store;
mod stream;
mod tls;
#[cfg(test)]
mod tls_testutil;
mod translate;
mod tts;

use session::KeyringStore;
use state::AppState;
use store::{db, DraftStore, NoteCacheStore, SettingsStore};
use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

/// tauri-specta の command / event 集合を構築する。TS バインディング export と
/// invoke_handler の両方でこの定義を使うため関数に切り出す。
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app::git_commit_hash,
            commands::app::check_latest_release,
            commands::app::open_devtools,
            commands::app::log_frontend_event,
            commands::app::get_pending_share,
            commands::app::get_network_status,
            commands::app::get_ui_locale,
            commands::app::is_safe_mode,
            commands::account::start_miauth,
            commands::account::complete_miauth,
            commands::account::list_accounts,
            commands::account::switch_account,
            commands::account::remove_account,
            commands::account::logout,
            commands::account::whoami,
            commands::account::refresh_instance_meta,
            commands::column::add_column,
            commands::column::split_pane,
            commands::column::resize_pane,
            commands::column::set_pane_auto,
            commands::column::move_pane,
            commands::column::load_pane_layout,
            commands::column::discard_empty_group,
            commands::column::resume_column,
            commands::column::reconnect_column,
            commands::column::list_groups,
            commands::column::list_columns,
            commands::column::note_count,
            commands::column::notes_since,
            commands::column::get_debug_metrics,
            commands::column::prune_note_cache,
            commands::column::fetch_backfill,
            commands::column::fetch_notifications_backfill,
            commands::column::close_column,
            commands::column::set_group_width,
            commands::column::set_group_auto,
            commands::column::reorder_groups,
            commands::column::move_tab,
            commands::column::capture_notes,
            commands::column::uncapture_notes,
            commands::column::validate_filter,
            commands::column::validate_tql_query,
            commands::column::tql_complete,
            commands::column::list_user_lists,
            commands::column::list_antennas,
            commands::column::list_channels,
            commands::column::resolve_user_acct,
            commands::column::rename_column,
            commands::column::set_column_notify,
            commands::column::update_column,
            commands::column::search_cache_notes,
            commands::column::get_search_capabilities,
            commands::column::search_server_notes,
            commands::scheduled::get_schedule_capabilities,
            commands::scheduled::schedule_note,
            commands::scheduled::list_scheduled_notes,
            commands::scheduled::cancel_scheduled_note,
            commands::scheduled::schedule_note_local,
            commands::scheduled::list_local_scheduled_notes,
            commands::scheduled::cancel_local_scheduled_note,
            commands::scheduled::post_local_scheduled_now,
            commands::note::post_note,
            commands::note::renote,
            commands::note::delete_note_cmd,
            commands::note::react,
            commands::note::unreact,
            commands::note::get_note_reactions,
            commands::note::get_note_renotes,
            commands::note::favorite_note,
            commands::note::unfavorite_note,
            commands::note::get_translator_available,
            commands::note::translate_note,
            commands::local_model::get_local_model_status,
            commands::local_model::start_local_model_download,
            commands::local_model::cancel_local_model_download,
            commands::local_model::delete_local_model,
            commands::local_model::is_translate_lang_supported,
            commands::note::vote_poll,
            commands::note::list_custom_emojis,
            commands::note::upload_file,
            commands::note::pick_attachments,
            commands::note::upload_bytes,
            commands::note::read_clipboard_image,
            commands::note::read_clipboard_files,
            commands::note::read_clipboard_text,
            commands::note::list_drive_files,
            commands::note::list_drive_folders,
            commands::note::save_url_to_file,
            commands::note::read_attachment_preview,
            commands::note::search_users,
            commands::note::search_hashtags,
            commands::note::fetch_url_preview,
            commands::note::get_drive_file,
            commands::draft::list_drafts,
            commands::draft::save_draft,
            commands::draft::delete_draft,
            commands::draft::get_auto_draft,
            commands::draft::save_auto_draft,
            commands::draft::clear_auto_draft,
            commands::haptics::vibrate,
            commands::mute::get_mute,
            commands::mute::set_mute,
            commands::mute::get_notify,
            commands::mute::set_notify,
            commands::mute::get_ui_prefs,
            commands::mute::set_ui_prefs,
            commands::mute::get_summaly_proxy_imported,
            commands::mute::trust_summaly_proxy,
            commands::mute::pick_notify_sound,
            commands::mute::pick_background_media,
            commands::sound::play_notify_sound,
            commands::sound::parse_mml,
            commands::mute::sync_server_mutes,
            commands::mute::mute_user,
            commands::mute::unmute_user,
            commands::mute::block_user,
            commands::mute::unblock_user,
            commands::mute::renote_mute_user,
            commands::mute::unrenote_mute_user,
            commands::settings_transfer::export_settings,
            commands::settings_transfer::pick_settings_import,
            commands::settings_transfer::import_settings,
            commands::settings_transfer::accounts_without_token,
            commands::clip::list_clips,
            commands::clip::create_clip,
            commands::clip::add_note_to_clip,
            commands::user::get_user_profile,
            commands::user::follow_user,
            commands::user::unfollow_user,
            commands::user::get_user_notes,
            commands::user::get_user_followers,
            commands::user::get_user_following,
            commands::user::report_user,
            commands::user::list_user_lists_with_membership,
            commands::user::add_user_to_list,
            commands::user::remove_user_from_list,
            commands::cache_backend::get_cache_backend,
            commands::cache_backend::set_cache_backend,
            commands::mcp::get_mcp_status,
            commands::mcp::set_mcp_enabled,
            commands::mcp::set_mcp_port,
            commands::mcp::set_mcp_account_exposed,
            commands::mcp::get_mcp_token,
            commands::mcp::regenerate_mcp_token,
            commands::speech::get_speech_settings,
            commands::speech::set_speech_settings,
            commands::speech::set_column_speech,
            commands::speech::list_speech_voices,
            commands::speech::speak_note,
            commands::speech::test_speech,
            commands::speech::stop_speech,
            commands::speech::get_speech_status,
            commands::speech_core::get_speech_core_info,
            commands::speech_core::get_speech_core_terms,
            commands::speech_core::start_speech_core_download,
            commands::speech_core::cancel_speech_core_download,
            commands::speech_core::delete_speech_core_pack,
            commands::speech_core::list_speech_core_voices,
            commands::speech::list_os_speech_voices,
            commands::plugin::get_plugins,
            commands::plugin::set_plugins_enabled,
            commands::plugin::add_plugin_from_file,
            commands::plugin::save_plugin,
            commands::plugin::get_plugin_source,
            commands::plugin::remove_plugin,
            commands::plugin::set_plugin_enabled,
            commands::plugin::run_plugin_action,
        ])
        .events(collect_events![
            events::ColumnNote,
            events::ColumnNoteUpdated,
            events::ColumnNotification,
            events::ColumnConnectionState,
            events::ColumnGapFill,
            events::ColumnNotificationGapFill,
            events::ScheduledPostPosted,
            events::ScheduledPostFailed,
            events::LocalModelStatusChanged,
            events::SpeechStatusChanged,
            events::SpeechCoreStatusChanged,
        ])
}

/// TS 生成の設定。i64 の扱いはフィールド単位で `#[specta(type = specta_typescript::Number)]`
/// を付けて JS `number` へ（epoch 秒は 2^53 に十分収まるため精度損失なし。domain/note.rs 参照）。
#[cfg(all(debug_assertions, not(any(target_os = "android", target_os = "ios"))))]
fn ts_config() -> specta_typescript::Typescript {
    specta_typescript::Typescript::default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // reqwest 0.13(rustls-no-provider)の Client を作る前に暗号プロバイダを導入する(Issue #539)。
    tls::install_crypto_provider();
    // OS の CA が 1 つも読めない環境では、このあとの `Client` の作成が失敗して、理由の分からない panic になる。
    // 先に確かめて、原因を言って止まる(Issue #539)。
    if let Err(e) = tls::preflight() {
        panic!("{e}");
    }

    let builder = specta_builder();

    // 開発ビルド時のみ、Rust→TS 型・invoke ラッパをフロントへ生成（二重管理回避）。
    // モバイルはアプリサンドボックス内で動くため ../frontend という相対パスが存在せず、
    // デスクトップ限定の処理とする（Android debugビルドでの起動時クラッシュを防ぐ）。
    #[cfg(all(debug_assertions, not(any(target_os = "android", target_os = "ios"))))]
    builder
        .export(ts_config(), "../frontend/src/bindings/tauri.gen.ts")
        .expect("failed to export typescript bindings");

    let tauri_builder = tauri::Builder::default();

    // 多重起動防止(Issue #53)。ノートキャッシュを SQLite に保存しており、複数プロセスが
    // 同時に起動すると DB 書き込みが競合しうるため、二重起動時は既存ウィンドウへフォーカスする。
    #[cfg(desktop)]
    let tauri_builder =
        tauri_builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));

    // Android ではメイン WebView が外部オリジンへ自分で遷移してしまうため、Rust 側でも止める(Issue #660)。
    #[cfg(target_os = "android")]
    let tauri_builder = tauri_builder.plugin(nav_guard::plugin());
    // OS 標準の音声合成(Issue #837)。画面には公開しない。
    #[cfg(target_os = "android")]
    let tauri_builder = tauri_builder.plugin(tauri_plugin_os_tts::init());

    tauri_builder
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_haptics::init())
        .invoke_handler({
            // fetch_url_bytes は生バイト列(tauri::ipc::Response)を返すため specta の型生成に
            // 載せられない。それ以外は従来どおり specta 側の handler に委譲する。
            let specta_handler = builder.invoke_handler();
            let raw_handler: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> =
                Box::new(tauri::generate_handler![commands::note::fetch_url_bytes]);
            move |invoke| {
                if invoke.message.command() == "fetch_url_bytes" {
                    raw_handler(invoke)
                } else {
                    specta_handler(invoke)
                }
            }
        })
        .setup(move |app| {
            builder.mount_events(app);

            // Android の OS 検証器(Kotlin コンポーネント)を使えるようにする(Issue #539)。
            // reqwest の Client はこのあと(モデル用・AppState::new)で作るので、最初に終えておく。
            #[cfg(target_os = "android")]
            if let Err(e) = tls::init_android() {
                // WebSocket は接続エラー(再接続のバックオフ)になるが、reqwest の https は最初のハンドシェイクで
                // 検証器の `expect` が panic する(上流の挙動)。起動直後に見つけられるよう、ここで目立つログを残す。
                log::error!("android platform verifier init failed (https requests will panic): {e}");
            }

            // 設定はプレーンテキスト(JSON)で app_config_dir に、ノートキャッシュは
            // SQLite で app_cache_dir に、それぞれ分けて置く（設定はバックアップしやすく
            // 人が読める形に、キャッシュは破棄しても再取得で復元できるので分離する）。
            let config_dir = app.path().app_config_dir().expect("no app config dir");
            std::fs::create_dir_all(&config_dir).expect("failed to create app config dir");
            let cache_dir = app.path().app_cache_dir().expect("no app cache dir");
            std::fs::create_dir_all(&cache_dir).expect("failed to create app cache dir");

            // Task 2 (import_background_media, commands/mute.rs) は app_data_dir()/backgrounds を
            // 使っているため、ここも同じディレクトリに揃える(config_dir にすると2つのタスクが
            // 別々のディレクトリを見てしまい、起動時の gc_unused_background_files が機能しなくなる)。
            let backgrounds_dir =
                app.path().app_data_dir().expect("no app data dir").join("backgrounds");
            let settings_path = config_dir.join("settings.json");
            let settings = if settings_path.exists() {
                SettingsStore::new(settings_path, backgrounds_dir.clone())
                    .expect("failed to open settings file")
            } else {
                // 旧バージョン(設定+キャッシュがSQLite一体型 tsumugi.db)からの一回限りの移行。
                // 新設定ファイルがまだ無く、旧 app_data_dir/tsumugi.db が存在する場合のみ実行する。
                let legacy_path = app.path().app_data_dir().ok().map(|d| d.join("tsumugi.db"));
                match legacy_path.filter(|p| p.exists()) {
                    Some(legacy_path) => {
                        let legacy_conn = db::open_settings(&legacy_path)
                            .expect("failed to open legacy settings db");
                        let settings = store::settings::migrate_from_legacy_sqlite(
                            &settings_path,
                            &legacy_conn,
                            &backgrounds_dir,
                        )
                        .expect("failed to migrate legacy settings");
                        drop(legacy_conn);
                        let backup_path = legacy_path.with_extension("db.bak");
                        std::fs::rename(&legacy_path, &backup_path)
                            .expect("failed to back up legacy db");
                        log::info!(
                            "migrated legacy settings from {} to {} (backed up old db to {})",
                            legacy_path.display(),
                            settings_path.display(),
                            backup_path.display()
                        );
                        settings
                    }
                    None => SettingsStore::new(settings_path, backgrounds_dir.clone())
                        .expect("failed to create settings file"),
                }
            };

            // 未保存で設定を閉じた/落ちた場合に backgrounds/ に残る使われなくなったファイルを
            // 起動時にまとめて掃除する(I1)。失敗しても起動をブロックしない。
            match settings.load_ui() {
                Ok(ui) => {
                    if let Err(e) = commands::mute::gc_unused_background_files(
                        &backgrounds_dir,
                        ui.background_path.as_deref(),
                    ) {
                        log::warn!("failed to gc unused background files: {e}");
                    }
                }
                Err(e) => {
                    log::warn!("failed to load ui prefs for background gc: {e}");
                }
            }

            let drafts_path = config_dir.join("drafts.json");
            let drafts = DraftStore::new(drafts_path).expect("failed to open drafts file");
            // クライアント側の予約投稿(Issue #60 B)。起動時に、送信中のまま残っていた予約は結果が
            // 分からないため、再送せず失敗にする。
            let scheduled_posts = store::ScheduledPostStore::new(config_dir.join("scheduled_posts.json"))
                .expect("failed to open scheduled posts file");
            match scheduled_posts.recover_posting() {
                Ok(0) => {}
                Ok(n) => log::warn!("{n} scheduled post(s) were left in 'posting'; marked as failed"),
                Err(e) => log::warn!("failed to recover scheduled posts: {e}"),
            }

            // 設定(UiPrefs.enable_file_logging)でON/OFFする(Issue #12: 「謎のタイミングで
            // 通知が来る」の調査用に、リリースビルドでもWS再接続/pingタイムアウトのログを
            // 残せるようにする)。既定ターゲット(Stdout + LogDir)のうち LogDir 側がアプリの
            // ログディレクトリに永続化される。切替はプラグイン登録の性質上、次回起動から反映。
            // devビルドでは設定に関係なく常に登録する(Issue #241: cargo tauri dev中に
            // log::info!等が無音でどこにも出ないと調査しづらいため)。releaseビルドの挙動は
            // enable_file_logging設定通りで変更なし。
            if cfg!(debug_assertions) || settings.load_ui().unwrap_or_default().enable_file_logging {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        // フロントの"発火"系詳細ログ(commands::app::log_frontend_event)だけは
                        // Debugレベルで送っている(Backstage UIには出さずファイルにだけ残すため)。
                        // 全体をDebugにすると依存クレートのログまで大量に混ざるので target 限定で緩める。
                        .level_for("frontend", log::LevelFilter::Debug)
                        // Misskey APIアクセスログ(Issue #241、api/client.rs::post)。debugビルド限定に
                        // すると、enable_file_logging設定でreleaseビルドの本番動作を追いたい場面
                        // (Issue #12)でこそ肝心のAPI呼び出しログが見えなくなり本末転倒なので、
                        // devビルドに限らず常時有効にする。
                        .level_for("api", log::LevelFilter::Debug)
                        // Streaming受信時のフィルタ/ミュートdropログ(Issue #241、stream/connection.rs)。
                        // 上記と同じ理由でdevビルド限定にはしない。
                        .level_for("filter", log::LevelFilter::Debug)
                        // 既定(RotationStrategy::KeepOne、上限40KB、アーカイブ無し)のままだと、
                        // 上記2ターゲットのDebugログでファイルが数分で一巡し、enable_file_loggingが
                        // 本来残したいWS再接続/pingタイムアウトの長期ログ(Issue #12)が消えてしまう。
                        // 上限を広げ、アーカイブせず削除するKeepOneではなく複数世代を残すKeepSomeに
                        // 変更することで、Debugログを流しつつ過去分も一定期間追えるようにする。
                        .max_file_size(2_000_000) // 1ファイルあたり2MB
                        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5)) // 直近5世代まで保持
                        .build(),
                )?;
            }

            // Linux はメインウィンドウをここで作る(`main_window`)。ウィンドウを使う処理より前、かつ
            // 「拡張が無い」の警告が残るようにログの登録より後。
            #[cfg(target_os = "linux")]
            main_window::create(app)?;

            let cache_conn =
                db::open_cache(&cache_dir.join("cache.db")).expect("failed to open cache db");
            let configured_backend = settings.load_cache_backend().unwrap_or_default();
            let cache_backend: std::sync::Arc<dyn store::note_cache::NoteCacheBackend> = match configured_backend {
                domain::CacheBackendConfig::Sqlite => {
                    std::sync::Arc::new(store::SqliteBackend::new(cache_conn))
                }
                domain::CacheBackendConfig::Postgres { host, port, database, user, tls } => {
                    match session::load_cache_backend_password() {
                        Ok(Some(password)) => {
                            let params = store::postgres_backend::PostgresConnectParams {
                                host, port, database, user, password, tls,
                            };
                            match tauri::async_runtime::block_on(store::postgres_backend::PostgresBackend::connect(&params)) {
                                Ok(backend) => std::sync::Arc::new(backend),
                                Err(e) => {
                                    log::error!(
                                        "failed to connect to configured Postgres cache backend at startup, \
                                         falling back to SQLite cache: {e}"
                                    );
                                    std::sync::Arc::new(store::SqliteBackend::new(cache_conn))
                                }
                            }
                        }
                        _ => {
                            log::error!(
                                "Postgres cache backend configured but no password found in keyring, \
                                 falling back to SQLite cache"
                            );
                            std::sync::Arc::new(store::SqliteBackend::new(cache_conn))
                        }
                    }
                }
                domain::CacheBackendConfig::MySql { host, port, database, user, tls } => {
                    match session::load_cache_backend_password() {
                        Ok(Some(password)) => {
                            let params = store::mysql_backend::MySqlConnectParams {
                                host, port, database, user, password, tls,
                            };
                            match tauri::async_runtime::block_on(store::mysql_backend::MySqlBackend::connect(&params)) {
                                Ok(backend) => std::sync::Arc::new(backend),
                                Err(e) => {
                                    log::error!(
                                        "failed to connect to configured MySQL cache backend at startup, \
                                         falling back to SQLite cache: {e}"
                                    );
                                    std::sync::Arc::new(store::SqliteBackend::new(cache_conn))
                                }
                            }
                        }
                        _ => {
                            log::error!(
                                "MySQL cache backend configured but no password found in keyring, \
                                 falling back to SQLite cache"
                            );
                            std::sync::Arc::new(store::SqliteBackend::new(cache_conn))
                        }
                    }
                }
            };
            let cache = NoteCacheStore::new_from_arc(cache_backend);
            // ローカル翻訳(Issue #603)。モデルは app_data_dir/models/ に置く。対応していないビルドでは「非対応」を返す。
            let models_dir = app.path().app_data_dir().expect("no app data dir").join("models");
            let local_translate = std::sync::Arc::new(translate::LocalTranslate::with_models_dir(models_dir.clone()));
            // モデルのダウンロードは固定のURLだけに接続し、私的アドレスは拒否する（許可リストは空）。
            let model_http = net_guard::build_fetch_client(state::USER_AGENT, net_guard::FetchAllowlist::default())
                .expect("failed to build the model download client");
            let local_models =
                std::sync::Arc::new(translate::LocalModels::new(models_dir, model_http.clone(), local_translate.clone()));
            // 内蔵 VOICEVOX CORE(Issue #625 段階2)。取得物は app_data_dir/voicevox/ に置く。
            // 古い版・途中のファイルは、ロードより前に掃除する。使われなくなったモデルは、アイドルで解放する。
            let speech_core = std::sync::Arc::new(tts::voicevox::SpeechCore::new(
                app.path().app_data_dir().expect("no app data dir").join("voicevox"),
                model_http.clone(),
            ));
            speech_core.store.clean_stale();
            tauri::async_runtime::spawn(tts::voicevox::engine::run_idle_sweeper(
                speech_core.engine.clone(),
                tts::voicevox::engine::IDLE_UNLOAD,
                tts::voicevox::engine::SWEEP_INTERVAL,
            ));
            // OS 標準の音声合成(Issue #837)。既定の声は、いまの表示言語で選ぶ。
            let handle = app.handle().clone();
            let speech_os = std::sync::Arc::new(tts::os::OsSpeech::new(
                app.handle(),
                std::sync::Arc::new(move || {
                    commands::app::current_ui_locale(&handle.state::<AppState>()).tag()
                }),
            ));
            translate::manager::spawn_idle_sweeper(
                local_translate.clone(),
                translate::IDLE_UNLOAD,
                translate::SWEEP_INTERVAL,
            );
            app.manage(
                AppState::new(Box::new(KeyringStore), settings, drafts, cache, cache_dir.clone())
                    .with_scheduled_posts(scheduled_posts)
                    .with_local_translate(local_translate)
                    .with_local_models(local_models)
                    .with_speech_core(speech_core)
                    .with_speech_os(speech_os)
                    .with_plugins_dir(
                        app.path().app_data_dir().expect("no app data dir").join("plugins"),
                    ),
            );
            scheduler::spawn(app.handle().clone());
            // 読み上げのワーカー(Issue #625)。キューが空の間は待つだけで、設定がオフなら何もしない。
            tts::runtime::spawn(app.handle().clone());

            // 既存の column_note から、アカウントの帰属を埋め直す(Issue #557)。`note_account` が空のときだけ
            // 動く一度きりの移行(`attribution::backfill_all`)。
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Some(state) = handle.try_state::<AppState>() {
                    attribution::backfill_all(&state.settings, &state.cache).await;
                }
            });

            // MCPサーバー(Issue #557)。設定がオンのときだけ起動する(既定はオフ)。バインド失敗は
            // 状態(`Error`)に残るだけで、アプリの起動は止めない。
            #[cfg(desktop)]
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = mcp::server::reconcile(&handle).await {
                        log::warn!("MCP server did not start: {e:?}");
                    }
                });
            }

            // Linux(WebKitGTK): wry がデフォルトで input method の preedit(IME変換中の
            // 未確定文字列インライン表示)を無効化しているため、明示的に再度有効化する。
            // 無効化されたままだと fcitx5 等が候補ウィンドウをカーソル位置にアンカー
            // 表示する前提になるが、環境によってはその代替表示も出ず、変換中の文字列が
            // どこにも見えなくなる(Issue #10)。
            #[cfg(target_os = "linux")]
            if let Some(webview) = app.get_webview_window("main") {
                let _ = webview.with_webview(|w| {
                    use webkit2gtk::WebViewExt;
                    if let Some(input_context) = w.inner().input_method_context() {
                        use webkit2gtk::InputMethodContextExt;
                        input_context.set_enable_preedit(true);
                    }
                });
            }

            // Claude等がユーザーの実行中インスタンスに対してJSを実行し、DOM調査/console.log
            // 確認を行うためのデバッグ専用ブリッジ(Issue #232)。デバッグビルド限定。
            #[cfg(all(debug_assertions, desktop))]
            debug_bridge::spawn(app.handle().clone());

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // speech-dispatcher は、アプリが終わっても読み上げを続ける。終了の前に取り消しを送り終える(Issue #837)。
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    tauri::async_runtime::block_on(state.speech.stop_and_wait(EXIT_SPEECH_WAIT));
                }
            }
        });
}

/// 終了のときに、読み上げの取り消しを待つ上限。
const EXIT_SPEECH_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

#[cfg(test)]
mod specta_export {
    use super::*;

    /// tauri-specta 推奨パターン: TS バインディング生成をテストで行う。
    /// `cargo test` で frontend/src/bindings/tauri.gen.ts を再生成し、
    /// 生成が成功すること + serde の camelCase が TS へ反映されていることを検証する。
    #[test]
    fn generates_frontend_bindings() {
        let path = "../frontend/src/bindings/tauri.gen.ts";
        specta_builder()
            .export(ts_config(), path)
            .expect("failed to export typescript bindings");

        let ts = std::fs::read_to_string(path).expect("bindings file not written");
        // command が生成されている（camelCase 化される）
        assert!(ts.contains("startMiauth"), "missing startMiauth in:\n{ts}");
        assert!(ts.contains("completeMiauth"));
        assert!(ts.contains("whoami"));
        // MCPサーバー(Issue #557)のコマンドと型
        assert!(ts.contains("getMcpStatus"), "missing getMcpStatus command");
        assert!(
            ts.contains("setMcpEnabled"),
            "missing setMcpEnabled command"
        );
        assert!(ts.contains("setMcpPort"), "missing setMcpPort command");
        assert!(
            ts.contains("setMcpAccountExposed"),
            "missing setMcpAccountExposed command"
        );
        assert!(ts.contains("getMcpToken"), "missing getMcpToken command");
        assert!(
            ts.contains("regenerateMcpToken"),
            "missing regenerateMcpToken command"
        );
        assert!(
            ts.contains("McpStatus") && ts.contains("exposedAccountIds"),
            "missing McpStatus type"
        );
        // サーバーサイド検索(Issue #430)のコマンドと型
        assert!(
            ts.contains("searchServerNotes"),
            "missing searchServerNotes command"
        );
        assert!(
            ts.contains("getSearchCapabilities"),
            "missing getSearchCapabilities command"
        );
        // 予約投稿(Issue #60)のコマンドと型
        assert!(ts.contains("scheduleNote"), "missing scheduleNote command");
        assert!(
            ts.contains("listScheduledNotes"),
            "missing listScheduledNotes command"
        );
        assert!(
            ts.contains("cancelScheduledNote"),
            "missing cancelScheduledNote command"
        );
        assert!(
            ts.contains("getScheduleCapabilities"),
            "missing getScheduleCapabilities command"
        );
        assert!(
            ts.contains("scheduledAt: number") || ts.contains("scheduledAt:number"),
            "ScheduledNote.scheduled_at should export as number (camelCase)"
        );
        // クライアント側予約(Issue #60 B)のコマンド・型・イベント
        assert!(
            ts.contains("scheduleNoteLocal"),
            "missing scheduleNoteLocal command"
        );
        assert!(
            ts.contains("listLocalScheduledNotes"),
            "missing listLocalScheduledNotes command"
        );
        assert!(
            ts.contains("cancelLocalScheduledNote"),
            "missing cancelLocalScheduledNote command"
        );
        assert!(
            ts.contains("postLocalScheduledNow"),
            "missing postLocalScheduledNow command"
        );
        assert!(
            ts.contains("LocalScheduledNote"),
            "missing LocalScheduledNote type"
        );
        assert!(
            ts.contains("ScheduledPostPosted"),
            "missing ScheduledPostPosted event"
        );
        assert!(
            ts.contains("ScheduledPostFailed"),
            "missing ScheduledPostFailed event"
        );
        assert!(
            ts.contains("\"pending\"") && ts.contains("\"expired\""),
            "LocalScheduleStatus should export camelCase variants"
        );
        assert!(
            ts.contains("dateRange"),
            "SearchCapabilities.date_range should be camelCase"
        );
        // serde(rename_all="camelCase") が specta 経由で TS に反映されていること
        assert!(
            ts.contains("displayName"),
            "Account.display_name should be camelCase (displayName). serde rename not applied:\n{ts}"
        );
        assert!(
            ts.contains("followersCount"),
            "User.followers_count should be camelCase"
        );
        // Issue #612: コマンドは画面からパスを受け取らない。ファイルは FileGrants の識別子で扱う。
        // 正規表現が空振りして素通りしないよう、見つかったコマンドの数も確かめる。
        let command_re = regex::Regex::new(r"(?m)^\t(\w+): \(([^)]*)\) =>").unwrap();
        let mut checked = 0;
        for cap in command_re.captures_iter(&ts) {
            checked += 1;
            for param in cap[2].split(',') {
                let name = param.trim().split(':').next().unwrap_or("").trim();
                assert!(
                    !matches!(name, "path" | "paths" | "filePath" | "filePaths"),
                    "command `{}` takes a path argument `{name}`: use a FileGrants id instead",
                    &cap[1]
                );
            }
        }
        assert!(
            checked > 100,
            "コマンドの検査が空振りしている({checked} 件)"
        );
        assert!(
            !ts.contains("filePaths"),
            "共有の型にパスが残っている(SharedContent は files を持つ)"
        );
        // token を戻り値に含めていないこと（型に token フィールドが無い）
        assert!(
            !ts.contains("token:"),
            "bindings unexpectedly expose a token field:\n{ts}"
        );
        // Phase 2: command と event が生成されていること
        assert!(ts.contains("addColumn"), "missing addColumn command");
        assert!(ts.contains("ColumnNote"), "missing ColumnNote event type");
        assert!(
            ts.contains("createdAt"),
            "Note.created_at should be camelCase"
        );
        // i64(created_at) が number として出ていること（BigInt ではない）
        assert!(
            ts.contains("createdAt: number") || ts.contains("createdAt:number"),
            "created_at should export as number:\n{ts}"
        );
        // MML 着メロ(Issue #75)のコマンドと型
        assert!(ts.contains("parseMml"), "missing parseMml command");
        assert!(ts.contains("MmlParseResult"), "missing MmlParseResult type");
        assert!(
            ts.contains("startSec"),
            "NoteEvent.start_sec should be camelCase"
        );
        assert!(
            ts.contains("\"parsed\"") && ts.contains("\"invalid\""),
            "MmlParseResult status tags"
        );
        assert!(ts.contains("export type Timbre"), "missing Timbre type");
        assert!(
            ts.contains("\"epiano\""),
            "Timbre variants must be camelCase strings"
        );
        // OS 標準の音声合成(Issue #837)
        assert!(
            ts.contains("listOsSpeechVoices"),
            "missing listOsSpeechVoices command"
        );
    }
}
