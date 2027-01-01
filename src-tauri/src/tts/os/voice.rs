//! OS の声の一覧の整形と、使う声の選び方(純粋な関数)。

use super::types::OsVoice;
use crate::domain::speech::OS_VOICE_PREFIX;
use crate::tts::engine::Voice;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 指定の声が一覧に無いとき、取り直すまでの間隔(起動中に足された声を拾う。読み上げのたびには取り直さない)。
pub const RELIST_AFTER: Duration = Duration::from_secs(60);

/// 直近の声の一覧。合成のたびに取り直さない(macOS はプロセスの起動になり、Linux は 1 万件を超える)。
#[derive(Default)]
pub struct VoiceCache(Mutex<Option<(Instant, Vec<OsVoice>)>>);

impl VoiceCache {
    pub fn store(&self, voices: &[OsVoice]) {
        *self.0.lock().unwrap() = Some((Instant::now(), voices.to_vec()));
    }

    /// WAV を返す OS だけが使う。
    #[cfg(any(windows, target_os = "macos", target_os = "android", test))]
    pub fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }

    /// 直近の一覧(古くても)。取り直せなかったときに使う。
    pub fn last(&self) -> Option<Vec<OsVoice>> {
        self.0.lock().unwrap().as_ref().map(|(_, v)| v.clone())
    }

    /// `voice_id` の声を選ぶのに、そのまま使える一覧。一覧が無いときと、指定の声が無くて一覧が
    /// `relist_after` 以上古いときは `None`(取り直す)。
    pub fn usable(&self, voice_id: &str, relist_after: Duration) -> Option<Vec<OsVoice>> {
        let cache = self.0.lock().unwrap();
        let (at, voices) = cache.as_ref()?;
        let missing =
            voice_id.starts_with(OS_VOICE_PREFIX) && requested(voice_id, voices).is_none();
        (!missing || at.elapsed() < relist_after).then(|| voices.clone())
    }
}

/// `ja` / `ja-JP` / `ja_JP` の言語の部分が `lang` と同じか。
fn lang_matches(tag: &str, lang: &str) -> bool {
    tag.split(['-', '_'])
        .next()
        .is_some_and(|head| head.eq_ignore_ascii_case(lang))
}

/// 一覧に出して、使ってよい声。ネットワークが要る声(本文が外部に送られる)、空や制御文字を含む名前、
/// 同じ名前の 2 つ目以降を除き、表示言語の声を先に、次に名前の順に並べる。
pub fn selectable(mut voices: Vec<OsVoice>, lang: &str) -> Vec<OsVoice> {
    let mut seen = HashSet::new();
    voices.retain(|v| {
        !v.needs_network
            && !v.name.is_empty()
            && !v.name.chars().any(char::is_control)
            && seen.insert(v.name.clone())
    });
    voices.sort_by(|a, b| {
        (!lang_matches(&a.language, lang), &a.name)
            .cmp(&(!lang_matches(&b.language, lang), &b.name))
    });
    voices
}

/// 画面に出す形。ID は `os:` + 声の名前。
pub fn to_voice(v: &OsVoice) -> Voice {
    Voice {
        id: format!("{OS_VOICE_PREFIX}{}", v.name),
        label: if v.language.is_empty() {
            v.name.clone()
        } else {
            format!("{} ({})", v.name, v.language)
        },
    }
}

/// 指定された声。無くなった声・空・別のエンジンの ID は `None`。
pub fn requested<'a>(voice_id: &str, voices: &'a [OsVoice]) -> Option<&'a OsVoice> {
    let name = voice_id.strip_prefix(OS_VOICE_PREFIX)?;
    voices.iter().find(|v| v.name == name)
}

/// 指定が無いときの声。表示言語の声の中から、`preferred` の名前、OS の既定、先頭の順に選ぶ。
/// WAV を返す OS だけが使う(Linux は、指定が無ければ speech-dispatcher の既定に任せる)。
#[cfg(any(windows, target_os = "macos", target_os = "android", test))]
pub fn default_voice<'a>(
    voices: &'a [OsVoice],
    lang: &str,
    preferred: &[&str],
) -> Option<&'a OsVoice> {
    let matching = || voices.iter().filter(|v| lang_matches(&v.language, lang));
    preferred
        .iter()
        .find_map(|name| matching().find(|v| v.name == *name))
        .or_else(|| matching().find(|v| v.is_default))
        .or_else(|| matching().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(name: &str, language: &str, is_default: bool, needs_network: bool) -> OsVoice {
        OsVoice {
            name: name.into(),
            language: language.into(),
            is_default,
            needs_network,
        }
    }
    fn names(voices: &[OsVoice]) -> Vec<&str> {
        voices.iter().map(|v| v.name.as_str()).collect()
    }

    #[test]
    fn network_and_control_character_voices_are_not_selectable() {
        let out = selectable(
            vec![
                v("net", "ja", true, true),
                v("a\nb", "ja", false, false),
                v("", "ja", false, false),
                v("ok", "ja", false, false),
                v("ok", "ja", false, false),
            ],
            "ja",
        );
        assert_eq!(names(&out), ["ok"]);
    }

    #[test]
    fn the_display_language_comes_first() {
        let out = selectable(
            vec![
                v("A", "en", false, false),
                v("B", "ja-JP", false, false),
                v("0", "en", false, false),
            ],
            "ja",
        );
        assert_eq!(names(&out), ["B", "0", "A"]);
    }

    #[test]
    fn a_missing_requested_voice_is_none() {
        let voices = [v("Kyoko", "ja_JP", false, false)];
        assert_eq!(
            requested("os:Kyoko", &voices).map(|v| v.name.as_str()),
            Some("Kyoko")
        );
        for id in ["os:gone", "", "3", "Kyoko"] {
            assert_eq!(requested(id, &voices), None, "{id}");
        }
    }

    #[test]
    fn the_default_voice_follows_preference_then_os_default_then_first_match() {
        let pick = |voices: &[OsVoice], lang: &str, preferred: &[&str]| {
            default_voice(voices, lang, preferred).map(|v| v.name.clone())
        };
        let voices = [
            v("a", "ja", false, false),
            v("Kyoko", "ja_JP", false, false),
            v("dflt", "ja-JP", true, false),
        ];
        assert_eq!(pick(&voices, "ja", &["Kyoko"]), Some("Kyoko".into()));
        assert_eq!(pick(&voices, "ja", &[]), Some("dflt".into()));
        let voices = [
            v("en", "en-US", true, false),
            v("x", "JA", false, false),
            v("y", "ja", false, false),
        ];
        assert_eq!(pick(&voices, "ja", &[]), Some("x".into()));
        // 好みの声でも、表示言語が違えば使わない。
        let voices = [
            v("Kyoko", "ja_JP", false, false),
            v("E", "en_US", false, false),
        ];
        assert_eq!(pick(&voices, "en", &["Kyoko"]), Some("E".into()));
    }

    #[test]
    fn there_is_no_default_voice_without_a_matching_language() {
        let voices = [v("en", "en-US", true, false), v("none", "", false, false)];
        assert_eq!(default_voice(&voices, "ja", &["Kyoko"]), None);
    }

    #[test]
    fn a_voice_id_has_the_os_prefix_and_the_label_shows_the_language() {
        assert_eq!(
            to_voice(&v("Kyoko", "ja_JP", false, false)),
            Voice {
                id: "os:Kyoko".into(),
                label: "Kyoko (ja_JP)".into()
            }
        );
        assert_eq!(to_voice(&v("x", "", false, false)).label, "x");
    }
}
