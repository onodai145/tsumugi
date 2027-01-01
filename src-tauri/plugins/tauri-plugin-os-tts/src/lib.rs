//! Android の `TextToSpeech` で、本文を WAV ファイルに合成する(tsumugi の Issue #837)。
//! Rust から呼ぶためだけのプラグインで、画面には何も公開しない。
//!
//! `models.rs` と `error.rs` は、本体(`src-tauri/src/tts/os/mod.rs`)のテストからも読み込む。
//! どちらも、このクレートの他のモジュールに依存させないこと。

mod error;
mod models;

#[cfg(target_os = "android")]
mod mobile;

pub use error::{Error, Result};
pub use models::Voice;

#[cfg(target_os = "android")]
pub use mobile::{init, OsTts, OsTtsExt};
