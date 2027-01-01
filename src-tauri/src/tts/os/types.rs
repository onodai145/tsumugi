//! OS の音声合成の実装と、共通部分がやり取りする型。
//! クレート内の他の型には依存しない(`windows.rs` とこのファイルだけを、Windows 向けに単独で型検査できるように)。

/// OS が持っている声。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsVoice {
    pub name: String,
    /// `ja` / `ja-JP` / `ja_JP` のような言語タグ。分からなければ空。
    pub language: String,
    /// OS の既定の声。
    pub is_default: bool,
    /// 合成にネットワークが要る(本文が外部に送られる)。使わない。
    pub needs_network: bool,
}

/// `detail` は英語の短い説明。**本文とフルパスを入れない**(画面とログに出る)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsError {
    /// 使えない(デーモンや声が無い、など)。
    Unavailable(String),
    /// 合成に失敗した。
    Failed(String),
}
