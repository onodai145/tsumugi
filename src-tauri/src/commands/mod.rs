//! Tauri command ハンドラ（invoke 対象）。

pub mod account;
pub mod app;
pub mod cache_backend;
pub mod clip;
pub mod column;
pub mod draft;
pub mod haptics;
pub mod local_model;
pub mod mute;
pub mod note;
pub mod plugin;
pub mod scheduled;
pub mod settings_transfer;
pub mod sound;
pub mod speech;
pub mod speech_core;
pub mod user;

// lib.rs は commands::<mod>::* をフルパス参照するため、この再エクスポートは今は未使用。
#[allow(unused_imports)]
pub use account::{
    complete_miauth, list_accounts, logout, remove_account, start_miauth, switch_account, whoami,
    MiAuthSession,
};
#[allow(unused_imports)]
pub use column::{
    add_column, capture_notes, close_column, fetch_backfill, fetch_notifications_backfill,
    list_antennas, list_channels, list_columns, list_groups, list_user_lists, move_tab, note_count,
    notes_since, rename_column, reorder_groups, resolve_user_acct, resume_column, set_group_auto,
    set_group_width, tql_complete, uncapture_notes, update_column, validate_filter,
    validate_tql_query, OpenedColumn,
};
#[allow(unused_imports)]
pub use mute::{get_mute, get_notify, set_mute, set_notify};
#[allow(unused_imports)]
pub use note::{
    delete_note_cmd, favorite_note, list_custom_emojis, post_note, react, read_clipboard_image,
    renote, unfavorite_note, unreact, upload_bytes, upload_file,
};
#[allow(unused_imports)]
pub use sound::{parse_mml, play_notify_sound};
#[allow(unused_imports)]
pub use user::{
    follow_user, get_user_followers, get_user_following, get_user_notes, get_user_profile,
    unfollow_user, UserProfile,
};
pub mod mcp;
