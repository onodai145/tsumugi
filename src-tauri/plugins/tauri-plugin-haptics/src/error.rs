use serde::{ser::Serializer, Serialize};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(mobile)]
    #[error(transparent)]
    PluginInvoke(#[from] tauri::plugin::mobile::PluginInvokeError),
    /// 触覚入りの音のキャッシュファイルを書けなかった(`io::Error` の文面にフルパスは入らない)。
    #[error("haptic audio cache I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// `app_cache_dir()` が取れなかった。
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[error("haptic audio cache path is not valid UTF-8")]
    NonUtf8Path,
}

impl Serialize for Error {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.to_string().as_ref())
    }
}
