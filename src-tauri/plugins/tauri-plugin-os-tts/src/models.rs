//! Kotlin(`OsTtsPlugin.kt`)とやり取りする型。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 端末の音声合成の声。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub name: String,
    /// BCP 47 の言語タグ。
    pub language: String,
    pub is_default: bool,
    /// 合成にネットワークが要る、または声のデータが端末に無い。
    pub needs_network: bool,
}

#[derive(Debug, Deserialize)]
pub struct VoicesResponse {
    pub voices: Vec<Voice>,
}

#[derive(Debug, Serialize)]
pub struct SynthesizeRequest<'a> {
    pub text: &'a str,
    pub voice: &'a str,
    pub rate: f32,
}

#[derive(Debug, Deserialize)]
pub struct SynthesizeResponse {
    /// Kotlin が `cacheDir/os-tts/` に書いた WAV。呼び出し側が読んで消す。
    pub path: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_voices_response_from_kotlin_is_parsed() {
        let r: VoicesResponse = serde_json::from_str(
            r#"{"voices":[{"name":"ja-jp-x","language":"ja-JP","isDefault":true,"needsNetwork":false}]}"#,
        )
        .unwrap();
        assert_eq!(
            r.voices,
            [Voice {
                name: "ja-jp-x".into(),
                language: "ja-JP".into(),
                is_default: true,
                needs_network: false
            }]
        );
    }
}
